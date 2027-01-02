//! Exclusive pool, command buffer, fence and target per slot. The readback
//! allocation has a separate non-overlapping range for every submission.
use super::{
    BYTES, EXTENT, FORMAT, Frame, Profile, Result, Sample, Series, elapsed_ns, pipeline::Pipeline,
    select_memory, vk,
};
use crate::renderer::allocations::{Charge, Error, Ledger};
use std::time::Instant;

const WAIT_NS: u64 = 15_000_000_000;
const LIMIT: u64 = 16 << 20;
const SIZE: vk::Extent3D = vk::Extent3D {
    width: EXTENT.width,
    height: EXTENT.height,
    depth: 1,
};

struct Slot<'a> {
    d: &'a ash::Device,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    pending: bool,
    image: vk::Image,
    view: vk::ImageView,
    memory: vk::DeviceMemory,
    charge: Option<Charge>,
    framebuffer: vk::Framebuffer,
}

impl<'a> Slot<'a> {
    fn new(p: &Pipeline<'a>, ledger: &Ledger) -> Result<Self> {
        let d = p.device;
        let mut slot = Self {
            d,
            pool: vk::CommandPool::null(),
            cmd: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            pending: false,
            image: vk::Image::null(),
            view: vk::ImageView::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            framebuffer: vk::Framebuffer::null(),
        };
        // SAFETY: one owner immediately records each successful handle.
        // The image, view and framebuffer match the single-sample color pass.
        unsafe {
            slot.pool = d.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(p.family),
                None,
            )?;
            slot.cmd = d.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(slot.pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            slot.fence = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
            slot.image = d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(FORMAT)
                    .extent(SIZE)
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .usage(
                        vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                    ),
                None,
            )?;
            let req = d.get_image_memory_requirements(slot.image);
            let ty = req.memory_type_bits.trailing_zeros();
            slot.charge = Some(ledger.reserve(ty, req.size)?);
            slot.memory = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ty),
                None,
            )?;
            d.bind_image_memory(slot.image, slot.memory, 0)?;
            slot.view = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(slot.image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(FORMAT)
                    .subresource_range(color()),
                None,
            )?;
            slot.framebuffer = d.create_framebuffer(
                &vk::FramebufferCreateInfo::default()
                    .render_pass(p.pass)
                    .attachments(&[slot.view])
                    .width(EXTENT.width)
                    .height(EXTENT.height)
                    .layers(1),
                None,
            )?;
        }
        Ok(slot)
    }

    fn wait(&mut self) -> Result<u64> {
        if !self.pending {
            return Ok(0);
        }
        let start = Instant::now();
        // SAFETY: pending is set only after a successful submit. No other
        // thread can reset this fence or reuse its command pool.
        let result = unsafe { self.d.wait_for_fences(&[self.fence], true, WAIT_NS) };
        if result.is_ok() || result == Err(vk::Result::ERROR_DEVICE_LOST) {
            self.pending = false;
        }
        result?;
        Ok(elapsed_ns(start))
    }
}

fn color() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .level_count(1)
        .layer_count(1)
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        if let Err(e) = self.wait()
            && self.pending
        {
            // In the isolated child only. Never destroy resources with
            // unknown completion, even on an error path during unwinding.
            eprintln!("GPU076 unsafe to tear down a pending slot: {e}");
            std::process::exit(2);
        }
        // SAFETY: no pending work or device lost. Pool frees its command
        // buffer. The charge field drops only after the actual memory free.
        unsafe {
            self.d.destroy_command_pool(self.pool, None);
            self.d.destroy_fence(self.fence, None);
            self.d.destroy_framebuffer(self.framebuffer, None);
            self.d.destroy_image_view(self.view, None);
            self.d.destroy_image(self.image, None);
            self.d.free_memory(self.memory, None);
        }
    }
}

struct Mode<'a> {
    p: &'a Pipeline<'a>,
    slots: Vec<Slot<'a>>,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<Charge>,
    coherent: bool,
    readback_bytes: u64,
    frames: usize,
    submitted: usize,
    queries: vk::QueryPool,
}

impl<'a> Mode<'a> {
    fn new(p: &'a Pipeline<'a>, ledger: &Ledger, profile: Profile, count: usize) -> Result<Self> {
        profile.check(count)?;
        let d = p.device;
        let frames = profile.frames();
        let size = (frames * BYTES) as u64;
        let mut m = Self {
            p,
            slots: Vec::with_capacity(count),
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            coherent: false,
            readback_bytes: 0,
            frames,
            submitted: 0,
            queries: vk::QueryPool::null(),
        };
        // SAFETY: frame count and sizes are bounded before creation. Whole
        // allocations are bound at offset zero. Each slot owns a disjoint target.
        unsafe {
            m.buffer = d.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::TRANSFER_DST)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = d.get_buffer_memory_requirements(m.buffer);
            let (ty, coherent) = select_memory(&p.memory, req.memory_type_bits)?;
            m.coherent = coherent;
            m.readback_bytes = req.size;
            m.charge = Some(ledger.reserve(ty, req.size)?);
            m.memory = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ty),
                None,
            )?;
            d.bind_buffer_memory(m.buffer, m.memory, 0)?;
            if p.timestamps.is_some() {
                m.queries = d.create_query_pool(
                    &vk::QueryPoolCreateInfo::default()
                        .query_type(vk::QueryType::TIMESTAMP)
                        .query_count(2 * frames as u32),
                    None,
                )?;
            }
        }
        for _ in 0..count {
            m.slots.push(Slot::new(p, ledger)?);
        }
        Ok(m)
    }

    fn submit(&mut self, frame: Frame) -> Result<Sample> {
        let start = Instant::now();
        let index = self.submitted;
        let instances = frame.instances()?;
        if index >= self.frames {
            return Err("GPU076 readback capacity exceeded".into());
        }
        let slot_index = super::slot_for(index, self.slots.len());
        let slot = &mut self.slots[slot_index];
        let wait = slot.wait()?;
        let prep = Instant::now();
        let p = self.p;
        let d = p.device;
        let cmd = slot.cmd;
        let query = 2 * index as u32;
        // SAFETY: this slot is idle. Reset only its own pool. Each timestamp
        // has a unique index and is reset before use. The prior contents of
        // the attachment can be discarded after the matching fence.
        unsafe {
            d.reset_command_pool(slot.pool, vk::CommandPoolResetFlags::empty())?;
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            if p.timestamps.is_some() {
                d.cmd_reset_query_pool(cmd, self.queries, query, 2);
                d.cmd_write_timestamp(
                    cmd,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    self.queries,
                    query,
                );
            }
            d.cmd_begin_render_pass(
                cmd,
                &vk::RenderPassBeginInfo::default()
                    .render_pass(p.pass)
                    .framebuffer(slot.framebuffer)
                    .render_area(vk::Rect2D::default().extent(EXTENT))
                    .clear_values(&[vk::ClearValue {
                        color: vk::ClearColorValue { float32: [0.; 4] },
                    }]),
                vk::SubpassContents::INLINE,
            );
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, p.handle);
            for packet in 0..frame.packets {
                let data = frame.params(packet * instances).map(u32::to_ne_bytes);
                d.cmd_push_constants(
                    cmd,
                    p.layout,
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    data.as_flattened(),
                );
                d.cmd_draw(cmd, 4, instances, 0, 0);
            }
            d.cmd_end_render_pass(cmd);
            let transfer = vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .image(slot.image)
                .subresource_range(color());
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[transfer],
            );
            let offset = (index * BYTES) as u64;
            let copy = vk::BufferImageCopy::default()
                .buffer_offset(offset)
                .image_extent(SIZE)
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                );
            d.cmd_copy_image_to_buffer(
                cmd,
                slot.image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                self.buffer,
                &[copy],
            );
            let host = vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .buffer(self.buffer)
                .offset(offset)
                .size(BYTES as u64);
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[],
                &[host],
                &[],
            );
            if p.timestamps.is_some() {
                d.cmd_write_timestamp(
                    cmd,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    self.queries,
                    query + 1,
                );
            }
            d.end_command_buffer(cmd)?;
            d.reset_fences(&[slot.fence])?;
        }
        let prepare = elapsed_ns(prep);
        let submission = Instant::now();
        let cmds = [cmd];
        let submit = vk::SubmitInfo::default().command_buffers(&cmds);
        // SAFETY: sole queue user, matching family, executable command buffer
        // and unsignalled fence. On failure it is not counted as pending.
        unsafe {
            d.queue_submit(p.queue, &[submit], slot.fence)?;
        }
        slot.pending = true;
        self.submitted += 1;
        Ok(Sample {
            wait,
            prepare,
            submit: elapsed_ns(submission),
            wall: elapsed_ns(start),
            gpu: None,
        })
    }

    fn drain(&mut self) -> Result<()> {
        for slot in &mut self.slots {
            slot.wait()?;
        }
        Ok(())
    }

    fn verify(&mut self, profile: Profile, work: Frame, samples: &mut [Sample]) -> Result<u64> {
        if self.submitted != self.frames || self.slots.iter().any(|s| s.pending) {
            return Err("GPU076 incomplete series".into());
        }
        let d = self.p.device;
        if let Some((bits, period)) = self.p.timestamps {
            let mut ticks = vec![0u64; 2 * samples.len()];
            // SAFETY: all measured queries have completed, two per frame.
            unsafe {
                d.get_query_pool_results(
                    self.queries,
                    2 * profile.warm as u32,
                    &mut ticks,
                    vk::QueryResultFlags::TYPE_64,
                )?;
            }
            for (s, pair) in samples.iter_mut().zip(ticks.as_chunks::<2>().0) {
                s.gpu = Some(super::gpu_ns(pair[0], pair[1], bits, period));
            }
        }
        // SAFETY: all submissions are complete with transfer-to-host barriers.
        // Map and invalidate the entire allocation once, including any padding
        // in the last atom. Only initialized image bytes are inspected.
        unsafe {
            let ptr = d.map_memory(self.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?;
            let result = (|| {
                if !self.coherent {
                    d.invalidate_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                        .memory(self.memory)
                        .size(vk::WHOLE_SIZE)])?;
                }
                let data = std::slice::from_raw_parts(ptr.cast::<u8>(), self.frames * BYTES);
                super::verify(profile, work, data)
            })();
            d.unmap_memory(self.memory);
            result
        }
    }
}

impl Drop for Mode<'_> {
    fn drop(&mut self) {
        self.slots.clear();
        // SAFETY: even on an early error all pending slots finish before
        // their shared query pool and readback are destroyed. A failed
        // verification still unmaps the buffer before returning.
        unsafe {
            self.p.device.destroy_query_pool(self.queries, None);
            self.p.device.destroy_buffer(self.buffer, None);
            self.p.device.free_memory(self.memory, None);
        }
    }
}

fn empty(ledger: &Ledger) -> Result<()> {
    let snap = ledger.snapshot();
    if snap.total.current_bytes != 0
        || snap.total.current_count != 0
        || snap
            .heaps
            .iter()
            .any(|h| h.usage.current_count != 0 || h.usage.current_bytes != 0)
    {
        return Err("GPU076 outstanding charges".into());
    }
    Ok(())
}

pub(super) fn rollback(p: &Pipeline<'_>, profile: Profile) -> Result<()> {
    // Limit only the last admission. The readback, first slot, second
    // image and second pool already exist at the point of failure.
    let limited = Ledger::new(&p.memory, 2, Some(LIMIT))?;
    match Mode::new(p, &limited, profile, 2) {
        Err(e) if e.downcast_ref::<Error>() == Some(&Error::CountLimit) => (),
        _ => return Err("GPU076 missing last-allocation rejection".into()),
    }
    empty(&limited)?;
    let ledger = Ledger::new(&p.memory, 3, Some(LIMIT))?;
    {
        let mut mode = Mode::new(p, &ledger, profile, 2)?;
        let frame = Frame {
            packets: 4,
            dense: false,
            tag: 1,
        };
        mode.submit(frame)?;
        if mode
            .submit(Frame {
                packets: 0,
                ..frame
            })
            .is_ok()
            || mode.submitted != 1
        {
            return Err("GPU076 failed preparation changed submitted work".into());
        }
        // Exercise early return with a pending fence and an unused slot.
    }
    empty(&ledger)
}

pub(super) fn measure(
    p: &Pipeline<'_>,
    profile: Profile,
    work: Frame,
    count: usize,
) -> Result<Series> {
    let ledger = Ledger::new(&p.memory, 3, Some(LIMIT))?;
    let mut mode = Mode::new(p, &ledger, profile, count)?;
    let mut samples = Vec::with_capacity(profile.measured);
    for i in 0..profile.warm {
        mode.submit(profile.frame(work, i))?;
    }
    mode.drain()?;
    let start = Instant::now();
    for i in profile.measured_range() {
        samples.push(mode.submit(profile.frame(work, i))?);
    }
    let tail = Instant::now();
    mode.drain()?;
    let drain_ns = elapsed_ns(tail);
    let series_ns = elapsed_ns(start);
    for i in profile.measured_range().end..profile.frames() {
        mode.submit(profile.frame(work, i))?;
    }
    mode.drain()?;
    let digest = mode.verify(profile, work, &mut samples)?;
    let readback = mode.readback_bytes;
    drop(mode);
    empty(&ledger)?;
    let usage = ledger.snapshot().total;
    if usage.peak_count != count as u32 + 1 || usage.errors != 0 || usage.peak_bytes <= readback {
        return Err("GPU076 allocation count or peak".into());
    }
    Ok(Series {
        samples,
        series_ns,
        drain_ns,
        digest,
        readback,
        peak: usage.peak_bytes,
    })
}
