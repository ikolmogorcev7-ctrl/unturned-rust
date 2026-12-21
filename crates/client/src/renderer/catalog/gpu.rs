use super::{
    super::{Renderer, Result, Textures, allocations::Charge},
    data::{Meta, Page},
};
use ash::vk;
use glam::Mat4;
use std::{mem, ptr};
struct Geometry {
    device: ash::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<Charge>,
}

impl Geometry {
    fn upload(r: &Renderer, p: &Page) -> Result<Self> {
        let ctx = &r.ctx;
        let d = &ctx.device;
        let mut s = Self {
            device: d.clone(),
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
        };
        let vertices = mem::size_of_val(p.triangles.as_slice());
        let instance = [0f32, 0., 0., 0., 0., 0., 1.];
        let size = (vertices + mem::size_of_val(&instance)) as u64;
        // SAFETY: all handles are owned immediately. The buffer is immutable after
        // upload. The last 28 bytes are the identity instance for the held pass.
        unsafe {
            s.buffer = d.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::VERTEX_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = d.get_buffer_memory_requirements(s.buffer);
            let kind = ctx.memory_type(
                req.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )?;
            s.charge = Some(ctx.ledger.reserve(kind, req.size)?);
            s.memory = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(kind),
                None,
            )?;
            d.bind_buffer_memory(s.buffer, s.memory, 0)?;
            let dst = d
                .map_memory(s.memory, 0, size, vk::MemoryMapFlags::empty())?
                .cast::<u8>();
            ptr::copy_nonoverlapping(p.triangles.as_ptr().cast::<u8>(), dst, vertices);
            ptr::copy_nonoverlapping(
                instance.as_ptr().cast::<u8>(),
                dst.add(vertices),
                mem::size_of_val(&instance),
            );
            d.unmap_memory(s.memory);
        }
        Ok(s)
    }
}
pub(super) struct Surface {
    geometry: Geometry,
    pub image: Textures,
}

impl Surface {
    pub fn upload(r: &Renderer, m: &Meta, p: &mut Page, allocations: u32) -> Result<Self> {
        r.allocation_room(3 + allocations)?;
        // Finish every fallible vertex operation before submitting any copy.
        // On image failure Geometry is unpublished and can be freed immediately.
        let geometry = Geometry::upload(r, p)?;
        p.triangles = Vec::new();
        let image = Textures::interface(&r.ctx, m.width, m.height, p.pixels())?;
        Ok(Self { geometry, image })
    }

    pub fn buffer(&self) -> vk::Buffer {
        self.geometry.buffer
    }

    pub fn held(&self, r: &Renderer, m: &Meta, vp: Mat4) {
        let d = &self.geometry.device;
        let cmd = r.frame.command;
        let layout = r.pipeline_layout;
        let mut push = [0f32; 20];
        push[..16].copy_from_slice(&(vp * m.unbake()).to_cols_array());
        push[16..].copy_from_slice(&[0., 1., 0., 0.75]);
        // SAFETY: same pass, layout and formats as the ground draw. The bound
        // buffers are pinned through completion of this frame.
        unsafe {
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, r.ground_pipeline);
            d.cmd_bind_vertex_buffers(cmd, 0, &[self.buffer(); 2], &[0, u64::from(m.count) * 36]);
            d.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                layout,
                0,
                &[self.image.set],
                &[],
            );
            d.cmd_push_constants(
                cmd,
                layout,
                vk::ShaderStageFlags::VERTEX,
                0,
                std::slice::from_raw_parts(push.as_ptr().cast(), 80),
            );
            d.cmd_draw(cmd, m.count, 1, 0, 0);
        }
    }
}
impl Drop for Geometry {
    fn drop(&mut self) {
        // SAFETY: unpublished or retired after the frame fence, before device teardown.
        unsafe {
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None)
        }
    }
}
