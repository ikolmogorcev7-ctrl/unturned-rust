//! Standalone, test-only compute device. No window, swapchain, game or renderer
//! scene resources are created. All host accesses follow explicit availability
//! barriers and fence completion. Allocation/descriptor budgets precede use.

use super::codec::{
    self, CAPACITY, HEADER_BYTES, MAX_FIXTURES, MAX_PALETTE,
    MAX_READBACK_BYTES as MAX_AGGREGATE_READBACK_BYTES, OUTPUT_BYTES as OUTPUT_CAPACITY_BYTES,
    PALETTE_STRIDE, VERTEX_STRIDE,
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
const MAX_BUFFER_BYTES: u64 = 256 * 1024;
const MAX_PALETTE_BYTES: usize = MAX_PALETTE * PALETTE_STRIDE;
const MAX_VERTEX_BYTES: usize = CAPACITY * VERTEX_STRIDE;
const WORKGROUP_SIZE: u32 = 64;
const MAX_DISPATCHES: usize = MAX_FIXTURES * 2;
pub(super) const ACTIVE_CANARY_WORD: u32 = 0x7fc01234;
pub(super) const TAIL_SENTINEL: u8 = 0x6b;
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
            let _ = writeln!(std::io::stderr(), "GPU012 Vulkan {severity:?}: {message}");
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
            return Err("GPU012 capability failure: Vulkan 1.1 loader required".into());
        }
        // SAFETY: The Entry owns the loader. Enumeration uses ash-owned output storage.
        let layers = unsafe { entry.enumerate_instance_layer_properties()? };
        let has_layer = layers.iter().any(|layer| {
            // SAFETY: Vulkan layer_name is a fixed, null-terminated array.
            unsafe { CStr::from_ptr(layer.layer_name.as_ptr()) == VALIDATION_LAYER }
        });
        if !has_layer {
            return Err(
                "GPU012 validation unavailable: VK_LAYER_KHRONOS_validation required".into(),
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
                    format!("GPU012 validation extension unavailable: {required:?}").into(),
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
            .application_name(c"GPU012 position skinning probe")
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
            // SAFETY: SkinProbe destroys child handles after waiting idle.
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

/// Complete guarded output is retained so repeat/fault checks do not silently
/// ignore capacity tail or bytes outside descriptor ranges.
pub(super) struct Dispatch {
    pub active_bytes: Vec<u8>,
    pub output_capacity_bytes: Vec<u8>,
    pub guarded_output_bytes: Vec<u8>,
    pub guards_ok: bool,
    pub input_unchanged: bool,
    pub untouched_tail_bytes: usize,
    pub prefix_guard_bytes: usize,
    pub suffix_guard_bytes: usize,
    pub budgets: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GuardError {
    Length,
    Count,
    Prefix,
    Suffix,
    Tail,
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

/// Cell fields intentionally make this owner !Sync. Queue/command pool/fence
/// external synchronization is therefore enforced by the safe single-owner API.
pub(super) struct SkinProbe {
    owner: DeviceOwner,
    properties: vk::PhysicalDeviceProperties,
    memory: vk::PhysicalDeviceMemoryProperties,
    max_allocation: u64,
    max_per_set_descriptors: u32,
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
    aggregate_readback: Cell<usize>,
}

fn validate_limits(limits: &vk::PhysicalDeviceLimits) -> Result<usize> {
    if limits.max_storage_buffer_range < MAX_VERTEX_BYTES as u32
        || limits.max_compute_work_group_invocations < WORKGROUP_SIZE
        || limits.max_compute_work_group_size[0] < WORKGROUP_SIZE
        || limits.max_compute_work_group_size[1..].contains(&0)
        || limits.max_compute_work_group_count[0] < 16
        || limits.max_compute_work_group_count[1..].contains(&0)
        || limits.max_bound_descriptor_sets < 1
        || limits.max_per_stage_descriptor_storage_buffers < 4
        || limits.max_descriptor_set_storage_buffers < 4
        || limits.max_per_stage_resources < 4
        || limits.max_memory_allocation_count < 4
    {
        return Err("GPU012 capability failure: compute64/group16/four-storage/descriptor/allocation limits insufficient".into());
    }
    let alignment = limits.min_storage_buffer_offset_alignment;
    if !alignment.is_power_of_two() || alignment > 65536 {
        return Err("GPU012 capability failure: unsupported storage offset alignment".into());
    }
    let prefix = (GUARD_BYTES as u64).div_ceil(alignment) * alignment;
    for payload in [
        HEADER_BYTES,
        MAX_PALETTE_BYTES,
        MAX_VERTEX_BYTES,
        OUTPUT_CAPACITY_BYTES,
    ] {
        if prefix + payload as u64 + GUARD_BYTES as u64 > MAX_BUFFER_BYTES {
            return Err("GPU012 logical buffer budget exceeded before allocation".into());
        }
    }
    Ok(prefix as usize)
}

impl SkinProbe {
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
                || maintenance.max_per_set_descriptors < 4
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
                maintenance.max_per_set_descriptors,
            ));
        }
        candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.0));
        let Some((
            _,
            physical,
            properties,
            memory,
            family,
            queue_flags,
            prefix,
            max_allocation,
            max_per_set_descriptors,
        )) = candidates.into_iter().next()
        else {
            return Err("GPU012 capability failure: no Vulkan1.1 compute device with bounded host-visible storage".into());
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
            max_per_set_descriptors,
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
            aggregate_readback: Cell::new(0),
        };
        probe.initialize()?;
        probe.check_validation()?;
        Ok(probe)
    }

    fn initialize(&mut self) -> Result<()> {
        let device = &self.owner.device;
        let bindings = [0, 1, 2, 3].map(|binding| {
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
            self.pipeline_layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&sets),
                None,
            )?;
            let code = ash::util::read_spv(&mut std::io::Cursor::new(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/skin_probe_cs_main.spv"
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
                .descriptor_count(4)];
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

    pub(super) fn dispatch(
        &self,
        header: &[u8; HEADER_BYTES],
        palette: &[u8],
        vertices: &[u8],
    ) -> Result<Dispatch> {
        // The parent preflights the complete fixture plan before new(). Repeat
        // full raw/domain validation here before any dispatch-local allocation.
        let validated = codec::validate(header, palette, vertices)
            .map_err(|error| format!("GPU012 raw input failed before allocation: {error}"))?;
        let vertex_count = validated.vertex_count;
        let palette_count = validated.palette_count;
        if self.dispatches.get() >= MAX_DISPATCHES {
            return Err("GPU012 at most16fixtures twice: dispatch count limit".into());
        }
        let aggregate = self
            .aggregate_readback
            .get()
            .checked_add(OUTPUT_CAPACITY_BYTES)
            .ok_or("GPU012 aggregate readback overflow")?;
        if aggregate > MAX_AGGREGATE_READBACK_BYTES {
            return Err("GPU012 aggregate full-capacity readback exceeds4MiB".into());
        }
        let payload_lengths = [
            HEADER_BYTES,
            palette.len(),
            vertices.len(),
            OUTPUT_CAPACITY_BYTES,
        ];
        let mut logical_sizes = [0usize; 4];
        for (size, payload) in logical_sizes.iter_mut().zip(payload_lengths) {
            *size = self
                .prefix
                .checked_add(payload)
                .and_then(|v| v.checked_add(GUARD_BYTES))
                .ok_or("GPU012 guarded logical buffer overflow")?;
            if *size as u64 > MAX_BUFFER_BYTES {
                return Err("GPU012 guarded logical buffer limit before allocation".into());
            }
        }
        self.check_validation()?;
        let buffers = logical_sizes
            .into_iter()
            .map(|size| Buffer::new(self, size as u64))
            .collect::<Result<Vec<_>>>()?;
        let coherent = buffers[..3].iter().all(|buffer| buffer.coherent);
        self.input_coherent
            .set(Some(self.input_coherent.get().unwrap_or(true) && coherent));
        self.output_coherent.set(Some(
            self.output_coherent.get().unwrap_or(true) && buffers[3].coherent,
        ));
        let expected_inputs: Vec<Vec<u8>> = [header.as_slice(), palette, vertices]
            .into_iter()
            .map(|payload| {
                let mut guarded = vec![SENTINEL; self.prefix + payload.len() + GUARD_BYTES];
                guarded[self.prefix..self.prefix + payload.len()].copy_from_slice(payload);
                guarded
            })
            .collect();
        for (buffer, bytes) in buffers.iter().zip(&expected_inputs) {
            buffer.write(bytes)?;
        }
        let mut expected_output = vec![SENTINEL; logical_sizes[3]];
        expected_output[self.prefix..self.prefix + OUTPUT_CAPACITY_BYTES].fill(TAIL_SENTINEL);
        let active_length = vertex_count
            .checked_mul(16)
            .ok_or("GPU012 active readback overflow")?;
        for word in expected_output[self.prefix..self.prefix + active_length]
            .as_chunks_mut::<4>()
            .0
        {
            word.copy_from_slice(&ACTIVE_CANARY_WORD.to_le_bytes());
        }
        buffers[3].write(&expected_output)?;
        let device = &self.owner.device;
        // Declared after every referenced buffer so an error waits completion
        // before any of those buffers can be destroyed.
        let mut submitted = PendingSubmission {
            device,
            queue: self.queue,
            armed: false,
            lost_during_cleanup: &self.owner.lost_during_cleanup,
        };
        // SAFETY: The preceding work is complete. This probe exclusively owns the fence, command
        // pool and all bound resources through submission and readback.
        unsafe {
            device.reset_fences(&[self.fence])?;
            device.reset_command_pool(self.command_pool, vk::CommandPoolResetFlags::empty())?;
            let infos = std::array::from_fn::<_, 4, _>(|i| {
                [vk::DescriptorBufferInfo::default()
                    .buffer(buffers[i].buffer)
                    .offset(self.prefix as u64)
                    .range(payload_lengths[i] as u64)]
            });
            let writes = std::array::from_fn::<_, 4, _>(|i| {
                vk::WriteDescriptorSet::default()
                    .dst_set(self.descriptor_set)
                    .dst_binding(i as u32)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&infos[i])
            });
            device.update_descriptor_sets(&writes, &[]);
            device.begin_command_buffer(
                self.command,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let to_compute = std::array::from_fn::<_, 4, _>(|i| {
                buffer_barrier(
                    buffers[i].buffer,
                    vk::AccessFlags::HOST_WRITE,
                    if i == 3 {
                        vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE
                    } else {
                        vk::AccessFlags::SHADER_READ
                    },
                )
            });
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
            device.cmd_dispatch(
                self.command,
                (vertex_count as u32).div_ceil(WORKGROUP_SIZE),
                1,
                1,
            );
            let to_host = std::array::from_fn::<_, 4, _>(|i| {
                buffer_barrier(
                    buffers[i].buffer,
                    if i == 3 {
                        vk::AccessFlags::SHADER_WRITE
                    } else {
                        vk::AccessFlags::SHADER_READ
                    },
                    vk::AccessFlags::HOST_READ,
                )
            });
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
            let submits = [vk::SubmitInfo::default().command_buffers(&commands)];
            submitted.armed = true;
            device.queue_submit(self.queue, &submits, self.fence)?;
            device.wait_for_fences(&[self.fence], true, FENCE_TIMEOUT_NS)?;
            submitted.armed = false;
        }
        // Host mapping/invalidation/readback follows the explicit dependencies
        // and completed fence. Full readonly payloads INCLUDING guards match.
        for (buffer, expected) in buffers.iter().zip(&expected_inputs) {
            if buffer.read()? != *expected {
                return Err(
                    "GPU012 input/guard failure: header,palette or vertices changed".into(),
                );
            }
        }
        let output = buffers[3].read()?;
        check_output_guards(&output, self.prefix, vertex_count)
            .map_err(|error| format!("GPU012 readback guard/tail failure: {error:?}"))?;
        let budgets = json!({
            "header_payload_bytes":HEADER_BYTES,"palette_payload_bytes":palette.len(),
            "vertex_payload_bytes":vertices.len(),"output_capacity_bytes":OUTPUT_CAPACITY_BYTES,
            "active_output_bytes":active_length,"tail_bytes":OUTPUT_CAPACITY_BYTES-active_length,
            "payload_total_bytes":payload_lengths.iter().sum::<usize>(),
            "logical_bytes_with_guards":logical_sizes,"descriptor_offset_bytes":self.prefix,
            "prefix_guard_bytes_each":self.prefix,"suffix_guard_bytes_each":GUARD_BYTES,
            "memory_allocation_bytes":buffers.iter().map(|b|b.allocation_size).collect::<Vec<_>>(),
            "memory_allocation_total_bytes":buffers.iter().map(|b|b.allocation_size).sum::<u64>(),
            "logical_buffer_limit_bytes":MAX_BUFFER_BYTES,"each_allocation_limit_bytes":MAX_ALLOCATION_BYTES,
            "driver_internal_allocations_rss_not_bounded":true,
            "vertex_count":vertex_count,"palette_count":palette_count,
            "workgroups_x":(vertex_count as u32).div_ceil(WORKGROUP_SIZE),
            "quiet_nan_active_initialization_word":"7fc01234", "tail_initialization_byte":"6b", "guard_initialization_byte":"a5",
        });
        let active_bytes = output[self.prefix..self.prefix + active_length].to_vec();
        let output_capacity_bytes =
            output[self.prefix..self.prefix + OUTPUT_CAPACITY_BYTES].to_vec();
        drop(buffers);
        self.check_validation()?;
        self.dispatches.set(self.dispatches.get() + 1);
        self.aggregate_readback.set(aggregate);
        Ok(Dispatch {
            active_bytes,
            output_capacity_bytes,
            guarded_output_bytes: output,
            guards_ok: true,
            input_unchanged: true,
            untouched_tail_bytes: OUTPUT_CAPACITY_BYTES - active_length,
            prefix_guard_bytes: self.prefix,
            suffix_guard_bytes: GUARD_BYTES,
            budgets,
        })
    }

    fn check_validation(&self) -> Result<()> {
        let errors = self.owner.instance.validation.errors.load(Ordering::SeqCst);
        if errors != 0 {
            return Err(format!("GPU012 Vulkan validation failure: {errors} errors (synchronization validation enabled)").into());
        }
        Ok(())
    }

    pub(super) fn metadata(&self) -> Value {
        let properties = self.properties;
        // SAFETY: Vulkan device_name is a null-terminated fixed array.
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
        let messages = state.messages.lock().map(|v| v.clone()).unwrap_or_default();
        let limits = properties.limits;
        // Keep each json! expansion bounded rather than raising crate-wide
        // recursion limits in the production binary or imported test entrypoint.
        let core = json!({
            "device_name":name,"device_type":format!("{:?}",properties.device_type),
            "vendor_id":properties.vendor_id,"device_id":properties.device_id,
            "device_api_version":properties.api_version,
            "device_api":format!("{}.{}.{}",vk::api_version_major(properties.api_version),vk::api_version_minor(properties.api_version),vk::api_version_patch(properties.api_version)),
            "driver_version_raw":driver,"nvidia_driver_version":nvidia,
            "queue_family":self.queue_family,"queue_flags":format!("{:?}",self.queue_flags),
            "validation_layer":"VK_LAYER_KHRONOS_validation","validation_required":true,
            "synchronization_validation":true,"validation_errors":state.errors.load(Ordering::SeqCst),
            "validation_warnings":state.warnings.load(Ordering::SeqCst),"validation_messages":messages,
            "shader_float16_enabled":false,"shader_float64_enabled":false,"optional_device_features_enabled":false,
        });
        let capabilities = json!({
            "header_transport":"separate readonly storage binding0; no push constants",
            "storage_bindings":4,"workgroup_size":WORKGROUP_SIZE,
            "storage_offset_alignment":limits.min_storage_buffer_offset_alignment,
            "prefix_guard_bytes":self.prefix,"suffix_guard_bytes":GUARD_BYTES,
            "max_storage_buffer_range":limits.max_storage_buffer_range,
            "max_per_stage_descriptor_storage_buffers":limits.max_per_stage_descriptor_storage_buffers,
            "max_descriptor_set_storage_buffers":limits.max_descriptor_set_storage_buffers,
            "max_bound_descriptor_sets":limits.max_bound_descriptor_sets,
            "maintenance3_max_per_set_descriptors":self.max_per_set_descriptors,
            "max_per_stage_resources":limits.max_per_stage_resources,
            "max_compute_work_group_invocations":limits.max_compute_work_group_invocations,
            "max_compute_work_group_size":limits.max_compute_work_group_size,
            "max_compute_work_group_count":limits.max_compute_work_group_count,
            "max_memory_allocation_count":limits.max_memory_allocation_count,
            "maintenance3_max_memory_allocation_size":self.max_allocation,
        });
        let execution = json!({
            "host_input_coherent":self.input_coherent.get(),"host_output_coherent":self.output_coherent.get(),
            "noncoherent_path_executed":self.input_coherent.get()==Some(false)||self.output_coherent.get()==Some(false),
            "noncoherent_support":"whole-allocation map/flush/invalidate with offset0 and VK_WHOLE_SIZE",
            "noncoherent_atom_size":limits.non_coherent_atom_size,
            "logical_buffer_limit_bytes":MAX_BUFFER_BYTES,"each_allocation_limit_bytes":MAX_ALLOCATION_BYTES,
            "header_payload_bytes":HEADER_BYTES,"maximum_palette_payload_bytes":MAX_PALETTE_BYTES,
            "maximum_vertex_payload_bytes":MAX_VERTEX_BYTES,"output_capacity_bytes":OUTPUT_CAPACITY_BYTES,
            "quiet_nan_active_initialization_word":"7fc01234","tail_initialization_byte":"6b","guard_initialization_byte":"a5",
            "dispatches_completed":self.dispatches.get(),"dispatch_count_limit":MAX_DISPATCHES,
            "aggregate_raw_full_capacity_readback_bytes":self.aggregate_readback.get(),
            "aggregate_raw_readback_limit_bytes":MAX_AGGREGATE_READBACK_BYTES,
            "host_read_after":"compute->host barrier + fence completion + invalidate when noncoherent",
            "fence_timeout_ns":FENCE_TIMEOUT_NS,"device_lost_during_cleanup":self.owner.lost_during_cleanup.get(),
        });
        let mut metadata = serde_json::Map::new();
        for group in [core, capabilities, execution] {
            let Value::Object(fields) = group else {
                unreachable!("literal metadata groups are objects")
            };
            metadata.extend(fields);
        }
        Value::Object(metadata)
    }

    /// Validate teardown as well as dispatch. Drop remains a cleanup fallback on
    /// every error path; successful test code should call finish explicitly.
    pub(super) fn finish(mut self) -> Result<Value> {
        self.destroy_children();
        self.owner.destroy();
        self.owner.instance.destroy();
        if self.owner.lost_during_cleanup.get() {
            return Err("GPU012 cleanup failure: VK_ERROR_DEVICE_LOST; lost-device destruction was permitted, calibration is not PASS".into());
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
impl Drop for SkinProbe {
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
                "GPU012 cleanup: VK_ERROR_DEVICE_LOST at {operation}; lost-device destruction is allowed, but calibration must fail"
            );
        }
        Err(error) => {
            // Aborting is intentional: unwinding/returning here would run buffer
            // destructors without evidence that pending device accesses ended.
            // The fallible diagnostic cannot prevent the unconditional abort.
            let _ = writeln!(
                std::io::stderr(),
                "GPU012 fatal cleanup failure: {operation} returned {error:?}; completion is unknown, aborting before resource destruction"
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
    fn new(probe: &'a SkinProbe, logical_size: u64) -> Result<Self> {
        if logical_size == 0 || logical_size > MAX_BUFFER_BYTES {
            return Err("GPU012 logical buffer budget exceeded".into());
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
                    "GPU012 memory requirements exceed bounded/device allocation limit".into(),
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
                    "GPU012 capability failure: storage buffer lacks host-visible memory type",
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
            return Err("GPU012 host write length mismatch".into());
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
