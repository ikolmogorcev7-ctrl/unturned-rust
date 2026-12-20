//! An immutable triangle list per definition and one small instance stream.
//! Camera movement that leaves the same items visible needs no vertex writes.
use super::{
    GroundItem, GroundModels, Instance, ItemId, Renderer, Result, SIDE, Vertex,
    steam::{GroundSteam, WorldView},
    visibility::{Draw, Frame, MAX_VISIBLE, Range},
};
use crate::item_billboards::{Light, Quad};
use crate::renderer::{TextureEncoding, Textures};
use ash::vk;
use glam::{Mat4, Vec3};
use std::{mem, ptr};

pub(crate) struct GroundGpu {
    device: ash::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<crate::renderer::allocations::Charge>,
    static_bytes: u64,
    textures: Textures,
    light: [f32; 4],
    frame: Frame,
    steam: Option<GroundSteam>,
    uploaded: [Vec<Instance>; 2],
}

impl GroundGpu {
    pub(in crate::renderer) fn add_ranges(&mut self, stream: &crate::renderer::catalog::Stream) {
        for (&id, m) in stream.entries.iter() {
            self.frame.ranges.insert(
                id,
                Range {
                    first: crate::renderer::catalog::VIRTUAL | u32::from(id),
                    count: m.count,
                    half: m.half.into(),
                },
            );
        }
    }
    pub(in crate::renderer) fn pages(&self) -> impl Iterator<Item = (u16, f32)> + '_ {
        self.frame.page_order()
    }
    pub(super) fn new(
        renderer: &Renderer,
        models: GroundModels,
        steam: Option<GroundSteam>,
    ) -> Result<Self> {
        let light = models.light.unwrap_or([0., 1., 0., 1.]);
        if !light.iter().all(|v| v.is_finite()) || !(0.0..=1.0).contains(&light[3]) {
            return Err("Invalid ground lighting".into());
        }
        // Texture and staging first. Staging is freed before the vertex allocation.
        renderer.allocation_room(2)?;
        let ctx = &renderer.ctx;
        let textures = if models.sheets.is_empty() {
            Textures::from_rgba8_nearest(ctx, 1, &[&[255; 4]], TextureEncoding::SrgbColor)?
        } else {
            let slices = models.sheets.iter().map(Vec::as_slice).collect::<Vec<_>>();
            Textures::from_rgba8_nearest(ctx, SIDE as u32, &slices, TextureEncoding::SrgbColor)?
        };
        let mut frame = Frame::default();
        let mut first = 0;
        for (&kind, mesh) in &models.meshes {
            let count = mesh.vertices.len() as u32;
            frame.ranges.insert(
                kind,
                Range {
                    first,
                    count,
                    half: mesh.half,
                },
            );
            first += count;
        }
        let static_bytes = u64::from(first) * mem::size_of::<Vertex>() as u64;
        let size = static_bytes
            + (renderer.ctx.frame_slots * MAX_VISIBLE * mem::size_of::<Instance>()) as u64;
        let d = &ctx.device;
        let mut owner = Self {
            device: d.clone(),
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            static_bytes,
            textures,
            light,
            frame,
            steam,
            uploaded: Default::default(),
        };
        // SAFETY: size and all offsets are bounded by the validated model and
        // instance budgets. Each acquired handle belongs to owner immediately.
        unsafe {
            owner.buffer = d.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::VERTEX_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = d.get_buffer_memory_requirements(owner.buffer);
            let kind = ctx.memory_type(
                req.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )?;
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(kind);
            owner.charge = Some(
                ctx.ledger
                    .reserve(info.memory_type_index, info.allocation_size)?,
            );
            owner.memory = d.allocate_memory(&info, None)?;
            d.bind_buffer_memory(owner.buffer, owner.memory, 0)?;
            let mut dst = d
                .map_memory(owner.memory, 0, static_bytes, vk::MemoryMapFlags::empty())?
                .cast::<Vertex>();
            for mesh in models.meshes.values() {
                ptr::copy_nonoverlapping(mesh.vertices.as_ptr(), dst, mesh.vertices.len());
                dst = dst.add(mesh.vertices.len());
            }
            d.unmap_memory(owner.memory);
        }
        Ok(owner)
    }

    pub(super) fn set(
        &mut self,
        drops: &[GroundItem],
        feet: [f32; 3],
        selected: Option<(ItemId, [f32; 3])>,
        time: f64,
    ) -> Result<()> {
        let changed = self.frame.set(drops, feet, selected);
        if let Some(steam) = &mut self.steam {
            steam.update(
                drops,
                feet.into(),
                selected.map(|(id, _)| id),
                changed,
                time,
            )?;
        }
        Ok(())
    }

    pub(in crate::renderer) fn project<'a>(
        &'a mut self,
        vp: Mat4,
        eye: Vec3,
        extent: [u32; 2],
        held: &'a [Quad],
        depth: f32,
    ) -> Result<&'a [Quad]> {
        let Some(steam) = &mut self.steam else {
            return Ok(held);
        };
        let [x, y, z, ambient] = self.light;
        let light = Light {
            toward_light: Vec3::new(x, y, z),
            ambient: Vec3::splat(ambient),
            direct: Vec3::splat(1. - ambient),
        };
        steam.project(
            self.frame.drawn(),
            WorldView {
                vp,
                eye,
                extent,
                light,
            },
            held,
            depth,
        )
    }

    pub(in crate::renderer) fn allocation_count(&self) -> u32 {
        self.textures.live_memory_allocation_count() + 1
    }

    pub(in crate::renderer) fn prepare(&mut self, vp: Mat4) -> Option<[f32; 3]> {
        self.frame.prepare(vp);
        self.frame.mask.map(|m| m.1)
    }

    /// The caller has waited on this slot’s frame fence. VK_QUEUE_SUBMIT makes
    /// preceding coherent host writes visible to vertex input in this frame.
    pub(in crate::renderer) fn upload(&mut self, slot: usize) -> Result<()> {
        let offset = self.static_bytes + (slot * MAX_VISIBLE * mem::size_of::<Instance>()) as u64;
        let current = &self.frame.instances;
        if current.is_empty() || *current == self.uploaded[slot] {
            return Ok(());
        }
        let bytes = mem::size_of_val(current.as_slice());
        debug_assert!(current.len() <= MAX_VISIBLE);
        // SAFETY: the mapped prefix ends exactly after these instances.
        unsafe {
            let dst = self.device.map_memory(
                self.memory,
                0,
                offset + bytes as u64,
                vk::MemoryMapFlags::empty(),
            )?;
            ptr::copy_nonoverlapping(
                current.as_ptr().cast::<u8>(),
                dst.cast::<u8>().add(offset as usize),
                bytes,
            );
            self.device.unmap_memory(self.memory);
        }
        self.uploaded[slot].clone_from(current);
        Ok(())
    }

    pub(in crate::renderer) fn record(&self, renderer: &Renderer, mask: bool) {
        if self.frame.instances.is_empty() {
            return;
        }
        let (pipeline, light) = if mask {
            (renderer.ground_mask, [0., 0., 0., -1.])
        } else {
            (renderer.ground_pipeline, self.light)
        };
        let cmd = renderer.frame.command;
        let layout = renderer.pipeline_layout;
        let d = &self.device;
        // SAFETY: scene and item arrays use the same Textures descriptor
        // layout. All vertex and instance ranges live in this same buffer.
        unsafe {
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            d.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                layout,
                0,
                &[self.textures.set],
                &[],
            );
            d.cmd_bind_vertex_buffers(
                cmd,
                0,
                &[self.buffer; 2],
                &[
                    0,
                    self.static_bytes
                        + (renderer.frame.index * MAX_VISIBLE * mem::size_of::<Instance>()) as u64,
                ],
            );
            // Keep the 64-byte view-projection matrix pushed by the scene.
            d.cmd_push_constants(
                cmd,
                layout,
                vk::ShaderStageFlags::VERTEX,
                64,
                std::slice::from_raw_parts(light.as_ptr().cast::<u8>(), 16),
            );
            let mut current = 0;
            let mut draw = |batch: Draw| {
                let mut first = batch.range.first;
                if first & crate::renderer::catalog::VIRTUAL != 0 {
                    let id = first as u16;
                    let Some((buf, set)) = renderer.pages.as_ref().and_then(|s| s.ground(id))
                    else {
                        return;
                    };
                    if current != id {
                        d.cmd_bind_vertex_buffers(cmd, 0, &[buf], &[0]);
                        d.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            layout,
                            0,
                            &[set],
                            &[],
                        );
                        current = id;
                    }
                    first = 0;
                } else if current != 0 {
                    d.cmd_bind_vertex_buffers(cmd, 0, &[self.buffer], &[0]);
                    d.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        layout,
                        0,
                        &[self.textures.set],
                        &[],
                    );
                    current = 0;
                }
                d.cmd_draw(cmd, batch.range.count, batch.count, first, batch.start);
            };
            if mask {
                if let Some((batch, _)) = self.frame.mask {
                    draw(batch);
                }
            } else {
                for &batch in &self.frame.batches {
                    draw(batch);
                }
            }
        }
    }
}

impl Drop for GroundGpu {
    fn drop(&mut self) {
        // SAFETY: a failed installation was never submitted. Successful
        // installations are released after device idle, before the device.
        unsafe {
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None);
        }
    }
}
