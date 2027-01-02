//! Standalone, test-only offscreen graphics device. No window, swapchain, game
//! or scene resources are created. Host accesses follow explicit barriers and
//! fence completion. Logical/allocation/descriptor budgets precede use.

use ash::{Entry, vk};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    error::Error,
    ffi::{CStr, c_void},
    io::Write,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const GUARD_BYTES: usize = 64;
const SENTINEL: u8 = 0xa5;
const MAX_BUFFER_BYTES: u64 = 4 * 1024 * 1024 + 512;
const MAX_ALLOCATION_BYTES: u64 = 16 * 1024 * 1024;
const FENCE_TIMEOUT_NS: u64 = 60_000_000_000;
const VALIDATION_LAYER: &CStr = c"VK_LAYER_KHRONOS_validation";

#[derive(Default)]
struct ValidationState {
    errors: AtomicUsize,
    warnings: AtomicUsize,
    messages: Mutex<Vec<String>>,
}

unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _kind: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    user: *mut c_void,
) -> vk::Bool32 {
    if user.is_null() {
        return vk::FALSE;
    }
    // SAFETY: InstanceOwner keeps this Box stable until instance destruction,
    // including the creation/destruction callbacks registered in pNext.
    let state = unsafe { &*user.cast::<ValidationState>() };
    if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        state.errors.fetch_add(1, Ordering::SeqCst);
    } else if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::WARNING) {
        state.warnings.fetch_add(1, Ordering::SeqCst);
    }
    if !data.is_null() {
        // SAFETY: Vulkan supplies valid callback data and a nullable C string for
        // the duration of this call. No pointer is retained.
        let message = unsafe { (*data).p_message };
        if !message.is_null() {
            // SAFETY: The checked non-null message is NUL-terminated by Vulkan and borrowed only
            // during this callback.
            let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
            use std::io::Write as _;
            let _ = writeln!(std::io::stderr(), "GPU011 Vulkan {severity:?}: {message}");
            if let Ok(mut messages) = state.messages.lock()
                && messages.len() < 32
            {
                messages.push(message.chars().take(2048).collect());
            }
        }
    }
    vk::FALSE
}

struct InstanceOwner {
    _entry: Entry,
    instance: ash::Instance,
    debug_api: ash::ext::debug_utils::Instance,
    debug: vk::DebugUtilsMessengerEXT,
    validation: Box<ValidationState>,
    alive: bool,
}

impl InstanceOwner {
    fn new() -> Result<Self> {
        // SAFETY: the dynamically loaded Entry is retained for all Vulkan use.
        let entry = unsafe { Entry::load()? };
        let loader_version =
            // SAFETY: The Entry retains the loaded Vulkan library throughout loader version
            // discovery.
            unsafe { entry.try_enumerate_instance_version()? }.unwrap_or(vk::API_VERSION_1_0);
        if loader_version < vk::API_VERSION_1_1 {
            return Err("GPU011 capability failure: Vulkan 1.1 loader required".into());
        }
        // SAFETY: The Entry owns the loader. Enumeration uses ash-owned output storage.
        let layers = unsafe { entry.enumerate_instance_layer_properties()? };
        let has_layer = layers.iter().any(|layer| {
            // SAFETY: Vulkan layer_name is a fixed, null-terminated array.
            unsafe { CStr::from_ptr(layer.layer_name.as_ptr()) == VALIDATION_LAYER }
        });
        if !has_layer {
            return Err(
                "GPU011 validation unavailable: VK_LAYER_KHRONOS_validation required".into(),
            );
        }
        // SAFETY: The loader is live. A null layer selects global extensions.
        let mut available = unsafe { entry.enumerate_instance_extension_properties(None)? };
        // SAFETY: The loader and the static NUL-terminated layer name outlive enumeration.
        available.extend(unsafe {
            entry.enumerate_instance_extension_properties(Some(VALIDATION_LAYER))?
        });
        let extensions = [
            ash::ext::debug_utils::NAME,
            ash::ext::validation_features::NAME,
        ];
        for required in extensions {
            if !available.iter().any(|extension| {
                // SAFETY: Vulkan extension_name is a null-terminated fixed array.
                unsafe { CStr::from_ptr(extension.extension_name.as_ptr()) == required }
            }) {
                return Err(
                    format!("GPU011 validation extension unavailable: {required:?}").into(),
                );
            }
        }
        let mut validation = Box::<ValidationState>::default();
        let mut debug_info = vk::DebugUtilsMessengerCreateInfoEXT::default()
            .message_severity(
                vk::DebugUtilsMessageSeverityFlagsEXT::ERROR
                    | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING,
            )
            .message_type(
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                    | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                    | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
            )
            .pfn_user_callback(Some(debug_callback))
            .user_data((&mut *validation as *mut ValidationState).cast());
        let enabled_validation = [vk::ValidationFeatureEnableEXT::SYNCHRONIZATION_VALIDATION];
        let mut validation_features =
            vk::ValidationFeaturesEXT::default().enabled_validation_features(&enabled_validation);
        let extension_names = extensions.map(CStr::as_ptr);
        let layer_names = [VALIDATION_LAYER.as_ptr()];
        let app = vk::ApplicationInfo::default()
            .application_name(c"GPU011 BRDF numeric probe")
            .api_version(vk::API_VERSION_1_1);
        let create = vk::InstanceCreateInfo::default()
            .application_info(&app)
            .enabled_extension_names(&extension_names)
            .enabled_layer_names(&layer_names)
            .push_next(&mut validation_features)
            .push_next(&mut debug_info);
        // SAFETY: all borrowed arrays/pNext nodes and callback state remain live
        // through creation; callback state is retained by the resulting owner.
        let instance = unsafe { entry.create_instance(&create, None)? };
        // push_next linked the instance-only ValidationFeatures node here. A
        // standalone messenger create must not reuse that instance pNext chain.
        debug_info.p_next = std::ptr::null();
        let debug_api = ash::ext::debug_utils::Instance::new(&entry, &instance);
        let mut owner = Self {
            _entry: entry,
            instance,
            debug_api,
            debug: vk::DebugUtilsMessengerEXT::null(),
            validation,
            alive: true,
        };
        // SAFETY: The extension was enabled. The owner retains the instance and the callback data
        // until messenger destruction.
        owner.debug = unsafe {
            owner
                .debug_api
                .create_debug_utils_messenger(&debug_info, None)?
        };
        Ok(owner)
    }

    fn destroy(&mut self) {
        if self.alive {
            // SAFETY: DeviceOwner has destroyed every device first. The callback
            // Box and Entry remain alive until both destruction calls complete.
            unsafe {
                if self.debug != vk::DebugUtilsMessengerEXT::null() {
                    self.debug_api
                        .destroy_debug_utils_messenger(self.debug, None);
                }
                self.instance.destroy_instance(None);
            }
            self.alive = false;
        }
    }
}
impl Drop for InstanceOwner {
    fn drop(&mut self) {
        self.destroy();
    }
}

struct DeviceOwner {
    device: ash::Device,
    instance: InstanceOwner,
    alive: bool,
    lost_during_cleanup: Cell<bool>,
}
impl DeviceOwner {
    fn destroy(&mut self) {
        if self.alive {
            // SAFETY: RasterProbe destroys child handles after waiting idle.
            // A lost-device result still permits destruction of its resources.
            unsafe {
                cleanup_idle_or_abort(
                    self.device.device_wait_idle(),
                    "device_wait_idle before device destruction",
                    &self.lost_during_cleanup,
                );
                self.device.destroy_device(None);
            }
            self.alive = false;
        }
    }
}
impl Drop for DeviceOwner {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Private upload for this calibration only; not a runtime scene/cache DTO.
pub(super) struct RasterUpload {
    pub width: u32,
    pub height: u32,
    pub vertices: Vec<u8>,
    pub indices: Vec<u32>,
    pub uniform: [u8; 160],
    pub clear: [f32; 4],
}

pub(super) struct Frame {
    pub passes: [Vec<u8>; 4],
    pub guards_ok: bool,
    pub input_unchanged: bool,
    pub budgets: Value,
}

/// A separate graphics test context, deliberately unavailable in normal play.
/// Cell fields make queue/pool/descriptor access !Sync. Calls are serial.
pub(super) struct RasterProbe {
    owner: DeviceOwner,
    properties: vk::PhysicalDeviceProperties,
    memory: vk::PhysicalDeviceMemoryProperties,
    max_allocation: u64,
    queue_family: u32,
    queue_flags: vk::QueueFlags,
    queue: vk::Queue,
    descriptor_layout: vk::DescriptorSetLayout,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    render_pass: vk::RenderPass,
    descriptor_pool: vk::DescriptorPool,
    descriptor_set: vk::DescriptorSet,
    command_pool: vk::CommandPool,
    command: vk::CommandBuffer,
    fence: vk::Fence,
    renders: Cell<usize>,
    noncoherent_executed: Cell<bool>,
    input_coherent: Cell<Option<bool>>,
    output_coherent: Cell<Option<bool>>,
    aggregate_readback: Cell<usize>,
}

const FORMAT: vk::Format = vk::Format::R32G32B32A32_SFLOAT;
const RAW_READBACK_LIMIT: usize = 4 * 1024 * 1024;

fn validate_limits(limits: &vk::PhysicalDeviceLimits) -> bool {
    limits.sub_pixel_precision_bits >= 8
        && limits.max_image_dimension2_d >= 256
        && limits.max_framebuffer_width >= 256
        && limits.max_framebuffer_height >= 256
        && limits.max_color_attachments >= 1
        && limits.max_fragment_output_attachments >= 1
        && limits.max_fragment_input_components >= 6
        && limits.max_vertex_output_components >= 10
        && limits.max_vertex_input_attributes >= 2
        && limits.max_vertex_input_bindings >= 1
        && limits.max_vertex_input_binding_stride >= 24
        && limits.max_vertex_input_attribute_offset >= 12
        && limits.max_uniform_buffer_range >= 160
        && limits.max_push_constants_size >= 16
        && limits.max_bound_descriptor_sets >= 1
        && limits.max_per_stage_descriptor_uniform_buffers >= 1
        && limits.max_descriptor_set_uniform_buffers >= 1
        && limits.max_per_stage_resources >= 1
        && limits.max_memory_allocation_count >= 5
        && limits.max_viewports >= 1
        && limits.max_viewport_dimensions[0] >= 256
        && limits.max_viewport_dimensions[1] >= 256
        && limits
            .framebuffer_color_sample_counts
            .contains(vk::SampleCountFlags::TYPE_1)
        && limits.min_uniform_buffer_offset_alignment.is_power_of_two()
        && limits.min_uniform_buffer_offset_alignment <= 65536
}

impl RasterProbe {
    pub(super) fn new() -> Result<Self> {
        let instance = InstanceOwner::new()?;
        // SAFETY: The probe holds the live instance owning every returned physical device.
        let physical_devices = unsafe { instance.instance.enumerate_physical_devices()? };
        let mut candidates = Vec::new();
        for physical in physical_devices {
            // SAFETY: This physical handle was just enumerated on the same live instance.
            let properties = unsafe { instance.instance.get_physical_device_properties(physical) };
            if properties.api_version < vk::API_VERSION_1_1 || !validate_limits(&properties.limits)
            {
                continue;
            }
            // SAFETY: The instance owns this physical device and the requested format is a
            // defined Vulkan format.
            let format = unsafe {
                instance
                    .instance
                    .get_physical_device_format_properties(physical, FORMAT)
            };
            if !format.optimal_tiling_features.contains(
                vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::TRANSFER_SRC,
            ) {
                continue;
            }
            // SAFETY: The instance owns this physical device and the requested format is a
            // defined Vulkan format.
            let vertex_format = unsafe {
                instance
                    .instance
                    .get_physical_device_format_properties(physical, vk::Format::R32G32B32_SFLOAT)
            };
            if !vertex_format
                .buffer_features
                .contains(vk::FormatFeatureFlags::VERTEX_BUFFER)
            {
                continue;
            }
            // SAFETY: The enumerated device belongs to this instance. This query checks support
            // before image creation.
            let Ok(image) = (unsafe {
                instance
                    .instance
                    .get_physical_device_image_format_properties(
                        physical,
                        FORMAT,
                        vk::ImageType::TYPE_2D,
                        vk::ImageTiling::OPTIMAL,
                        vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                        vk::ImageCreateFlags::empty(),
                    )
            }) else {
                continue;
            };
            if image.max_extent.width < 256
                || image.max_extent.height < 256
                || image.max_extent.depth < 1
                || image.max_mip_levels < 1
                || image.max_array_layers < 1
                || image.max_resource_size < 256 * 256 * 16
                || !image.sample_counts.contains(vk::SampleCountFlags::TYPE_1)
            {
                continue;
            }
            // SAFETY: The physical handle is from this instance. The returned heap table is a
            // value copy.
            let memory = unsafe {
                instance
                    .instance
                    .get_physical_device_memory_properties(physical)
            };
            if !memory.memory_types[..memory.memory_type_count as usize]
                .iter()
                .any(|ty| {
                    ty.property_flags
                        .contains(vk::MemoryPropertyFlags::HOST_VISIBLE)
                })
            {
                continue;
            }
            // SAFETY: The enumerating instance remains live and ash supplies the family array.
            let families = unsafe {
                instance
                    .instance
                    .get_physical_device_queue_family_properties(physical)
            };
            let Some((family, queue_properties)) =
                families.iter().enumerate().find(|(_, family)| {
                    family.queue_count > 0 && family.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                })
            else {
                continue;
            };
            let mut maintenance = vk::PhysicalDeviceMaintenance3Properties::default();
            let mut extended = vk::PhysicalDeviceProperties2::default().push_next(&mut maintenance);
            // SAFETY: The device supports 1.1 and the local maintenance structure remains linked
            // and writable throughout the query.
            unsafe {
                instance
                    .instance
                    .get_physical_device_properties2(physical, &mut extended)
            };
            if maintenance.max_memory_allocation_size == 0
                || maintenance.max_per_set_descriptors < 1
            {
                continue;
            }
            let rank = match properties.device_type {
                vk::PhysicalDeviceType::DISCRETE_GPU => 4,
                vk::PhysicalDeviceType::INTEGRATED_GPU => 3,
                vk::PhysicalDeviceType::VIRTUAL_GPU => 2,
                vk::PhysicalDeviceType::CPU => 1,
                _ => 0,
            };
            candidates.push((
                rank,
                physical,
                properties,
                memory,
                family as u32,
                queue_properties.queue_flags,
                maintenance.max_memory_allocation_size,
            ));
        }
        candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.0));
        let Some((_, physical, properties, memory, family, queue_flags, max_allocation)) =
            candidates.into_iter().next()
        else {
            return Err("GPU011 capability failure: no Vulkan1.1 graphics device with required RGBA32F attachment/transfer/limits/host-visible memory".into());
        };
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&priorities)];
        // Core f32 only: no optional features or device extensions are enabled.
        let create = vk::DeviceCreateInfo::default().queue_create_infos(&queues);
        // SAFETY: The selected family belongs to this device. The queue descriptions and
        // priorities live through creation.
        let device = unsafe { instance.instance.create_device(physical, &create, None)? };
        // SAFETY: Index zero was requested at creation for this family of the new device.
        let queue = unsafe { device.get_device_queue(family, 0) };
        let mut probe = Self {
            owner: DeviceOwner {
                device,
                instance,
                alive: true,
                lost_during_cleanup: Cell::new(false),
            },
            properties,
            memory,
            max_allocation,
            queue_family: family,
            queue_flags,
            queue,
            descriptor_layout: vk::DescriptorSetLayout::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            render_pass: vk::RenderPass::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            descriptor_set: vk::DescriptorSet::null(),
            command_pool: vk::CommandPool::null(),
            command: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            renders: Cell::new(0),
            noncoherent_executed: Cell::new(false),
            input_coherent: Cell::new(None),
            output_coherent: Cell::new(None),
            aggregate_readback: Cell::new(0),
        };
        probe.initialize()?;
        probe.check_validation()?;
        Ok(probe)
    }

    fn initialize(&mut self) -> Result<()> {
        let device = &self.owner.device;
        let bindings = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)];
        // All child handles are recorded immediately, so partial initialization
        // is cleaned by Drop without leaking descriptors, pipelines or modules.
        // SAFETY: All bindings and layout slices live through the calls. The probe owns the
        // created handles and no descriptor sets are in flight.
        unsafe {
            self.descriptor_layout = device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let sets = [self.descriptor_layout];
            let push = [vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
                .offset(0)
                .size(16)];
            self.pipeline_layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&sets)
                    .push_constant_ranges(&push),
                None,
            )?;
            let attachments = [vk::AttachmentDescription::default()
                .format(FORMAT)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
            let references = [vk::AttachmentReference::default()
                .attachment(0)
                .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
            let subpasses = [vk::SubpassDescription::default()
                .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                .color_attachments(&references)];
            self.render_pass = device.create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(&subpasses),
                None,
            )?;
        }
        // SAFETY: The pool covers the requested layouts. Descriptor writes refer to live, bound
        // and range-checked buffers before submission.
        unsafe {
            let sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)];
            self.descriptor_pool = device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )?;
            let sets = [self.descriptor_layout];
            self.descriptor_set = device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(self.descriptor_pool)
                    .set_layouts(&sets),
            )?[0];
            self.command_pool = device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(self.queue_family)
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )?;
            self.command = device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(self.command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            self.fence = device.create_fence(&vk::FenceCreateInfo::default(), None)?;
        }
        self.initialize_pipeline()?;
        Ok(())
    }

    fn initialize_pipeline(&mut self) -> Result<()> {
        let device = &self.owner.device;
        let code = [
            include_bytes!(concat!(env!("OUT_DIR"), "/brdf_raster_vs_main.spv")).as_slice(),
            include_bytes!(concat!(env!("OUT_DIR"), "/brdf_raster_fs_main.spv")).as_slice(),
        ];
        let mut modules = ShaderModules {
            device,
            handles: Vec::new(),
        };
        for bytes in code {
            let words = ash::util::read_spv(&mut std::io::Cursor::new(bytes))?;
            // SAFETY: The aligned words come from the compiled probe shader and live through
            // module creation on this device.
            modules.handles.push(unsafe {
                device.create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&words),
                    None,
                )?
            });
        }
        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(modules.handles[0])
                .name(c"vs_main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(modules.handles[1])
                .name(c"fs_main"),
        ];
        let bindings = [vk::VertexInputBindingDescription {
            binding: 0,
            stride: 24,
            input_rate: vk::VertexInputRate::VERTEX,
        }];
        let attributes = [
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
        ];
        let vertex = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&bindings)
            .vertex_attribute_descriptions(&attributes);
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0)
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .depth_bias_enable(false);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1)
            .sample_shading_enable(false)
            .alpha_to_coverage_enable(false)
            .alpha_to_one_enable(false);
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(false)
            .depth_write_enable(false)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);
        let blend_attachment = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&blend_attachment);
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let creates = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&multisample)
            .depth_stencil_state(&depth)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(self.pipeline_layout)
            .render_pass(self.render_pass)
            .subpass(0)];
        // SAFETY: The shader modules, render pass and layout belong to this device. All
        // referenced pipeline state remains live until creation returns.
        match unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &creates, None) }
        {
            Ok(pipelines) => self.pipeline = pipelines[0],
            Err((partial, error)) => {
                for pipeline in partial {
                    if pipeline != vk::Pipeline::null() {
                        // SAFETY: Only non-null partial results of this failed creation are
                        // released. None were submitted or transferred to the owner.
                        unsafe { device.destroy_pipeline(pipeline, None) }
                    }
                }
                return Err(error.into());
            }
        }
        Ok(())
    }
    pub(super) fn render(&self, upload: &RasterUpload) -> Result<Frame> {
        // The parent validates geometric/math invariants before constructing the
        // Vulkan instance. Independently validate wire and allocation bounds here.
        let frame_bytes = upload_bytes(upload)?;
        let raw_bytes = frame_bytes
            .checked_mul(4)
            .ok_or("GPU011 readback overflow")?;
        let aggregate = self
            .aggregate_readback
            .get()
            .checked_add(raw_bytes)
            .ok_or("GPU011 aggregate overflow")?;
        if aggregate > RAW_READBACK_LIMIT {
            return Err("GPU011 aggregate four-pass readback exceeds4MiB".into());
        }
        let alignment = self.properties.limits.min_uniform_buffer_offset_alignment as usize;
        let uniform_prefix = GUARD_BYTES.div_ceil(alignment) * alignment;
        let index_bytes: Vec<u8> = upload
            .indices
            .iter()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        let vertex_size = upload.vertices.len() + 2 * GUARD_BYTES;
        let index_size = index_bytes.len() + 2 * GUARD_BYTES;
        let uniform_size = uniform_prefix + upload.uniform.len() + GUARD_BYTES;
        let pass_stride = frame_bytes + 2 * GUARD_BYTES;
        let staging_size = pass_stride
            .checked_mul(4)
            .ok_or("GPU011 staging overflow")?;
        for bytes in [vertex_size, index_size, uniform_size, staging_size] {
            if bytes as u64 > MAX_BUFFER_BYTES {
                return Err("GPU011 logical buffer budget exceeded before allocation".into());
            }
        }
        self.check_validation()?;
        let vertex_buffer = Buffer::new(
            self,
            vertex_size as u64,
            vk::BufferUsageFlags::VERTEX_BUFFER,
        )?;
        let index_buffer =
            Buffer::new(self, index_size as u64, vk::BufferUsageFlags::INDEX_BUFFER)?;
        let uniform_buffer = Buffer::new(
            self,
            uniform_size as u64,
            vk::BufferUsageFlags::UNIFORM_BUFFER,
        )?;
        let output = Buffer::new(
            self,
            staging_size as u64,
            vk::BufferUsageFlags::TRANSFER_DST,
        )?;
        let image = FrameImage::new(self, upload.width, upload.height)?;
        let coherent = vertex_buffer.coherent && index_buffer.coherent && uniform_buffer.coherent;
        self.input_coherent
            .set(Some(self.input_coherent.get().unwrap_or(true) && coherent));
        self.output_coherent.set(Some(
            self.output_coherent.get().unwrap_or(true) && output.coherent,
        ));
        if !coherent || !output.coherent {
            self.noncoherent_executed.set(true);
        }
        let guarded = |bytes: &[u8], prefix: usize| {
            let mut out = vec![SENTINEL; prefix + bytes.len() + GUARD_BYTES];
            out[prefix..prefix + bytes.len()].copy_from_slice(bytes);
            out
        };
        let vertex_input = guarded(&upload.vertices, GUARD_BYTES);
        let index_input = guarded(&index_bytes, GUARD_BYTES);
        let uniform_input = guarded(&upload.uniform, uniform_prefix);
        vertex_buffer.write(&vertex_input)?;
        index_buffer.write(&index_input)?;
        uniform_buffer.write(&uniform_input)?;
        output.write(&vec![SENTINEL; staging_size])?;
        let device = &self.owner.device;
        let mut submitted = PendingSubmission {
            device,
            queue: self.queue,
            armed: false,
            lost_during_cleanup: &self.owner.lost_during_cleanup,
        };
        // All referenced buffers/image/framebuffer outlive submission. The guard
        // waits completion before they can drop on timeout/submit error paths.
        // SAFETY: The preceding work is complete. This probe exclusively owns the fence, command
        // pool and all bound resources through submission and readback.
        unsafe {
            device.reset_fences(&[self.fence])?;
            device.reset_command_pool(self.command_pool, vk::CommandPoolResetFlags::empty())?;
            let info = [vk::DescriptorBufferInfo::default()
                .buffer(uniform_buffer.buffer)
                .offset(uniform_prefix as u64)
                .range(160)];
            let writes = [vk::WriteDescriptorSet::default()
                .dst_set(self.descriptor_set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .buffer_info(&info)];
            device.update_descriptor_sets(&writes, &[]);
            device.begin_command_buffer(
                self.command,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let to_gpu = [
                buffer_barrier(
                    vertex_buffer.buffer,
                    vk::AccessFlags::HOST_WRITE,
                    vk::AccessFlags::VERTEX_ATTRIBUTE_READ,
                ),
                buffer_barrier(
                    index_buffer.buffer,
                    vk::AccessFlags::HOST_WRITE,
                    vk::AccessFlags::INDEX_READ,
                ),
                buffer_barrier(
                    uniform_buffer.buffer,
                    vk::AccessFlags::HOST_WRITE,
                    vk::AccessFlags::UNIFORM_READ,
                ),
                buffer_barrier(
                    output.buffer,
                    vk::AccessFlags::HOST_WRITE,
                    vk::AccessFlags::TRANSFER_WRITE,
                ),
            ];
            device.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::HOST,
                vk::PipelineStageFlags::VERTEX_INPUT
                    | vk::PipelineStageFlags::VERTEX_SHADER
                    | vk::PipelineStageFlags::FRAGMENT_SHADER
                    | vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &to_gpu,
                &[],
            );
            for mode in 0..4u32 {
                let old = if mode == 0 {
                    vk::ImageLayout::UNDEFINED
                } else {
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL
                };
                let source_stage = if mode == 0 {
                    vk::PipelineStageFlags::TOP_OF_PIPE
                } else {
                    vk::PipelineStageFlags::TRANSFER
                };
                let source_access = if mode == 0 {
                    vk::AccessFlags::empty()
                } else {
                    vk::AccessFlags::TRANSFER_READ
                };
                let to_color = [image_barrier(
                    image.image,
                    old,
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                    source_access,
                    vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                )];
                device.cmd_pipeline_barrier(
                    self.command,
                    source_stage,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &to_color,
                );
                let area = vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: vk::Extent2D {
                        width: upload.width,
                        height: upload.height,
                    },
                };
                let clears = [vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: upload.clear,
                    },
                }];
                let begin = vk::RenderPassBeginInfo::default()
                    .render_pass(self.render_pass)
                    .framebuffer(image.framebuffer)
                    .render_area(area)
                    .clear_values(&clears);
                device.cmd_begin_render_pass(self.command, &begin, vk::SubpassContents::INLINE);
                device.cmd_bind_pipeline(
                    self.command,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipeline,
                );
                let viewport = [vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: upload.width as f32,
                    height: upload.height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }];
                device.cmd_set_viewport(self.command, 0, &viewport);
                device.cmd_set_scissor(self.command, 0, &[area]);
                device.cmd_bind_descriptor_sets(
                    self.command,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipeline_layout,
                    0,
                    &[self.descriptor_set],
                    &[],
                );
                device.cmd_bind_vertex_buffers(
                    self.command,
                    0,
                    &[vertex_buffer.buffer],
                    &[GUARD_BYTES as u64],
                );
                device.cmd_bind_index_buffer(
                    self.command,
                    index_buffer.buffer,
                    GUARD_BYTES as u64,
                    vk::IndexType::UINT32,
                );
                let mut push = [0u8; 16];
                push[..4].copy_from_slice(&mode.to_le_bytes());
                device.cmd_push_constants(
                    self.command,
                    self.pipeline_layout,
                    vk::ShaderStageFlags::FRAGMENT,
                    0,
                    &push,
                );
                device.cmd_draw_indexed(self.command, upload.indices.len() as u32, 1, 0, 0, 0);
                device.cmd_end_render_pass(self.command);
                let to_copy = [image_barrier(
                    image.image,
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                    vk::AccessFlags::TRANSFER_READ,
                )];
                device.cmd_pipeline_barrier(
                    self.command,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &to_copy,
                );
                let region = [vk::BufferImageCopy::default()
                    .buffer_offset((mode as usize * pass_stride + GUARD_BYTES) as u64)
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .mip_level(0)
                            .base_array_layer(0)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width: upload.width,
                        height: upload.height,
                        depth: 1,
                    })];
                device.cmd_copy_image_to_buffer(
                    self.command,
                    image.image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    output.buffer,
                    &region,
                );
            }
            let to_host = [
                buffer_barrier(
                    output.buffer,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::AccessFlags::HOST_READ,
                ),
                buffer_barrier(
                    vertex_buffer.buffer,
                    vk::AccessFlags::VERTEX_ATTRIBUTE_READ,
                    vk::AccessFlags::HOST_READ,
                ),
                buffer_barrier(
                    index_buffer.buffer,
                    vk::AccessFlags::INDEX_READ,
                    vk::AccessFlags::HOST_READ,
                ),
                buffer_barrier(
                    uniform_buffer.buffer,
                    vk::AccessFlags::UNIFORM_READ,
                    vk::AccessFlags::HOST_READ,
                ),
            ];
            device.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::TRANSFER
                    | vk::PipelineStageFlags::VERTEX_INPUT
                    | vk::PipelineStageFlags::VERTEX_SHADER
                    | vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[],
                &to_host,
                &[],
            );
            device.end_command_buffer(self.command)?;
            let commands = [self.command];
            let submits = [vk::SubmitInfo::default().command_buffers(&commands)];
            submitted.armed = true;
            device.queue_submit(self.queue, &submits, self.fence)?;
            device.wait_for_fences(&[self.fence], true, FENCE_TIMEOUT_NS)?;
            submitted.armed = false;
        }
        // Only now map/invalidate and inspect GPU-visible resources.
        let bytes = output.read()?;
        if vertex_buffer.read()? != vertex_input
            || index_buffer.read()? != index_input
            || uniform_buffer.read()? != uniform_input
        {
            return Err(
                "GPU011 guard failure: readonly vertex/index/uniform or input guards changed"
                    .into(),
            );
        }
        let mut passes: [Vec<u8>; 4] = std::array::from_fn(|_| Vec::new());
        for (mode, pass) in passes.iter_mut().enumerate() {
            let start = mode * pass_stride;
            if bytes[start..start + GUARD_BYTES]
                .iter()
                .chain(&bytes[start + GUARD_BYTES + frame_bytes..start + pass_stride])
                .any(|&byte| byte != SENTINEL)
            {
                return Err(format!(
                    "GPU011 guard failure: readback pass{mode} prefix/suffix changed"
                )
                .into());
            }
            pass.extend_from_slice(&bytes[start + GUARD_BYTES..start + GUARD_BYTES + frame_bytes]);
        }
        let budgets = json!({
            "vertex_payload_bytes":upload.vertices.len(),"index_payload_bytes":index_bytes.len(),
            "uniform_payload_bytes":160,"attachment_bytes":frame_bytes,"readback_raw_bytes":raw_bytes,
            "staging_bytes_with_guards":staging_size,"vertex_bytes_with_guards":vertex_size,
            "index_bytes_with_guards":index_size,"uniform_bytes_with_guards":uniform_size,
            "vertex_allocation_bytes":vertex_buffer.allocation_size,"index_allocation_bytes":index_buffer.allocation_size,
            "uniform_allocation_bytes":uniform_buffer.allocation_size,"staging_allocation_bytes":output.allocation_size,
            "attachment_allocation_bytes":image.allocation_size,
            "total_explicit_allocation_bytes":vertex_buffer.allocation_size+index_buffer.allocation_size
                +uniform_buffer.allocation_size+output.allocation_size+image.allocation_size,
            "driver_internal_allocations_rss_not_bounded":true,
            "per_pass_prefix_guard_bytes":GUARD_BYTES,"per_pass_suffix_guard_bytes":GUARD_BYTES,
            "image_count":1,"diagnostic_passes":4,
        });
        drop(image);
        drop(output);
        drop(uniform_buffer);
        drop(index_buffer);
        drop(vertex_buffer);
        self.check_validation()?;
        self.renders.set(self.renders.get() + 1);
        self.aggregate_readback.set(aggregate);
        Ok(Frame {
            passes,
            guards_ok: true,
            input_unchanged: true,
            budgets,
        })
    }

    fn check_validation(&self) -> Result<()> {
        let errors = self.owner.instance.validation.errors.load(Ordering::SeqCst);
        if errors != 0 {
            return Err(format!("GPU011 Vulkan validation failure: {errors} errors; synchronization validation enabled").into());
        }
        Ok(())
    }

    pub(super) fn metadata(&self) -> Value {
        let properties = self.properties;
        // SAFETY: Vulkan NUL-terminates the device name. Its properties structure outlives the
        // borrowed string.
        let name = unsafe { CStr::from_ptr(properties.device_name.as_ptr()) }.to_string_lossy();
        let driver = properties.driver_version;
        let nvidia = (properties.vendor_id == 0x10de).then(|| {
            format!(
                "{}.{}.{}.{}",
                driver >> 22,
                (driver >> 14) & 0xff,
                (driver >> 6) & 0xff,
                driver & 0x3f
            )
        });
        let state = &self.owner.instance.validation;
        let messages = state
            .messages
            .lock()
            .map(|messages| messages.clone())
            .unwrap_or_default();
        json!({
            "device_name":name,"device_type":format!("{:?}",properties.device_type),
            "vendor_id":properties.vendor_id,"device_id":properties.device_id,
            "device_api_version":properties.api_version,"device_api":format!("{}.{}.{}",vk::api_version_major(properties.api_version),
                vk::api_version_minor(properties.api_version),vk::api_version_patch(properties.api_version)),
            "driver_version_raw":driver,"nvidia_driver_version":nvidia,
            "queue_family":self.queue_family,"queue_flags":format!("{:?}",self.queue_flags),
            "validation_layer":"VK_LAYER_KHRONOS_validation","validation_required":true,"synchronization_validation":true,
            "validation_errors":state.errors.load(Ordering::SeqCst),"validation_warnings":state.warnings.load(Ordering::SeqCst),
            "validation_messages":messages,"device_lost_during_cleanup":self.owner.lost_during_cleanup.get(),
            "shader_float16_enabled":false,"optional_device_features_enabled":false,
            "format":"R32G32B32A32_SFLOAT","sample_count":1,"blend_enabled":false,"depth_enabled":false,"cull_enabled":false,
            "viewport_height":"positive","naga_adjust_coordinate_space":"default; one shader clip-Y flip",
            "sub_pixel_precision_bits":properties.limits.sub_pixel_precision_bits,"minimum_sub_pixel_precision_bits":8,
            "host_input_coherent":self.input_coherent.get(),"host_output_coherent":self.output_coherent.get(),
            "noncoherent_path_executed":self.noncoherent_executed.get(),"noncoherent_atom_size":properties.limits.non_coherent_atom_size,
            "noncoherent_support":"whole-allocation map/flush/invalidate with offset0 and VK_WHOLE_SIZE",
            "host_read_after":"color->transfer and transfer->host barriers + fence completion + invalidate when noncoherent",
            "fence_timeout_ns":FENCE_TIMEOUT_NS,"renders_completed":self.renders.get(),"diagnostic_passes_per_render":4,
            "aggregate_raw_readback_bytes_including_repeats":self.aggregate_readback.get(),"aggregate_raw_readback_limit":RAW_READBACK_LIMIT,
        })
    }

    pub(super) fn finish(mut self) -> Result<Value> {
        self.destroy_children();
        self.owner.destroy();
        self.owner.instance.destroy();
        if self.owner.lost_during_cleanup.get() {
            return Err("GPU011 cleanup failure: VK_ERROR_DEVICE_LOST; destruction allowed but calibration is not PASS".into());
        }
        self.check_validation()?;
        Ok(self.metadata())
    }

    fn destroy_children(&mut self) {
        if !self.owner.alive {
            return;
        }
        // SAFETY: Exclusive teardown waits for completion or device loss before destroying this
        // probe’s handles on their creating device.
        unsafe {
            let device = &self.owner.device;
            cleanup_idle_or_abort(
                device.device_wait_idle(),
                "device_wait_idle before child destruction",
                &self.owner.lost_during_cleanup,
            );
            if self.fence != vk::Fence::null() {
                device.destroy_fence(self.fence, None);
                self.fence = vk::Fence::null();
            }
            if self.command_pool != vk::CommandPool::null() {
                device.destroy_command_pool(self.command_pool, None);
                self.command_pool = vk::CommandPool::null();
            }
            if self.descriptor_pool != vk::DescriptorPool::null() {
                device.destroy_descriptor_pool(self.descriptor_pool, None);
                self.descriptor_pool = vk::DescriptorPool::null();
            }
            if self.pipeline != vk::Pipeline::null() {
                device.destroy_pipeline(self.pipeline, None);
                self.pipeline = vk::Pipeline::null();
            }
            if self.render_pass != vk::RenderPass::null() {
                device.destroy_render_pass(self.render_pass, None);
                self.render_pass = vk::RenderPass::null();
            }
            if self.pipeline_layout != vk::PipelineLayout::null() {
                device.destroy_pipeline_layout(self.pipeline_layout, None);
                self.pipeline_layout = vk::PipelineLayout::null();
            }
            if self.descriptor_layout != vk::DescriptorSetLayout::null() {
                device.destroy_descriptor_set_layout(self.descriptor_layout, None);
                self.descriptor_layout = vk::DescriptorSetLayout::null();
            }
        }
    }
}

impl Drop for RasterProbe {
    fn drop(&mut self) {
        self.destroy_children();
    }
}

fn upload_bytes(upload: &RasterUpload) -> Result<usize> {
    if upload.width == 0
        || upload.height == 0
        || upload.width > 256
        || upload.height > 256
        || upload.vertices.is_empty()
        || !upload.vertices.len().is_multiple_of(24)
        || upload.vertices.len() / 24 > 256
        || upload.indices.is_empty()
        || !upload.indices.len().is_multiple_of(3)
        || upload.indices.len() / 3 > 256
        || upload
            .indices
            .iter()
            .any(|&index| index as usize >= upload.vertices.len() / 24)
        || upload.clear.iter().any(|x| !x.is_finite())
    {
        return Err(
            "GPU011 malformed upload dimensions/vertex/index/count/clear before allocation".into(),
        );
    }
    for data in [upload.vertices.as_slice(), upload.uniform.as_slice()] {
        for bytes in data.as_chunks::<4>().0 {
            if !f32::from_le_bytes(*bytes).is_finite() {
                return Err("GPU011 malformed upload nonfinite float before allocation".into());
            }
        }
    }
    let pixels = (upload.width as usize)
        .checked_mul(upload.height as usize)
        .ok_or("GPU011 pixel product overflow")?;
    let bytes = pixels
        .checked_mul(16)
        .ok_or("GPU011 RGBA32F product overflow")?;
    if bytes.checked_mul(4).ok_or("GPU011 four-pass overflow")? > RAW_READBACK_LIMIT {
        return Err("GPU011 raw readback limit exceeded before allocation".into());
    }
    Ok(bytes)
}

#[test]
fn malformed_raster_uploads_fail_without_creating_vulkan_objects() {
    let make = || RasterUpload {
        width: 32,
        height: 32,
        vertices: vec![0; 3 * 24],
        indices: vec![0, 1, 2],
        uniform: [0; 160],
        clear: [-17.0, -19.0, -23.0, -29.0],
    };
    assert_eq!(upload_bytes(&make()).unwrap(), 32 * 32 * 16);
    let mut maximum = make();
    maximum.width = 256;
    maximum.height = 256;
    assert_eq!(upload_bytes(&maximum).unwrap() * 4, RAW_READBACK_LIMIT);
    for dimensions in [(0, 32), (32, 0), (257, 32), (32, u32::MAX)] {
        let mut bad = make();
        bad.width = dimensions.0;
        bad.height = dimensions.1;
        assert!(upload_bytes(&bad).is_err());
    }
    let mut bad = make();
    bad.vertices.pop();
    assert!(upload_bytes(&bad).is_err());
    let mut bad = make();
    bad.vertices.resize(257 * 24, 0);
    assert!(upload_bytes(&bad).is_err());
    let mut bad = make();
    bad.indices[2] = u32::MAX;
    assert!(upload_bytes(&bad).is_err());
    let mut bad = make();
    bad.indices.pop();
    assert!(upload_bytes(&bad).is_err());
    let mut bad = make();
    bad.indices = vec![0; 257 * 3];
    assert!(upload_bytes(&bad).is_err());
    let mut bad = make();
    bad.vertices[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(upload_bytes(&bad).is_err());
    let mut bad = make();
    bad.uniform[..4].copy_from_slice(&f32::INFINITY.to_le_bytes());
    assert!(upload_bytes(&bad).is_err());
    let mut bad = make();
    bad.clear[0] = f32::NEG_INFINITY;
    assert!(upload_bytes(&bad).is_err());
}

struct ShaderModules<'a> {
    device: &'a ash::Device,
    handles: Vec<vk::ShaderModule>,
}
impl Drop for ShaderModules<'_> {
    fn drop(&mut self) {
        for &module in &self.handles {
            // SAFETY: This owner retires each created shader module once after pipeline creation
            // returns. Pipelines do not retain modules.
            unsafe { self.device.destroy_shader_module(module, None) }
        }
    }
}

fn image_barrier(
    image: vk::Image,
    old: vk::ImageLayout,
    new: vk::ImageLayout,
    source: vk::AccessFlags,
    destination: vk::AccessFlags,
) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .image(image)
        .old_layout(old)
        .new_layout(new)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .src_access_mask(source)
        .dst_access_mask(destination)
        .subresource_range(
            vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .base_mip_level(0)
                .level_count(1)
                .base_array_layer(0)
                .layer_count(1),
        )
}

struct FrameImage<'a> {
    device: &'a ash::Device,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    framebuffer: vk::Framebuffer,
    allocation_size: u64,
}
impl<'a> FrameImage<'a> {
    fn new(probe: &'a RasterProbe, width: u32, height: u32) -> Result<Self> {
        let mut image = Self {
            device: &probe.owner.device,
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            view: vk::ImageView::null(),
            framebuffer: vk::Framebuffer::null(),
            allocation_size: 0,
        };
        // SAFETY: The queried format and dimensions support this attachment. The image owner
        // binds compatible dedicated memory and keeps it through view and framebuffer use.
        unsafe {
            image.image = image.device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(FORMAT)
                    .extent(vk::Extent3D {
                        width,
                        height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(
                        vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                    )
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )?;
            let requirements = image.device.get_image_memory_requirements(image.image);
            if requirements.size > MAX_ALLOCATION_BYTES || requirements.size > probe.max_allocation
            {
                return Err(
                    "GPU011 attachment requirements exceed bounded/device allocation limit".into(),
                );
            }
            let types = &probe.memory.memory_types[..probe.memory.memory_type_count as usize];
            let compatible = |index: usize| requirements.memory_type_bits & (1 << index) != 0;
            let selected = types
                .iter()
                .enumerate()
                .find(|(i, ty)| {
                    compatible(*i)
                        && ty
                            .property_flags
                            .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                })
                .or_else(|| types.iter().enumerate().find(|(i, _)| compatible(*i)))
                .ok_or("GPU011 attachment lacks compatible memory type")?;
            image.allocation_size = requirements.size;
            image.memory = image.device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(selected.0 as u32),
                None,
            )?;
            image
                .device
                .bind_image_memory(image.image, image.memory, 0)?;
            image.view = image.device.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image.image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(FORMAT)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .base_mip_level(0)
                            .level_count(1)
                            .base_array_layer(0)
                            .layer_count(1),
                    ),
                None,
            )?;
            let views = [image.view];
            image.framebuffer = image.device.create_framebuffer(
                &vk::FramebufferCreateInfo::default()
                    .render_pass(probe.render_pass)
                    .attachments(&views)
                    .width(width)
                    .height(height)
                    .layers(1),
                None,
            )?;
        }
        Ok(image)
    }
}
impl Drop for FrameImage<'_> {
    fn drop(&mut self) {
        // The pending-submission guard outlives this local on every error path.
        // Successful paths reached fence completion before destroying handles.
        // SAFETY: The owner no longer submits work and waits before teardown. Its live handles
        // are released in dependency order, skipping null handles after partial construction.
        unsafe {
            if self.framebuffer != vk::Framebuffer::null() {
                self.device.destroy_framebuffer(self.framebuffer, None);
            }
            if self.view != vk::ImageView::null() {
                self.device.destroy_image_view(self.view, None);
            }
            if self.image != vk::Image::null() {
                self.device.destroy_image(self.image, None);
            }
            if self.memory != vk::DeviceMemory::null() {
                self.device.free_memory(self.memory, None);
            }
        }
    }
}
fn buffer_barrier(
    buffer: vk::Buffer,
    source: vk::AccessFlags,
    destination: vk::AccessFlags,
) -> vk::BufferMemoryBarrier<'static> {
    vk::BufferMemoryBarrier::default()
        .buffer(buffer)
        .offset(0)
        .size(vk::WHOLE_SIZE)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .src_access_mask(source)
        .dst_access_mask(destination)
}

struct PendingSubmission<'a> {
    device: &'a ash::Device,
    queue: vk::Queue,
    armed: bool,
    lost_during_cleanup: &'a Cell<bool>,
}
impl Drop for PendingSubmission<'_> {
    fn drop(&mut self) {
        if self.armed {
            // SAFETY: this guard drops before referenced buffers on an error path.
            unsafe {
                cleanup_idle_or_abort(
                    self.device.queue_wait_idle(self.queue),
                    "queue_wait_idle after incomplete submission",
                    self.lost_during_cleanup,
                );
            }
        }
    }
}

/// Only successful completion, or the Vulkan lost-device destruction rule,
/// permits freeing resources that might have been submitted. Other errors do
/// not establish completion and cannot safely be ignored by a destructor.
fn cleanup_idle_state(
    result: std::result::Result<(), vk::Result>,
) -> std::result::Result<bool, vk::Result> {
    match result {
        Ok(()) => Ok(false),
        Err(vk::Result::ERROR_DEVICE_LOST) => Ok(true),
        Err(error) => Err(error),
    }
}

fn cleanup_idle_or_abort(
    result: std::result::Result<(), vk::Result>,
    operation: &str,
    lost_during_cleanup: &Cell<bool>,
) {
    match cleanup_idle_state(result) {
        Ok(false) => {}
        Ok(true) => {
            lost_during_cleanup.set(true);
            let _ = writeln!(
                std::io::stderr(),
                "GPU011 cleanup: VK_ERROR_DEVICE_LOST at {operation}; lost-device destruction is allowed, but calibration must fail"
            );
        }
        Err(error) => {
            // Aborting is intentional: unwinding/returning here would run buffer
            // destructors without evidence that pending device accesses ended.
            // The fallible diagnostic cannot prevent the unconditional abort.
            let _ = writeln!(
                std::io::stderr(),
                "GPU011 fatal cleanup failure: {operation} returned {error:?}; completion is unknown, aborting before resource destruction"
            );
            std::process::abort();
        }
    }
}

#[test]
fn cleanup_requires_completion_and_never_treats_device_loss_as_success() {
    let lost = Cell::new(false);
    cleanup_idle_or_abort(Ok(()), "CPU policy test", &lost);
    assert!(!lost.get());
    cleanup_idle_or_abort(Err(vk::Result::ERROR_DEVICE_LOST), "CPU policy test", &lost);
    assert!(lost.get());
    cleanup_idle_or_abort(Ok(()), "CPU policy test after loss", &lost);
    assert!(
        lost.get(),
        "a later successful wait cannot erase device loss"
    );
    for error in [
        vk::Result::ERROR_OUT_OF_HOST_MEMORY,
        vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
        vk::Result::ERROR_INITIALIZATION_FAILED,
        vk::Result::ERROR_UNKNOWN,
        vk::Result::TIMEOUT,
    ] {
        assert_eq!(cleanup_idle_state(Err(error)), Err(error));
    }
}

struct Buffer<'a> {
    device: &'a ash::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    logical_size: u64,
    allocation_size: u64,
    coherent: bool,
}
impl<'a> Buffer<'a> {
    fn new(probe: &'a RasterProbe, logical_size: u64, usage: vk::BufferUsageFlags) -> Result<Self> {
        if logical_size == 0 || logical_size > MAX_BUFFER_BYTES {
            return Err("GPU011 logical buffer budget exceeded".into());
        }
        let mut buffer = Self {
            device: &probe.owner.device,
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            logical_size,
            allocation_size: 0,
            coherent: false,
        };
        // SAFETY: The exclusive owner uses a checked nonzero size, selects a compatible memory
        // type from the requirements and binds its own allocation at offset zero.
        unsafe {
            buffer.buffer = buffer.device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(logical_size)
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let requirements = buffer.device.get_buffer_memory_requirements(buffer.buffer);
            if requirements.size > MAX_ALLOCATION_BYTES || requirements.size > probe.max_allocation
            {
                return Err(
                    "GPU011 memory requirements exceed bounded/device allocation limit".into(),
                );
            }
            let candidates = &probe.memory.memory_types[..probe.memory.memory_type_count as usize];
            let eligible = |index: usize, ty: &vk::MemoryType| {
                requirements.memory_type_bits & (1 << index) != 0
                    && ty
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::HOST_VISIBLE)
            };
            let selected = candidates
                .iter()
                .enumerate()
                .find(|(i, ty)| {
                    eligible(*i, ty)
                        && ty
                            .property_flags
                            .contains(vk::MemoryPropertyFlags::HOST_COHERENT)
                })
                .or_else(|| {
                    candidates
                        .iter()
                        .enumerate()
                        .find(|(i, ty)| eligible(*i, ty))
                })
                .ok_or(
                    "GPU011 capability failure: storage buffer lacks host-visible memory type",
                )?;
            buffer.coherent = selected
                .1
                .property_flags
                .contains(vk::MemoryPropertyFlags::HOST_COHERENT);
            buffer.allocation_size = requirements.size;
            buffer.memory = buffer.device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(selected.0 as u32),
                None,
            )?;
            buffer
                .device
                .bind_buffer_memory(buffer.buffer, buffer.memory, 0)?;
        }
        Ok(buffer)
    }

    fn write(&self, bytes: &[u8]) -> Result<()> {
        if bytes.len() as u64 != self.logical_size {
            return Err("GPU011 host write length mismatch".into());
        }
        let mapping = self.map()?;
        // SAFETY: the whole checked allocation is mapped, both source and target
        // spans are in bounds and non-overlapping. Fill allocation padding too.
        unsafe {
            std::ptr::write_bytes(
                mapping.pointer.cast::<u8>(),
                SENTINEL,
                self.allocation_size as usize,
            );
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                mapping.pointer.cast::<u8>(),
                bytes.len(),
            );
            if !self.coherent {
                self.device
                    .flush_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                        .memory(self.memory)
                        .offset(0)
                        .size(vk::WHOLE_SIZE)])?;
            }
        }
        Ok(())
    }
    fn read(&self) -> Result<Vec<u8>> {
        let mapping = self.map()?;
        // SAFETY: GPU writes have completed. The entire allocation is mapped and an offset-zero
        // whole-range invalidate covers noncoherent atoms before the bounded host copy.
        unsafe {
            if !self.coherent {
                // Whole mapped allocation, offset0, satisfies atom alignment even
                // when the driver's allocation size is not a multiple of the atom.
                self.device
                    .invalidate_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                        .memory(self.memory)
                        .offset(0)
                        .size(vk::WHOLE_SIZE)])?;
            }
            // SAFETY: caller reached fence completion and the shader->host
            // barrier; the mapped allocation contains this checked logical span.
            Ok(
                std::slice::from_raw_parts(
                    mapping.pointer.cast::<u8>(),
                    self.logical_size as usize,
                )
                .to_vec(),
            )
        }
    }
    fn map(&self) -> Result<Mapping<'_>> {
        // SAFETY: memory is HOST_VISIBLE, not currently mapped, and whole-range
        // mapping is within the recorded allocation. Mapping's Drop unmaps it.
        let pointer = unsafe {
            self.device
                .map_memory(self.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?
        };
        Ok(Mapping {
            device: self.device,
            memory: self.memory,
            pointer,
        })
    }
}
impl Drop for Buffer<'_> {
    fn drop(&mut self) {
        // SAFETY: all mappings dropped and PendingSubmission has completed any
        // queued access before Buffer drops, including on an error return.
        unsafe {
            if self.buffer != vk::Buffer::null() {
                self.device.destroy_buffer(self.buffer, None);
            }
            if self.memory != vk::DeviceMemory::null() {
                self.device.free_memory(self.memory, None);
            }
        }
    }
}
struct Mapping<'a> {
    device: &'a ash::Device,
    memory: vk::DeviceMemory,
    pointer: *mut c_void,
}
impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        // SAFETY: the successful whole-memory mapping is uniquely owned here.
        unsafe {
            self.device.unmap_memory(self.memory);
        }
    }
}
