//! A slot owns every pool referenced by its primary. Only the primary's
//! thread submits. A section never depends on which worker picks it up.
use super::{BYTES, EXTENT, FORMAT, Frame, Path, Plan, Result, Workers, pipeline::Pipeline, vk};
use crate::renderer::allocations::{Charge, Ledger};
use std::ops::Range;

const SIZE: vk::Extent3D = vk::Extent3D {
    width: EXTENT.width,
    height: EXTENT.height,
    depth: 1,
};

pub(super) fn stream(
    frame: Frame,
    instances: u32,
    packets: Range<u32>,
) -> impl Iterator<Item = [u32; 4]> {
    packets.map(move |packet| frame.params(packet * instances))
}

struct Pool<'a> {
    d: &'a ash::Device,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    result: std::result::Result<(), vk::Result>,
}

impl<'a> Pool<'a> {
    fn new(p: &Pipeline<'a>, level: vk::CommandBufferLevel) -> Result<Self> {
        let d = p.device;
        // SAFETY: the owner is live before the fallible command allocation.
        // No pool is shared between slots or between concurrent jobs.
        unsafe {
            let pool = d.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(p.family),
                None,
            )?;
            let mut owner = Self {
                d,
                pool,
                cmd: vk::CommandBuffer::null(),
                result: Ok(()),
            };
            owner.cmd = d.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .level(level)
                    .command_buffer_count(1),
            )?[0];
            Ok(owner)
        }
    }

    fn reset(&mut self) -> std::result::Result<(), vk::Result> {
        // SAFETY: caller has confirmed this slot's fence, with exclusive
        // access to this pool and no remaining primary references.
        unsafe {
            self.d
                .reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())
        }
    }

    fn draws(&mut self, p: &Pipeline<'_>, frame: Frame, instances: u32, packets: Range<u32>) {
        // SAFETY: in the matching pass, inline or inherited. Each recording
        // binds all of its own state. The shader consumes exactly 16 bytes.
        unsafe {
            self.d
                .cmd_bind_pipeline(self.cmd, vk::PipelineBindPoint::GRAPHICS, p.handle);
            for params in stream(frame, instances, packets) {
                let data = params.map(u32::to_ne_bytes);
                self.d.cmd_push_constants(
                    self.cmd,
                    p.layout,
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    data.as_flattened(),
                );
                self.d.cmd_draw(self.cmd, 4, instances, 0, 0);
            }
        }
    }

    fn secondary(
        &mut self,
        pass: &Recording<'_>,
        packets: Range<u32>,
    ) -> std::result::Result<(), vk::Result> {
        if pass.reuse {
            self.reset()?;
        }
        let inherit = vk::CommandBufferInheritanceInfo::default()
            .render_pass(pass.pipeline.pass)
            .subpass(0)
            .framebuffer(pass.framebuffer);
        let flags = vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT
            | vk::CommandBufferUsageFlags::RENDER_PASS_CONTINUE;
        // SAFETY: the slot's framebuffer and pass survive execution. Only
        // this job can mutate this secondary, even if another job fails.
        unsafe {
            self.d.begin_command_buffer(
                self.cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(flags)
                    .inheritance_info(&inherit),
            )?;
            self.draws(pass.pipeline, pass.frame, pass.plan.instances, packets);
            self.d.end_command_buffer(self.cmd)
        }
    }
}

impl Drop for Pool<'_> {
    fn drop(&mut self) {
        // SAFETY: the slot has waited for pending work, including on errors.
        unsafe { self.d.destroy_command_pool(self.pool, None) }
    }
}

struct Recording<'a> {
    pipeline: &'a Pipeline<'a>,
    framebuffer: vk::Framebuffer,
    frame: Frame,
    plan: Plan,
    reuse: bool,
}

pub(super) struct Slot<'a> {
    p: &'a Pipeline<'a>,
    primary: Pool<'a>,
    sections: Vec<Pool<'a>>,
    ordered: Vec<vk::CommandBuffer>,
    fence: vk::Fence,
    pending: bool,
    used: bool,
    image: vk::Image,
    memory: vk::DeviceMemory,
    charge: Option<Charge>,
    view: vk::ImageView,
    framebuffer: vk::Framebuffer,
}

impl<'a> Slot<'a> {
    pub(super) fn new(p: &'a Pipeline<'a>, ledger: &Ledger, plan: Plan) -> Result<Self> {
        let mut slot = Self {
            p,
            primary: Pool::new(p, vk::CommandBufferLevel::PRIMARY)?,
            sections: Vec::with_capacity(plan.parts),
            ordered: Vec::with_capacity(plan.parts),
            fence: vk::Fence::null(),
            pending: false,
            used: false,
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            view: vk::ImageView::null(),
            framebuffer: vk::Framebuffer::null(),
        };
        for _ in 0..plan.parts {
            let section = Pool::new(p, vk::CommandBufferLevel::SECONDARY)?;
            slot.ordered.push(section.cmd);
            slot.sections.push(section);
        }
        let d = p.device;
        // SAFETY: same supported single-sample color pass as GPU-076.
        // Each acquired handle belongs to slot before another fallible call.
        unsafe {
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

    pub(super) fn wait(&mut self) -> Result<()> {
        if self.pending {
            // SAFETY: exactly one successful submit uses this slot's fence.
            let result = unsafe {
                self.p
                    .device
                    .wait_for_fences(&[self.fence], true, 5_000_000_000)
            };
            if result.is_ok() || result == Err(vk::Result::ERROR_DEVICE_LOST) {
                self.pending = false;
            }
            result?;
        }
        Ok(())
    }

    pub(super) fn record_submit(
        &mut self,
        path: Path,
        workers: &Workers,
        plan: Plan,
        frame: Frame,
        target: &super::measure::Readback<'_>,
        index: usize,
    ) -> Result<(u64, u64)> {
        let start = std::time::Instant::now();
        let (buffer, offset) = target.range(index)?;
        if self.pending || frame.packets != plan.packets || self.sections.len() != plan.parts {
            return Err("GPU077 slot busy or wrong workload".into());
        }
        if self.used {
            self.primary.reset()?;
        }
        let d = self.p.device;
        let cmd = self.primary.cmd;
        let contents = match path {
            Path::Direct => vk::SubpassContents::INLINE,
            Path::Secondary => vk::SubpassContents::SECONDARY_COMMAND_BUFFERS,
        };
        // SAFETY: fresh or completed primary. The target is exclusive to
        // this slot and its previous contents can be discarded after wait.
        unsafe {
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            d.cmd_begin_render_pass(
                cmd,
                &vk::RenderPassBeginInfo::default()
                    .render_pass(self.p.pass)
                    .framebuffer(self.framebuffer)
                    .render_area(vk::Rect2D::default().extent(EXTENT))
                    .clear_values(&[vk::ClearValue {
                        color: vk::ClearColorValue { float32: [0.; 4] },
                    }]),
                contents,
            );
        }
        match path {
            Path::Direct => self
                .primary
                .draws(self.p, frame, plan.instances, 0..plan.packets),
            Path::Secondary => {
                let pass = Recording {
                    pipeline: self.p,
                    framebuffer: self.framebuffer,
                    frame,
                    plan,
                    reuse: self.used,
                };
                plan.dispatch(workers, &mut self.sections, |range, section| {
                    section.result = section.secondary(&pass, range);
                })?;
                for section in &self.sections {
                    section.result?;
                }
                // SAFETY: all jobs joined successfully. The immutable handle
                // array follows packet order, independent of completion order.
                unsafe { d.cmd_execute_commands(cmd, &self.ordered) };
            }
        }
        // SAFETY: end the only subpass and copy to this frame's disjoint range.
        unsafe {
            d.cmd_end_render_pass(cmd);
            self.copy(buffer, offset);
            d.end_command_buffer(cmd)?;
        }
        let record = super::super::elapsed_ns(start);
        let before_submit = std::time::Instant::now();
        self.submit()?;
        Ok((record, super::super::elapsed_ns(before_submit)))
    }

    fn copy(&self, buffer: vk::Buffer, offset: u64) {
        let d = self.p.device;
        let cmd = self.primary.cmd;
        let image = vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
            .image(self.image)
            .subresource_range(color());
        let copy = vk::BufferImageCopy::default()
            .buffer_offset(offset)
            .image_extent(SIZE)
            .image_subresource(
                vk::ImageSubresourceLayers::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .layer_count(1),
            );
        let host = vk::BufferMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::HOST_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(buffer)
            .offset(offset)
            .size(BYTES as u64);
        // SAFETY: matching layout at pass end. The buffer outlives both
        // slots. Copy and host visibility cover precisely this frame.
        unsafe {
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[image],
            );
            d.cmd_copy_image_to_buffer(
                cmd,
                self.image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                buffer,
                &[copy],
            );
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[],
                &[host],
                &[],
            );
        }
    }

    fn submit(&mut self) -> Result<()> {
        let commands = [self.primary.cmd];
        let submit = vk::SubmitInfo::default().command_buffers(&commands);
        // SAFETY: called after successful recording on the only queue owner.
        // On failed submission no wait is armed for the reset fence.
        unsafe {
            if self.used {
                self.p.device.reset_fences(&[self.fence])?;
            }
            self.p
                .device
                .queue_submit(self.p.queue, &[submit], self.fence)?;
        }
        self.used = true;
        self.pending = true;
        Ok(())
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
            // Isolated child only. Never destroy resources still in use.
            eprintln!("GPU077 unknown fence completion at teardown {e}");
            std::process::exit(2);
        }
        let d = self.p.device;
        // SAFETY: no pending commands or device lost. Pool fields are
        // released before the enclosing session frees its shared readback.
        unsafe {
            d.destroy_fence(self.fence, None);
            d.destroy_framebuffer(self.framebuffer, None);
            d.destroy_image_view(self.view, None);
            d.destroy_image(self.image, None);
            d.free_memory(self.memory, None);
        }
    }
}
