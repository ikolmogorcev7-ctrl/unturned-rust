//! Standalone, test-only compute device. No window, swapchain, game or renderer
//! scene resources are created. All host accesses follow explicit availability
//! barriers and fence completion. Allocation/descriptor budgets precede use.

use super::super::brdf_probe_contract::{
    HEADER_BYTES, MAX_INPUT_BYTES, MAX_READBACK_BYTES, ProbeHeader, WORKGROUP_SIZE,
};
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
const MAX_BUFFER_BYTES: u64 = 128 * 1024;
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
            let _ = writeln!(std::io::stderr(), "GPU010 Vulkan {severity:?}: {message}");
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
            return Err("GPU010 capability failure: Vulkan 1.1 loader required".into());
        }
        // SAFETY: The Entry owns the loader. Enumeration uses ash-owned output storage.
        let layers = unsafe { entry.enumerate_instance_layer_properties()? };
        let has_layer = layers.iter().any(|layer| {
            // SAFETY: Vulkan layer_name is a fixed, null-terminated array.
            unsafe { CStr::from_ptr(layer.layer_name.as_ptr()) == VALIDATION_LAYER }
        });
        if !has_layer {
            return Err(
                "GPU010 validation unavailable: VK_LAYER_KHRONOS_validation required".into(),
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
                    format!("GPU010 validation extension unavailable: {required:?}").into(),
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
            .application_name(c"GPU010 BRDF numeric probe")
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
            // SAFETY: ComputeProbe destroys child handles after waiting idle.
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

pub(super) struct Dispatch {
    pub active_bytes: Vec<u8>,
    pub guards_ok: bool,
    pub input_unchanged: bool,
    pub untouched_tail_bytes: usize,
    pub prefix_guard_bytes: usize,
    pub suffix_guard_bytes: usize,
}

/// Cell fields intentionally make this owner !Sync. Queue/command pool/fence
/// external synchronization is therefore enforced by the safe single-owner API.
pub(super) struct ComputeProbe {
    owner: DeviceOwner,
    properties: vk::PhysicalDeviceProperties,
    memory: vk::PhysicalDeviceMemoryProperties,
    max_allocation: u64,
    queue_family: u32,
    queue_flags: vk::QueueFlags,
    queue: vk::Queue,
    prefix: usize,
    descriptor_layout: vk::DescriptorSetLayout,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    descriptor_pool: vk::DescriptorPool,
    descriptor_set: vk::DescriptorSet,
    command_pool: vk::CommandPool,
    command: vk::CommandBuffer,
    fence: vk::Fence,
    input_coherent: Cell<Option<bool>>,
    output_coherent: Cell<Option<bool>>,
    dispatches: Cell<usize>,
}

fn validate_limits(limits: &vk::PhysicalDeviceLimits) -> Result<usize> {
    if limits.max_storage_buffer_range < MAX_READBACK_BYTES as u32
        || limits.max_push_constants_size < HEADER_BYTES as u32
        || limits.max_compute_work_group_invocations < WORKGROUP_SIZE
        || limits.max_compute_work_group_size[0] < WORKGROUP_SIZE
        || limits.max_compute_work_group_size[1..].contains(&0)
        || limits.max_compute_work_group_count.contains(&0)
        || limits.max_bound_descriptor_sets < 1
        || limits.max_per_stage_descriptor_storage_buffers < 2
        || limits.max_descriptor_set_storage_buffers < 2
        || limits.max_per_stage_resources < 2
        || limits.max_memory_allocation_count < 2
    {
        return Err(
            "GPU010 capability failure: compute/storage/push/descriptor limits insufficient".into(),
        );
    }
    let alignment = limits.min_storage_buffer_offset_alignment;
    if !alignment.is_power_of_two() || alignment > 65536 {
        return Err("GPU010 capability failure: unsupported storage offset alignment".into());
    }
    let prefix = (GUARD_BYTES as u64).div_ceil(alignment) * alignment;
    if prefix + MAX_READBACK_BYTES as u64 + GUARD_BYTES as u64 > MAX_BUFFER_BYTES {
        return Err("GPU010 buffer budget exceeded before allocation".into());
    }
    Ok(prefix as usize)
}

impl ComputeProbe {
    pub(super) fn new() -> Result<Self> {
        let instance = InstanceOwner::new()?;
        // SAFETY: The probe holds the live instance owning every returned physical device.
        let physical_devices = unsafe { instance.instance.enumerate_physical_devices()? };
        let mut candidates = Vec::new();
        for physical in physical_devices {
            // SAFETY: This physical handle was just enumerated on the same live instance.
            let properties = unsafe { instance.instance.get_physical_device_properties(physical) };
            if properties.api_version < vk::API_VERSION_1_1 {
                continue;
            }
            let Ok(prefix) = validate_limits(&properties.limits) else {
                continue;
            };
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
                    family.queue_count > 0 && family.queue_flags.contains(vk::QueueFlags::COMPUTE)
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
                || maintenance.max_per_set_descriptors < 2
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
                prefix,
                maintenance.max_memory_allocation_size,
            ));
        }
        candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.0));
        let Some((_, physical, properties, memory, family, queue_flags, prefix, max_allocation)) =
            candidates.into_iter().next()
        else {
            return Err("GPU010 capability failure: no Vulkan1.1 compute device with bounded host-visible storage".into());
        };
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&priorities)];
        // No optional device features/extensions (in particular no shaderFloat16).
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
            prefix,
            descriptor_layout: vk::DescriptorSetLayout::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            descriptor_set: vk::DescriptorSet::null(),
            command_pool: vk::CommandPool::null(),
            command: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            input_coherent: Cell::new(None),
            output_coherent: Cell::new(None),
            dispatches: Cell::new(0),
        };
        probe.initialize()?;
        probe.check_validation()?;
        Ok(probe)
    }

    fn initialize(&mut self) -> Result<()> {
        let device = &self.owner.device;
        let bindings = [0, 1].map(|binding| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE)
        });
        // SAFETY: all description arrays live through their calls. Null handles
        // in self make every partial initialization path destructible.
        unsafe {
            self.descriptor_layout = device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let sets = [self.descriptor_layout];
            let push = [vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::COMPUTE)
                .offset(0)
                .size(HEADER_BYTES as u32)];
            self.pipeline_layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&sets)
                    .push_constant_ranges(&push),
                None,
            )?;
            let code = ash::util::read_spv(&mut std::io::Cursor::new(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/brdf_probe_cs_main.spv"
            ))))?;
            let module = device
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::COMPUTE)
                .module(module)
                .name(c"cs_main");
            let create = [vk::ComputePipelineCreateInfo::default()
                .stage(stage)
                .layout(self.pipeline_layout)];
            let result = device.create_compute_pipelines(vk::PipelineCache::null(), &create, None);
            device.destroy_shader_module(module, None);
            match result {
                Ok(pipelines) => self.pipeline = pipelines[0],
                Err((partial, error)) => {
                    for pipeline in partial {
                        if pipeline != vk::Pipeline::null() {
                            device.destroy_pipeline(pipeline, None);
                        }
                    }
                    return Err(error.into());
                }
            }
            let sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(2)];
            self.descriptor_pool = device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )?;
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
        Ok(())
    }

    pub(super) fn dispatch(&self, bytes: &[u8; HEADER_BYTES], input: &[u8]) -> Result<Dispatch> {
        let header = ProbeHeader::from_bytes(bytes)?;
        if input.len() != header.input_byte_len() {
            return Err(
                "GPU010 malformed input: packed byte length differs from root header".into(),
            );
        }
        self.check_validation()?;
        // Checked static limits, exact wire count and bounded logical lengths all
        // precede allocations. The full64-case descriptors make count-tail checks
        // independent of robust descriptor out-of-bounds behavior.
        let input_length = self.prefix + MAX_INPUT_BYTES + GUARD_BYTES;
        let output_length = self.prefix + MAX_READBACK_BYTES + GUARD_BYTES;
        let input_buffer = Buffer::new(self, input_length as u64)?;
        let output_buffer = Buffer::new(self, output_length as u64)?;
        self.input_coherent.set(Some(input_buffer.coherent));
        self.output_coherent.set(Some(output_buffer.coherent));
        let mut expected_input = vec![SENTINEL; input_length];
        expected_input[self.prefix..self.prefix + input.len()].copy_from_slice(input);
        input_buffer.write(&expected_input)?;
        output_buffer.write(&vec![SENTINEL; output_length])?;
        let device = &self.owner.device;
        // A guard waits the queue idle on any post-submit early return, before
        // buffers drop. Successful fence completion disarms it.
        let mut submitted = PendingSubmission {
            device,
            queue: self.queue,
            armed: false,
            lost_during_cleanup: &self.owner.lost_during_cleanup,
        };
        // SAFETY: this !Sync owner serializes queue/pool/descriptor access. All
        // referenced handles remain live until fence completion or the error
        // guard's queue-idle wait. Buffer ranges/push/workgroups were prechecked.
        unsafe {
            device.reset_fences(&[self.fence])?;
            device.reset_command_pool(self.command_pool, vk::CommandPoolResetFlags::empty())?;
            let input_info = [vk::DescriptorBufferInfo::default()
                .buffer(input_buffer.buffer)
                .offset(self.prefix as u64)
                .range(MAX_INPUT_BYTES as u64)];
            let output_info = [vk::DescriptorBufferInfo::default()
                .buffer(output_buffer.buffer)
                .offset(self.prefix as u64)
                .range(MAX_READBACK_BYTES as u64)];
            let writes = [
                vk::WriteDescriptorSet::default()
                    .dst_set(self.descriptor_set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&input_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(self.descriptor_set)
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&output_info),
            ];
            device.update_descriptor_sets(&writes, &[]);
            device.begin_command_buffer(
                self.command,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let to_compute = [
                buffer_barrier(
                    input_buffer.buffer,
                    vk::AccessFlags::HOST_WRITE,
                    vk::AccessFlags::SHADER_READ,
                ),
                buffer_barrier(
                    output_buffer.buffer,
                    vk::AccessFlags::HOST_WRITE,
                    vk::AccessFlags::SHADER_WRITE,
                ),
            ];
            device.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::HOST,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &to_compute,
                &[],
            );
            device.cmd_bind_pipeline(self.command, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            device.cmd_bind_descriptor_sets(
                self.command,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline_layout,
                0,
                &[self.descriptor_set],
                &[],
            );
            device.cmd_push_constants(
                self.command,
                self.pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                bytes,
            );
            device.cmd_dispatch(self.command, header.workgroups_x(), 1, 1);
            let to_host = [
                buffer_barrier(
                    output_buffer.buffer,
                    vk::AccessFlags::SHADER_WRITE,
                    vk::AccessFlags::HOST_READ,
                ),
                buffer_barrier(
                    input_buffer.buffer,
                    vk::AccessFlags::SHADER_READ,
                    vk::AccessFlags::HOST_READ,
                ),
            ];
            device.cmd_pipeline_barrier(
                self.command,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[],
                &to_host,
                &[],
            );
            device.end_command_buffer(self.command)?;
            let commands = [self.command];
            let submit = [vk::SubmitInfo::default().command_buffers(&commands)];
            submitted.armed = true;
            device.queue_submit(self.queue, &submit, self.fence)?;
            device.wait_for_fences(&[self.fence], true, FENCE_TIMEOUT_NS)?;
            submitted.armed = false;
        }
        // No host mapping/read or invalidate occurs before the fence above.
        let output = output_buffer.read()?;
        let after_input = input_buffer.read()?;
        let end = self.prefix + header.output_byte_len();
        if output[..self.prefix].iter().any(|&b| b != SENTINEL) {
            return Err("GPU010 guard failure: output prefix changed".into());
        }
        if output[end..self.prefix + MAX_READBACK_BYTES]
            .iter()
            .any(|&b| b != SENTINEL)
        {
            return Err("GPU010 guard failure: invocation>=count wrote output tail".into());
        }
        if output[self.prefix + MAX_READBACK_BYTES..]
            .iter()
            .any(|&b| b != SENTINEL)
        {
            return Err("GPU010 guard failure: output suffix changed".into());
        }
        if after_input != expected_input {
            return Err("GPU010 guard failure: readonly input or its guards changed".into());
        }
        let active_bytes = output[self.prefix..end].to_vec();
        drop(output_buffer);
        drop(input_buffer);
        self.check_validation()?;
        self.dispatches.set(self.dispatches.get() + 1);
        Ok(Dispatch {
            active_bytes,
            guards_ok: true,
            input_unchanged: true,
            untouched_tail_bytes: MAX_READBACK_BYTES - header.output_byte_len(),
            prefix_guard_bytes: self.prefix,
            suffix_guard_bytes: GUARD_BYTES,
        })
    }

    fn check_validation(&self) -> Result<()> {
        let errors = self.owner.instance.validation.errors.load(Ordering::SeqCst);
        if errors != 0 {
            return Err(format!("GPU010 Vulkan validation failure: {errors} errors (synchronization validation enabled)").into());
        }
        Ok(())
    }

    pub(super) fn metadata(&self) -> Value {
        let properties = self.properties;
        // SAFETY: Vulkan guarantees null-terminated device_name.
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
            "device_name": name, "device_type": format!("{:?}", properties.device_type),
            "vendor_id": properties.vendor_id, "device_id": properties.device_id,
            "device_api_version": properties.api_version,
            "device_api": format!("{}.{}.{}", vk::api_version_major(properties.api_version),
                vk::api_version_minor(properties.api_version), vk::api_version_patch(properties.api_version)),
            "driver_version_raw": driver, "nvidia_driver_version": nvidia,
            "queue_family": self.queue_family, "queue_flags": format!("{:?}", self.queue_flags),
            "validation_layer": "VK_LAYER_KHRONOS_validation", "validation_required": true,
            "synchronization_validation": true, "validation_errors": state.errors.load(Ordering::SeqCst),
            "validation_warnings": state.warnings.load(Ordering::SeqCst), "validation_messages": messages,
            "shader_float16_enabled": false, "optional_device_features_enabled": false,
            "host_input_coherent": self.input_coherent.get(), "host_output_coherent": self.output_coherent.get(),
            "noncoherent_path_executed": self.input_coherent.get() == Some(false) || self.output_coherent.get() == Some(false),
            "noncoherent_support": "whole-allocation map/flush/invalidate with offset0 and VK_WHOLE_SIZE",
            "noncoherent_atom_size": properties.limits.non_coherent_atom_size,
            "storage_offset_alignment": properties.limits.min_storage_buffer_offset_alignment,
            "prefix_guard_bytes": self.prefix, "suffix_guard_bytes": GUARD_BYTES,
            "input_storage_capacity_bytes": MAX_INPUT_BYTES, "output_storage_capacity_bytes": MAX_READBACK_BYTES,
            "dispatches_completed": self.dispatches.get(), "host_read_after": "compute->host barrier + fence completion + invalidate when noncoherent",
            "fence_timeout_ns": FENCE_TIMEOUT_NS,
            "device_lost_during_cleanup": self.owner.lost_during_cleanup.get(),
        })
    }

    /// Validate teardown as well as dispatch. Drop remains a cleanup fallback on
    /// every error path; successful test code should call finish explicitly.
    pub(super) fn finish(mut self) -> Result<Value> {
        self.destroy_children();
        self.owner.destroy();
        self.owner.instance.destroy();
        if self.owner.lost_during_cleanup.get() {
            return Err("GPU010 cleanup failure: VK_ERROR_DEVICE_LOST; lost-device destruction was permitted, calibration is not PASS".into());
        }
        self.check_validation()?;
        Ok(self.metadata())
    }

    fn destroy_children(&mut self) {
        if !self.owner.alive {
            return;
        }
        // SAFETY: all dispatch-local buffers have dropped after completion; wait
        // idle also covers errors. Child handles are destroyed before their owner.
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
impl Drop for ComputeProbe {
    fn drop(&mut self) {
        self.destroy_children();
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
                "GPU010 cleanup: VK_ERROR_DEVICE_LOST at {operation}; lost-device destruction is allowed, but calibration must fail"
            );
        }
        Err(error) => {
            // Aborting is intentional: unwinding/returning here would run buffer
            // destructors without evidence that pending device accesses ended.
            // The fallible diagnostic cannot prevent the unconditional abort.
            let _ = writeln!(
                std::io::stderr(),
                "GPU010 fatal cleanup failure: {operation} returned {error:?}; completion is unknown, aborting before resource destruction"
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
    fn new(probe: &'a ComputeProbe, logical_size: u64) -> Result<Self> {
        if logical_size == 0 || logical_size > MAX_BUFFER_BYTES {
            return Err("GPU010 logical buffer budget exceeded".into());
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
                    .usage(vk::BufferUsageFlags::STORAGE_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let requirements = buffer.device.get_buffer_memory_requirements(buffer.buffer);
            if requirements.size > MAX_ALLOCATION_BYTES || requirements.size > probe.max_allocation
            {
                return Err(
                    "GPU010 memory requirements exceed bounded/device allocation limit".into(),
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
                    "GPU010 capability failure: storage buffer lacks host-visible memory type",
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
            return Err("GPU010 host write length mismatch".into());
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
