//! Shared immutable graphics state. No surface, presentation, or swapchain.
use super::{Context, Device, EXTENT, FORMAT, Profile, Result, compare, vk};
use std::io::Cursor;

pub(super) struct Pipeline<'a> {
    pub device: &'a ash::Device,
    pub memory: vk::PhysicalDeviceMemoryProperties,
    pub family: u32,
    pub queue: vk::Queue,
    pub timestamps: Option<(u32, f64)>,
    pub pass: vk::RenderPass,
    pub layout: vk::PipelineLayout,
    pub handle: vk::Pipeline,
    modules: [vk::ShaderModule; 2],
}

pub(super) fn exercise(ctx: &Context<'_>, profile: Profile) -> Result<()> {
    let instance = &ctx.instance;
    // SAFETY: the parent context owns the loader and instance throughout the probe.
    let physicals = unsafe { instance.enumerate_physical_devices()? };
    for physical in physicals {
        // SAFETY: physical is from this instance. No extension queries are needed.
        let (props, families, memory, support) = unsafe {
            (
                instance.get_physical_device_properties(physical),
                instance.get_physical_device_queue_family_properties(physical),
                instance.get_physical_device_memory_properties(physical),
                instance.get_physical_device_image_format_properties(
                    physical,
                    FORMAT,
                    vk::ImageType::TYPE_2D,
                    vk::ImageTiling::OPTIMAL,
                    vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                    vk::ImageCreateFlags::empty(),
                ),
            )
        };
        let Some((family, info)) = families
            .iter()
            .enumerate()
            .find(|(_, q)| q.queue_count > 0 && q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        else {
            continue;
        };
        let image = match support {
            Ok(x) => x,
            Err(vk::Result::ERROR_FORMAT_NOT_SUPPORTED) => continue,
            Err(e) => return Err(e.into()),
        };
        let limits = &props.limits;
        if image.max_extent.width < EXTENT.width
            || image.max_extent.height < EXTENT.height
            || !image.sample_counts.contains(vk::SampleCountFlags::TYPE_1)
            || limits.max_framebuffer_width < EXTENT.width
            || limits.max_framebuffer_height < EXTENT.height
            || limits.max_push_constants_size < 16
            || limits.max_memory_allocation_count < 3
        {
            continue;
        }
        let family = family as u32;
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&[1.])];
        let create = vk::DeviceCreateInfo::default().queue_create_infos(&queues);
        // SAFETY: the graphics family has at least one queue. Child resources
        // are scoped inside this guard, including all partial initialization.
        let device = Device(unsafe { instance.create_device(physical, &create, None)? });
        let bits = info.timestamp_valid_bits;
        let period = f64::from(limits.timestamp_period);
        let timestamps = ((1..=64).contains(&bits) && period.is_finite() && period > 0.)
            .then_some((bits, period));
        eprintln!(
            "GPU076 device={:?} type={:?} driver={} family={family} timestamp_bits={bits} period_ns={period} profile={profile:?}",
            props.device_name_as_c_str()?,
            props.device_type,
            props.driver_version
        );
        let mut p = Pipeline {
            device: &device.0,
            memory,
            family,
            // SAFETY: index zero was requested above.
            queue: unsafe { device.0.get_device_queue(family, 0) },
            timestamps,
            pass: vk::RenderPass::null(),
            layout: vk::PipelineLayout::null(),
            handle: vk::Pipeline::null(),
            modules: [vk::ShaderModule::null(); 2],
        };
        p.build()?;
        return compare(&p, profile, ctx._validation);
    }
    Err("GPU076 requires a graphics queue and transferable RGBA8 color target".into())
}

impl Pipeline<'_> {
    fn build(&mut self) -> Result<()> {
        let d = self.device;
        let attachments = [vk::AttachmentDescription::default()
            .format(FORMAT)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let refs = [vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let subpasses = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&refs)];
        let ranges = [vk::PushConstantRange::default()
            .size(16)
            .stage_flags(vk::ShaderStageFlags::VERTEX)];
        let sources: [&[u8]; 2] = [
            include_bytes!(concat!(env!("OUT_DIR"), "/frame_probe_vs_main.spv")),
            include_bytes!(concat!(env!("OUT_DIR"), "/frame_probe_fs_main.spv")),
        ];
        // SAFETY: all borrowed descriptions outlive their respective create calls.
        // Every successful handle goes directly into this partial owner.
        unsafe {
            self.pass = d.create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(&subpasses),
                None,
            )?;
            self.layout = d.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&ranges),
                None,
            )?;
            for (dst, source) in self.modules.iter_mut().zip(sources) {
                let code = ash::util::read_spv(&mut Cursor::new(source))?;
                *dst = d.create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&code),
                    None,
                )?;
            }
        }
        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(self.modules[0])
                .name(c"vs_main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(self.modules[1])
                .name(c"fs_main"),
        ];
        let vertex = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);
        let viewports = [vk::Viewport::default()
            .width(EXTENT.width as f32)
            .height(EXTENT.height as f32)
            .max_depth(1.)];
        let scissors = [vk::Rect2D::default().extent(EXTENT)];
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewports(&viewports)
            .scissors(&scissors);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .line_width(1.)
            .cull_mode(vk::CullModeFlags::NONE);
        let msaa = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let colors = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&colors);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&msaa)
            .color_blend_state(&blend)
            .layout(self.layout)
            .render_pass(self.pass);
        // SAFETY: single compatible color attachment, no depth. Modules and
        // pipeline state remain alive and partial handles are returned here.
        unsafe {
            match d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None) {
                Ok(handles) => self.handle = handles[0],
                Err((partial, e)) => {
                    for h in partial {
                        d.destroy_pipeline(h, None);
                    }
                    return Err(e.into());
                }
            }
        }
        Ok(())
    }
}

impl Drop for Pipeline<'_> {
    fn drop(&mut self) {
        // SAFETY: all modes and their pending work are gone. Null handles
        // are valid no-ops for these Vulkan destruction functions.
        unsafe {
            self.device.destroy_pipeline(self.handle, None);
            for module in self.modules {
                self.device.destroy_shader_module(module, None);
            }
            self.device.destroy_pipeline_layout(self.layout, None);
            self.device.destroy_render_pass(self.pass, None);
        }
    }
}
