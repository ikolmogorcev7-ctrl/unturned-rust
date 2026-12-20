//! Graphics pipelines and their render-pass dependencies.
use super::*;

impl Renderer {
    pub(super) fn create_render_pass(
        &self,
        color_final: vk::ImageLayout,
    ) -> Result<vk::RenderPass> {
        self.create_pass(Pass::Scene, color_final)
    }

    pub(super) fn create_pass(
        &self,
        pass: Pass,
        color_final: vk::ImageLayout,
    ) -> Result<vk::RenderPass> {
        let resume = matches!(pass, Pass::Resume);
        let load_depth = matches!(pass, Pass::Mask | Pass::Resume);
        let store_depth = matches!(pass, Pass::Pause | Pass::Mask);
        let filter = matches!(pass, Pass::Filter);
        // SAFETY: formats come from swapchain setup on this live device.
        // All descriptions remain valid through render pass creation.
        unsafe {
            let attachments = [
                vk::AttachmentDescription::default()
                    .format(pass.format(self.format))
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .load_op(if resume {
                        vk::AttachmentLoadOp::LOAD
                    } else {
                        vk::AttachmentLoadOp::CLEAR
                    })
                    .store_op(vk::AttachmentStoreOp::STORE)
                    .initial_layout(if resume {
                        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
                    } else {
                        vk::ImageLayout::UNDEFINED
                    })
                    .final_layout(color_final),
                vk::AttachmentDescription::default()
                    .format(self.depth_format)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .load_op(if load_depth {
                        vk::AttachmentLoadOp::LOAD
                    } else {
                        vk::AttachmentLoadOp::CLEAR
                    })
                    .store_op(if store_depth {
                        vk::AttachmentStoreOp::STORE
                    } else {
                        vk::AttachmentStoreOp::DONT_CARE
                    })
                    .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                    .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                    .initial_layout(if load_depth {
                        vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL
                    } else {
                        vk::ImageLayout::UNDEFINED
                    })
                    .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL),
            ];
            let color = [vk::AttachmentReference {
                attachment: 0,
                layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            }];
            let depth = vk::AttachmentReference {
                attachment: 1,
                layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
            };
            let subpass = vk::SubpassDescription::default()
                .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                .color_attachments(&color);
            let subpasses = [if filter {
                subpass
            } else {
                subpass.depth_stencil_attachment(&depth)
            }];
            // Keep dependencies identical across compatible scene passes.
            // Ping-pong targets can be written again after a fragment read.
            let dependencies = [vk::SubpassDependency::default()
                .src_subpass(vk::SUBPASS_EXTERNAL)
                .dst_subpass(0)
                .src_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                        | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE
                        | vk::AccessFlags::SHADER_READ,
                )
                .src_stage_mask(
                    vk::PipelineStageFlags::FRAGMENT_SHADER
                        | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                        | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                        | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                )
                .dst_stage_mask(
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                        | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                        | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                )
                .dst_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_READ
                        | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                        | vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                        | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                )];
            Ok(self.ctx.device.create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments[..if filter { 1 } else { 2 }])
                    .subpasses(&subpasses)
                    .dependencies(&dependencies),
                None,
            )?)
        }
    }

    pub(super) fn create_pipeline(&mut self) -> Result<()> {
        if let Some(material) = &self.material {
            if !matches!(
                self.format,
                vk::Format::R8G8B8A8_SRGB | vk::Format::B8G8R8A8_SRGB
            ) {
                return Err("Material template requires an sRGB render target".into());
            }
            (self.pipeline_layout, self.pipeline) = if let Some(lighting) = &material.lighting {
                material_pipeline::create_lambert(
                    &self.ctx,
                    self.render_pass,
                    material.resources[0].layout,
                    lighting.layout,
                )?
            } else {
                material_pipeline::create(
                    &self.ctx,
                    self.render_pass,
                    material.resources[0].layout,
                )?
            };
            return Ok(());
        }
        let key = Program::Scene;
        #[cfg(test)]
        let key = self
            .texture_probe_lod
            .map_or(key, |lod| Program::Probe(lod.to_bits()));
        self.create_scene_pipeline(key, None, false)
    }

    pub(super) fn create_ground_pipeline(&mut self, pass: Option<vk::RenderPass>) -> Result<()> {
        self.create_scene_pipeline(Program::Ground, pass, true)
    }

    pub(super) fn create_scene_pipeline(
        &mut self,
        key: Program,
        mask_pass: Option<vk::RenderPass>,
        instanced: bool,
    ) -> Result<()> {
        let bodies = key == Program::Bodies;
        let outline = mask_pass.is_some();
        let (vertex, fragment) = self.ctx.programs.pair(&self.ctx.device, key)?;
        // SAFETY: cached modules belong to this device. All layouts and
        // borrowed descriptions live through the synchronous pipeline build.
        unsafe {
            let d = &self.ctx.device;
            if !outline && !instanced {
                let ranges = [vk::PushConstantRange {
                    stage_flags: vk::ShaderStageFlags::VERTEX,
                    offset: 0,
                    // Camera matrix and optional world lighting for item instances.
                    size: 80,
                }];
                self.pipeline_layout = d.create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .push_constant_ranges(&ranges)
                        .set_layouts(&[self
                            .textures
                            .as_ref()
                            .ok_or("Missing scene textures")?
                            .layout]),
                    None,
                )?;
            }
            let stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(vertex)
                    .name(if bodies { c"vs_body" } else { c"vs_main" }),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(fragment)
                    .name(c"fs_main"),
            ];
            let bindings = [
                vk::VertexInputBindingDescription {
                    binding: 0,
                    stride: mem::size_of::<Vertex>() as u32,
                    input_rate: vk::VertexInputRate::VERTEX,
                },
                vk::VertexInputBindingDescription {
                    binding: 1,
                    stride: if bodies {
                        mem::size_of::<crate::scene::BodyInstance>()
                    } else {
                        mem::size_of::<ground::Instance>()
                    } as u32,
                    input_rate: vk::VertexInputRate::INSTANCE,
                },
            ];
            let attrs = [
                vk::VertexInputAttributeDescription {
                    location: 0,
                    binding: 0,
                    format: vk::Format::R32G32B32_SFLOAT,
                    offset: 0,
                },
                vk::VertexInputAttributeDescription {
                    location: 1,
                    binding: 0,
                    format: vk::Format::R32G32B32_SFLOAT,
                    offset: 12,
                },
                vk::VertexInputAttributeDescription {
                    location: 2,
                    binding: 0,
                    format: vk::Format::R32G32_SFLOAT,
                    offset: 24,
                },
                vk::VertexInputAttributeDescription {
                    location: 3,
                    binding: 0,
                    format: vk::Format::R32_SFLOAT,
                    offset: 32,
                },
                vk::VertexInputAttributeDescription {
                    location: 4,
                    binding: 1,
                    format: vk::Format::R32G32B32_SFLOAT,
                    offset: 0,
                },
                vk::VertexInputAttributeDescription {
                    location: 5,
                    binding: 1,
                    format: if bodies {
                        vk::Format::R32G32B32_SFLOAT
                    } else {
                        vk::Format::R32G32B32A32_SFLOAT
                    },
                    offset: 12,
                },
            ];
            let (nb, na) = if instanced { (2, 6) } else { (1, 4) };
            let input = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(&bindings[..nb])
                .vertex_attribute_descriptions(&attrs[..na]);
            let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
            let viewport = vk::PipelineViewportStateCreateInfo::default()
                .viewport_count(1)
                .scissor_count(1);
            let raster = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                // All currently imported Standard/Decalable passes use
                // Back culling. Naga flips clip Y; native front winding is CCW.
                .cull_mode(if instanced && !bodies {
                    vk::CullModeFlags::NONE
                } else {
                    vk::CullModeFlags::BACK
                })
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .line_width(1.0);
            let msaa = vk::PipelineMultisampleStateCreateInfo::default()
                .rasterization_samples(vk::SampleCountFlags::TYPE_1);
            let depth = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(!outline)
                .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL);
            let color = [vk::PipelineColorBlendAttachmentState::default()
                .color_write_mask(vk::ColorComponentFlags::RGBA)];
            let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&color);
            let states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&states);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
                .vertex_input_state(&input)
                .input_assembly_state(&assembly)
                .viewport_state(&viewport)
                .rasterization_state(&raster)
                .multisample_state(&msaa)
                .depth_stencil_state(&depth)
                .color_blend_state(&blend)
                .dynamic_state(&dynamic)
                .layout(self.pipeline_layout)
                .render_pass(mask_pass.unwrap_or(self.render_pass))
                .subpass(0);
            match d.create_graphics_pipelines(self.ctx.programs.driver, &[info], None) {
                Ok(p) => {
                    match (instanced, outline) {
                        (true, true) => self.ground_mask = p[0],
                        (true, false) if bodies => self.bodies_pipeline = p[0],
                        (true, false) => self.ground_pipeline = p[0],
                        (false, true) => self.outline = p[0],
                        (false, false) => self.pipeline = p[0],
                    }
                    Ok(())
                }
                Err((pipelines, err)) => {
                    for p in pipelines {
                        d.destroy_pipeline(p, None);
                    }
                    Err(err.into())
                }
            }
        }
    }
}
