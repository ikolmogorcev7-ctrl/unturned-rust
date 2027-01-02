//! A render-pass-dependent child of the existing production Vulkan context.
use super::super::super::{DeviceContext, Result};
use ash::vk;

pub(super) struct CharacterPipeline {
    device: ash::Device,
    pub(super) layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    body: Option<vk::Pipeline>,
    /// Actual capacities of the two temporary read_spv Vec<u32> allocations;
    /// released at the end of construction, never retained or per-frame.
    pub(super) build_spirv_bytes: u64,
}

impl CharacterPipeline {
    pub(super) fn for_draw(&self, viewmodel: bool) -> vk::Pipeline {
        if viewmodel {
            self.pipeline
        } else {
            self.body.unwrap_or(self.pipeline)
        }
    }

    pub(super) fn new(
        ctx: &DeviceContext,
        pass: vk::RenderPass,
        format: vk::Format,
        surface_layout: Option<vk::DescriptorSetLayout>,
        table_layout: Option<vk::DescriptorSetLayout>,
        lit_surface: bool,
        cull_body: bool,
    ) -> Result<Self> {
        if !matches!(
            format,
            vk::Format::R8G8B8A8_SRGB | vk::Format::B8G8R8A8_SRGB
        ) {
            return Err("GPU014 diagnostic character requires RGBA8/BGRA8 SRGB target".into());
        }
        if pass == vk::RenderPass::null() {
            return Err("GPU014 character requires a live render pass".into());
        }
        if surface_layout == Some(vk::DescriptorSetLayout::null()) {
            return Err("Character surface requires a live texture layout".into());
        }
        let textured = surface_layout.is_some();
        if lit_surface && !textured {
            return Err("Lit character pipeline requires a texture layout".into());
        }
        let equipped = table_layout.is_some();
        if equipped && !textured {
            return Err("Missing equipment texture".into());
        }
        let normals = lit_surface || equipped;
        let inputs = 1 + u32::from(textured) + u32::from(normals);
        let attributes_needed = inputs + if equipped { 2 } else { 0 };
        // SAFETY: this physical device and instance belong to the existing live
        // context; no optional feature, extension or API-version request changes.
        let limits = unsafe {
            ctx.base
                .instance
                .get_physical_device_properties(ctx.physical)
        }
        .limits;
        if limits.max_push_constants_size < 80
            || limits.max_vertex_input_binding_stride < 12
            || limits.max_vertex_input_attributes < attributes_needed
            || (equipped
                && (limits.max_vertex_input_attribute_offset < 12
                    || limits.max_vertex_input_binding_stride < 16))
            || limits.max_vertex_input_bindings < inputs
            || limits.max_draw_indexed_index_value < 49999
        {
            return Err("GPU014 character push/vertex/index limits insufficient".into());
        }
        if textured
            && (limits.max_bound_descriptor_sets < 1
                || limits.max_descriptor_set_sampled_images < 1
                || limits.max_descriptor_set_samplers < 1
                || limits.max_per_stage_descriptor_sampled_images < 1
                || limits.max_per_stage_descriptor_samplers < 1
                || limits.max_per_stage_resources < 2)
        {
            return Err("Insufficient character surface descriptor limits".into());
        }
        let bindings = [
            vk::VertexInputBindingDescription {
                binding: 0,
                stride: 12,
                input_rate: vk::VertexInputRate::VERTEX,
            },
            vk::VertexInputBindingDescription {
                binding: 1,
                stride: if equipped { 16 } else { 8 },
                input_rate: vk::VertexInputRate::VERTEX,
            },
            vk::VertexInputBindingDescription {
                binding: 2,
                stride: 4,
                input_rate: vk::VertexInputRate::VERTEX,
            },
        ];
        let attributes = [
            vk::VertexInputAttributeDescription {
                location: 0,
                binding: 0,
                format: vk::Format::R32G32B32_SFLOAT,
                offset: 0,
            },
            vk::VertexInputAttributeDescription {
                location: 1,
                binding: 1,
                format: vk::Format::R32G32_SFLOAT,
                offset: 0,
            },
            vk::VertexInputAttributeDescription {
                location: 4,
                binding: 2,
                format: vk::Format::R8G8B8A8_SNORM,
                offset: 0,
            },
            vk::VertexInputAttributeDescription {
                location: 2,
                binding: 1,
                format: vk::Format::R8G8B8A8_UNORM,
                offset: 8,
            },
            vk::VertexInputAttributeDescription {
                location: 3,
                binding: 1,
                format: vk::Format::R32_UINT,
                offset: 12,
            },
        ];
        let bindings = &bindings[..inputs as usize];
        let attributes = &attributes[..attributes_needed as usize];
        for attribute in attributes {
            // SAFETY: this is a read-only query on the live physical device.
            let features = unsafe {
                ctx.base
                    .instance
                    .get_physical_device_format_properties(ctx.physical, attribute.format)
            };
            if !features
                .buffer_features
                .contains(vk::FormatFeatureFlags::VERTEX_BUFFER)
            {
                return Err(
                    format!("Character vertex input {:?} unsupported", attribute.format).into(),
                );
            }
        }
        let (vertex_bytes, fragment_bytes): (&[u8], &[u8]) = if equipped {
            (
                include_bytes!(concat!(env!("OUT_DIR"), "/character_equipped_vs_main.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/character_equipped_fs_main.spv")),
            )
        } else if lit_surface {
            (
                include_bytes!(concat!(
                    env!("OUT_DIR"),
                    "/character_surface_lit_vs_main.spv"
                )),
                include_bytes!(concat!(
                    env!("OUT_DIR"),
                    "/character_surface_lit_fs_main.spv"
                )),
            )
        } else if textured {
            (
                include_bytes!(concat!(env!("OUT_DIR"), "/character_surface_vs_main.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/character_surface_fs_main.spv")),
            )
        } else {
            (
                include_bytes!(concat!(env!("OUT_DIR"), "/character_vs_main.spv")),
                include_bytes!(concat!(env!("OUT_DIR"), "/character_fs_main.spv")),
            )
        };
        let vertex = ash::util::read_spv(&mut std::io::Cursor::new(vertex_bytes))?;
        let fragment = ash::util::read_spv(&mut std::io::Cursor::new(fragment_bytes))?;
        let device = &ctx.device;
        let build_spirv_bytes = vertex
            .capacity()
            .checked_add(fragment.capacity())
            .and_then(|words| words.checked_mul(4))
            .ok_or("GPU014 SPIRV host byte count overflow")? as u64;
        let mut modules = Modules {
            device,
            vertex: vk::ShaderModule::null(),
            fragment: vk::ShaderModule::null(),
        };
        let mut owner = Self {
            device: device.clone(),
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            body: None,
            build_spirv_bytes,
        };
        // SAFETY: validated Naga modules and all borrowed descriptions outlive
        // creation. RAII records every successful handle before the next call.
        unsafe {
            modules.vertex = device
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&vertex), None)?;
            modules.fragment = device.create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&fragment),
                None,
            )?;
            let range = [vk::PushConstantRange {
                stage_flags: vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                offset: 0,
                size: 80,
            }];
            let layouts = [
                surface_layout.unwrap_or_default(),
                table_layout.unwrap_or_default(),
            ];
            let sets = usize::from(textured) + usize::from(equipped);
            owner.layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&layouts[..sets])
                    .push_constant_ranges(&range),
                None,
            )?;
            let stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(modules.vertex)
                    .name(c"vs_main"),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(modules.fragment)
                    .name(c"fs_main"),
            ];
            let vertex = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(bindings)
                .vertex_attribute_descriptions(attributes);
            let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
                .primitive_restart_enable(false);
            let viewport = vk::PipelineViewportStateCreateInfo::default()
                .viewport_count(1)
                .scissor_count(1);
            let raster = vk::PipelineRasterizationStateCreateInfo::default()
                .depth_clamp_enable(false)
                .rasterizer_discard_enable(false)
                .polygon_mode(vk::PolygonMode::FILL)
                .cull_mode(vk::CullModeFlags::NONE)
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .depth_bias_enable(false)
                .line_width(1.0);
            let sample = vk::PipelineMultisampleStateCreateInfo::default()
                .rasterization_samples(vk::SampleCountFlags::TYPE_1)
                .sample_shading_enable(false)
                .alpha_to_coverage_enable(false)
                .alpha_to_one_enable(false);
            let depth = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(true)
                .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL)
                .depth_bounds_test_enable(false)
                .stencil_test_enable(false);
            let attachments = [vk::PipelineColorBlendAttachmentState::default()
                .blend_enable(false)
                .color_write_mask(vk::ColorComponentFlags::RGBA)];
            let blend = vk::PipelineColorBlendStateCreateInfo::default()
                .logic_op_enable(false)
                .attachments(&attachments);
            let states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&states);
            // Both variants share shaders, descriptors and layout. Never
            // create a pipeline on a perspective change or a collision.
            let exterior = raster.cull_mode(vk::CullModeFlags::BACK);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
                .vertex_input_state(&vertex)
                .input_assembly_state(&assembly)
                .viewport_state(&viewport)
                .rasterization_state(&raster)
                .multisample_state(&sample)
                .depth_stencil_state(&depth)
                .color_blend_state(&blend)
                .dynamic_state(&dynamic)
                .layout(owner.layout)
                .render_pass(pass)
                .subpass(0);
            let variants = [info, info.rasterization_state(&exterior)];
            let count = if cull_body { 2 } else { 1 };
            match device.create_graphics_pipelines(ctx.programs.driver, &variants[..count], None) {
                Ok(pipelines) => {
                    owner.pipeline = pipelines[0];
                    owner.body = pipelines.get(1).copied();
                }
                Err((partial, error)) => {
                    for handle in partial {
                        if handle != vk::Pipeline::null() {
                            device.destroy_pipeline(handle, None);
                        }
                    }
                    return Err(error.into());
                }
            }
        }
        Ok(owner)
    }
}
impl Drop for CharacterPipeline {
    fn drop(&mut self) {
        // SAFETY: root waited preceding completion; this owner is explicitly
        // released before the compatible render pass and DeviceContext.
        unsafe {
            if let Some(body) = self.body {
                self.device.destroy_pipeline(body, None);
            }
            if self.pipeline != vk::Pipeline::null() {
                self.device.destroy_pipeline(self.pipeline, None);
            }
            if self.layout != vk::PipelineLayout::null() {
                self.device.destroy_pipeline_layout(self.layout, None);
            }
        }
    }
}
struct Modules<'a> {
    device: &'a ash::Device,
    vertex: vk::ShaderModule,
    fragment: vk::ShaderModule,
}
impl Drop for Modules<'_> {
    fn drop(&mut self) {
        // SAFETY: pipelines retain compiled code, not shader-module lifetimes.
        unsafe {
            if self.fragment != vk::ShaderModule::null() {
                self.device.destroy_shader_module(self.fragment, None);
            }
            if self.vertex != vk::ShaderModule::null() {
                self.device.destroy_shader_module(self.vertex, None);
            }
        }
    }
}
