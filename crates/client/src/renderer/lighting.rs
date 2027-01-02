//! One immutable uniform allocation for a synthetic Lambert material scene.
//! The renderer validates source readiness before constructing these resources.
use super::materials::{AllocationAccountingError, AllocationUsage};
use super::{DeviceContext, Result};
use ash::vk;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::{mem, ptr};

pub(super) const LIGHT_BYTES: u64 = 288;

/// Matches WGSL LightRecord: two vec4<f32> values, with a 32-byte array stride.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct LightRecord {
    pub direction: [f32; 4],
    pub rgb: [f32; 4],
}

/// Uniform layout: ambient at 0, counts at 16, eight records at 32.
/// Only counts[0] is active. The caller zeroes all reserved/padding components.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct LightData {
    pub ambient: [f32; 4],
    pub counts: [u32; 4],
    pub directionals: [LightRecord; 8],
}

// Every member is plain initialized numeric data. These compile-time checks
// guard the byte copy and the shader's independent uniform field offsets.
const _: [(); 32] = [(); mem::size_of::<LightRecord>()];
const _: [(); LIGHT_BYTES as usize] = [(); mem::size_of::<LightData>()];
const _: [(); 16] = [(); mem::offset_of!(LightData, counts)];
const _: [(); 32] = [(); mem::offset_of!(LightData, directionals)];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct LightStats {
    pub bytes: u64,
    pub uploads: u64,
}

#[cfg(test)]
static NEXT_RESIDENCY: AtomicU64 = AtomicU64::new(1);

pub(super) struct LightGpu {
    device: ash::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<crate::renderer::allocations::Charge>,
    memory_allocation_bytes: u64,
    pool: vk::DescriptorPool,
    pub layout: vk::DescriptorSetLayout,
    pub set: vk::DescriptorSet,
    pub stats: LightStats,
    #[cfg(test)]
    pub residency: u64,
}

impl LightGpu {
    pub(super) fn allocation_usage(
        &self,
    ) -> std::result::Result<AllocationUsage, AllocationAccountingError> {
        AllocationUsage::from_live_parts(
            self.memory != vk::DeviceMemory::null(),
            self.memory_allocation_bytes,
        )
    }

    /// Independent test-only requirements query, not the saved allocation size.
    #[cfg(test)]
    pub(super) fn queried_allocation_usage(
        &self,
    ) -> std::result::Result<AllocationUsage, AllocationAccountingError> {
        if self.memory == vk::DeviceMemory::null() {
            return Ok(AllocationUsage::default());
        }
        if self.buffer == vk::Buffer::null() {
            return Err(AllocationAccountingError::AccountingInvariant);
        }
        // SAFETY: this live immutable UBO belongs to this device.
        let size = unsafe { self.device.get_buffer_memory_requirements(self.buffer) }.size;
        AllocationUsage::from_live_parts(true, size)
    }

    /// One actual uniform-memory allocation at most, regardless of light count.
    pub(super) fn live_memory_allocation_count(&self) -> u32 {
        u32::from(self.memory != vk::DeviceMemory::null())
    }

    pub fn new(ctx: &DeviceContext, data: &LightData) -> Result<Self> {
        // The parent preflights every material/device budget before any image
        // allocation. Retain the uniform-specific guard for direct internal use.
        if data.counts[0] > 8 {
            return Err("GPU-007: directional light count exceeds eight".into());
        }
        // SAFETY: immutable physical-device properties are queried on a live instance.
        let limits = unsafe {
            ctx.base
                .instance
                .get_physical_device_properties(ctx.physical)
        }
        .limits;
        if u64::from(limits.max_uniform_buffer_range) < LIGHT_BYTES
            || limits.max_bound_descriptor_sets < 2
            || limits.max_descriptor_set_uniform_buffers < 1
            || limits.max_per_stage_descriptor_uniform_buffers < 1
        {
            return Err("GPU-007: device uniform/descriptor limits are insufficient".into());
        }
        let mut light = Self {
            device: ctx.device.clone(),
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            memory_allocation_bytes: 0,
            pool: vk::DescriptorPool::null(),
            layout: vk::DescriptorSetLayout::null(),
            set: vk::DescriptorSet::null(),
            stats: LightStats::default(),
            #[cfg(test)]
            residency: NEXT_RESIDENCY.fetch_add(1, Ordering::Relaxed),
        };
        // SAFETY: all successful allocations immediately belong to light, so
        // errors clean up partial construction. Coherent host memory is written
        // once before any submission, then never changed while work is in flight.
        unsafe {
            let device = &ctx.device;
            light.buffer = device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(LIGHT_BYTES)
                    .usage(vk::BufferUsageFlags::UNIFORM_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let requirements = device.get_buffer_memory_requirements(light.buffer);
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(ctx.memory_type(
                    requirements.memory_type_bits,
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                )?);
            light.charge = Some(
                ctx.ledger
                    .reserve(info.memory_type_index, info.allocation_size)?,
            );
            light.memory = device.allocate_memory(&info, None)?;
            light.memory_allocation_bytes = requirements.size;
            device.bind_buffer_memory(light.buffer, light.memory, 0)?;
            let mapped =
                device.map_memory(light.memory, 0, LIGHT_BYTES, vk::MemoryMapFlags::empty())?;
            ptr::copy_nonoverlapping(
                (data as *const LightData).cast::<u8>(),
                mapped.cast::<u8>(),
                mem::size_of::<LightData>(),
            );
            device.unmap_memory(light.memory);
            // Count the completed host copy, not a plan or an attempted upload.
            light.stats = LightStats {
                bytes: LIGHT_BYTES,
                uploads: 1,
            };
            let bindings = [vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
            light.layout = device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let sizes = [vk::DescriptorPoolSize {
                ty: vk::DescriptorType::UNIFORM_BUFFER,
                descriptor_count: 1,
            }];
            light.pool = device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )?;
            light.set = device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(light.pool)
                    .set_layouts(&[light.layout]),
            )?[0];
            let buffers = [vk::DescriptorBufferInfo::default()
                .buffer(light.buffer)
                .offset(0)
                .range(LIGHT_BYTES)];
            device.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(light.set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                    .buffer_info(&buffers)],
                &[],
            );
        }
        Ok(light)
    }
}

impl Drop for LightGpu {
    fn drop(&mut self) {
        // SAFETY: this also covers partial initialization. The parent destroys
        // its pipeline/layout before these descriptors and before the device.
        unsafe {
            let _ = self.device.device_wait_idle();
            self.device.destroy_descriptor_pool(self.pool, None);
            self.device.destroy_descriptor_set_layout(self.layout, None);
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None);
            self.memory = vk::DeviceMemory::null();
            self.memory_allocation_bytes = 0;
        }
    }
}
