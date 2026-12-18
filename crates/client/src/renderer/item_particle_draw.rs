//! Draw an already sorted GPU-063 prefix. All uploads, camera state and
//! synchronization belong to the renderer. No queue calls or implicit clears.
use crate::{
    item_billboards::{INDICES, MAX_QUADS, Quad, Vertex},
    item_emitters::MAX_OUTPUT,
};
use ash::vk;
use std::{ffi::CStr, io::Cursor, mem::offset_of};

#[cfg(test)]
#[path = "item_particle_draw/tests.rs"]
mod tests;

pub const MAX_VERTEX_BYTES: vk::DeviceSize = (MAX_OUTPUT * size_of::<Quad>()) as u64;
pub const INDEX_BYTES: vk::DeviceSize = size_of_val(&INDICES) as u64;
const INDICES_PER_QUAD: usize = INDICES.len() / MAX_QUADS;
const _: () = assert!(INDICES_PER_QUAD == 6 && INDICES.len() <= u32::MAX as usize);

/// A reserved window [offset, offset + bytes) in a buffer of logical size
/// `size`. All three are byte counts. Use the buffer size, not allocation size.
#[derive(Clone, Copy, Debug)]
pub struct BufferRange {
    pub buffer: vk::Buffer,
    pub size: vk::DeviceSize,
    pub offset: vk::DeviceSize,
    pub bytes: vk::DeviceSize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    MissingPass,
    MissingImage,
    MissingCommandBuffer,
    InvalidShader(&'static CStr),
    TooManyQuads,
    VertexRange,
    IndexRange,
    AliasedRanges,
    PipelineResult,
    Vulkan(&'static str, vk::Result),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "particle draw: {self:?}")
    }
}
impl std::error::Error for Error {}

impl BufferRange {
    fn end(self, needed: u64, alignment: u64) -> Option<u64> {
        let end = self.offset.checked_add(self.bytes)?;
        (self.buffer != vk::Buffer::null()
            && self.offset.is_multiple_of(alignment)
            && needed <= self.bytes
            && end <= self.size)
            .then_some(end)
    }
}

/// Optional preflight before filling the camera window. Zero needs no storage.
pub fn validate(vertices: BufferRange, indices: BufferRange, quads: usize) -> Result<(), Error> {
    if quads == 0 {
        return Ok(());
    }
    if quads > MAX_OUTPUT {
        return Err(Error::TooManyQuads);
    }
    // Both products are bounded by the two compile-time byte budgets.
    let vertex_end = vertices
        .end((quads * size_of::<Quad>()) as u64, 4)
        .ok_or(Error::VertexRange)?;
    let index_end = indices
        .end(
            (quads.min(MAX_QUADS) * INDICES_PER_QUAD * size_of::<u16>()) as u64,
            2,
        )
        .ok_or(Error::IndexRange)?;
    if vertices.buffer == indices.buffer
        && (vertices.size != indices.size
            || (vertices.offset < index_end && indices.offset < vertex_end))
    {
        return Err(Error::AliasedRanges);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Command {
    Bind {
        buffer: vk::Buffer,
        offset: u64,
    },
    Draw {
        buffer: vk::Buffer,
        offset: u64,
        index_count: u32,
    },
}

fn commands(
    cmd: vk::CommandBuffer,
    vertices: BufferRange,
    indices: BufferRange,
    quads: usize,
    mut emit: impl FnMut(Command),
) -> Result<(), Error> {
    if quads == 0 {
        return Ok(());
    }
    if cmd == vk::CommandBuffer::null() {
        return Err(Error::MissingCommandBuffer);
    }
    validate(vertices, indices, quads)?;
    emit(Command::Bind {
        buffer: indices.buffer,
        offset: indices.offset,
    });
    // The full prefix fits. Every offset is strictly below its checked end.
    for start in (0..quads).step_by(MAX_QUADS) {
        let n = (quads - start).min(MAX_QUADS);
        emit(Command::Draw {
            buffer: vertices.buffer,
            offset: vertices.offset + (start * size_of::<Quad>()) as u64,
            index_count: (n * INDICES_PER_QUAD) as u32,
        });
    }
    Ok(())
}

fn binding() -> vk::DescriptorSetLayoutBinding<'static> {
    vk::DescriptorSetLayoutBinding::default()
        .binding(0)
        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
        .descriptor_count(1)
        .stage_flags(vk::ShaderStageFlags::FRAGMENT)
}

fn sampled_image(view: vk::ImageView) -> vk::DescriptorImageInfo {
    vk::DescriptorImageInfo::default()
        .image_view(view)
        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
}

// Own the values used by the create infos. No borrowed pointers escape setup.
struct State {
    stream: vk::VertexInputBindingDescription,
    attributes: [vk::VertexInputAttributeDescription; 3],
    assembly: vk::PipelineInputAssemblyStateCreateInfo<'static>,
    viewport: vk::PipelineViewportStateCreateInfo<'static>,
    dynamic: [vk::DynamicState; 2],
    raster: vk::PipelineRasterizationStateCreateInfo<'static>,
    samples: vk::PipelineMultisampleStateCreateInfo<'static>,
    depth: vk::PipelineDepthStencilStateCreateInfo<'static>,
    blend: vk::PipelineColorBlendAttachmentState,
}

fn state() -> State {
    let attribute = |location, format, offset| {
        vk::VertexInputAttributeDescription::default()
            .location(location)
            .binding(0)
            .format(format)
            .offset(offset as u32)
    };
    State {
        stream: vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(size_of::<Vertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX),
        attributes: [
            attribute(0, vk::Format::R32G32B32A32_SFLOAT, offset_of!(Vertex, clip)),
            attribute(1, vk::Format::R32G32_SFLOAT, offset_of!(Vertex, uv)),
            attribute(
                2,
                vk::Format::R32G32B32A32_SFLOAT,
                offset_of!(Vertex, color),
            ),
        ],
        assembly: vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST),
        viewport: vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1),
        dynamic: [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR],
        raster: vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .cull_mode(vk::CullModeFlags::BACK),
        samples: vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1),
        depth: vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(false)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL),
        // The source material applies the same straight-alpha factors to A.
        blend: vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA),
    }
}

const VS: &CStr = c"vs_main";
const FS: &CStr = c"fs_main";

// Catch truncated or exchanged build outputs before acquiring any handles.
// Semantic validity and the shader ABI still require the trusted Naga build.
fn words(bytes: &[u8], name: &'static CStr, model: u32) -> Result<Vec<u32>, Error> {
    let bad = Error::InvalidShader(name);
    let code = ash::util::read_spv(&mut Cursor::new(bytes)).map_err(|_| bad)?;
    if code.len() < 5 || code[1] != 0x0001_0000 || code[3] == 0 || code[4] != 0 {
        return Err(bad);
    }
    let mut tail = &code[5..];
    let mut found = false;
    while let Some(&head) = tail.first() {
        let count = (head >> 16) as usize;
        if count == 0 || count > tail.len() {
            return Err(bad);
        }
        // OpEntryPoint, execution model, function id, nul-terminated name.
        if head & 0xffff == 15 && count >= 5 && tail[1] == model {
            let bytes = tail[3..5].iter().flat_map(|w| w.to_le_bytes());
            found |= bytes.eq(name.to_bytes_with_nul().iter().copied());
        }
        tail = &tail[count..];
    }
    if found { Ok(code) } else { Err(bad) }
}

fn prepare(
    pass: vk::RenderPass,
    view: vk::ImageView,
    vs: &[u8],
    fs: &[u8],
) -> Result<[Vec<u32>; 2], Error> {
    if pass == vk::RenderPass::null() {
        return Err(Error::MissingPass);
    }
    if view == vk::ImageView::null() {
        return Err(Error::MissingImage);
    }
    Ok([words(vs, VS, 0)?, words(fs, FS, 4)?])
}

#[derive(Default)]
struct Handles {
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    layout: vk::PipelineLayout,
    shaders: [vk::ShaderModule; 2],
    pipeline: vk::Pipeline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Child {
    Pipeline(vk::Pipeline),
    Shader(vk::ShaderModule),
    Layout(vk::PipelineLayout),
    Pool(vk::DescriptorPool),
    SetLayout(vk::DescriptorSetLayout),
}

impl Handles {
    fn release_shaders(&mut self, mut free: impl FnMut(Child)) {
        for module in std::mem::take(&mut self.shaders).into_iter().rev() {
            if module != vk::ShaderModule::null() {
                free(Child::Shader(module));
            }
        }
    }

    fn release(&mut self, mut free: impl FnMut(Child)) {
        let mut h = std::mem::take(self);
        if h.pipeline != vk::Pipeline::null() {
            free(Child::Pipeline(h.pipeline));
        }
        h.release_shaders(&mut free);
        if h.layout != vk::PipelineLayout::null() {
            free(Child::Layout(h.layout));
        }
        if h.pool != vk::DescriptorPool::null() {
            free(Child::Pool(h.pool)); // also frees the set
        }
        if h.set_layout != vk::DescriptorSetLayout::null() {
            free(Child::SetLayout(h.set_layout));
        }
    }
}

unsafe fn destroy(device: &ash::Device, child: Child) {
    // SAFETY: the owner passes each live, non-pending child exactly once.
    unsafe {
        match child {
            Child::Pipeline(p) => device.destroy_pipeline(p, None),
            Child::Shader(s) => device.destroy_shader_module(s, None),
            Child::Layout(l) => device.destroy_pipeline_layout(l, None),
            Child::Pool(p) => device.destroy_descriptor_pool(p, None),
            Child::SetLayout(l) => device.destroy_descriptor_set_layout(l, None),
        }
    }
}

fn one_pipeline(
    result: Result<Vec<vk::Pipeline>, (Vec<vk::Pipeline>, vk::Result)>,
    mut free: impl FnMut(Child),
) -> Result<vk::Pipeline, Error> {
    let (partial, error) = match result {
        Ok(v) if v.len() == 1 && v[0] != vk::Pipeline::null() => return Ok(v[0]),
        Ok(v) => (v, Error::PipelineResult),
        Err((v, code)) => (v, Error::Vulkan("create_graphics_pipelines", code)),
    };
    for p in partial {
        if p != vk::Pipeline::null() {
            free(Child::Pipeline(p));
        }
    }
    Err(error)
}

/// One pipeline and immutable image binding shared by compatible passes.
/// Cloning the dispatch table does not retain the underlying Vulkan device.
pub struct ParticleDraw {
    device: ash::Device,
    handles: Handles,
}

impl ParticleDraw {
    /// Build a complete replacement before retiring the previous owner.
    ///
    /// # Safety
    /// All handles must be live on the same device. Subpass 0 needs one
    /// blendable color attachment and depth, both single-sampled. Supply the
    /// trusted GPU-062 Naga SPIR-V with its single Y adjustment, and a sampled
    /// 2D RGBA8_SRGB view. Keep the device, dispatch and image resources alive
    /// through drop. Retire all uses before drop and never resubmit stale
    /// recordings. This owner does not wait or synchronize external access.
    pub unsafe fn new(
        device: &ash::Device,
        pass: vk::RenderPass,
        image_view: vk::ImageView,
        vs_spv: &[u8],
        fs_spv: &[u8],
    ) -> Result<Self, Error> {
        let codes = prepare(pass, image_view, vs_spv, fs_spv)?;
        let mut owner = Self {
            device: device.clone(),
            handles: Handles::default(),
        };
        let h = &mut owner.handles;
        let bindings = [binding()];
        let set_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        let pools = [vk::DescriptorPoolSize::default()
            .ty(bindings[0].descriptor_type)
            .descriptor_count(1)];
        let pool_info = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(&pools);

        // SAFETY: all create-info slices outlive their calls. Store each
        // successful child immediately so every subsequent error drops it.
        unsafe {
            h.set_layout = device
                .create_descriptor_set_layout(&set_info, None)
                .map_err(|e| Error::Vulkan("create_descriptor_set_layout", e))?;
            h.pool = device
                .create_descriptor_pool(&pool_info, None)
                .map_err(|e| Error::Vulkan("create_descriptor_pool", e))?;
            let layouts = [h.set_layout];
            let allocation = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(h.pool)
                .set_layouts(&layouts);
            h.set = device
                .allocate_descriptor_sets(&allocation)
                .map_err(|e| Error::Vulkan("allocate_descriptor_sets", e))?[0];
            let images = [sampled_image(image_view)];
            let write = vk::WriteDescriptorSet::default()
                .dst_set(h.set)
                .dst_binding(0)
                .descriptor_type(bindings[0].descriptor_type)
                .image_info(&images);
            device.update_descriptor_sets(&[write], &[]);
            let layout = vk::PipelineLayoutCreateInfo::default().set_layouts(&layouts);
            h.layout = device
                .create_pipeline_layout(&layout, None)
                .map_err(|e| Error::Vulkan("create_pipeline_layout", e))?;
            for (slot, code) in h.shaders.iter_mut().zip(&codes) {
                let info = vk::ShaderModuleCreateInfo::default().code(code);
                *slot = device
                    .create_shader_module(&info, None)
                    .map_err(|e| Error::Vulkan("create_shader_module", e))?;
            }

            let stage = |flags, module, name| {
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(flags)
                    .module(module)
                    .name(name)
            };
            let stages = [
                stage(vk::ShaderStageFlags::VERTEX, h.shaders[0], VS),
                stage(vk::ShaderStageFlags::FRAGMENT, h.shaders[1], FS),
            ];
            let s = state();
            let streams = [s.stream];
            let input = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(&streams)
                .vertex_attribute_descriptions(&s.attributes);
            let attachments = [s.blend];
            let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
            let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&s.dynamic);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
                .vertex_input_state(&input)
                .input_assembly_state(&s.assembly)
                .viewport_state(&s.viewport)
                .rasterization_state(&s.raster)
                .multisample_state(&s.samples)
                .depth_stencil_state(&s.depth)
                .color_blend_state(&blend)
                .dynamic_state(&dynamic)
                .layout(h.layout)
                .render_pass(pass)
                .subpass(0);
            let result = device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None);
            h.pipeline = one_pipeline(result, |p| destroy(device, p))?;
            h.release_shaders(|s| destroy(device, s));
        }
        Ok(owner)
    }

    /// Draw the prefix in GPU-063 order after opaque geometry of this camera.
    /// No commands on error or zero. Rebind the next pipeline, descriptors
    /// (including the UI atlas), vertex binding 0 and index buffer afterwards.
    ///
    /// # Safety
    /// For nonzero counts, record in a compatible subpass 0 on this device,
    /// with dynamic positive-height viewport and scissor already set. Keep
    /// depth from this camera. The image must be shader-readable in
    /// SHADER_READ_ONLY_OPTIMAL. Supply truthful buffer sizes, usage flags,
    /// aligned memory bindings, GPU-062 Quad data and the INDICES prefix.
    /// Make writes visible, avoid memory aliasing across buffers and keep
    /// separate camera/frame windows alive and unchanged through completion.
    pub unsafe fn record(
        &self,
        cmd: vk::CommandBuffer,
        vertices: BufferRange,
        indices: BufferRange,
        quads: usize,
    ) -> Result<(), Error> {
        let device = &self.device;
        let h = &self.handles;
        let graphics = vk::PipelineBindPoint::GRAPHICS;
        // SAFETY: commands checks the full prefix before invoking this closure.
        // Recording state and external storage are guaranteed by the caller.
        commands(cmd, vertices, indices, quads, |op| unsafe {
            match op {
                Command::Bind { buffer, offset } => {
                    device.cmd_bind_pipeline(cmd, graphics, h.pipeline);
                    device.cmd_bind_descriptor_sets(cmd, graphics, h.layout, 0, &[h.set], &[]);
                    device.cmd_bind_index_buffer(cmd, buffer, offset, vk::IndexType::UINT16);
                }
                Command::Draw {
                    buffer,
                    offset,
                    index_count,
                } => {
                    device.cmd_bind_vertex_buffers(cmd, 0, &[buffer], &[offset]);
                    device.cmd_draw_indexed(cmd, index_count, 1, 0, 0, 0);
                }
            }
        })
    }
}

impl Drop for ParticleDraw {
    fn drop(&mut self) {
        // SAFETY: creation rollback has no submitted work. Otherwise new's
        // caller must have retired all uses and kept the device alive.
        self.handles
            .release(|child| unsafe { destroy(&self.device, child) });
    }
}
