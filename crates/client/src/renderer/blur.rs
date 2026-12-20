//! Optional background for a visible overlay. Render the scene once at
//! half width and height, then sample it in the ordinary presentation pass.
//! No transfer or sampling usage is requested from the swapchain.
use super::{Pass, Renderer, Result, capture_format, color_range};
use ash::vk;
use std::io::Cursor;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    Menu,
    Grayscale,
    Filter,
    Composite,
}

// One render target with a linear sampler. Menu and interaction effects
// share the allocation, descriptor and fullscreen pipeline implementation.
pub(super) struct Background {
    device: ash::Device,
    pub(super) extent: vk::Extent2D,
    pub(super) pass: vk::RenderPass,
    pub(super) framebuffer: vk::Framebuffer,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    sampler: vk::Sampler,
    descriptor_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    pub(super) set: vk::DescriptorSet,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

fn reduced(extent: vk::Extent2D) -> vk::Extent2D {
    vk::Extent2D {
        width: extent.width.div_ceil(2),
        height: extent.height.div_ceil(2),
    }
}

impl Background {
    /// An unsupported surface format leaves the existing sharp menu path
    /// available. Resource creation and device errors are still reported.
    pub(super) fn new(renderer: &Renderer) -> Result<Option<Self>> {
        let Some(mut bg) = Self::target(renderer, reduced(renderer.extent), Pass::Scene)? else {
            return Ok(None);
        };
        bg.prepare_pipeline(renderer.render_pass, Effect::Menu)?;
        Ok(Some(bg))
    }
    pub(super) fn target(
        renderer: &Renderer,
        extent: vk::Extent2D,
        pass: Pass,
    ) -> Result<Option<Self>> {
        let ctx = &renderer.ctx;
        let format = pass.format(renderer.format);
        let usage = vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED;
        // SAFETY: immutable capability queries for this live device.
        unsafe {
            let instance = &ctx.base.instance;
            let features = instance
                .get_physical_device_format_properties(ctx.physical, format)
                .optimal_tiling_features;
            let required = vk::FormatFeatureFlags::COLOR_ATTACHMENT
                | vk::FormatFeatureFlags::SAMPLED_IMAGE
                | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR;
            if (matches!(pass, Pass::Scene) && !capture_format(format))
                || !features.contains(required)
            {
                return Ok(None);
            }
            let properties = match instance.get_physical_device_image_format_properties(
                ctx.physical,
                format,
                vk::ImageType::TYPE_2D,
                vk::ImageTiling::OPTIMAL,
                usage,
                vk::ImageCreateFlags::empty(),
            ) {
                Ok(properties) => properties,
                Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED) => return Ok(None),
                Err(error) => return Err(error.into()),
            };
            if properties.max_extent.width < extent.width
                || properties.max_extent.height < extent.height
                || properties.max_resource_size
                    < u64::from(if format == vk::Format::R8_UNORM {
                        1u32
                    } else {
                        4
                    }) * u64::from(extent.width)
                        * u64::from(extent.height)
                || !properties
                    .sample_counts
                    .contains(vk::SampleCountFlags::TYPE_1)
            {
                return Ok(None);
            }
        }
        renderer.allocation_room(1)?;
        let d = &ctx.device;
        let mut bg = Self {
            device: d.clone(),
            extent,
            pass: renderer.create_pass(pass, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)?,
            framebuffer: vk::Framebuffer::null(),
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            view: vk::ImageView::null(),
            sampler: vk::Sampler::null(),
            descriptor_layout: vk::DescriptorSetLayout::null(),
            pool: vk::DescriptorPool::null(),
            set: vk::DescriptorSet::null(),
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
        };
        // SAFETY: each successful handle is immediately owned by bg. The parent's depth
        // attachment fully covers the smaller framebuffer and outlives it.
        unsafe {
            bg.image = d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D {
                        width: extent.width,
                        height: extent.height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = d.get_image_memory_requirements(bg.image);
            bg.memory = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ctx.memory_type(
                        req.memory_type_bits,
                        vk::MemoryPropertyFlags::DEVICE_LOCAL,
                    )?),
                None,
            )?;
            d.bind_image_memory(bg.image, bg.memory, 0)?;
            bg.view = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(bg.image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(color_range()),
                None,
            )?;
            let views = [bg.view, renderer.depth_view];
            bg.framebuffer = d.create_framebuffer(
                &vk::FramebufferCreateInfo::default()
                    .render_pass(bg.pass)
                    .attachments(&views[..if matches!(pass, Pass::Filter) { 1 } else { 2 }])
                    .width(extent.width)
                    .height(extent.height)
                    .layers(1),
                None,
            )?;
        }
        bg.prepare_sampling()?;
        Ok(Some(bg))
    }

    fn prepare_sampling(&mut self) -> Result<()> {
        let d = &self.device;
        // SAFETY: both immutable bindings reference this owner's live base
        // level. The descriptor pool owns the only allocated descriptor set.
        unsafe {
            self.sampler = d.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .min_filter(vk::Filter::LINEAR)
                    .mag_filter(vk::Filter::LINEAR)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .max_lod(0.0),
                None,
            )?;
            let types = [
                vk::DescriptorType::SAMPLED_IMAGE,
                vk::DescriptorType::SAMPLER,
            ];
            let bindings = [0, 1].map(|i| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(i)
                    .descriptor_type(types[i as usize])
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT)
            });
            self.descriptor_layout = d.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let sizes = types.map(|ty| vk::DescriptorPoolSize {
                ty,
                descriptor_count: 1,
            });
            self.pool = d.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )?;
            self.set = d.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(self.pool)
                    .set_layouts(&[self.descriptor_layout]),
            )?[0];
            let image = [vk::DescriptorImageInfo::default()
                .image_view(self.view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let sampler = [vk::DescriptorImageInfo::default().sampler(self.sampler)];
            d.update_descriptor_sets(
                &[
                    vk::WriteDescriptorSet::default()
                        .dst_set(self.set)
                        .dst_binding(0)
                        .descriptor_type(types[0])
                        .image_info(&image),
                    vk::WriteDescriptorSet::default()
                        .dst_set(self.set)
                        .dst_binding(1)
                        .descriptor_type(types[1])
                        .image_info(&sampler),
                ],
                &[],
            );
        }
        Ok(())
    }

    pub(super) fn prepare_pipeline(&mut self, pass: vk::RenderPass, effect: Effect) -> Result<()> {
        let d = &self.device;
        let (vs, fs): (&[u8], &[u8]) = match effect {
            Effect::Menu => (
                include_bytes!(concat!(env!("OUT_DIR"), "/blur_vs_main.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/blur_fs_main.spv")),
            ),
            Effect::Grayscale => (
                include_bytes!(concat!(env!("OUT_DIR"), "/grayscale_vs_main.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/grayscale_fs_main.spv")),
            ),
            _ => (
                include_bytes!(concat!(env!("OUT_DIR"), "/halo_vs_main.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/halo_fs_main.spv")),
            ),
        };
        let vertex = ash::util::read_spv(&mut Cursor::new(vs))?;
        let fragment = ash::util::read_spv(&mut Cursor::new(fs))?;
        let input = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&states);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .line_width(1.);
        let msaa = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(false)
            .depth_write_enable(false);
        let color = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(effect == Effect::Composite)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ZERO)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&color);
        // SAFETY: Naga-validated stages and descriptions live through creation.
        // Temporary modules and partial pipeline handles are released on error.
        unsafe {
            let layouts = [self.descriptor_layout; 2];
            let push = [vk::PushConstantRange {
                stage_flags: vk::ShaderStageFlags::FRAGMENT,
                offset: 0,
                size: 32,
            }];
            let info = vk::PipelineLayoutCreateInfo::default();
            let info = match effect {
                Effect::Menu => info.set_layouts(&layouts[..1]),
                Effect::Grayscale => info.set_layouts(&layouts[..1]).push_constant_ranges(&push),
                _ => info.set_layouts(&layouts).push_constant_ranges(&push),
            };
            self.layout = d.create_pipeline_layout(&info, None)?;
            let vs =
                d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&vertex), None)?;
            let fs = match d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&fragment), None)
            {
                Ok(module) => module,
                Err(error) => {
                    d.destroy_shader_module(vs, None);
                    return Err(error.into());
                }
            };
            let shaders = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(vs)
                    .name(c"vs_main"),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(fs)
                    .name(c"fs_main"),
            ];
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&shaders)
                .vertex_input_state(&input)
                .input_assembly_state(&assembly)
                .viewport_state(&viewport)
                .dynamic_state(&dynamic)
                .rasterization_state(&raster)
                .multisample_state(&msaa)
                .depth_stencil_state(&depth)
                .color_blend_state(&blend)
                .layout(self.layout)
                .render_pass(pass)
                .subpass(0);
            let result = d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None);
            d.destroy_shader_module(fs, None);
            d.destroy_shader_module(vs, None);
            match result {
                Ok(pipelines) => self.pipeline = pipelines[0],
                Err((partial, error)) => {
                    for pipeline in partial {
                        d.destroy_pipeline(pipeline, None);
                    }
                    return Err(error.into());
                }
            }
        }
        Ok(())
    }

    pub(super) fn make_readable(&self, command: vk::CommandBuffer) {
        let tests = vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS;
        let color = vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ)
            .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(self.image)
            .subresource_range(color_range());
        let depth = vk::MemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE);
        // SAFETY: outside both passes on the single graphics queue. Finish
        // colour writes before sampling and guard the shared depth image
        // against the next clear. The existing fence protects next-frame reuse.
        unsafe {
            self.device.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | tests,
                vk::PipelineStageFlags::FRAGMENT_SHADER | tests,
                vk::DependencyFlags::empty(),
                &[depth],
                &[],
                &[color],
            );
        }
    }

    pub(super) fn draw(&self, command: vk::CommandBuffer) {
        self.sample(command, &[self.set], None);
    }
    pub(super) fn sample(
        &self,
        command: vk::CommandBuffer,
        sets: &[vk::DescriptorSet],
        params: Option<[f32; 8]>,
    ) {
        // SAFETY: the owner has made the image readable and begun the full
        // presentation pass with the swapchain viewport and scissor.
        unsafe {
            self.device
                .cmd_bind_pipeline(command, vk::PipelineBindPoint::GRAPHICS, self.pipeline);
            self.device.cmd_bind_descriptor_sets(
                command,
                vk::PipelineBindPoint::GRAPHICS,
                self.layout,
                0,
                sets,
                &[],
            );
            if let Some(params) = params {
                self.device.cmd_push_constants(
                    command,
                    self.layout,
                    vk::ShaderStageFlags::FRAGMENT,
                    0,
                    std::slice::from_raw_parts(
                        params.as_ptr().cast::<u8>(),
                        std::mem::size_of_val(&params),
                    ),
                );
            }
            self.device.cmd_draw(command, 3, 1, 0, 0);
        }
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        // SAFETY: the renderer idles and releases us before its depth view,
        // render pass and device. A failed constructor submitted no commands.
        unsafe {
            let d = &self.device;
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_descriptor_set_layout(self.descriptor_layout, None);
            d.destroy_sampler(self.sampler, None);
            d.destroy_framebuffer(self.framebuffer, None);
            d.destroy_render_pass(self.pass, None);
            d.destroy_image_view(self.view, None);
            d.destroy_image(self.image, None);
            d.free_memory(self.memory, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_and_odd_sizes_keep_a_nonempty_target() {
        for (width, height, w, h) in [
            (1, 1, 1, 1),
            (2, 3, 1, 2),
            (1919, 1081, 960, 541),
            (3440, 1440, 1720, 720),
        ] {
            let target = reduced(vk::Extent2D { width, height });
            assert_eq!((target.width, target.height), (w, h));
        }
    }
}
