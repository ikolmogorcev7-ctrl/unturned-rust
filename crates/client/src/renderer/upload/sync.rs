//! Command pools belong to a frame-independent upload slot and queue family.
//! The transfer and acquire submissions share a private timeline per slot.
use super::{Queue, Result, plan::Job};
use ash::vk;

type Barrier = vk::ImageMemoryBarrier<'static>;
type Stage = vk::PipelineStageFlags;

fn initial(j: Job) -> Barrier {
    Barrier::default()
        .image(j.image)
        .subresource_range(j.range())
        .old_layout(vk::ImageLayout::UNDEFINED)
        .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
}

/// A family transfer uses identical subresources, layouts and family indices
/// on both sides. A transfer-only command pool never uses a shader stage.
pub(super) fn finish(j: Job, copy: u32, graphics: u32) -> (Barrier, Option<Barrier>) {
    let b = initial(j)
        .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
        .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
        .dst_access_mask(vk::AccessFlags::SHADER_READ);
    if copy == graphics {
        return (b, None);
    }
    let b = b
        .src_queue_family_index(copy)
        .dst_queue_family_index(graphics);
    (
        b.dst_access_mask(vk::AccessFlags::empty()),
        Some(b.src_access_mask(vk::AccessFlags::empty())),
    )
}

struct Lane {
    device: ash::Device,
    queue: Queue,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
}
impl Lane {
    fn new(device: &ash::Device, queue: Queue) -> Result<Self> {
        let info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(queue.family)
            .flags(vk::CommandPoolCreateFlags::TRANSIENT);
        // SAFETY: the caller provided an enabled queue with the required
        // commands. The lane owns the pool even if allocating the primary fails.
        unsafe {
            let mut lane = Self {
                device: device.clone(),
                queue,
                pool: device.create_command_pool(&info, None)?,
                cmd: vk::CommandBuffer::null(),
            };
            let info = vk::CommandBufferAllocateInfo::default()
                .command_pool(lane.pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(1);
            lane.cmd = device.allocate_command_buffers(&info)?[0];
            Ok(lane)
        }
    }

    fn begin(&self) -> VkResult<()> {
        // SAFETY: only called for a free slot after observing final completion
        // or after an unsubmitted recording failed. No pool is shared.
        unsafe {
            self.device
                .reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())?;
            self.device.begin_command_buffer(
                self.cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
        }
    }

    fn barrier(&self, src: Stage, dst: Stage, b: Barrier) {
        // SAFETY: the command buffer is recording outside a render pass.
        // Entries describe live, exclusively owned images from enqueue.
        unsafe {
            self.device.cmd_pipeline_barrier(
                self.cmd,
                src,
                dst,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[b],
            );
        }
    }

    fn timeline_submit(&self, sem: vk::Semaphore, wait: Option<u64>, signal: u64) -> VkResult<()> {
        let sems = [sem];
        let signals = [signal];
        let waits = [wait.unwrap_or_default()];
        let stages = [Stage::ALL_COMMANDS];
        let cmds = [self.cmd];
        let mut info = vk::TimelineSemaphoreSubmitInfo::default().signal_semaphore_values(&signals);
        let mut submit = vk::SubmitInfo::default()
            .command_buffers(&cmds)
            .signal_semaphores(&sems);
        if wait.is_some() {
            info = info.wait_semaphore_values(&waits);
            submit = submit.wait_semaphores(&sems).wait_dst_stage_mask(&stages);
        }
        // SAFETY: all arrays and the timeline node live through submit.
        // Per-slot values strictly increase. ALL_COMMANDS orders ownership
        // acquisition after release. Queues are serialized by the caller.
        unsafe {
            self.device.queue_submit(
                self.queue.handle,
                &[submit.push_next(&mut info)],
                vk::Fence::null(),
            )
        }
    }
}
impl Drop for Lane {
    fn drop(&mut self) {
        // SAFETY: the parent has retired the slot or construction failed.
        // The pool owns its command buffer.
        unsafe {
            self.device.destroy_command_pool(self.pool, None);
        }
    }
}

use ash::prelude::VkResult;

pub(super) struct Commands {
    copy: Lane,
    acquire: Option<Lane>,
    fence: vk::Fence,
    timeline: vk::Semaphore,
}

impl Commands {
    pub fn new(device: &ash::Device, copy: Queue, graphics: Queue, timeline: bool) -> Result<Self> {
        let mut s = Self {
            copy: Lane::new(device, copy)?,
            acquire: if copy.family == graphics.family {
                None
            } else {
                Some(Lane::new(device, graphics)?)
            },
            fence: vk::Fence::null(),
            timeline: vk::Semaphore::null(),
        };
        // SAFETY: only the negotiated 1.2 path enables timeline features.
        // The default initial value is zero. No handles escape on failure.
        unsafe {
            if timeline {
                let mut ty = vk::SemaphoreTypeCreateInfo::default()
                    .semaphore_type(vk::SemaphoreType::TIMELINE);
                s.timeline = device.create_semaphore(
                    &vk::SemaphoreCreateInfo::default().push_next(&mut ty),
                    None,
                )?;
            } else {
                s.fence = device.create_fence(&vk::FenceCreateInfo::default(), None)?;
            }
        }
        Ok(s)
    }

    pub fn record(&self, jobs: &[Job], buffer: vk::Buffer) -> VkResult<()> {
        let lane = &self.copy;
        let dst = self
            .acquire
            .as_ref()
            .map_or(lane.queue.family, |a| a.queue.family);
        lane.begin()?;
        if let Some(a) = &self.acquire {
            a.begin()?;
        }
        let mut regions = [vk::BufferImageCopy::default(); 32];
        for &j in jobs {
            lane.barrier(Stage::TOP_OF_PIPE, Stage::TRANSFER, initial(j));
            // SAFETY: RGBA8 full-subresource copies use four-byte aligned
            // offsets, exact admitted extents and all array layers. Sources
            // remain mapped and untouched until the completion signal.
            unsafe {
                lane.device.cmd_copy_buffer_to_image(
                    lane.cmd,
                    buffer,
                    j.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    j.regions(&mut regions),
                );
            }
            let (after, before) = finish(j, lane.queue.family, dst);
            if let (Some(a), Some(b)) = (&self.acquire, before) {
                lane.barrier(Stage::TRANSFER, Stage::BOTTOM_OF_PIPE, after);
                a.barrier(Stage::TOP_OF_PIPE, Stage::FRAGMENT_SHADER, b);
            } else {
                lane.barrier(Stage::TRANSFER, Stage::FRAGMENT_SHADER, after);
            }
        }
        // SAFETY: both primaries have begun and all commands are complete
        // before any submission, so recording errors submit nothing.
        unsafe {
            lane.device.end_command_buffer(lane.cmd)?;
            if let Some(a) = &self.acquire {
                a.device.end_command_buffer(a.cmd)?;
            }
        }
        Ok(())
    }

    pub fn send_copy(&self, value: u64) -> VkResult<()> {
        let lane = &self.copy;
        if self.timeline != vk::Semaphore::null() {
            return lane.timeline_submit(self.timeline, None, value);
        }
        let cmds = [lane.cmd];
        let info = vk::SubmitInfo::default().command_buffers(&cmds);
        // SAFETY: the fence is unused or already retired. Submission goes
        // to the very same graphics queue that will sample the images.
        unsafe {
            lane.device.reset_fences(&[self.fence])?;
            lane.device
                .queue_submit(lane.queue.handle, &[info], self.fence)
        }
    }

    pub fn send_acquire(&self, value: u64) -> VkResult<()> {
        self.acquire
            .as_ref()
            .ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?
            .timeline_submit(
                self.timeline,
                Some(
                    value
                        .checked_sub(1)
                        .ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?,
                ),
                value,
            )
    }

    pub fn completed(&self, value: u64, timeout_ns: Option<u64>) -> VkResult<bool> {
        let d = &self.copy.device;
        // SAFETY: a submitted nonzero value is queried on the owning device.
        // The fence path uses only core Vulkan 1.0 entrypoints.
        unsafe {
            let status = if self.timeline == vk::Semaphore::null() {
                let Some(ns) = timeout_ns else {
                    return d.get_fence_status(self.fence);
                };
                d.wait_for_fences(&[self.fence], true, ns)
            } else {
                let Some(ns) = timeout_ns else {
                    return d
                        .get_semaphore_counter_value(self.timeline)
                        .map(|v| v >= value);
                };
                let sems = [self.timeline];
                let values = [value];
                let info = vk::SemaphoreWaitInfo::default()
                    .semaphores(&sems)
                    .values(&values);
                d.wait_semaphores(&info, ns)
            };
            match status {
                Ok(()) => Ok(true),
                Err(vk::Result::TIMEOUT) => Ok(false),
                Err(e) => Err(e),
            }
        }
    }
}

impl Drop for Commands {
    fn drop(&mut self) {
        // SAFETY: Uploads::drop retires even a release whose acquire failed.
        // Null handles are allowed for the unused mode and incomplete setup.
        unsafe {
            self.copy.device.destroy_fence(self.fence, None);
            self.copy.device.destroy_semaphore(self.timeline, None);
        }
    }
}
