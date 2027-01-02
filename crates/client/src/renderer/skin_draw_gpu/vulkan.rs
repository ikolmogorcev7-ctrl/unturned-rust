//! GPU-013 test-only combined compute-to-indexed-draw device. Accepted skin
//! SPIR-V is loaded unchanged; this host contains no duplicate skin arithmetic.
//! Every scene retains one resource set across A/B/A/B. Host position reads only
//! occur after all three indexed draws, image copies and fence completion.
use super::codec::{self, DrawScene};
use ash::vk::Handle;
use ash::{Entry, vk};
use native_assets::source::sha256;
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
const TAIL_SENTINEL: u8 = 0x6b;
const ACTIVE_CANARY_WORD: u32 = 0x7fc01234;
const CAPACITY: usize = 1024;
const OUTPUT_CAPACITY_BYTES: usize = CAPACITY * 16;
pub(super) const IMAGE_BYTES: usize = 64 * 64 * 16;
pub(super) const PASS_STRIDE: usize = IMAGE_BYTES + 2 * GUARD_BYTES;
const STAGING_BYTES: usize = 3 * PASS_STRIDE;
const RAW_FRAME_BYTES: usize = 3 * IMAGE_BYTES + OUTPUT_CAPACITY_BYTES;
const MAX_SCENES: usize = 4;
const MAX_RAW_BYTES: usize = 4 * 1024 * 1024;
const MAX_BUFFER_BYTES: u64 = 256 * 1024;
const MAX_ALLOCATION_BYTES: u64 = 16 * 1024 * 1024;
const FENCE_TIMEOUT_NS: u64 = 60_000_000_000;
const FORMAT: vk::Format = vk::Format::R32G32B32A32_SFLOAT;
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
            let _ = writeln!(std::io::stderr(), "GPU013 Vulkan {severity:?}: {message}");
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
            return Err("GPU013 capability failure: Vulkan 1.1 loader required".into());
        }
        // SAFETY: The Entry owns the loader. Enumeration uses ash-owned output storage.
        let layers = unsafe { entry.enumerate_instance_layer_properties()? };
        let has_layer = layers.iter().any(|layer| {
            // SAFETY: Vulkan layer_name is a fixed, null-terminated array.
            unsafe { CStr::from_ptr(layer.layer_name.as_ptr()) == VALIDATION_LAYER }
        });
        if !has_layer {
            return Err(
                "GPU013 validation unavailable: VK_LAYER_KHRONOS_validation required".into(),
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
                    format!("GPU013 validation extension unavailable: {required:?}").into(),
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
            .application_name(c"GPU013 compute to draw probe")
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
            // SAFETY: DrawProbe destroys child handles after waiting idle.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GuardError {
    Length,
    Count,
    Prefix,
    Suffix,
    Tail,
    Input,
}

/// Pure host check: safe to inject corruptions into recorded bytes without
/// issuing deliberately invalid GPU accesses. Active data belongs to the codec.
pub(super) fn check_output_guards(
    bytes: &[u8],
    prefix: usize,
    vertex_count: usize,
) -> std::result::Result<(), GuardError> {
    if !(1..=CAPACITY).contains(&vertex_count) {
        return Err(GuardError::Count);
    }
    let total = prefix
        .checked_add(OUTPUT_CAPACITY_BYTES)
        .and_then(|v| v.checked_add(GUARD_BYTES))
        .ok_or(GuardError::Length)?;
    if bytes.len() != total || prefix < GUARD_BYTES {
        return Err(GuardError::Length);
    }
    if bytes[..prefix].iter().any(|&v| v != SENTINEL) {
        return Err(GuardError::Prefix);
    }
    if bytes[prefix + OUTPUT_CAPACITY_BYTES..]
        .iter()
        .any(|&v| v != SENTINEL)
    {
        return Err(GuardError::Suffix);
    }
    if bytes[prefix + vertex_count * 16..prefix + OUTPUT_CAPACITY_BYTES]
        .iter()
        .any(|&v| v != TAIL_SENTINEL)
    {
        return Err(GuardError::Tail);
    }
    Ok(())
}

pub(super) struct Frame {
    pub positions_active: Vec<u8>,
    pub positions_capacity: Vec<u8>,
    pub positions_guarded: Vec<u8>,
    pub images: [Vec<u8>; 3],
    pub staging_guarded_bytes: Vec<u8>,
    pub input_guarded_bytes: Vec<Vec<u8>>,
    pub input_payload_offsets: Vec<usize>,
    pub guards_ok: bool,
    pub input_unchanged: bool,
    pub budgets: Value,
    pub resource_identity: Value,
}
pub(super) struct SceneFrames {
    pub frames: Vec<Frame>,
    pub resource_identity: Value,
    pub budgets: Value,
    pub repeat_bit_identical: [bool; 2],
}

/// A completed frame can fail integrity/validation before the parent receives
/// SceneFrames. Preserve the actual fenced bytes in bounded log records first;
/// neither expected values nor a replacement position stream are emitted here.
fn emit_completed_frame_failure(
    scene: &str,
    frame_index: usize,
    frame: &Frame,
    failures: &[String],
) {
    let mut payloads = vec![
        (
            "positions_guarded".to_owned(),
            frame.positions_guarded.as_slice(),
        ),
        (
            "staging_guarded".to_owned(),
            frame.staging_guarded_bytes.as_slice(),
        ),
    ];
    for (index, bytes) in frame.input_guarded_bytes.iter().enumerate() {
        payloads.push((format!("input_guarded{index}"), bytes.as_slice()));
    }
    for (index, bytes) in frame.images.iter().enumerate() {
        payloads.push((format!("image{index}"), bytes.as_slice()));
    }
    // Exactly eight logical buffers plus the three image payloads. Each
    // logical buffer was bounded before allocation; this is a second bound on
    // failure-log generation, independent of validation/numeric success.
    if payloads.len() != 11
        || payloads
            .iter()
            .any(|(_, bytes)| bytes.len() > MAX_BUFFER_BYTES as usize)
    {
        eprintln!(
            "GPU013_HOST_FAILURE_JSON={}",
            json!({
                "record":"manifest","scene":scene,"frame":frame_index,"failed":true,
                "failures":failures,"raw_dump_unavailable":"bounded host payload inventory violated",
                "resource_identity":frame.resource_identity,
            })
        );
        return;
    }
    let inventory = payloads.iter().map(|(role, bytes)| json!({
        "role":role,"bytes":bytes.len(),"sha256":sha256(bytes),"chunks":bytes.len().div_ceil(1536),
    })).collect::<Vec<_>>();
    eprintln!(
        "GPU013_HOST_FAILURE_JSON={}",
        json!({
            "record":"manifest","scene":scene,"frame":frame_index,"pose":frame_index%2,
            "failed":true,"failures":failures,"actual_bytes_only":true,"read_after_fence_completion":true,
            "resource_identity":frame.resource_identity,"budgets":frame.budgets,
            "input_payload_offsets":frame.input_payload_offsets,"guards_ok":frame.guards_ok,
            "input_unchanged":frame.input_unchanged,"payloads":inventory,
            "total_dump_payload_bytes":payloads.iter().map(|(_, bytes)|bytes.len()).sum::<usize>(),
            "maximum_dump_payload_bytes":11*MAX_BUFFER_BYTES,"chunk_bytes":1536,
        })
    );
    for (role, bytes) in payloads {
        let hash = sha256(bytes);
        for (sequence, chunk) in bytes.chunks(1536).enumerate() {
            let hex: String = chunk.iter().map(|byte| format!("{byte:02x}")).collect();
            eprintln!(
                "GPU013_HOST_FAILURE_JSON={}",
                json!({
                    "record":"chunk","scene":scene,"frame":frame_index,"role":role,
                    "sequence":sequence,"chunks":bytes.len().div_ceil(1536),"bytes":bytes.len(),"sha256":hash,"hex":hex,
                })
            );
        }
    }
}
/// Cell fields keep this owner !Sync: queue/command-pool/descriptor external
/// synchronization is enforced by one serial owner and one frame in flight.
pub(super) struct DrawProbe {
    owner: DeviceOwner,
    properties: vk::PhysicalDeviceProperties,
    memory: vk::PhysicalDeviceMemoryProperties,
    max_allocation: u64,
    max_per_set_descriptors: u32,
    format_witness: Value,
    queue_family: u32,
    queue_flags: vk::QueueFlags,
    queue: vk::Queue,
    storage_prefix: usize,
    uniform_prefix: usize,
    compute_descriptor_layout: vk::DescriptorSetLayout,
    graphics_descriptor_layout: vk::DescriptorSetLayout,
    compute_layout: vk::PipelineLayout,
    graphics_layout: vk::PipelineLayout,
    compute_pipeline: vk::Pipeline,
    graphics_pipeline: vk::Pipeline,
    render_pass: vk::RenderPass,
    descriptor_pool: vk::DescriptorPool,
    compute_set: vk::DescriptorSet,
    graphics_set: vk::DescriptorSet,
    command_pool: vk::CommandPool,
    command: vk::CommandBuffer,
    fence: vk::Fence,
    input_coherent: Cell<Option<bool>>,
    output_coherent: Cell<Option<bool>>,
    scenes: Cell<usize>,
    frames: Cell<usize>,
    aggregate_raw: Cell<usize>,
    host_inspected: Cell<usize>,
}
fn aligned_prefix(alignment: u64) -> Result<usize> {
    if !alignment.is_power_of_two() || alignment > 65536 {
        return Err("GPU013 unsupported descriptor alignment".into());
    }
    Ok(((GUARD_BYTES as u64).div_ceil(alignment) * alignment) as usize)
}
fn validate_limits(l: &vk::PhysicalDeviceLimits) -> Result<(usize, usize)> {
    if l.sub_pixel_precision_bits < 8
        || l.max_draw_indexed_index_value < 1023
        || l.max_storage_buffer_range < 49152
        || l.max_uniform_buffer_range < 128
        || l.max_compute_work_group_invocations < 64
        || l.max_compute_work_group_size[0] < 64
        || l.max_compute_work_group_count[0] < 16
        || l.max_compute_work_group_count[1..].contains(&0)
        || l.max_compute_work_group_size[1..].contains(&0)
        || l.max_bound_descriptor_sets < 1
        || l.max_per_stage_descriptor_storage_buffers < 4
        || l.max_descriptor_set_storage_buffers < 4
        || l.max_per_stage_resources < 4
        || l.max_per_stage_descriptor_uniform_buffers < 1
        || l.max_descriptor_set_uniform_buffers < 1
        || l.max_memory_allocation_count < 9
        || l.max_push_constants_size < 16
        || l.max_vertex_input_attributes < 3
        || l.max_vertex_input_bindings < 2
        || l.max_vertex_input_binding_stride < 32
        || l.max_vertex_input_attribute_offset < 16
        || l.max_vertex_output_components < 12
        || l.max_fragment_input_components < 8
        || l.max_image_dimension2_d < 64
        || l.max_framebuffer_width < 64
        || l.max_framebuffer_height < 64
        || l.max_framebuffer_layers < 1
        || l.max_color_attachments < 1
        || l.max_fragment_output_attachments < 1
        || l.max_viewports < 1
        || l.max_viewport_dimensions[0] < 64
        || l.max_viewport_dimensions[1] < 64
        || l.viewport_bounds_range[0] > 0.0
        || l.viewport_bounds_range[1] < 64.0
        || !l
            .framebuffer_color_sample_counts
            .contains(vk::SampleCountFlags::TYPE_1)
    {
        return Err("GPU013 combined compute/graphics/format/descriptor/vertex/9allocation limits insufficient".into());
    }
    let storage = aligned_prefix(l.min_storage_buffer_offset_alignment)?;
    let uniform = aligned_prefix(l.min_uniform_buffer_offset_alignment)?;
    for (prefix, payload) in [
        (storage, 16),
        (storage, 16384),
        (storage, 49152),
        (storage, OUTPUT_CAPACITY_BYTES),
        (GUARD_BYTES, 32768),
        (GUARD_BYTES, 24576),
        (uniform, 128),
        (0, STAGING_BYTES),
    ] {
        if prefix + payload + (if prefix == 0 { 0 } else { GUARD_BYTES })
            > MAX_BUFFER_BYTES as usize
        {
            return Err("GPU013 guarded logical buffer bound".into());
        }
    }
    Ok((storage, uniform))
}
pub(super) fn check_image_guards(bytes: &[u8]) -> std::result::Result<(), GuardError> {
    if bytes.len() != STAGING_BYTES {
        return Err(GuardError::Length);
    }
    for pass in 0..3 {
        let base = pass * PASS_STRIDE;
        if bytes[base..base + GUARD_BYTES]
            .iter()
            .any(|&v| v != SENTINEL)
        {
            return Err(GuardError::Prefix);
        }
        if bytes[base + GUARD_BYTES + IMAGE_BYTES..base + PASS_STRIDE]
            .iter()
            .any(|&v| v != SENTINEL)
        {
            return Err(GuardError::Suffix);
        }
    }
    Ok(())
}
pub(super) fn check_input_bytes(
    actual: &[u8],
    expected: &[u8],
) -> std::result::Result<(), GuardError> {
    if actual.len() != expected.len() {
        return Err(GuardError::Length);
    }
    if actual != expected {
        return Err(GuardError::Input);
    }
    Ok(())
}

impl DrawProbe {
    pub(super) fn new() -> Result<Self> {
        let instance = InstanceOwner::new()?;
        // SAFETY: The probe holds the live instance owning every returned physical device.
        let physicals = unsafe { instance.instance.enumerate_physical_devices()? };
        let mut candidates = Vec::new();
        for physical in physicals {
            // SAFETY: This physical handle was just enumerated on the same live instance.
            let properties = unsafe { instance.instance.get_physical_device_properties(physical) };
            if properties.api_version < vk::API_VERSION_1_1 {
                continue;
            }
            let Ok((storage_prefix, uniform_prefix)) = validate_limits(&properties.limits) else {
                continue;
            };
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
            let vertex_formats =
                // SAFETY: The instance owns this physical device and the requested format is a
                // defined Vulkan format.
                [vk::Format::R32G32B32_SFLOAT, vk::Format::R32G32_SFLOAT].map(|format| unsafe {
                    instance
                        .instance
                        .get_physical_device_format_properties(physical, format)
                });
            let formats_ok = vertex_formats.iter().all(|properties| {
                properties
                    .buffer_features
                    .contains(vk::FormatFeatureFlags::VERTEX_BUFFER)
            });
            if !formats_ok {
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
            if image.max_extent.width < 64
                || image.max_extent.height < 64
                || image.max_extent.depth < 1
                || image.max_mip_levels < 1
                || image.max_array_layers < 1
                || image.max_resource_size < IMAGE_BYTES as u64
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
                .any(|t| {
                    t.property_flags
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
            let Some((family, q)) = families.iter().enumerate().find(|(_, q)| {
                q.queue_count > 0
                    && q.queue_flags
                        .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
            }) else {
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
                || maintenance.max_per_set_descriptors < 4
            {
                continue;
            }
            let format_witness = json!({
                "color_format":"R32G32B32A32_SFLOAT","color_optimal_tiling_features_raw":format.optimal_tiling_features.as_raw(),
                "color_attachment_transfer_src_checked":true,"image_format_query_checked":true,
                "image_max_extent":[image.max_extent.width,image.max_extent.height,image.max_extent.depth],
                "image_max_mip_levels":image.max_mip_levels,"image_max_array_layers":image.max_array_layers,
                "image_max_resource_size":image.max_resource_size,"image_sample_counts_raw":image.sample_counts.as_raw(),
                "position_color_vertex_format":"R32G32B32_SFLOAT","position_color_vertex_buffer_features_raw":vertex_formats[0].buffer_features.as_raw(),
                "uv_vertex_format":"R32G32_SFLOAT","uv_vertex_buffer_features_raw":vertex_formats[1].buffer_features.as_raw(),
                "vertex_buffer_format_support_checked":true,
            });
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
                q.queue_flags,
                storage_prefix,
                uniform_prefix,
                maintenance.max_memory_allocation_size,
                maintenance.max_per_set_descriptors,
                format_witness,
            ));
        }
        candidates.sort_by_key(|v| std::cmp::Reverse(v.0));
        let Some((
            _,
            physical,
            properties,
            memory,
            queue_family,
            queue_flags,
            storage_prefix,
            uniform_prefix,
            max_allocation,
            max_per_set_descriptors,
            format_witness,
        )) = candidates.into_iter().next()
        else {
            return Err("GPU013 unsupported: Vulkan1.1 combinedGRAPHICS|COMPUTE/RGBA32F/vertex-format/subpixel8/descriptor/allocation limits required".into());
        };
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family)
            .queue_priorities(&priorities)];
        let create = vk::DeviceCreateInfo::default().queue_create_infos(&queues);
        // SAFETY: The selected family belongs to this device. The queue descriptions and
        // priorities live through creation.
        let device = unsafe { instance.instance.create_device(physical, &create, None)? };
        // SAFETY: Index zero was requested at creation for this family of the new device.
        let queue = unsafe { device.get_device_queue(queue_family, 0) };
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
            max_per_set_descriptors,
            format_witness,
            queue_family,
            queue_flags,
            queue,
            storage_prefix,
            uniform_prefix,
            compute_descriptor_layout: vk::DescriptorSetLayout::null(),
            graphics_descriptor_layout: vk::DescriptorSetLayout::null(),
            compute_layout: vk::PipelineLayout::null(),
            graphics_layout: vk::PipelineLayout::null(),
            compute_pipeline: vk::Pipeline::null(),
            graphics_pipeline: vk::Pipeline::null(),
            render_pass: vk::RenderPass::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            compute_set: vk::DescriptorSet::null(),
            graphics_set: vk::DescriptorSet::null(),
            command_pool: vk::CommandPool::null(),
            command: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            input_coherent: Cell::new(None),
            output_coherent: Cell::new(None),
            scenes: Cell::new(0),
            frames: Cell::new(0),
            aggregate_raw: Cell::new(0),
            host_inspected: Cell::new(0),
        };
        probe.initialize()?;
        probe.check_validation()?;
        Ok(probe)
    }
    fn initialize(&mut self) -> Result<()> {
        {
            let device = &self.owner.device;
            let compute_bindings = [0, 1, 2, 3].map(|binding| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(binding)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE)
            });
            let graphics_bindings = [vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)];
            // SAFETY: Both layouts use bindings matching the probe shaders. Their arrays outlive
            // creation, and only the owner updates the descriptors before recording.
            unsafe {
                self.compute_descriptor_layout = device.create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&compute_bindings),
                    None,
                )?;
                self.graphics_descriptor_layout = device.create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&graphics_bindings),
                    None,
                )?;
                self.compute_layout = device.create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&[self.compute_descriptor_layout]),
                    None,
                )?;
                let push = [vk::PushConstantRange::default()
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT)
                    .offset(0)
                    .size(16)];
                self.graphics_layout = device.create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&[self.graphics_descriptor_layout])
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
                let refs = [vk::AttachmentReference::default()
                    .attachment(0)
                    .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
                let subpasses = [vk::SubpassDescription::default()
                    .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                    .color_attachments(&refs)];
                self.render_pass = device.create_render_pass(
                    &vk::RenderPassCreateInfo::default()
                        .attachments(&attachments)
                        .subpasses(&subpasses),
                    None,
                )?;
                let pool_sizes = [
                    vk::DescriptorPoolSize::default()
                        .ty(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(4),
                    vk::DescriptorPoolSize::default()
                        .ty(vk::DescriptorType::UNIFORM_BUFFER)
                        .descriptor_count(1),
                ];
                self.descriptor_pool = device.create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(2)
                        .pool_sizes(&pool_sizes),
                    None,
                )?;
                let sets = device.allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(self.descriptor_pool)
                        .set_layouts(&[
                            self.compute_descriptor_layout,
                            self.graphics_descriptor_layout,
                        ]),
                )?;
                self.compute_set = sets[0];
                self.graphics_set = sets[1];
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
                // Signaled makes the FIRST host update obey the same explicit
                // preceding-completion wait as every subsequent frame.
                self.fence = device.create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )?;
            }
        }
        self.initialize_pipelines()
    }
    fn initialize_pipelines(&mut self) -> Result<()> {
        let device = &self.owner.device;
        let mut modules = ShaderModules {
            device,
            handles: Vec::new(),
        };
        for bytes in [
            include_bytes!(concat!(env!("OUT_DIR"), "/skin_probe_cs_main.spv")).as_slice(),
            include_bytes!(concat!(env!("OUT_DIR"), "/skin_draw_vs_main.spv")).as_slice(),
            include_bytes!(concat!(env!("OUT_DIR"), "/skin_draw_fs_main.spv")).as_slice(),
        ] {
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
        let compute = [vk::ComputePipelineCreateInfo::default()
            .stage(
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::COMPUTE)
                    .module(modules.handles[0])
                    .name(c"cs_main"),
            )
            .layout(self.compute_layout)];
        // SAFETY: The layout and compute module are live children of this device. Stage data
        // remains valid throughout creation.
        match unsafe { device.create_compute_pipelines(vk::PipelineCache::null(), &compute, None) }
        {
            Ok(v) => self.compute_pipeline = v[0],
            Err((partial, error)) => {
                for p in partial {
                    if p != vk::Pipeline::null() {
                        // SAFETY: Only non-null partial results of this failed creation are
                        // released. None were submitted or transferred to the owner.
                        unsafe { device.destroy_pipeline(p, None) }
                    }
                }
                return Err(error.into());
            }
        }
        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(modules.handles[1])
                .name(c"vs_main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(modules.handles[2])
                .name(c"fs_main"),
        ];
        let bindings = [
            vk::VertexInputBindingDescription {
                binding: 0,
                stride: 16,
                input_rate: vk::VertexInputRate::VERTEX,
            },
            vk::VertexInputBindingDescription {
                binding: 1,
                stride: 32,
                input_rate: vk::VertexInputRate::VERTEX,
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
                binding: 1,
                format: vk::Format::R32G32_SFLOAT,
                offset: 0,
            },
            vk::VertexInputAttributeDescription {
                location: 2,
                binding: 1,
                format: vk::Format::R32G32B32_SFLOAT,
                offset: 16,
            },
        ];
        let vertex = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&bindings)
            .vertex_attribute_descriptions(&attrs);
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
        let sample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1)
            .sample_shading_enable(false)
            .alpha_to_coverage_enable(false)
            .alpha_to_one_enable(false);
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(false)
            .depth_write_enable(false)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);
        let color = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&color);
        let dynamic = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let states = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic);
        let graphics = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&sample)
            .depth_stencil_state(&depth)
            .color_blend_state(&blend)
            .dynamic_state(&states)
            .layout(self.graphics_layout)
            .render_pass(self.render_pass)
            .subpass(0)];
        // SAFETY: The shader modules, render pass and layout belong to this device. All
        // referenced pipeline state remains live until creation returns.
        match unsafe {
            device.create_graphics_pipelines(vk::PipelineCache::null(), &graphics, None)
        } {
            Ok(v) => self.graphics_pipeline = v[0],
            Err((partial, error)) => {
                for p in partial {
                    if p != vk::Pipeline::null() {
                        // SAFETY: Only non-null partial results of this failed creation are
                        // released. None were submitted or transferred to the owner.
                        unsafe { device.destroy_pipeline(p, None) }
                    }
                }
                return Err(error.into());
            }
        }
        Ok(())
    }

    pub(super) fn render_scene(&self, scene: &DrawScene) -> Result<SceneFrames> {
        // Parent validates the WHOLE math/conditioning/raw plan before new().
        // Repeat exact wire/resource validation here, before scene allocations.
        let validated = codec::validate_scene(scene)?;
        if self.scenes.get() >= MAX_SCENES {
            return Err("GPU013 scene count exceeds4 before allocation".into());
        }
        let planned = RAW_FRAME_BYTES
            .checked_mul(4)
            .ok_or("GPU013 frame budget overflow")?;
        let aggregate = self
            .aggregate_raw
            .get()
            .checked_add(planned)
            .ok_or("GPU013 aggregate overflow")?;
        if aggregate > MAX_RAW_BYTES {
            return Err("GPU013 raw output plan exceeds4MiB before allocation".into());
        }
        self.check_validation()?;
        let device = &self.owner.device;
        // SAFETY: The probe owns this live fence on this device. No concurrent reset or
        // destruction can occur during the bounded wait.
        unsafe {
            device.wait_for_fences(&[self.fence], true, FENCE_TIMEOUT_NS)?;
        }
        let prefixes = [
            self.storage_prefix,
            self.storage_prefix,
            self.storage_prefix,
            self.storage_prefix,
            GUARD_BYTES,
            GUARD_BYTES,
            self.uniform_prefix,
            0,
        ];
        let payloads = [
            16,
            scene.frames[0].palette.len(),
            scene.frames[0].vertices.len(),
            OUTPUT_CAPACITY_BYTES,
            scene.static_attrs.len(),
            scene.indices.len(),
            128,
            STAGING_BYTES,
        ];
        let mut logical = [0usize; 8];
        for i in 0..8 {
            logical[i] = prefixes[i]
                .checked_add(payloads[i])
                .and_then(|v| v.checked_add(if i == 7 { 0 } else { GUARD_BYTES }))
                .ok_or("GPU013 logical product overflow")?;
            if logical[i] as u64 > MAX_BUFFER_BYTES {
                return Err("GPU013 logical buffer bound before allocation".into());
            }
        }
        let usage = [
            vk::BufferUsageFlags::STORAGE_BUFFER,
            vk::BufferUsageFlags::STORAGE_BUFFER,
            vk::BufferUsageFlags::STORAGE_BUFFER,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::VERTEX_BUFFER,
            vk::BufferUsageFlags::VERTEX_BUFFER,
            vk::BufferUsageFlags::INDEX_BUFFER,
            vk::BufferUsageFlags::UNIFORM_BUFFER,
            vk::BufferUsageFlags::TRANSFER_DST,
        ];
        let buffers = (0..8)
            .map(|i| Buffer::new(self, logical[i] as u64, usage[i]))
            .collect::<Result<Vec<_>>>()?;
        let image = FrameImage::new(self, 64, 64)?;
        let readonly = [0usize, 1, 2, 4, 5, 6];
        let coherent = readonly.into_iter().all(|i| buffers[i].coherent);
        self.input_coherent
            .set(Some(self.input_coherent.get().unwrap_or(true) && coherent));
        let output_coherent = buffers[3].coherent && buffers[7].coherent;
        self.output_coherent.set(Some(
            self.output_coherent.get().unwrap_or(true) && output_coherent,
        ));
        let guarded = |bytes: &[u8], prefix: usize| {
            let mut out = vec![SENTINEL; prefix + bytes.len() + GUARD_BYTES];
            out[prefix..prefix + bytes.len()].copy_from_slice(bytes);
            out
        };
        // Immutable buffers are uploaded ONCE for this resource set. Only the
        // palette and defined output/staging initialization change per frame.
        let immutable = [
            (0, guarded(&scene.frames[0].header, prefixes[0])),
            (2, guarded(&scene.frames[0].vertices, prefixes[2])),
            (4, guarded(&scene.static_attrs, prefixes[4])),
            (5, guarded(&scene.indices, prefixes[5])),
            (6, guarded(&scene.uniform, prefixes[6])),
        ];
        for (i, bytes) in &immutable {
            buffers[*i].write(bytes)?;
        }
        let descriptor_position = buffers[3].buffer;
        let descriptor_offset = prefixes[3] as u64;
        let vertex_position = buffers[3].buffer;
        let vertex_offset = prefixes[3] as u64;
        assert_eq!(
            descriptor_position, vertex_position,
            "GPU013 compute output and VBO0 handle MUST be identical"
        );
        assert_eq!(
            descriptor_offset, vertex_offset,
            "GPU013 compute output and VBO0 byte offset MUST be identical"
        );
        assert!(
            usage[3].contains(
                vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::VERTEX_BUFFER
            )
        );
        let handles = buffers
            .iter()
            .map(|b| format!("{:016x}", b.buffer.as_raw()))
            .collect::<Vec<_>>();
        let identity = json!({
            "scene_resource_generation":self.scenes.get(),"scene":scene.name,
            "buffer_roles":["header","palette","source_vertices","computed_position","static_attributes","indices","graphics_uniform","staging"],
            "buffer_handles_hex":handles,"computed_position_allocation_hex":format!("{:016x}",buffers[3].memory.as_raw()),
            "descriptor_binding3_buffer_hex":format!("{:016x}",descriptor_position.as_raw()),
            "vertex_binding0_buffer_hex":format!("{:016x}",vertex_position.as_raw()),
            "descriptor_binding3_offset":descriptor_offset,"vertex_binding0_offset":vertex_offset,
            "same_buffer_and_offset_asserted":true,"dynamic_usage":"STORAGE_BUFFER|VERTEX_BUFFER",
            "image_handle_hex":format!("{:016x}",image.image.as_raw()),"framebuffer_handle_hex":format!("{:016x}",image.framebuffer.as_raw()),
            "compute_pipeline_hex":format!("{:016x}",self.compute_pipeline.as_raw()),"graphics_pipeline_hex":format!("{:016x}",self.graphics_pipeline.as_raw()),
            "allocation_replacement_between_frames":false,"host_position_substitution":false,
        });
        let allocations = buffers
            .iter()
            .map(|b| b.allocation_size)
            .chain([image.allocation_size])
            .collect::<Vec<_>>();
        let budget = json!({
            "payload_bytes_by_role":payloads,"logical_buffer_bytes_with_guards":logical,
            "prefix_bytes_by_role":prefixes,"buffer_memory_allocation_bytes":buffers.iter().map(|b|b.allocation_size).collect::<Vec<_>>(),
            "attachment_payload_bytes":IMAGE_BYTES,"attachment_memory_allocation_bytes":image.allocation_size,
            "simultaneously_live_explicit_memory_allocations":9,"simultaneously_live_explicit_allocation_bytes":allocations.iter().sum::<u64>(),
            "raw_acceptance_bytes_per_frame":RAW_FRAME_BYTES,"raw_acceptance_bytes_per_scene_including_repeats":planned,
            "staging_pass_stride":PASS_STRIDE,"staging_pass_payload_bytes":IMAGE_BYTES,"staging_pass_prefix_suffix_bytes":GUARD_BYTES,
            "input_roles":["header","palette","source_vertices","static_attributes","indices","graphics_uniform"],
            "input_payload_offsets":readonly.map(|i|prefixes[i]),"input_payload_lengths":readonly.map(|i|payloads[i]),
            "logical_buffer_limit_bytes":MAX_BUFFER_BYTES,"each_memory_allocation_limit_bytes":MAX_ALLOCATION_BYTES,
            "driver_internal_allocations_rss_not_bounded":true,
        });
        let mut frames = Vec::with_capacity(4);
        for frame_index in 0..4 {
            // The previous fence establishes prior vertex reads and transfers
            // finished before host palette/canary/staging updates.
            // SAFETY: The probe owns this live fence on this device. No concurrent reset or
            // destruction can occur during the bounded wait.
            unsafe {
                device.wait_for_fences(&[self.fence], true, FENCE_TIMEOUT_NS)?;
            }
            let pose_index = frame_index % 2;
            let pose = &scene.frames[pose_index];
            let palette_input = guarded(&pose.palette, prefixes[1]);
            buffers[1].write(&palette_input)?;
            let mut output_initial = vec![SENTINEL; logical[3]];
            output_initial[prefixes[3]..prefixes[3] + OUTPUT_CAPACITY_BYTES].fill(TAIL_SENTINEL);
            let active_bytes = validated.vertex_count * 16;
            for word in output_initial[prefixes[3]..prefixes[3] + active_bytes]
                .as_chunks_mut::<4>()
                .0
            {
                word.copy_from_slice(&ACTIVE_CANARY_WORD.to_le_bytes());
            }
            buffers[3].write(&output_initial)?;
            buffers[7].write(&vec![SENTINEL; STAGING_BYTES])?;
            let mut pending = PendingSubmission {
                device,
                queue: self.queue,
                armed: false,
                lost_during_cleanup: &self.owner.lost_during_cleanup,
            };
            // SAFETY: The preceding work is complete. This probe exclusively owns the fence,
            // command pool and all bound resources through submission and readback.
            unsafe {
                device.reset_fences(&[self.fence])?;
                device.reset_command_pool(self.command_pool, vk::CommandPoolResetFlags::empty())?;
                let infos = std::array::from_fn::<_, 4, _>(|i| {
                    [vk::DescriptorBufferInfo::default()
                        .buffer(buffers[i].buffer)
                        .offset(prefixes[i] as u64)
                        .range(payloads[i] as u64)]
                });
                assert_eq!(infos[3][0].buffer, vertex_position);
                assert_eq!(infos[3][0].offset, vertex_offset);
                let mut writes = (0..4)
                    .map(|i| {
                        vk::WriteDescriptorSet::default()
                            .dst_set(self.compute_set)
                            .dst_binding(i as u32)
                            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                            .buffer_info(&infos[i])
                    })
                    .collect::<Vec<_>>();
                let graphics_info = [vk::DescriptorBufferInfo::default()
                    .buffer(buffers[6].buffer)
                    .offset(prefixes[6] as u64)
                    .range(128)];
                writes.push(
                    vk::WriteDescriptorSet::default()
                        .dst_set(self.graphics_set)
                        .dst_binding(0)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .buffer_info(&graphics_info),
                );
                device.update_descriptor_sets(&writes, &[]);
                device.begin_command_buffer(
                    self.command,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )?;
                let destination = [
                    vk::AccessFlags::SHADER_READ,
                    vk::AccessFlags::SHADER_READ,
                    vk::AccessFlags::SHADER_READ,
                    vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
                    vk::AccessFlags::VERTEX_ATTRIBUTE_READ,
                    vk::AccessFlags::INDEX_READ,
                    vk::AccessFlags::UNIFORM_READ,
                    vk::AccessFlags::TRANSFER_WRITE,
                ];
                let to_device = std::array::from_fn::<_, 8, _>(|i| {
                    buffer_barrier(
                        buffers[i].buffer,
                        vk::AccessFlags::HOST_WRITE,
                        destination[i],
                    )
                });
                device.cmd_pipeline_barrier(
                    self.command,
                    vk::PipelineStageFlags::HOST,
                    vk::PipelineStageFlags::COMPUTE_SHADER
                        | vk::PipelineStageFlags::VERTEX_INPUT
                        | vk::PipelineStageFlags::VERTEX_SHADER
                        | vk::PipelineStageFlags::FRAGMENT_SHADER
                        | vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &to_device,
                    &[],
                );
                device.cmd_bind_pipeline(
                    self.command,
                    vk::PipelineBindPoint::COMPUTE,
                    self.compute_pipeline,
                );
                device.cmd_bind_descriptor_sets(
                    self.command,
                    vk::PipelineBindPoint::COMPUTE,
                    self.compute_layout,
                    0,
                    &[self.compute_set],
                    &[],
                );
                device.cmd_dispatch(
                    self.command,
                    (validated.vertex_count as u32).div_ceil(64),
                    1,
                    1,
                );
                // This exact SAME-buffer compute-write -> vertex-input-read
                // dependency is the consumption proof; fences/HOST barriers
                // and color transitions do not substitute for it.
                let to_vertex = [buffer_barrier(
                    descriptor_position,
                    vk::AccessFlags::SHADER_WRITE,
                    vk::AccessFlags::VERTEX_ATTRIBUTE_READ,
                )
                .offset(descriptor_offset)
                .size(OUTPUT_CAPACITY_BYTES as u64)];
                device.cmd_pipeline_barrier(
                    self.command,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::VERTEX_INPUT,
                    vk::DependencyFlags::empty(),
                    &[],
                    &to_vertex,
                    &[],
                );
                for mode in 0..3u32 {
                    let first = frame_index == 0 && mode == 0;
                    let old = if first {
                        vk::ImageLayout::UNDEFINED
                    } else {
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL
                    };
                    let source_stage = if first {
                        vk::PipelineStageFlags::TOP_OF_PIPE
                    } else {
                        vk::PipelineStageFlags::TRANSFER
                    };
                    let source_access = if first {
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
                            width: 64,
                            height: 64,
                        },
                    };
                    let clear = [vk::ClearValue {
                        color: vk::ClearColorValue {
                            float32: [-17.0, -19.0, -23.0, -29.0],
                        },
                    }];
                    let begin = vk::RenderPassBeginInfo::default()
                        .render_pass(self.render_pass)
                        .framebuffer(image.framebuffer)
                        .render_area(area)
                        .clear_values(&clear);
                    device.cmd_begin_render_pass(self.command, &begin, vk::SubpassContents::INLINE);
                    device.cmd_bind_pipeline(
                        self.command,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.graphics_pipeline,
                    );
                    device.cmd_bind_descriptor_sets(
                        self.command,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.graphics_layout,
                        0,
                        &[self.graphics_set],
                        &[],
                    );
                    device.cmd_set_viewport(
                        self.command,
                        0,
                        &[vk::Viewport {
                            x: 0.0,
                            y: 0.0,
                            width: 64.0,
                            height: 64.0,
                            min_depth: 0.0,
                            max_depth: 1.0,
                        }],
                    );
                    device.cmd_set_scissor(self.command, 0, &[area]);
                    let vertex_buffers = [vertex_position, buffers[4].buffer];
                    let vertex_offsets = [vertex_offset, prefixes[4] as u64];
                    assert_eq!(vertex_buffers[0], infos[3][0].buffer);
                    assert_eq!(vertex_offsets[0], infos[3][0].offset);
                    device.cmd_bind_vertex_buffers(
                        self.command,
                        0,
                        &vertex_buffers,
                        &vertex_offsets,
                    );
                    device.cmd_bind_index_buffer(
                        self.command,
                        buffers[5].buffer,
                        prefixes[5] as u64,
                        vk::IndexType::UINT32,
                    );
                    let mut push = [0u8; 16];
                    push[..4].copy_from_slice(&mode.to_le_bytes());
                    device.cmd_push_constants(
                        self.command,
                        self.graphics_layout,
                        vk::ShaderStageFlags::FRAGMENT,
                        0,
                        &push,
                    );
                    device.cmd_draw_indexed(
                        self.command,
                        (scene.indices.len() / 4) as u32,
                        1,
                        0,
                        0,
                        0,
                    );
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
                        .buffer_offset((mode as usize * PASS_STRIDE + GUARD_BYTES) as u64)
                        .image_subresource(
                            vk::ImageSubresourceLayers::default()
                                .aspect_mask(vk::ImageAspectFlags::COLOR)
                                .mip_level(0)
                                .base_array_layer(0)
                                .layer_count(1),
                        )
                        .image_extent(vk::Extent3D {
                            width: 64,
                            height: 64,
                            depth: 1,
                        })];
                    device.cmd_copy_image_to_buffer(
                        self.command,
                        image.image,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        buffers[7].buffer,
                        &region,
                    );
                }
                let source = [
                    vk::AccessFlags::SHADER_READ,
                    vk::AccessFlags::SHADER_READ,
                    vk::AccessFlags::SHADER_READ,
                    vk::AccessFlags::SHADER_WRITE | vk::AccessFlags::VERTEX_ATTRIBUTE_READ,
                    vk::AccessFlags::VERTEX_ATTRIBUTE_READ,
                    vk::AccessFlags::INDEX_READ,
                    vk::AccessFlags::UNIFORM_READ,
                    vk::AccessFlags::TRANSFER_WRITE,
                ];
                let to_host = std::array::from_fn::<_, 8, _>(|i| {
                    buffer_barrier(
                        buffers[i].buffer,
                        source[i],
                        vk::AccessFlags::HOST_READ | vk::AccessFlags::HOST_WRITE,
                    )
                });
                device.cmd_pipeline_barrier(
                    self.command,
                    vk::PipelineStageFlags::COMPUTE_SHADER
                        | vk::PipelineStageFlags::VERTEX_INPUT
                        | vk::PipelineStageFlags::VERTEX_SHADER
                        | vk::PipelineStageFlags::FRAGMENT_SHADER
                        | vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::HOST,
                    vk::DependencyFlags::empty(),
                    &[],
                    &to_host,
                    &[],
                );
                device.end_command_buffer(self.command)?;
                let commands = [self.command];
                let submits = [vk::SubmitInfo::default().command_buffers(&commands)];
                pending.armed = true;
                device.queue_submit(self.queue, &submits, self.fence)?;
                device.wait_for_fences(&[self.fence], true, FENCE_TIMEOUT_NS)?;
                pending.armed = false;
            }
            // ALL graphics passes/copies and fence completed. Only here is
            // computed position memory read by the host; it never feeds a VBO.
            // Read the complete actual frame before any integrity rejection so
            // a failure can retain the offending data, guards and inputs.
            let position = buffers[3].read()?;
            let staging = buffers[7].read()?;
            let mut input_guarded_bytes = Vec::with_capacity(6);
            for i in readonly {
                input_guarded_bytes.push(buffers[i].read()?);
            }
            let mut failures = Vec::new();
            let position_guards =
                check_output_guards(&position, prefixes[3], validated.vertex_count);
            if let Err(error) = position_guards {
                failures.push(format!("GPU013 position guard/tail: {error:?}"));
            }
            let staging_guards = check_image_guards(&staging);
            if let Err(error) = staging_guards {
                failures.push(format!("GPU013 staging guards: {error:?}"));
            }
            let mut input_unchanged = true;
            for (input_index, i) in readonly.into_iter().enumerate() {
                let expected = if i == 1 {
                    &palette_input
                } else {
                    &immutable
                        .iter()
                        .find(|(slot, _)| *slot == i)
                        .expect("immutable slot")
                        .1
                };
                if let Err(error) = check_input_bytes(&input_guarded_bytes[input_index], expected) {
                    input_unchanged = false;
                    failures.push(format!("GPU013 readonly input/guard slot{i}: {error:?}"));
                }
            }
            self.host_inspected.set(
                self.host_inspected
                    .get()
                    .checked_add(
                        position.len()
                            + staging.len()
                            + input_guarded_bytes.iter().map(Vec::len).sum::<usize>(),
                    )
                    .ok_or("GPU013 host byte charge overflow")?,
            );
            let images = std::array::from_fn(|mode| {
                staging[mode * PASS_STRIDE + GUARD_BYTES
                    ..mode * PASS_STRIDE + GUARD_BYTES + IMAGE_BYTES]
                    .to_vec()
            });
            let frame_budget = json!({
                "scene_resources":budget,"frame_index":frame_index,"pose_index":pose_index,
                "position_readback_after":"three indexed draws + image copies + dependencies + fence completion",
                "host_position_upload_between_dispatch_and_draw":false,"position_producing_dispatches_per_frame":1,
                "indexed_draws_per_frame":3,"index_count":scene.indices.len()/4,"instance_count":1,"vertex_offset":0,
                "dynamic_position_stride":16,"static_attribute_stride":32,
                "input_guarded_sha256":input_guarded_bytes.iter().map(|v|sha256(v)).collect::<Vec<_>>(),
                "position_capacity_sha256":sha256(&position[prefixes[3]..prefixes[3]+OUTPUT_CAPACITY_BYTES]),
                "position_guarded_sha256":sha256(&position),"staging_guarded_sha256":sha256(&staging),
            });
            let frame = Frame {
                positions_active: position[prefixes[3]..prefixes[3] + active_bytes].to_vec(),
                positions_capacity: position[prefixes[3]..prefixes[3] + OUTPUT_CAPACITY_BYTES]
                    .to_vec(),
                positions_guarded: position,
                images,
                staging_guarded_bytes: staging,
                input_guarded_bytes,
                input_payload_offsets: readonly.map(|i| prefixes[i]).to_vec(),
                guards_ok: position_guards.is_ok() && staging_guards.is_ok(),
                input_unchanged,
                budgets: frame_budget,
                resource_identity: identity.clone(),
            };
            if let Err(error) = self.check_validation() {
                failures.push(error.to_string());
            }
            if !failures.is_empty() {
                emit_completed_frame_failure(&scene.name, frame_index, &frame, &failures);
                return Err(failures.join("; ").into());
            }
            frames.push(frame);
        }
        let repeat = std::array::from_fn(|pose| {
            frames[pose].positions_guarded == frames[pose + 2].positions_guarded
                && frames[pose].images == frames[pose + 2].images
                && frames[pose].staging_guarded_bytes == frames[pose + 2].staging_guarded_bytes
                && frames[pose].input_guarded_bytes == frames[pose + 2].input_guarded_bytes
        });
        // A false repeat flag remains an acceptance failure in the parent, but
        // return all actual frames so both differing runs can be preserved.
        drop(image);
        drop(buffers);
        if let Err(error) = self.check_validation() {
            let failures = [format!("after scene resource teardown: {error}")];
            for (frame_index, frame) in frames.iter().enumerate() {
                emit_completed_frame_failure(&scene.name, frame_index, frame, &failures);
            }
            return Err(error);
        }
        self.scenes.set(self.scenes.get() + 1);
        self.frames.set(self.frames.get() + 4);
        self.aggregate_raw.set(aggregate);
        Ok(SceneFrames {
            frames,
            resource_identity: identity,
            budgets: budget,
            repeat_bit_identical: repeat,
        })
    }

    fn check_validation(&self) -> Result<()> {
        let errors = self.owner.instance.validation.errors.load(Ordering::SeqCst);
        if errors != 0 {
            return Err(format!("GPU013 Vulkan validation failure: {errors} errors; synchronization validation enabled").into());
        }
        Ok(())
    }
    fn metadata(&self) -> Value {
        let p = self.properties;
        let l = p.limits;
        let driver = p.driver_version;
        // SAFETY: Vulkan NUL-terminates device_name. The copied properties remain live for this
        // conversion.
        let name = unsafe { CStr::from_ptr(p.device_name.as_ptr()) }.to_string_lossy();
        let nvidia = (p.vendor_id == 0x10de).then(|| {
            format!(
                "{}.{}.{}.{}",
                driver >> 22,
                (driver >> 14) & 255,
                (driver >> 6) & 255,
                driver & 63
            )
        });
        let state = &self.owner.instance.validation;
        let messages = state.messages.lock().map(|v| v.clone()).unwrap_or_default();
        let core = json!({
            "device_name":name,"device_type":format!("{:?}",p.device_type),"vendor_id":p.vendor_id,"device_id":p.device_id,
            "device_api_version":p.api_version,"device_api":format!("{}.{}.{}",vk::api_version_major(p.api_version),vk::api_version_minor(p.api_version),vk::api_version_patch(p.api_version)),
            "driver_version_raw":driver,"nvidia_driver_version":nvidia,"queue_family":self.queue_family,"queue_flags":format!("{:?}",self.queue_flags),
            "validation_required":true,"validation_layer":"VK_LAYER_KHRONOS_validation","synchronization_validation":true,
            "validation_errors":state.errors.load(Ordering::SeqCst),"validation_warnings":state.warnings.load(Ordering::SeqCst),"validation_messages":messages,
            "optional_device_features_enabled":false,"shader_float16_enabled":false,"shader_float64_enabled":false,
        });
        let capabilities = json!({
            "combined_graphics_compute_queue":true,"sub_pixel_precision_bits":l.sub_pixel_precision_bits,"required_sub_pixel_precision_bits":8,
            "max_storage_buffer_range":l.max_storage_buffer_range,"max_uniform_buffer_range":l.max_uniform_buffer_range,
            "max_per_stage_resources":l.max_per_stage_resources,"max_per_stage_descriptor_storage_buffers":l.max_per_stage_descriptor_storage_buffers,
            "max_descriptor_set_storage_buffers":l.max_descriptor_set_storage_buffers,
            "max_compute_work_group_invocations":l.max_compute_work_group_invocations,"max_compute_work_group_size":l.max_compute_work_group_size,
            "max_compute_work_group_count":l.max_compute_work_group_count,"max_memory_allocation_count":l.max_memory_allocation_count,
            "maintenance3_max_memory_allocation_size":self.max_allocation,"maintenance3_max_per_set_descriptors":self.max_per_set_descriptors,
            "storage_alignment":l.min_storage_buffer_offset_alignment,"uniform_alignment":l.min_uniform_buffer_offset_alignment,
            "max_vertex_input_attributes":l.max_vertex_input_attributes,"max_vertex_input_bindings":l.max_vertex_input_bindings,
            "max_draw_indexed_index_value":l.max_draw_indexed_index_value,
        });
        let graphics_limits = json!({
            "max_vertex_input_binding_stride":l.max_vertex_input_binding_stride,"max_vertex_input_attribute_offset":l.max_vertex_input_attribute_offset,
            "max_vertex_output_components":l.max_vertex_output_components,"max_fragment_input_components":l.max_fragment_input_components,
            "max_push_constants_size":l.max_push_constants_size,"max_per_stage_descriptor_uniform_buffers":l.max_per_stage_descriptor_uniform_buffers,
            "max_descriptor_set_uniform_buffers":l.max_descriptor_set_uniform_buffers,
            "max_color_attachments":l.max_color_attachments,"max_fragment_output_attachments":l.max_fragment_output_attachments,
            "max_image_dimension2d":l.max_image_dimension2_d,"max_framebuffer_width":l.max_framebuffer_width,
            "max_framebuffer_height":l.max_framebuffer_height,"max_framebuffer_layers":l.max_framebuffer_layers,
            "framebuffer_color_sample_counts_raw":l.framebuffer_color_sample_counts.as_raw(),"max_viewports":l.max_viewports,
            "max_viewport_dimensions":l.max_viewport_dimensions,"viewport_bounds_range":l.viewport_bounds_range,
            "format_capabilities":self.format_witness,
        });
        let execution = json!({
            "scenes_completed":self.scenes.get(),"frames_completed":self.frames.get(),"compute_dispatches_completed":self.frames.get(),
            "indexed_draws_completed":self.frames.get()*3,"frames_per_scene":4,"passes_per_frame":3,
            "raw_acceptance_output_bytes":self.aggregate_raw.get(),"raw_output_limit_bytes":MAX_RAW_BYTES,
            "host_inspected_buffer_bytes_including_inputs_guards":self.host_inspected.get(),
            "host_input_coherent":self.input_coherent.get(),"host_output_coherent":self.output_coherent.get(),
            "noncoherent_path_executed":self.input_coherent.get()==Some(false)||self.output_coherent.get()==Some(false),
            "noncoherent_support":"whole-allocation map/flush/invalidate with offset0 and VK_WHOLE_SIZE","noncoherent_atom_size":l.non_coherent_atom_size,
            "fence_timeout_ns":FENCE_TIMEOUT_NS,"device_lost_during_cleanup":self.owner.lost_during_cleanup.get(),
            "logical_buffer_limit_bytes":MAX_BUFFER_BYTES,"each_allocation_limit_bytes":MAX_ALLOCATION_BYTES,
        });
        let drawing = json!({
            "same_output_vbo_handle_offset_asserted":true,
            "compute_to_vertex_dependency":"COMPUTE_SHADER/SHADER_WRITE -> VERTEX_INPUT/VERTEX_ATTRIBUTE_READ; same dynamic VkBuffer payload",
            "position_readback_after":"three indexed draws + image copies + dependencies + fence completion",
            "host_position_upload_between_dispatch_and_draw":false,
            "accepted_compute_spirv_loaded_unchanged":true,"compute_storage_header":"separate readonly16byte storage; notpushconstants",
            "format":"R32G32B32A32_SFLOAT","extent":[64,64],"sample_count":1,"blend_enabled":false,"cull_enabled":false,"depth_enabled":false,
            "position_stride":16,"static_stride":32,"index_type":"UINT32","viewport_height":"positive","naga_clip_y_flips":1,
            "per_pass_staging_guard_bytes_each":GUARD_BYTES,"staging_pass_stride":PASS_STRIDE,
        });
        let mut map = serde_json::Map::new();
        for group in [core, capabilities, graphics_limits, execution, drawing] {
            let Value::Object(object) = group else {
                unreachable!("literal metadata group")
            };
            map.extend(object);
        }
        Value::Object(map)
    }
    pub(super) fn finish(mut self) -> Result<Value> {
        self.destroy_children();
        self.owner.destroy();
        self.owner.instance.destroy();
        if self.owner.lost_during_cleanup.get() {
            return Err(
                "GPU013 device loss cleanup permitted destruction but calibration is FAILURE"
                    .into(),
            );
        }
        self.check_validation()?;
        Ok(self.metadata())
    }
    fn destroy_children(&mut self) {
        if !self.owner.alive {
            return;
        }
        // SAFETY: The probe has exclusive device access. Cleanup verifies completion or device
        // loss before retiring the owned Vulkan handles.
        unsafe {
            let d = &self.owner.device;
            cleanup_idle_or_abort(
                d.device_wait_idle(),
                "device_wait_idle before child destruction",
                &self.owner.lost_during_cleanup,
            );
            if self.fence != vk::Fence::null() {
                d.destroy_fence(self.fence, None);
                self.fence = vk::Fence::null();
            }
            if self.command_pool != vk::CommandPool::null() {
                d.destroy_command_pool(self.command_pool, None);
                self.command_pool = vk::CommandPool::null();
            }
            if self.descriptor_pool != vk::DescriptorPool::null() {
                d.destroy_descriptor_pool(self.descriptor_pool, None);
                self.descriptor_pool = vk::DescriptorPool::null();
            }
            if self.graphics_pipeline != vk::Pipeline::null() {
                d.destroy_pipeline(self.graphics_pipeline, None);
                self.graphics_pipeline = vk::Pipeline::null();
            }
            if self.compute_pipeline != vk::Pipeline::null() {
                d.destroy_pipeline(self.compute_pipeline, None);
                self.compute_pipeline = vk::Pipeline::null();
            }
            if self.graphics_layout != vk::PipelineLayout::null() {
                d.destroy_pipeline_layout(self.graphics_layout, None);
                self.graphics_layout = vk::PipelineLayout::null();
            }
            if self.compute_layout != vk::PipelineLayout::null() {
                d.destroy_pipeline_layout(self.compute_layout, None);
                self.compute_layout = vk::PipelineLayout::null();
            }
            if self.render_pass != vk::RenderPass::null() {
                d.destroy_render_pass(self.render_pass, None);
                self.render_pass = vk::RenderPass::null();
            }
            if self.graphics_descriptor_layout != vk::DescriptorSetLayout::null() {
                d.destroy_descriptor_set_layout(self.graphics_descriptor_layout, None);
                self.graphics_descriptor_layout = vk::DescriptorSetLayout::null();
            }
            if self.compute_descriptor_layout != vk::DescriptorSetLayout::null() {
                d.destroy_descriptor_set_layout(self.compute_descriptor_layout, None);
                self.compute_descriptor_layout = vk::DescriptorSetLayout::null();
            }
        }
    }
}
impl Drop for DrawProbe {
    fn drop(&mut self) {
        self.destroy_children();
    }
}

#[test]
fn gpu013_host_guards_reject_every_staging_pass_and_input_corruption() {
    let good = vec![SENTINEL; STAGING_BYTES];
    assert_eq!(check_image_guards(&good), Ok(()));
    for pass in 0..3 {
        let mut bad = good.clone();
        bad[pass * PASS_STRIDE] ^= 1;
        assert_eq!(check_image_guards(&bad), Err(GuardError::Prefix));
        let mut bad = good.clone();
        bad[pass * PASS_STRIDE + GUARD_BYTES + IMAGE_BYTES] ^= 1;
        assert_eq!(check_image_guards(&bad), Err(GuardError::Suffix));
    }
    assert_eq!(
        check_image_guards(&good[..good.len() - 1]),
        Err(GuardError::Length)
    );
    assert_eq!(check_input_bytes(&[1, 2, 3], &[1, 2, 3]), Ok(()));
    assert_eq!(
        check_input_bytes(&[1, 4, 3], &[1, 2, 3]),
        Err(GuardError::Input)
    );
    assert_eq!(
        check_input_bytes(&[1, 2], &[1, 2, 3]),
        Err(GuardError::Length)
    );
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
    fn new(probe: &'a DrawProbe, width: u32, height: u32) -> Result<Self> {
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
                    "GPU013 attachment requirements exceed bounded/device allocation limit".into(),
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
                .ok_or("GPU013 attachment lacks compatible memory type")?;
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
        // The later-declared pending guard drops first and establishes completion
        // before this resource can drop on any error path.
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
                "GPU013 cleanup: VK_ERROR_DEVICE_LOST at {operation}; lost-device destruction is allowed, but calibration must fail"
            );
        }
        Err(error) => {
            // Aborting is intentional: unwinding/returning here would run buffer
            // destructors without evidence that pending device accesses ended.
            // The fallible diagnostic cannot prevent the unconditional abort.
            let _ = writeln!(
                std::io::stderr(),
                "GPU013 fatal cleanup failure: {operation} returned {error:?}; completion is unknown, aborting before resource destruction"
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

#[test]
fn guarded_output_rejects_host_tail_guard_and_length_corruption() {
    let prefix = 256;
    let mut bytes = vec![SENTINEL; prefix + OUTPUT_CAPACITY_BYTES + GUARD_BYTES];
    bytes[prefix..prefix + OUTPUT_CAPACITY_BYTES].fill(TAIL_SENTINEL);
    // Transport decoding of active xyz/w is separate from tail/guard checks.
    bytes[prefix..prefix + 16].fill(0);
    assert_eq!(check_output_guards(&bytes, prefix, 1), Ok(()));
    let mut bad = bytes.clone();
    bad[0] ^= 1;
    assert_eq!(
        check_output_guards(&bad, prefix, 1),
        Err(GuardError::Prefix)
    );
    let mut bad = bytes.clone();
    bad[prefix + OUTPUT_CAPACITY_BYTES] ^= 1;
    assert_eq!(
        check_output_guards(&bad, prefix, 1),
        Err(GuardError::Suffix)
    );
    let mut bad = bytes.clone();
    bad[prefix + 16] ^= 1;
    assert_eq!(check_output_guards(&bad, prefix, 1), Err(GuardError::Tail));
    assert_eq!(
        check_output_guards(&bytes[..bytes.len() - 1], prefix, 1),
        Err(GuardError::Length)
    );
    assert_eq!(
        check_output_guards(&bytes, prefix, 0),
        Err(GuardError::Count)
    );
    assert_eq!(
        check_output_guards(&bytes, prefix, CAPACITY + 1),
        Err(GuardError::Count)
    );
    assert_eq!(
        check_output_guards(&bytes, usize::MAX, 1),
        Err(GuardError::Length)
    );
    // At full capacity there is no inactive tail to interpret as transport.
    bytes[prefix..prefix + OUTPUT_CAPACITY_BYTES].fill(0);
    assert_eq!(check_output_guards(&bytes, prefix, CAPACITY), Ok(()));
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
    fn new(probe: &'a DrawProbe, logical_size: u64, usage: vk::BufferUsageFlags) -> Result<Self> {
        if logical_size == 0 || logical_size > MAX_BUFFER_BYTES {
            return Err("GPU013 logical buffer budget exceeded".into());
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
                    "GPU013 memory requirements exceed bounded/device allocation limit".into(),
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
                    "GPU013 capability failure: storage buffer lacks host-visible memory type",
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
            return Err("GPU013 host write length mismatch".into());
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
