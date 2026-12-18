//! One four-vertex strip per item, in painter's order. The atlas stays resident between frames.
use super::overlay_clip::{Batch, Clip, Plan};
use super::{DeviceContext, Result, TextureEncoding, Textures};
use ash::vk;
use native_assets::cache::materials::resources::{Filter, MipFilter, Sampler, Wrap};
use std::io::Cursor;

const PUSH_BYTES: usize = size_of::<[u32; 32]>();

fn stages() -> vk::ShaderStageFlags {
    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT
}

struct Shader<'a> {
    device: &'a ash::Device,
    handle: vk::ShaderModule,
}

impl<'a> Shader<'a> {
    fn new(device: &'a ash::Device, bytes: &[u8]) -> Result<Self> {
        let words = ash::util::read_spv(&mut Cursor::new(bytes))?;
        let info = vk::ShaderModuleCreateInfo::default().code(&words);
        // SAFETY: build.rs validates this shader with Naga. The aligned SPIR-V
        // words remain live through creation on the renderer's device.
        let handle = unsafe { device.create_shader_module(&info, None)? };
        Ok(Self { device, handle })
    }
}

impl Drop for Shader<'_> {
    fn drop(&mut self) {
        // SAFETY: this temporary module is exclusively owned during creation.
        // Vulkan pipelines do not retain references to shader modules.
        unsafe { self.device.destroy_shader_module(self.handle, None) }
    }
}

/// The renderer releases this owner before dropping the device or rebuilding
/// its render pass. Cloning the dispatch table does not keep a VkDevice alive.
pub(super) struct Pipeline {
    device: ash::Device,
    layout: vk::PipelineLayout,
    handle: vk::Pipeline,
    atlas: Textures,
    mesh: vk::Pipeline,
}

impl Pipeline {
    /// One top-down, tightly packed RGBA8 layer. The texture owner checks
    /// dimensions, byte budgets and device limits before submitting the upload.
    pub(super) fn new(
        ctx: &DeviceContext,
        pass: vk::RenderPass,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<Self> {
        let device = &ctx.device;
        let vertex = Shader::new(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/overlay_vs_main.spv")),
        )?;
        let fragment = Shader::new(
            device,
            include_bytes!(concat!(env!("OUT_DIR"), "/overlay_fs_main.spv")),
        )?;
        let shaders = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vertex.handle)
                .name(c"vs_main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(fragment.handle)
                .name(c"fs_main"),
        ];
        let input = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);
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
        let attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
        let ranges = [vk::PushConstantRange {
            stage_flags: stages(),
            offset: 0,
            size: PUSH_BYTES as u32,
        }];
        // Upload once per installation. Only sample level zero so filtered
        // access cannot blend neighbouring sprites through coarser mip levels.
        let atlas = Textures::from_rgba8_sampled(
            ctx,
            width,
            height,
            &[rgba],
            TextureEncoding::SrgbColor,
            &Sampler {
                min: Filter::Linear,
                mag: Filter::Linear,
                mip: MipFilter::None,
                wrap_u: Wrap::ClampToEdge,
                wrap_v: Wrap::ClampToEdge,
                anisotropy: 1,
                mip_bias: 0.,
            },
        )?;
        let layouts = [atlas.layout];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&layouts)
            .push_constant_ranges(&ranges);
        // SAFETY: all inputs including subpass zero and both shader modules
        // belong to this live device. The pipeline borrows descriptions only
        // during creation. Vulkan guarantees at least 128 push-constant bytes.
        unsafe {
            let layout = device.create_pipeline_layout(&layout_info, None)?;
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
                .layout(layout)
                .render_pass(pass)
                .subpass(0);
            let depth_mesh = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(true)
                .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL);
            let portrait = info.depth_stencil_state(&depth_mesh);
            match device.create_graphics_pipelines(
                vk::PipelineCache::null(),
                &[info, portrait],
                None,
            ) {
                Ok(pipelines) => Ok(Self {
                    device: device.clone(),
                    layout,
                    handle: pipelines[0],
                    mesh: pipelines[1],
                    atlas,
                }),
                Err((partial, error)) => {
                    // Partial results may include null handles, valid for destruction.
                    for handle in partial {
                        device.destroy_pipeline(handle, None);
                    }
                    device.destroy_pipeline_layout(layout, None);
                    Err(error.into())
                }
            }
        }
    }

    pub(super) fn live_memory_allocation_count(&self) -> u32 {
        self.atlas.live_memory_allocation_count()
    }

    pub(super) fn record(
        &self,
        command: vk::CommandBuffer,
        items: &[[u32; 32]],
        extent: vk::Extent2D,
        portrait: Option<(usize, &super::particles::Prepared<'_>)>,
        plan: Option<&Plan>,
    ) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        // SAFETY: the renderer calls this last inside its active compatible
        // subpass, with full viewport and scissor set. An initialized array of
        // u32 contains no padding. Vulkan copies the bytes during recording.
        unsafe {
            let bind_ui = || {
                self.device.cmd_bind_pipeline(
                    command,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.handle,
                );
                self.device.cmd_bind_descriptor_sets(
                    command,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.layout,
                    0,
                    &[self.atlas.set],
                    &[],
                );
            };
            let viewport = |[x, y, width, height]: [f32; 4]| {
                self.device.cmd_set_viewport(
                    command,
                    0,
                    &[vk::Viewport {
                        x,
                        y,
                        width,
                        height,
                        min_depth: 0.,
                        max_depth: 1.,
                    }],
                );
            };
            let restore = || {
                viewport([0., 0., extent.width as f32, extent.height as f32]);
                self.device
                    .cmd_set_scissor(command, 0, &[vk::Rect2D::default().extent(extent)]);
                bind_ui();
            };
            bind_ui();
            let mut in_mesh = false;
            let whole = [Batch {
                packets: 0..items.len(),
                clip: Clip::Full,
            }];
            let mut active = Clip::Full;
            for batch in plan.map_or(whole.as_slice(), Plan::batches) {
                if batch.clip == Clip::Skip {
                    continue;
                }
                // A mesh run cannot share a batch with a constrained scissor.
                // Restore the UI before setting a possible following mask.
                if in_mesh {
                    restore();
                    in_mesh = false;
                }
                if active != batch.clip {
                    let scissor = match batch.clip {
                        Clip::Full => vk::Rect2D::default().extent(extent),
                        Clip::Scissor {
                            offset: [x, y],
                            extent: [width, height],
                        } => vk::Rect2D {
                            offset: vk::Offset2D { x, y },
                            extent: vk::Extent2D { width, height },
                        },
                        Clip::Skip => unreachable!(),
                    };
                    self.device.cmd_set_scissor(command, 0, &[scissor]);
                    active = batch.clip;
                }
                for index in batch.packets.clone() {
                    let item = &items[index];
                    let triangle = item[11] == (-3f32).to_bits();
                    debug_assert!(!triangle || active == Clip::Full);
                    if triangle != in_mesh {
                        in_mesh = triangle;
                        if triangle {
                            // Only the foreground preview uses depth in this last pass.
                            // Preserve all previously drawn colour and begin with empty depth.
                            let clear = vk::ClearAttachment::default()
                                .aspect_mask(vk::ImageAspectFlags::DEPTH)
                                .clear_value(vk::ClearValue {
                                    depth_stencil: vk::ClearDepthStencilValue {
                                        depth: 1.,
                                        stencil: 0,
                                    },
                                });
                            let rect = vk::ClearRect::default()
                                .rect(vk::Rect2D::default().extent(extent))
                                .layer_count(1);
                            self.device
                                .cmd_clear_attachments(command, &[clear], &[rect]);
                            // Retain the full square even as the panel slides partly off screen.
                            viewport([item[0], item[1], item[8], item[9]].map(f32::from_bits));
                            self.device.cmd_bind_pipeline(
                                command,
                                vk::PipelineBindPoint::GRAPHICS,
                                self.mesh,
                            );
                        } else {
                            restore();
                        }
                    }
                    let bytes = std::slice::from_raw_parts(item.as_ptr().cast::<u8>(), PUSH_BYTES);
                    self.device
                        .cmd_push_constants(command, self.layout, stages(), 0, bytes);
                    self.device
                        .cmd_draw(command, if triangle { 3 } else { 4 }, 1, 0, 0);
                    if let Some((end, batch)) = portrait
                        && index + 1 == end
                    {
                        debug_assert!(in_mesh);
                        // Preserve the portrait depth, then restore the atlas and full
                        // viewport. UI strips use vertex_index and no vertex bindings.
                        batch.record_portrait(command)?;
                        restore();
                        in_mesh = false;
                    }
                }
            }
            if in_mesh || active != Clip::Full {
                restore();
            }
        }
        Ok(())
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        // SAFETY: the parent waits for completion before releasing these
        // unique handles and keeps the device alive until afterwards.
        unsafe {
            self.device.destroy_pipeline(self.mesh, None);
            self.device.destroy_pipeline(self.handle, None);
            self.device.destroy_pipeline_layout(self.layout, None);
        }
    }
}
