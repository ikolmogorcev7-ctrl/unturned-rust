//! Optional retained CPU-position draw resources on the existing DeviceContext.
//! The Renderer owns completion waits and MUST drop this child before its ctx.
#[path = "pipeline.rs"]
mod pipeline;
#[path = "surface.rs"]
mod surface;
#[path = "table.rs"]
mod table;
use super::super::{CharacterSurfaceInput, DeviceContext, Result};
use super::{CharacterFrame, CharacterHandle, CharacterPlan};
use ash::vk;
#[cfg(test)]
use ash::vk::Handle;
use glam::Mat4;
use pipeline::CharacterPipeline;
use std::{ptr, sync::Arc};
use surface::Surface;

const GUARD: usize = 64;
const GUARD_BYTE: u8 = 0xa5;
const MAX_ALLOCATION: u64 = 8 * 1024 * 1024;
const MAX_STEADY_ALLOCATIONS: u32 = 4;
const MAX_STEADY_MEMORY: u64 = 32 * 1024 * 1024;
const MAX_STEADY_LOGICAL: u64 = 2_400_512;
const _: [(); 12] = [(); std::mem::size_of::<[f32; 3]>()];

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AllocationContext {
    /// ALL other live explicit allocations on this device, including renderer
    /// VBO, resident textures, depth and optional capture. Supplied by Renderer.
    pub other_live_allocations: u32,
    pub old_character_allocations: u32,
    pub old_character_allocation_bytes: u64,
    pub old_character_logical_bytes: u64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub(crate) struct CandidateReport {
    pub other_live_allocations: u32,
    pub old_character_allocations: u32,
    pub allocation_attempts: u32,
    pub candidate_buffer_objects_created: u32,
    pub peak_old_plus_candidate_buffer_objects: u32,
    /// Logical VkBuffer sizes, including the final unbound buffer on failure.
    pub candidate_buffer_logical_bytes: u64,
    pub peak_old_plus_candidate_buffer_logical_bytes: u64,
    pub candidate_allocations_created: u32,
    pub candidate_allocation_bytes: u64,
    /// Logical sizes of buffers with successfully allocated memory only.
    pub candidate_allocation_backed_logical_bytes: u64,
    pub peak_old_plus_candidate_allocations: u32,
    pub peak_old_plus_candidate_allocation_bytes: u64,
    pub peak_old_plus_candidate_allocation_backed_logical_bytes: u64,
    pub prospective_old_plus_candidate_allocations: u32,
    pub prospective_old_plus_candidate_allocation_bytes: u64,
    pub prospective_old_plus_candidate_logical_bytes: u64,
    pub prospective_total_device_allocations: u32,
    pub install_succeeded: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub(crate) struct CharacterStats {
    pub mesh_count: u32,
    pub buffer_count: u32,
    pub position_payload_bytes: u64,
    pub index_payload_bytes: u64,
    pub guard_bytes: u64,
    pub logical_bytes: u64,
    pub allocation_bytes: u64,
    pub retained_cpu_index_bytes: u64,
    pub retained_cpu_mesh_metadata_bytes: u64,
    pub initial_host_write_bytes: u64,
    pub transient_geometry_heap_packing_bytes: u64,
    pub pipeline_build_transient_spirv_bytes: u64,
    pub coherent_buffers: u32,
    pub noncoherent_buffers: u32,
    pub index_uploads: u64,
    pub index_upload_bytes: u64,
    pub uv_uploads: u64,
    pub uv_upload_bytes: u64,
    pub texture_uploads: u64,
    /// Staging payload including the generated mip levels, uploaded once.
    pub texture_upload_bytes: u64,
    /// Image device memory, separate from geometry allocation_bytes.
    pub texture_allocation_bytes: u64,
    pub position_frame_uploads: u64,
    pub position_buffer_uploads: u64,
    pub position_upload_bytes: u64,
    pub normal_upload_bytes: u64,
    pub normal_capacity_per_slot: u64,
    pub submitted_frames: u64,
    pub submitted_draws: u64,
    pub held_draws: u64,
    pub completed_frames: u64,
    pub completed_draws: u64,
    pub pipeline_generation: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct CharacterCapabilities {
    pub requested_api_version: u32,
    pub physical_api_version: u32,
    pub driver_version: u32,
    pub queue_family: u32,
    pub target_format_raw: i32,
    pub max_memory_allocation_count: u32,
    pub max_push_constants_size: u32,
    pub max_vertex_input_binding_stride: u32,
    pub max_vertex_input_attributes: u32,
    pub max_vertex_input_bindings: u32,
    pub max_draw_indexed_index_value: u32,
    pub non_coherent_atom_size: u64,
    /// Unavailable through the preserved Vulkan1.0 instance without enabling a
    /// new query extension. Actual requirements, selected heap and allocation
    /// errors are checked; no core1.1 maintenance3 query is silently assumed.
    pub maintenance3_max_allocation_bytes: Option<u64>,
    pub own_each_allocation_limit_bytes: u64,
}
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum CharacterInstallFault {
    BeforeAllocation(u32),
}

pub(crate) struct CharacterGpu {
    device: ash::Device,
    handle: CharacterHandle,
    meshes: [Option<MeshGpu>; 2],
    frame_slot: usize,
    position_slots: usize,
    pipeline: Option<CharacterPipeline>,
    surface: Option<Surface>,
    stats: CharacterStats,
    capabilities: CharacterCapabilities,
}
struct MeshGpu {
    position: Buffer,
    index: Buffer,
    index_count: u32,
}

#[derive(Default)]
struct InstallOptions<'a> {
    surface: Option<CharacterSurfaceInput<'a>>,
    fail_before: Option<u32>,
}

impl CharacterGpu {
    pub(crate) fn new(
        ctx: &DeviceContext,
        plan: Arc<CharacterPlan>,
        pass: vk::RenderPass,
        format: vk::Format,
        allocation: AllocationContext,
        report: &mut CandidateReport,
    ) -> Result<Self> {
        Self::create(
            ctx,
            plan,
            pass,
            format,
            allocation,
            report,
            InstallOptions::default(),
        )
    }
    pub(crate) fn new_textured(
        ctx: &DeviceContext,
        plan: Arc<CharacterPlan>,
        pass: vk::RenderPass,
        format: vk::Format,
        allocation: AllocationContext,
        report: &mut CandidateReport,
        surface: CharacterSurfaceInput<'_>,
    ) -> Result<Self> {
        Self::create(
            ctx,
            plan,
            pass,
            format,
            allocation,
            report,
            InstallOptions {
                surface: Some(surface),
                fail_before: None,
            },
        )
    }
    #[cfg(test)]
    pub(crate) fn new_with_fault(
        ctx: &DeviceContext,
        plan: Arc<CharacterPlan>,
        pass: vk::RenderPass,
        format: vk::Format,
        allocation: AllocationContext,
        report: &mut CandidateReport,
        fault: CharacterInstallFault,
    ) -> Result<Self> {
        let CharacterInstallFault::BeforeAllocation(index) = fault;
        Self::create(
            ctx,
            plan,
            pass,
            format,
            allocation,
            report,
            InstallOptions {
                surface: None,
                fail_before: Some(index),
            },
        )
    }
    fn create(
        ctx: &DeviceContext,
        plan: Arc<CharacterPlan>,
        pass: vk::RenderPass,
        format: vk::Format,
        allocation: AllocationContext,
        report: &mut CandidateReport,
        options: InstallOptions<'_>,
    ) -> Result<Self> {
        if plan.lit_surface() && options.surface.is_none() {
            return Err("Lit character plan requires a texture".into());
        }
        if (plan.surface_layers() > 1 || plan.has_selections()) && options.surface.is_none() {
            return Err("Character variants require a texture array".into());
        }
        *report = CandidateReport {
            other_live_allocations: allocation.other_live_allocations,
            old_character_allocations: allocation.old_character_allocations,
            peak_old_plus_candidate_buffer_objects: allocation.old_character_allocations,
            peak_old_plus_candidate_buffer_logical_bytes: allocation.old_character_logical_bytes,
            peak_old_plus_candidate_allocations: allocation.old_character_allocations,
            peak_old_plus_candidate_allocation_bytes: allocation.old_character_allocation_bytes,
            peak_old_plus_candidate_allocation_backed_logical_bytes: allocation
                .old_character_logical_bytes,
            ..CandidateReport::default()
        };
        let bytes = plan.bytes();
        if !(1..=2).contains(&plan.mesh_count())
            || bytes.logical_bytes as u64 > MAX_STEADY_LOGICAL
            || allocation.old_character_allocations > MAX_STEADY_ALLOCATIONS
            || allocation.old_character_allocation_bytes > MAX_STEADY_MEMORY
            || allocation.old_character_logical_bytes > MAX_STEADY_LOGICAL
        {
            return Err("GPU014 retained/candidate plan bounds".into());
        }
        // SAFETY: use only Vulkan1.0 physical queries from the existing context.
        let properties = unsafe {
            ctx.base
                .instance
                .get_physical_device_properties(ctx.physical)
        };
        // SAFETY: ctx holds the live instance and its enumerated physical device.
        let memory = unsafe {
            ctx.base
                .instance
                .get_physical_device_memory_properties(ctx.physical)
        };
        let limits = properties.limits;
        let capabilities = CharacterCapabilities {
            requested_api_version: vk::API_VERSION_1_0,
            physical_api_version: properties.api_version,
            driver_version: properties.driver_version,
            queue_family: ctx.family,
            target_format_raw: format.as_raw(),
            max_memory_allocation_count: limits.max_memory_allocation_count,
            max_push_constants_size: limits.max_push_constants_size,
            max_vertex_input_binding_stride: limits.max_vertex_input_binding_stride,
            max_vertex_input_attributes: limits.max_vertex_input_attributes,
            max_vertex_input_bindings: limits.max_vertex_input_bindings,
            max_draw_indexed_index_value: limits.max_draw_indexed_index_value,
            non_coherent_atom_size: limits.non_coherent_atom_size,
            maintenance3_max_allocation_bytes: None,
            own_each_allocation_limit_bytes: MAX_ALLOCATION,
        };
        // All candidate resources remain local until the complete install
        // succeeds. The texture owner finishes its transfer before returning.
        let mut meshes = [None, None];
        // Preserve the per-character safety cap. A plan that cannot fit a
        // second position range continues on the serial path.
        let (surface, pipeline, position_slots, normal_bytes) = {
            let mut budget = BufferBudget {
                memory: &memory,
                max_count: limits.max_memory_allocation_count,
                old: allocation,
                report,
                fail_before: options.fail_before,
            };
            let surface = options
                .surface
                .map(|input| Surface::new(ctx, &plan, input, &mut budget))
                .transpose()?;
            // The normal stream shares the mapped position buffer and its
            // existing frame fence. Reserve every indexed vertex, even though
            // only the body's prefix needs updating. Zero means flat shading.
            let normals = plan.lit_surface() || surface.as_ref().is_some_and(|s| s.table.is_some());
            let normal_bytes = if normals {
                bytes.position_payload_bytes / 12 * 4
            } else {
                0
            };
            let position_slots = if budget
                .report
                .candidate_allocation_backed_logical_bytes
                .saturating_add(bytes.logical_bytes as u64)
                .saturating_add(bytes.position_payload_bytes as u64)
                .saturating_add(2 * normal_bytes as u64)
                <= MAX_STEADY_LOGICAL
            {
                ctx.frame_slots
            } else {
                1
            };
            let pipeline = CharacterPipeline::new(
                ctx,
                pass,
                format,
                surface.as_ref().map(|s| s.texture.layout),
                surface
                    .as_ref()
                    .and_then(|s| s.table.as_ref())
                    .map(|t| t.layout),
                plan.lit_surface(),
                plan.cull_body,
            )?;
            for (i, mesh) in plan.meshes().iter().enumerate() {
                let position_bytes = mesh
                    .vertex_count()
                    .checked_mul(if normals { 16 } else { 12 })
                    .ok_or("GPU014 position size overflow")?;
                let index_bytes = mesh
                    .indices()
                    .len()
                    .checked_mul(4)
                    .ok_or("GPU014 index size overflow")?;
                let position = Buffer::new(
                    ctx,
                    position_bytes * position_slots,
                    vk::BufferUsageFlags::VERTEX_BUFFER,
                    &mut budget,
                )?;
                let index = Buffer::new(
                    ctx,
                    index_bytes,
                    vk::BufferUsageFlags::INDEX_BUFFER,
                    &mut budget,
                )?;
                position.initialize(None)?;
                // SAFETY: Rust's u32 slice has no padding; validated byte product and
                // immutable indices stay live through this direct mapped copy.
                let indices = unsafe {
                    std::slice::from_raw_parts(mesh.indices().as_ptr().cast::<u8>(), index_bytes)
                };
                index.initialize(Some(indices))?;
                meshes[i] = Some(MeshGpu {
                    position,
                    index,
                    index_count: plan.primary_indices(i) as u32,
                });
            }
            (surface, pipeline, position_slots, normal_bytes)
        };
        let uv_upload_bytes = surface.as_ref().map_or(0, |s| s.uv.payload as u64);
        let texture_upload_bytes = surface.as_ref().map_or(0, |s| s.texture.stats.upload_bytes);
        let coherent_buffers = meshes
            .iter()
            .flatten()
            .map(|mesh| u32::from(mesh.position.coherent) + u32::from(mesh.index.coherent))
            .sum::<u32>()
            + surface.as_ref().map_or(0, |s| u32::from(s.uv.coherent));
        let stats = CharacterStats {
            mesh_count: plan.mesh_count() as u32,
            buffer_count: report.candidate_allocations_created,
            position_payload_bytes: bytes.position_payload_bytes as u64,
            normal_capacity_per_slot: normal_bytes as u64,
            index_payload_bytes: bytes.index_payload_bytes as u64,
            guard_bytes: bytes.guard_bytes as u64
                + u64::from(surface.is_some()) * (2 * GUARD) as u64,
            logical_bytes: report.candidate_allocation_backed_logical_bytes,
            allocation_bytes: report.candidate_allocation_bytes,
            retained_cpu_index_bytes: bytes.retained_index_bytes as u64,
            retained_cpu_mesh_metadata_bytes: bytes.retained_mesh_metadata_bytes as u64,
            initial_host_write_bytes: report.candidate_allocation_backed_logical_bytes
                + bytes.payload_bytes as u64
                + (normal_bytes * position_slots) as u64
                + (position_slots - 1) as u64 * bytes.position_payload_bytes as u64
                + uv_upload_bytes
                + texture_upload_bytes,
            transient_geometry_heap_packing_bytes: 0,
            pipeline_build_transient_spirv_bytes: pipeline.build_spirv_bytes,
            index_uploads: plan.mesh_count() as u64,
            index_upload_bytes: bytes.index_payload_bytes as u64,
            uv_uploads: u64::from(surface.is_some()),
            uv_upload_bytes,
            texture_uploads: u64::from(surface.is_some()),
            texture_upload_bytes,
            texture_allocation_bytes: surface.as_ref().map_or(0, |s| s.image_bytes),
            coherent_buffers,
            noncoherent_buffers: report.candidate_allocations_created - coherent_buffers,
            pipeline_generation: 1,
            ..CharacterStats::default()
        };
        report.install_succeeded = true;
        // Mint resource identity only after every allocation, map and pipeline
        // succeeds. Candidate failure cannot mutate the old GPU or its handle.
        Ok(Self {
            device: ctx.device.clone(),
            handle: CharacterHandle::installed(plan),
            meshes,
            position_slots,
            frame_slot: 0,
            pipeline: Some(pipeline),
            surface,
            stats,
            capabilities,
        })
    }
    pub(crate) fn handle(&self) -> &CharacterHandle {
        &self.handle
    }
    pub(crate) fn stats(&self) -> CharacterStats {
        self.stats
    }
    pub(crate) fn texture_allocation_count(&self) -> u32 {
        self.surface
            .as_ref()
            .map_or(0, |s| s.texture.live_memory_allocation_count())
    }
    pub(crate) fn allocation_count(&self) -> u32 {
        self.stats.buffer_count
    }
    pub(crate) fn allocation_bytes(&self) -> u64 {
        self.stats.allocation_bytes
    }
    pub(crate) fn logical_bytes(&self) -> u64 {
        self.stats.logical_bytes
    }
    pub(crate) fn is_ready(&self) -> bool {
        self.pipeline.is_some()
    }
    pub(crate) fn validate_frame(&self, frame: &CharacterFrame<'_>, vp: &Mat4) -> Result<()> {
        if !self.is_ready() {
            return Err("GPU014 character pipeline unavailable".into());
        }
        frame.validate_for(&self.handle, vp)?;
        self.stats
            .position_frame_uploads
            .checked_add(1)
            .ok_or("GPU014 upload counter overflow")?;
        self.stats
            .position_buffer_uploads
            .checked_add(u64::from(self.stats.mesh_count))
            .ok_or("GPU014 upload counter overflow")?;
        self.stats
            .position_upload_bytes
            .checked_add(self.stats.position_payload_bytes)
            .ok_or("GPU014 byte counter overflow")?;
        self.stats
            .normal_upload_bytes
            .checked_add(std::mem::size_of_val(frame.normals) as u64)
            .ok_or("Character normal byte counter overflow")?;
        self.stats
            .submitted_frames
            .checked_add(1)
            .ok_or("GPU014 submit counter overflow")?;
        self.stats
            .submitted_draws
            .checked_add(u64::from(self.stats.mesh_count) + u64::from(frame.held_draw().is_some()))
            .ok_or("GPU014 draw counter overflow")?;
        Ok(())
    }
    /// Root waits the existing preceding-frame fence and validates before
    /// acquisition. This repeat validation also guarantees all-before-first-map.
    pub(crate) fn can_overlap(&self) -> bool {
        // Noncoherent mappings flush the full allocation, so serialize
        // access on those adapters even when two streams fit in the budget.
        self.position_slots == 2 && self.meshes.iter().flatten().all(|m| m.position.coherent)
    }
    pub(crate) fn upload_positions(
        &mut self,
        slot: usize,
        frame: &CharacterFrame<'_>,
        vp: &Mat4,
    ) -> Result<()> {
        self.validate_frame(frame, vp)?;
        self.frame_slot = if self.position_slots == 1 { 0 } else { slot };
        for (mesh, positions) in self.meshes.iter().flatten().zip(frame.positions()) {
            mesh.position.write_positions(
                self.frame_slot,
                self.position_slots,
                positions,
                frame.normals,
            )?;
        }
        self.stats.normal_upload_bytes += std::mem::size_of_val(frame.normals) as u64;
        self.stats.position_frame_uploads += 1;
        self.stats.position_buffer_uploads += u64::from(self.stats.mesh_count);
        self.stats.position_upload_bytes += self.stats.position_payload_bytes;
        Ok(())
    }
    /// MUST be recorded outside the render pass, before vertex/index fetch.
    pub(crate) fn host_dependency(&self, command: vk::CommandBuffer) {
        // A two-mesh plan has four buffers. A textured one-mesh plan
        // needs three, including its immutable UV stream.
        let mut barriers = [vk::BufferMemoryBarrier::default(); MAX_STEADY_ALLOCATIONS as usize];
        let mut count = 0;
        let mut depend = |buffer: &Buffer, access| {
            barriers[count] = vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::HOST_WRITE)
                .dst_access_mask(access)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .buffer(buffer.buffer)
                .offset(0)
                .size(vk::WHOLE_SIZE);
            count += 1;
        };
        for mesh in self.meshes.iter().flatten() {
            depend(&mesh.position, vk::AccessFlags::VERTEX_ATTRIBUTE_READ);
            depend(&mesh.index, vk::AccessFlags::INDEX_READ);
        }
        let mut destinations = vk::PipelineStageFlags::VERTEX_INPUT;
        if let Some(surface) = &self.surface {
            let mut access = vk::AccessFlags::VERTEX_ATTRIBUTE_READ;
            if surface.table.is_some() {
                access |= vk::AccessFlags::SHADER_READ;
                destinations |= vk::PipelineStageFlags::FRAGMENT_SHADER;
            }
            depend(&surface.uv, access);
        }
        // SAFETY: Renderer owns serial command recording on this device and
        // retained buffers remain live until its submitted fence completes.
        unsafe {
            self.device.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::HOST,
                destinations,
                vk::DependencyFlags::empty(),
                &[],
                &barriers[..count],
                &[],
            );
        }
    }
    pub(crate) fn record(
        &self,
        command: vk::CommandBuffer,
        vp: Mat4,
        frame: &CharacterFrame<'_>,
    ) -> Result<()> {
        let pipeline = self
            .pipeline
            .as_ref()
            .ok_or("GPU014 character pipeline unavailable")?;
        // Upload already consumed this frame's admitted counter increments.
        // Recheck immutable identity/inputs/MVP only: validate_frame() here
        // would incorrectly reserve NEXT-frame counters after writes, rejecting
        // an otherwise legal final operation that reaches u64::MAX exactly.
        frame.validate_for(&self.handle, &vp)?;
        // SAFETY: Renderer validated the complete immutable borrowed frame,
        // records in the compatible live pass and supplies viewport/scissor.
        unsafe {
            self.device.cmd_bind_pipeline(
                command,
                vk::PipelineBindPoint::GRAPHICS,
                pipeline.for_draw(frame.viewmodel_count().is_some()),
            );
            if let Some(surface) = &self.surface {
                self.device.cmd_bind_descriptor_sets(
                    command,
                    vk::PipelineBindPoint::GRAPHICS,
                    pipeline.layout,
                    0,
                    &[surface.texture.set],
                    &[],
                );
                if let Some(table) = &surface.table {
                    self.device.cmd_bind_descriptor_sets(
                        command,
                        vk::PipelineBindPoint::GRAPHICS,
                        pipeline.layout,
                        1,
                        &[table.set],
                        &[],
                    );
                }
            }
            for (i, mesh) in self.meshes.iter().flatten().enumerate() {
                let mut push = [0.0f32; 20];
                push[..16].copy_from_slice(&frame.mvp(i, vp));
                push[16..].copy_from_slice(&frame.push_tail(i));
                if self.surface.as_ref().is_some_and(|s| s.table.is_some())
                    && !self.handle.plan().lit_surface()
                {
                    push[16..].copy_from_slice(&[0., 0., 0., 1.]);
                }
                let bytes = std::slice::from_raw_parts(push.as_ptr().cast::<u8>(), 80);
                self.device.cmd_push_constants(
                    command,
                    pipeline.layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    bytes,
                );
                self.device.cmd_bind_index_buffer(
                    command,
                    mesh.index.buffer,
                    GUARD as u64,
                    vk::IndexType::UINT32,
                );
                let pos = (GUARD + self.frame_slot * (mesh.position.payload / self.position_slots))
                    as u64;
                // Draw the selected model first, preserving the original
                // depth order. Its indices are local to every bound slice.
                // All ranges are verified before installation, and a frame
                // can only name a slot in this exact immutable plan.
                if let Some(surface) = &self.surface {
                    let (start, stride) = surface
                        .table
                        .as_ref()
                        .map_or((GUARD as u64, 8), |t| (t.vertex_start, 16));
                    let buffers = [
                        mesh.position.buffer,
                        surface.uv.buffer,
                        mesh.position.buffer,
                    ];
                    let count = if self.stats.normal_capacity_per_slot == 0 {
                        2
                    } else {
                        3
                    };
                    let normals = pos + frame.positions()[i].len() as u64 * 12;
                    // Positions and normals share one vertex range. UVs are
                    // unique per model. The held range has zero normals, so
                    // even equipment sharing the outfit atlas stays flat-lit.
                    let bind = |vertex: u32, uv: u32| {
                        let offsets = [
                            pos + u64::from(vertex) * 12,
                            start + u64::from(uv) * stride,
                            normals + u64::from(vertex) * 4,
                        ];
                        self.device.cmd_bind_vertex_buffers(
                            command,
                            0,
                            &buffers[..count],
                            &offsets[..count],
                        );
                    };
                    if let Some(draw) = frame.held_draw() {
                        bind(draw.first_position, draw.first_uv);
                        self.device.cmd_draw_indexed(
                            command,
                            draw.count,
                            1,
                            draw.first_index,
                            0,
                            frame.surface_layer(),
                        );
                    }
                    // Restore every stream for the body or first-person prefix.
                    bind(0, 0);
                } else {
                    self.device.cmd_bind_vertex_buffers(
                        command,
                        0,
                        &[mesh.position.buffer],
                        &[pos],
                    );
                }
                self.device.cmd_draw_indexed(
                    command,
                    frame.viewmodel_count().unwrap_or(mesh.index_count),
                    1,
                    0,
                    0,
                    frame.surface_layer(),
                );
            }
        }
        Ok(())
    }
    pub(crate) fn note_submission(&mut self, frame: &CharacterFrame<'_>) -> Result<()> {
        let frames = self
            .stats
            .submitted_frames
            .checked_add(1)
            .ok_or("GPU014 submit counter overflow")?;
        let extra = u64::from(frame.held_draw().is_some());
        let draws = self
            .stats
            .submitted_draws
            .checked_add(u64::from(self.stats.mesh_count) + extra)
            .ok_or("GPU014 draw counter overflow")?;
        self.stats.submitted_frames = frames;
        self.stats.submitted_draws = draws;
        self.stats.held_draws += extra;
        Ok(())
    }
    /// Called only after the actual preceding-frame fence has signaled.
    pub(crate) fn note_completion(&mut self) {
        self.stats.completed_frames = self.stats.submitted_frames;
        self.stats.completed_draws = self.stats.submitted_draws;
    }
    pub(crate) fn release_pipeline(&mut self) {
        self.pipeline.take();
    }
    pub(crate) fn recreate_pipeline(
        &mut self,
        ctx: &DeviceContext,
        pass: vk::RenderPass,
        format: vk::Format,
    ) -> Result<()> {
        self.release_pipeline();
        let generation = self
            .stats
            .pipeline_generation
            .checked_add(1)
            .ok_or("GPU014 pipeline generation overflow")?;
        let pipeline = CharacterPipeline::new(
            ctx,
            pass,
            format,
            self.surface.as_ref().map(|s| s.texture.layout),
            self.surface
                .as_ref()
                .and_then(|s| s.table.as_ref())
                .map(|t| t.layout),
            self.handle.plan().lit_surface(),
            self.handle.plan().cull_body,
        )?;
        self.stats.pipeline_build_transient_spirv_bytes = pipeline.build_spirv_bytes;
        self.pipeline = Some(pipeline);
        self.capabilities.target_format_raw = format.as_raw();
        self.stats.pipeline_generation = generation;
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Result<CharacterSnapshot> {
        if self.stats.completed_frames != self.stats.submitted_frames {
            return Err("GPU014 snapshot requires completed preceding fence".into());
        }
        let meshes = self
            .meshes
            .iter()
            .flatten()
            .map(|mesh| {
                Ok(MeshSnapshot {
                    position: mesh.position.snapshot()?,
                    index: mesh.index.snapshot()?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(CharacterSnapshot {
            stats: self.stats,
            capabilities: self.capabilities,
            pipeline_ready: self.is_ready(),
            uv0: self.surface.as_ref().map(|s| s.uv.snapshot()).transpose()?,
            meshes,
        })
    }
}
impl Drop for CharacterGpu {
    fn drop(&mut self) {
        // Renderer proves completion and explicitly drops this owner before ctx;
        // release pipeline/layout before geometry fields and their device.
        self.release_pipeline();
    }
}

struct Buffer {
    device: ash::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<crate::renderer::allocations::Charge>,
    payload: usize,
    logical: usize,
    allocation: u64,
    coherent: bool,
    #[cfg(test)]
    memory_type: u32,
    #[cfg(test)]
    heap_index: u32,
    #[cfg(test)]
    heap_size: u64,
    #[cfg(test)]
    requirements_alignment: u64,
}
/// Local candidate accounting, not an allocator or an additional resource pool.
struct BufferBudget<'a> {
    memory: &'a vk::PhysicalDeviceMemoryProperties,
    max_count: u32,
    old: AllocationContext,
    report: &'a mut CandidateReport,
    fail_before: Option<u32>,
}
impl Buffer {
    fn new(
        ctx: &DeviceContext,
        payload: usize,
        usage: vk::BufferUsageFlags,
        budget: &mut BufferBudget<'_>,
    ) -> Result<Self> {
        let props = budget.memory;
        let old = budget.old;
        let report = &mut *budget.report;
        let logical = payload
            .checked_add(2 * GUARD)
            .ok_or("GPU014 guarded buffer size overflow")?;
        if logical as u64 > MAX_STEADY_LOGICAL {
            return Err("GPU014 logical buffer bound".into());
        }
        let buffer_objects = report
            .candidate_buffer_objects_created
            .checked_add(1)
            .ok_or("GPU014 buffer object count overflow")?;
        let total_buffer_objects = old
            .old_character_allocations
            .checked_add(buffer_objects)
            .ok_or("GPU014 peak buffer object count overflow")?;
        let buffer_logical_bytes = report
            .candidate_buffer_logical_bytes
            .checked_add(logical as u64)
            .ok_or("GPU014 buffer logical byte overflow")?;
        let total_buffer_logical_bytes = old
            .old_character_logical_bytes
            .checked_add(buffer_logical_bytes)
            .ok_or("GPU014 peak buffer logical byte overflow")?;
        if buffer_objects > MAX_STEADY_ALLOCATIONS
            || total_buffer_objects > 8
            || buffer_logical_bytes > MAX_STEADY_LOGICAL
            || total_buffer_logical_bytes > 2 * MAX_STEADY_LOGICAL
        {
            return Err("GPU014 buffer object peak before create".into());
        }
        let mut owner = Self {
            device: ctx.device.clone(),
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            payload,
            logical,
            allocation: 0,
            coherent: false,
            #[cfg(test)]
            memory_type: 0,
            #[cfg(test)]
            heap_index: 0,
            #[cfg(test)]
            heap_size: 0,
            #[cfg(test)]
            requirements_alignment: 0,
        };
        // SAFETY: the owner records each handle immediately; candidate failure
        // drops its own handles only. No submitted work references a candidate.
        unsafe {
            owner.buffer = owner.device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(logical as u64)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            report.candidate_buffer_objects_created = buffer_objects;
            report.peak_old_plus_candidate_buffer_objects = total_buffer_objects;
            report.candidate_buffer_logical_bytes = buffer_logical_bytes;
            report.peak_old_plus_candidate_buffer_logical_bytes = total_buffer_logical_bytes;
            let req = owner.device.get_buffer_memory_requirements(owner.buffer);
            let kind = (0..props.memory_type_count)
                .filter(|&i| {
                    req.memory_type_bits & (1 << i) != 0
                        && props.memory_types[i as usize]
                            .property_flags
                            .contains(vk::MemoryPropertyFlags::HOST_VISIBLE)
                })
                .max_by_key(|&i| {
                    props.memory_types[i as usize]
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::HOST_COHERENT)
                })
                .ok_or("GPU014 compatible HOST_VISIBLE memory unavailable")?;
            let heap = props.memory_types[kind as usize].heap_index;
            let heap_size = props.memory_heaps[heap as usize].size;
            let count = report
                .candidate_allocations_created
                .checked_add(1)
                .ok_or("GPU014 allocation count overflow")?;
            let allocation_bytes = report
                .candidate_allocation_bytes
                .checked_add(req.size)
                .ok_or("GPU014 allocation byte overflow")?;
            let logical_bytes = report
                .candidate_allocation_backed_logical_bytes
                .checked_add(logical as u64)
                .ok_or("GPU014 logical byte overflow")?;
            let all_count = old
                .old_character_allocations
                .checked_add(count)
                .ok_or("GPU014 peak allocation count overflow")?;
            let all_bytes = old
                .old_character_allocation_bytes
                .checked_add(allocation_bytes)
                .ok_or("GPU014 peak allocation byte overflow")?;
            let all_logical = old
                .old_character_logical_bytes
                .checked_add(logical_bytes)
                .ok_or("GPU014 peak logical byte overflow")?;
            let device_count = old
                .other_live_allocations
                .checked_add(all_count)
                .ok_or("GPU014 device allocation count overflow")?;
            report.allocation_attempts = report
                .allocation_attempts
                .checked_add(1)
                .ok_or("GPU014 attempts overflow")?;
            report.prospective_old_plus_candidate_allocations = all_count;
            report.prospective_old_plus_candidate_allocation_bytes = all_bytes;
            report.prospective_old_plus_candidate_logical_bytes = all_logical;
            report.prospective_total_device_allocations = device_count;
            if req.size < logical as u64
                || req.size > MAX_ALLOCATION
                || req.size > heap_size
                || count > MAX_STEADY_ALLOCATIONS
                || allocation_bytes > MAX_STEADY_MEMORY
                || logical_bytes > MAX_STEADY_LOGICAL
                || all_count > 8
                || all_bytes > 2 * MAX_STEADY_MEMORY
                || all_logical > 2 * MAX_STEADY_LOGICAL
                || device_count > budget.max_count
            {
                return Err("GPU014 requirement/heap/remaining-allocation/transaction peak bound before allocate".into());
            }
            if budget.fail_before == Some(report.allocation_attempts) {
                return Err(format!(
                    "GPU014 controlled candidate failure before allocation {}",
                    report.allocation_attempts
                )
                .into());
            }
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(kind);
            owner.charge = Some(
                ctx.ledger
                    .reserve(info.memory_type_index, info.allocation_size)?,
            );
            owner.memory = owner.device.allocate_memory(&info, None)?;
            owner.allocation = req.size;
            owner.coherent = props.memory_types[kind as usize]
                .property_flags
                .contains(vk::MemoryPropertyFlags::HOST_COHERENT);
            #[cfg(test)]
            {
                owner.memory_type = kind;
                owner.heap_index = heap;
                owner.heap_size = heap_size;
                owner.requirements_alignment = req.alignment;
            }
            report.candidate_allocations_created = count;
            report.candidate_allocation_bytes = allocation_bytes;
            report.candidate_allocation_backed_logical_bytes = logical_bytes;
            report.peak_old_plus_candidate_allocations = all_count;
            report.peak_old_plus_candidate_allocation_bytes = all_bytes;
            report.peak_old_plus_candidate_allocation_backed_logical_bytes = all_logical;
            owner
                .device
                .bind_buffer_memory(owner.buffer, owner.memory, 0)?;
        }
        Ok(owner)
    }
    fn initialize(&self, payload: Option<&[u8]>) -> Result<()> {
        if payload.is_some_and(|v| v.len() != self.payload) {
            return Err("GPU014 initial payload length".into());
        }
        let map = self.map()?;
        // SAFETY: logical size was validated before allocation; full-allocation
        // map covers it and guards. Initial index bytes borrow immutable plan.
        unsafe {
            ptr::write_bytes(map.ptr, GUARD_BYTE, self.logical);
            if let Some(bytes) = payload {
                ptr::copy_nonoverlapping(bytes.as_ptr(), map.ptr.add(GUARD), self.payload);
            } else {
                ptr::write_bytes(map.ptr.add(GUARD), 0, self.payload);
            }
        }
        map.flush(self.coherent)
    }
    fn write_positions(
        &self,
        slot: usize,
        slots: usize,
        positions: &[[f32; 3]],
        normals: &[[i8; 4]],
    ) -> Result<()> {
        let len = positions
            .len()
            .checked_mul(12)
            .ok_or("GPU014 position byte overflow")?;
        let normal_len = std::mem::size_of_val(normals);
        let stride = self.payload / slots;
        if slot >= slots
            || !self.payload.is_multiple_of(slots)
            || len > stride
            || normal_len > stride - len
        {
            return Err("GPU014 position/normal payload length".into());
        }
        let map = self.map()?;
        // SAFETY: all meshes/model/camera validated before the first map; Rust
        // array layout is12bytes, map covers guard+complete ordered payload.
        unsafe {
            let base = map.ptr.add(GUARD + slot * stride);
            ptr::copy_nonoverlapping(positions.as_ptr().cast::<u8>(), base, len);
            if normal_len != 0 {
                ptr::copy_nonoverlapping(normals.as_ptr().cast::<u8>(), base.add(len), normal_len);
            }
        }
        map.flush(self.coherent)
    }
    fn map(&self) -> Result<Mapping<'_>> {
        // SAFETY: serial Renderer owns completion; no other map of this memory
        // is live. Whole allocation makes noncoherent atom alignment explicit.
        let ptr = unsafe {
            self.device
                .map_memory(self.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?
        }
        .cast::<u8>();
        Ok(Mapping {
            device: &self.device,
            memory: self.memory,
            ptr,
        })
    }
    #[cfg(test)]
    fn snapshot(&self) -> Result<BufferSnapshot> {
        let map = self.map()?;
        if !self.coherent {
            // SAFETY: completed GPU work, whole allocation mapped; offset0 and
            // WHOLE_SIZE satisfy atom boundaries including allocation padding.
            unsafe {
                self.device
                    .invalidate_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                        .memory(self.memory)
                        .offset(0)
                        .size(vk::WHOLE_SIZE)])?;
            }
        }
        let mut bytes = vec![0u8; self.logical];
        // SAFETY: The mapped, synchronized range covers this buffer. The destination is a
        // separate initialized byte vector of exactly the copied length.
        unsafe {
            ptr::copy_nonoverlapping(map.ptr, bytes.as_mut_ptr(), bytes.len());
        }
        Ok(BufferSnapshot {
            buffer_handle: format!("{:016x}", self.buffer.as_raw()),
            memory_handle: format!("{:016x}", self.memory.as_raw()),
            payload_offset: GUARD,
            payload_bytes: self.payload,
            logical_bytes: self.logical,
            allocation_bytes: self.allocation,
            coherent: self.coherent,
            memory_type: self.memory_type,
            heap_index: self.heap_index,
            heap_size: self.heap_size,
            requirements_alignment: self.requirements_alignment,
            guarded_bytes: bytes,
        })
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: candidates were never submitted, or Renderer proved idle/fence
        // completion before replacement/remove/drop. Unknown completion aborts
        // in Renderer rather than reaching this destructor.
        unsafe {
            if self.buffer != vk::Buffer::null() {
                self.device.destroy_buffer(self.buffer, None);
            }
            if self.memory != vk::DeviceMemory::null() {
                self.device.free_memory(self.memory, None);
            }
        }
    }
}
struct Mapping<'a> {
    device: &'a ash::Device,
    memory: vk::DeviceMemory,
    ptr: *mut u8,
}
impl Mapping<'_> {
    fn flush(&self, coherent: bool) -> Result<()> {
        if !coherent {
            // SAFETY: entire allocation mapped with offset0/WHOLE_SIZE; RAII
            // unmaps even if the required flush fails.
            unsafe {
                self.device
                    .flush_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                        .memory(self.memory)
                        .offset(0)
                        .size(vk::WHOLE_SIZE)])?;
            }
        }
        Ok(())
    }
}
impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        // SAFETY: map() creates exactly one guard per successful mapping.
        // Its borrow keeps this allocation alive through this sole unmap.
        unsafe {
            self.device.unmap_memory(self.memory);
        }
    }
}
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct CharacterSnapshot {
    pub stats: CharacterStats,
    pub capabilities: CharacterCapabilities,
    pub pipeline_ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uv0: Option<BufferSnapshot>,
    pub meshes: Vec<MeshSnapshot>,
}
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct MeshSnapshot {
    pub position: BufferSnapshot,
    pub index: BufferSnapshot,
}
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct BufferSnapshot {
    pub buffer_handle: String,
    pub memory_handle: String,
    pub payload_offset: usize,
    pub payload_bytes: usize,
    pub logical_bytes: usize,
    pub allocation_bytes: u64,
    pub coherent: bool,
    pub memory_type: u32,
    pub heap_index: u32,
    pub heap_size: u64,
    pub requirements_alignment: u64,
    pub guarded_bytes: Vec<u8>,
}
