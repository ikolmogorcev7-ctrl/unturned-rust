//! Surface and swapchain resources, recreated as one lifetime.
use super::*;

impl Renderer {
    pub fn recreate(&mut self, window: &Window) -> Result<()> {
        self.update_budget(true);
        submission::FrameGuard::check(&self.submission_failed)?;
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        // SAFETY: wait-idle makes swapchain resources unused before destroying/replacing them.
        unsafe {
            self.ctx.device.device_wait_idle()?;
            self.retired_particles
                .complete(self.last_submit, |bank| bank.release_completed())?;
            self.particles_used = false;
            if let Some(gpu) = &mut self.character {
                gpu.note_completion();
            }
            if let Some(timing) = &mut self.frame.timing {
                timing.discard();
            }
            if let Some(timing) = self.other.as_mut().and_then(|f| f.timing.as_mut()) {
                timing.discard();
            }
            self.previous_independent = false;
            self.destroy_swapchain();
            let b = &self.ctx.base;
            let caps = b
                .surface_api
                .get_physical_device_surface_capabilities(self.ctx.physical, b.surface)?;
            let formats = b
                .surface_api
                .get_physical_device_surface_formats(self.ctx.physical, b.surface)?;
            let format = formats
                .iter()
                .copied()
                .find(|f| f.format == vk::Format::B8G8R8A8_SRGB)
                .or_else(|| formats.iter().copied().find(|f| capture_format(f.format)))
                .or_else(|| formats.first().copied())
                .ok_or("Surface has no formats")?;
            let format = if format.format == vk::Format::UNDEFINED {
                vk::SurfaceFormatKHR {
                    format: vk::Format::B8G8R8A8_SRGB,
                    color_space: format.color_space,
                }
            } else {
                format
            };
            self.format = format.format;
            let mut usage = vk::ImageUsageFlags::COLOR_ATTACHMENT;
            if self.capture_enabled {
                if !caps
                    .supported_usage_flags
                    .contains(vk::ImageUsageFlags::TRANSFER_SRC)
                {
                    return Err(
                        "This surface does not support --capture (TRANSFER_SRC swapchain usage)"
                            .into(),
                    );
                }
                if !capture_format(self.format) {
                    return Err(format!(
                        "--capture requires an RGBA8 or BGRA8 swapchain, got {:?}",
                        self.format
                    )
                    .into());
                }
                usage |= vk::ImageUsageFlags::TRANSFER_SRC;
            }
            self.extent = if caps.current_extent.width != u32::MAX {
                caps.current_extent
            } else {
                vk::Extent2D {
                    width: size
                        .width
                        .clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                    height: size
                        .height
                        .clamp(caps.min_image_extent.height, caps.max_image_extent.height),
                }
            };
            let count = if caps.max_image_count == 0 {
                caps.min_image_count + 1
            } else {
                (caps.min_image_count + 1).min(caps.max_image_count)
            };
            let alpha = [
                vk::CompositeAlphaFlagsKHR::OPAQUE,
                vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
                vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
                vk::CompositeAlphaFlagsKHR::INHERIT,
            ]
            .into_iter()
            .find(|f| caps.supported_composite_alpha.contains(*f))
            .ok_or("No surface composite alpha mode")?;
            self.present_mode = if self.uncapped {
                let available = b
                    .surface_api
                    .get_physical_device_surface_present_modes(self.ctx.physical, b.surface)?;
                [
                    vk::PresentModeKHR::IMMEDIATE,
                    vk::PresentModeKHR::MAILBOX,
                    vk::PresentModeKHR::FIFO,
                ]
                .into_iter()
                .find(|mode| available.contains(mode))
                .ok_or("Surface has no supported presentation mode")?
            } else {
                vk::PresentModeKHR::FIFO
            };
            let info = vk::SwapchainCreateInfoKHR::default()
                .surface(b.surface)
                .min_image_count(count)
                .image_format(format.format)
                .image_color_space(format.color_space)
                .image_extent(self.extent)
                .image_array_layers(1)
                .image_usage(usage)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(caps.current_transform)
                .composite_alpha(alpha)
                .present_mode(self.present_mode)
                .clipped(!self.capture_enabled);
            self.swapchain = self.ctx.swap_api.create_swapchain(&info, None)?;
            let d = &self.ctx.device;
            self.images = self.ctx.swap_api.get_swapchain_images(self.swapchain)?;
            for image in &self.images {
                self.views.push(
                    d.create_image_view(
                        &vk::ImageViewCreateInfo::default()
                            .image(*image)
                            .view_type(vk::ImageViewType::TYPE_2D)
                            .format(format.format)
                            .subresource_range(color_range()),
                        None,
                    )?,
                );
                self.finished
                    .push(d.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?);
            }
            if self.capture_enabled {
                let bytes = u64::from(self.extent.width) * u64::from(self.extent.height) * 4;
                self.readback = d.create_buffer(
                    &vk::BufferCreateInfo::default()
                        .size(bytes)
                        .usage(vk::BufferUsageFlags::TRANSFER_DST)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE),
                    None,
                )?;
                let requirements = d.get_buffer_memory_requirements(self.readback);
                self.allocation_room(1)?;
                let info = vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(self.ctx.memory_type(
                        requirements.memory_type_bits,
                        vk::MemoryPropertyFlags::HOST_VISIBLE
                            | vk::MemoryPropertyFlags::HOST_COHERENT,
                    )?);
                let (memory, receipt) = self
                    .ctx
                    .ledger
                    .allocate(&info, || d.allocate_memory(&info, None))?;
                self.readback_memory = memory;
                self.readback_charge = Some(receipt);
                d.bind_buffer_memory(self.readback, self.readback_memory, 0)?;
            }
            let depth_format = [vk::Format::D32_SFLOAT, vk::Format::D16_UNORM]
                .into_iter()
                .find(|f| {
                    b.instance
                        .get_physical_device_format_properties(self.ctx.physical, *f)
                        .optimal_tiling_features
                        .contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT)
                })
                .ok_or("No supported depth buffer format")?;
            self.depth = d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(depth_format)
                    .extent(vk::Extent3D {
                        width: self.extent.width,
                        height: self.extent.height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )?;
            let req = d.get_image_memory_requirements(self.depth);
            self.allocation_room(1)?;
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(
                    self.ctx
                        .memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)?,
                );
            let (memory, receipt) = self
                .ctx
                .ledger
                .allocate(&info, || d.allocate_memory(&info, None))?;
            self.depth_memory = memory;
            self.depth_charge = Some(receipt);
            d.bind_image_memory(self.depth, self.depth_memory, 0)?;
            self.depth_view = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(self.depth)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(depth_format)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::DEPTH)
                            .level_count(1)
                            .layer_count(1),
                    ),
                None,
            )?;
            self.depth_format = depth_format;
            self.render_pass = self.create_render_pass(vk::ImageLayout::PRESENT_SRC_KHR)?;
            for view in &self.views {
                let attachments = [*view, self.depth_view];
                self.framebuffers.push(
                    d.create_framebuffer(
                        &vk::FramebufferCreateInfo::default()
                            .render_pass(self.render_pass)
                            .attachments(&attachments)
                            .width(self.extent.width)
                            .height(self.extent.height)
                            .layers(1),
                        None,
                    )?,
                );
            }
            self.create_pipeline()?;
            if let Some(gpu) = &mut self.character {
                gpu.recreate_pipeline(&self.ctx, self.render_pass, self.format)?;
            }
            if let Some(gpu) = &mut self.particles {
                gpu.recreate(&self.ctx.device, self.render_pass)?;
            }
            self.swapchain_builds += 1;
        }
        Ok(())
    }

    // Keep the presentation and reduced scene passes compatible with the
    // same scene, material and character pipelines.
    pub(super) fn destroy_swapchain(&mut self) {
        self.halo.take();
        self.outline_retry = Default::default();
        self.background.take();
        self.background_retry = Default::default();
        self.health = health::Health::default();
        self.overlay.take();
        self.portrait = None;
        self.overlay_plan = None;
        self.overlay_items.clear();
        if let Some(gpu) = &mut self.particles {
            gpu.release();
        }
        if let Some(gpu) = &mut self.character {
            gpu.release_pipeline();
        }
        // SAFETY: caller ensures device idle; null handles are valid for Vulkan destruction functions.
        unsafe {
            let d = &self.ctx.device;
            d.destroy_buffer(self.readback, None);
            self.readback = vk::Buffer::null();
            d.free_memory(self.readback_memory, None);
            self.readback_charge.take();
            self.readback_memory = vk::DeviceMemory::null();
            for fb in self.framebuffers.drain(..) {
                d.destroy_framebuffer(fb, None);
            }
            d.destroy_pipeline(self.bodies_pipeline, None);
            self.bodies_pipeline = vk::Pipeline::null();
            d.destroy_pipeline(self.ground_pipeline, None);
            d.destroy_pipeline(self.ground_mask, None);
            self.ground_pipeline = vk::Pipeline::null();
            self.ground_mask = vk::Pipeline::null();
            d.destroy_pipeline(self.outline, None);
            self.outline = vk::Pipeline::null();
            d.destroy_pipeline(self.pipeline, None);
            self.pipeline = vk::Pipeline::null();
            d.destroy_pipeline_layout(self.pipeline_layout, None);
            self.pipeline_layout = vk::PipelineLayout::null();
            d.destroy_render_pass(self.render_pass, None);
            self.render_pass = vk::RenderPass::null();
            d.destroy_image_view(self.depth_view, None);
            self.depth_view = vk::ImageView::null();
            d.destroy_image(self.depth, None);
            self.depth = vk::Image::null();
            d.free_memory(self.depth_memory, None);
            self.depth_charge.take();
            self.depth_memory = vk::DeviceMemory::null();
            for view in self.views.drain(..) {
                d.destroy_image_view(view, None);
            }
            for sem in self.finished.drain(..) {
                d.destroy_semaphore(sem, None);
            }
            self.ctx.swap_api.destroy_swapchain(self.swapchain, None);
            self.swapchain = vk::SwapchainKHR::null();
            self.images.clear();
        }
    }
}
