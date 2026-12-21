//! Resources whose host mutation must wait for one specific submission.
//! Both slots are fields before DeviceContext, so they drop on a live device.
use super::{DeviceContext, GpuTiming, Result};
use ash::vk;

pub(super) struct Slot {
    device: ash::Device,
    pub index: usize,
    pub pool: vk::CommandPool,
    pub command: vk::CommandBuffer,
    pub acquire: vk::Semaphore,
    pub fence: vk::Fence,
    pub timing: Option<GpuTiming>,
}
impl Slot {
    pub fn new(ctx: &DeviceContext, index: usize, measure: bool) -> Result<Self> {
        let d = &ctx.device;
        let mut s = Self {
            device: d.clone(),
            index,
            pool: vk::CommandPool::null(),
            command: vk::CommandBuffer::null(),
            acquire: vk::Semaphore::null(),
            fence: vk::Fence::null(),
            timing: None,
        };
        // SAFETY: this live graphics family belongs to d. Store each handle
        // immediately, including partial setup, before another fallible call.
        unsafe {
            s.pool = d.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(ctx.family),
                None,
            )?;
            s.command = d.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(s.pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            s.acquire = d.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
            s.fence = d.create_fence(
                &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                None,
            )?;
        }
        if measure {
            s.timing = GpuTiming::new(ctx)?;
        }
        Ok(s)
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        // SAFETY: fresh slots have no submissions. Installed slots are released
        // only after Renderer::drop waits for the device. Null handles are valid.
        unsafe {
            self.device.destroy_command_pool(self.pool, None);
            self.device.destroy_semaphore(self.acquire, None);
            self.device.destroy_fence(self.fence, None);
        }
    }
}

/// Return the additional slot that must be waited and read on this draw.
/// With overlap, rotate the whole slot including its query pool and leave
/// the most recent submission alone until its own fence is reached.
pub(super) fn select<'a, T>(
    current: &mut T,
    other: Option<&'a mut T>,
    overlap: bool,
) -> Option<&'a mut T> {
    let other = other?;
    if overlap {
        std::mem::swap(current, other);
        None
    } else {
        Some(other)
    }
}

/// Static vertices stay read-only. Slot zero appends instances to them, slot
/// one starts halfway through the remaining space. Keep the base aligned
/// and independent of instance count, even while the other slot is in use.
pub(super) fn offset(capacity: usize, fixed: usize, dynamic: usize, slot: usize) -> Option<usize> {
    let half = (capacity.checked_sub(fixed)? / 2) & !3;
    if dynamic > half || !fixed.is_multiple_of(4) {
        return None;
    }
    match slot {
        0 => Some(fixed),
        1 => Some(fixed + half),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn varying_instance_counts_never_alias_the_other_slot_or_static_prefix() {
        let cap = 1024;
        for fixed in [0, 4, 256, 512, 1000, 1024] {
            for a in 0..=45 {
                for b in 0..=45 {
                    if let (Some(left), Some(right)) =
                        (offset(cap, fixed, a * 24, 0), offset(cap, fixed, b * 24, 1))
                    {
                        assert!(fixed <= left && left + a * 24 <= right && right + b * 24 <= cap);
                        assert_eq!(right % 4, 0);
                    }
                }
            }
        }
        assert_eq!(offset(cap, 0, 512, 1), Some(512));
        assert_eq!(offset(cap, 4, 24, 1), offset(cap, 4, 480, 1));
        assert_eq!(offset(cap, 2, 24, 1), None);
        assert_eq!(offset(cap, 0, 513, 0), None);
        assert_eq!(offset(cap, usize::MAX, 0, 0), None);
        assert_eq!(offset(cap, 0, 0, 2), None);
    }
}
