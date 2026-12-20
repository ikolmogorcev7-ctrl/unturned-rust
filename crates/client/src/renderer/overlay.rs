//! Instanced strips and portrait triangles, in painter's order.
#[path = "overlay/batches.rs"]
mod batches;
#[path = "overlay/instances.rs"]
mod instances;
#[cfg(test)]
#[path = "overlay/tests.rs"]
mod tests;

use super::overlay_clip::{Batch, Clip, Plan};
use super::{DeviceContext, Result, TextureEncoding, Textures};
use ash::vk;
use batches::{Command, List};
use instances::{Instances, STRIDE};
use native_assets::cache::materials::resources::{Filter, MipFilter, Sampler, Wrap};
use std::io::Cursor;

type Packet = [u32; 32];

fn attributes() -> [vk::VertexInputAttributeDescription; 8] {
    std::array::from_fn(|i| {
        vk::VertexInputAttributeDescription::default()
            .binding(0)
            .location(i as u32)
            .format(vk::Format::R32G32B32A32_UINT)
            .offset(i as u32 * 16)
    })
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
    instances: Instances,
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
        Self::with_slots(ctx, pass, width, height, rgba, 1)
    }

    pub(super) fn with_slots(
        ctx: &DeviceContext,
        pass: vk::RenderPass,
        width: u32,
        height: u32,
        rgba: &[u8],
        slots: usize,
    ) -> Result<Self> {
        instances::bytes(slots)?;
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
        // Eight uint4 attributes, 128-byte stride and 34 varying components
        // fit the Vulkan 1.0 core limits. Integer paths preserve all 32 words.
        let bindings = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(STRIDE as u32)
            .input_rate(vk::VertexInputRate::INSTANCE)];
        let attributes = attributes();
        let input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&bindings)
            .vertex_attribute_descriptions(&attributes);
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
            stage_flags: vk::ShaderStageFlags::VERTEX,
            offset: 0,
            size: STRIDE as u32,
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
        let instances = Instances::new(ctx, slots)?;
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
                    instances,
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
        self.atlas.live_memory_allocation_count() + 1
    }

    pub(super) fn record(
        &self,
        command: vk::CommandBuffer,
        items: &[[u32; 32]],
        extent: vk::Extent2D,
        portrait: Option<(usize, &super::particles::Prepared<'_>)>,
        plan: Option<&Plan>,
    ) -> Result<()> {
        self.record_slot(0, command, items, extent, portrait, plan)
    }

    /// Wait for this slot's fence before recording. The two existing calls
    /// are an optional inline tint and at most one dashboard list per slot.
    /// This is a frame slot, not a swapchain image index.
    pub(super) fn record_slot(
        &self,
        slot: usize,
        command: vk::CommandBuffer,
        items: &[Packet],
        extent: vk::Extent2D,
        portrait: Option<(usize, &super::particles::Prepared<'_>)>,
        plan: Option<&Plan>,
    ) -> Result<()> {
        let whole = [Batch {
            packets: 0..items.len(),
            clip: Clip::Full,
        }];
        let list = List::new(items, &whole, plan, portrait.map(|(end, _)| end))?;
        let offset = self.instances.stage(slot, &list)?;
        if list.visible == 0 {
            return Ok(());
        }

        // SAFETY: recorded last in a compatible subpass with full viewport
        // and scissor. The completed slot stays bound until submission retires.
        unsafe {
            let bind_ui = || {
                self.device.cmd_bind_vertex_buffers(
                    command,
                    0,
                    &[self.instances.buffer],
                    &[offset],
                );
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
            list.commands(|op| {
                match op {
                    Command::Scissor(clip) => {
                        let scissor = match clip {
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
                    }
                    Command::BeginMesh(square) => {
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
                        viewport(square);
                        self.device.cmd_bind_pipeline(
                            command,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.mesh,
                        );
                    }
                    Command::Push(packet) => {
                        // Contiguous initialized u32 words, copied at record time.
                        let bytes =
                            std::slice::from_raw_parts(packet.as_ptr().cast::<u8>(), STRIDE);
                        self.device.cmd_push_constants(
                            command,
                            self.layout,
                            vk::ShaderStageFlags::VERTEX,
                            0,
                            bytes,
                        );
                    }
                    Command::Draw {
                        vertices,
                        count,
                        first,
                    } => {
                        self.device.cmd_draw(command, vertices, count, 0, first);
                    }
                    Command::Steam => {
                        let (_, batch) = portrait.ok_or("Missing Inspect particles")?;
                        batch.record_portrait(command)?;
                    }
                    // Steam uses a different vertex buffer and pipeline.
                    Command::Restore => restore(),
                }
                Ok(())
            })
        }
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
