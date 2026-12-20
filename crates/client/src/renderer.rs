//! Small native Vulkan renderer. All GPU handles have one owner and are released in reverse order.
#[path = "renderer/allocations.rs"]
pub(crate) mod allocations;
#[path = "renderer/blur.rs"]
mod blur;
#[path = "renderer/geometry_data.rs"]
mod geometry_data;
pub(crate) use geometry_data::Attachment;
#[path = "renderer/catalog.rs"]
pub(crate) mod catalog;
#[path = "renderer/ground.rs"]
pub(crate) mod ground;
#[path = "renderer/inspect.rs"]
pub(crate) mod inspect;
#[path = "renderer/particles.rs"]
mod particles;
#[path = "renderer/portrait_particles.rs"]
mod portrait_particles;
#[path = "renderer/submission.rs"]
mod submission;
pub(crate) use ground::{GroundItem, GroundModels, GroundShape};
#[path = "renderer/health.rs"]
mod health;
#[path = "renderer/highlight.rs"]
mod highlight;
use highlight::{Halo, Pass};
#[cfg(test)]
#[path = "renderer/brdf_probe_contract.rs"]
mod brdf_probe_contract;
#[cfg(test)]
#[path = "renderer/brdf_probe_gpu.rs"]
mod brdf_probe_gpu;
#[cfg(test)]
#[path = "renderer/brdf_raster_gpu.rs"]
mod brdf_raster_gpu;
#[cfg(test)]
#[path = "renderer/brdf_reference.rs"]
mod brdf_reference;
#[path = "renderer/character.rs"]
mod character;
// User's ultrawide references put the torso about 0.116 screen widths
// off centre. Use the high end of the SDK slider (OptionsSettings.cs:90-127).
pub(crate) const PLAYER_FOV: f32 = 100.;

#[path = "renderer/card_text.rs"]
pub(crate) mod card_text;
#[cfg(test)]
#[path = "renderer/character_gpu_tests.rs"]
mod character_gpu_tests;
#[cfg(test)]
#[path = "renderer/character_material_gpu_tests.rs"]
mod character_material_gpu_tests;
#[cfg(test)]
#[path = "renderer/character_material_tests.rs"]
mod character_material_tests;
#[cfg(test)]
#[path = "renderer/character_tests.rs"]
mod character_tests;
#[path = "renderer/culling.rs"]
pub(crate) mod culling;
#[path = "renderer/programs.rs"]
mod programs;
use programs::{Program, Programs};
#[path = "renderer/gpu_timing.rs"]
mod gpu_timing;
#[cfg(test)]
#[path = "renderer/lambert_gpu_tests.rs"]
mod lambert_gpu_tests;
#[path = "renderer/lighting.rs"]
mod lighting;
#[cfg(test)]
#[path = "renderer/material_fixtures.rs"]
mod material_fixtures;
#[cfg(test)]
#[path = "renderer/material_gpu_tests.rs"]
mod material_gpu_tests;
#[cfg(test)]
#[path = "renderer/material_memory_gpu_tests.rs"]
mod material_memory_gpu_tests;
#[cfg(test)]
#[path = "renderer/material_memory_tests.rs"]
mod material_memory_tests;
#[path = "renderer/material_pipeline.rs"]
mod material_pipeline;
#[cfg(test)]
#[path = "renderer/material_v2_gpu_tests.rs"]
mod material_v2_gpu_tests;
#[allow(dead_code)]
#[path = "renderer/materials.rs"]
mod materials;
#[path = "renderer/overlay.rs"]
mod overlay;
#[path = "renderer/overlay_clip.rs"]
pub(crate) mod overlay_clip;
#[cfg(test)]
#[path = "renderer/skin_draw_gpu.rs"]
mod skin_draw_gpu;
#[cfg(test)]
#[path = "renderer/skin_probe_gpu.rs"]
mod skin_probe_gpu;
#[path = "renderer/slots.rs"]
mod slots;
#[cfg(test)]
#[path = "renderer/texture_probe.rs"]
mod texture_probe;
#[path = "renderer/textures.rs"]
mod textures;
#[path = "renderer/upload.rs"]
mod upload;
use crate::scene::{SceneGeometry, VERTEX_BUFFER_BYTES, Vertex};
use ash::{Entry, vk};
// The imported_gpu test includes renderer.rs without either capture client.
#[cfg_attr(test, allow(unused_imports))]
pub(crate) use character::CharacterMeshInput;
pub(crate) use character::validate_player_camera;
pub(crate) use character::{CharacterFrame, CharacterHandle, CharacterPlan};
use glam::{Mat4, Vec3};
use gpu_timing::GpuTiming;
pub use lighting::LightStats;
use materials::MaterialGpu;
pub use materials::MaterialStats;
pub(crate) use materials::{AllocationAccountingError, MaterialAllocationSummary};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::{
    error::Error,
    ffi::{CStr, c_void},
    mem,
    path::Path,
    ptr,
    sync::atomic::{AtomicUsize, Ordering},
};
pub(crate) use textures::TextureEncoding;
pub use textures::TextureSamplingStats;
pub use textures::TextureStats;
use textures::Textures;
use winit::window::Window;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Convert an authored sRGB channel before multiplying by lighting or tint.
pub(crate) fn linear_channel(c: u8) -> f32 {
    let v = f32::from(c) / 255.;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// A single, prevalidated sRGB surface, borrowed only during installation.
/// The renderer is independent of asset identities and the cache parser.
pub(crate) struct CharacterSurfaceInput<'a> {
    pub generation: [u8; 32],
    pub uv0_native_bytes: &'a [u8],
    pub table_bytes: usize,
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u8],
}

/// Explicit opt-in profiles share admission and the existing resource owner.
#[derive(Clone, Copy)]
enum CharacterProfile {
    Legacy,
    Material,
}
fn validate_character_profile(
    profile: CharacterProfile,
    has_material: bool,
    has_legacy_geometry: bool,
) -> Result<()> {
    match (profile, has_material, has_legacy_geometry) {
        (CharacterProfile::Legacy, false, _) | (CharacterProfile::Material, true, false) => Ok(()),
        (CharacterProfile::Legacy, true, _) => {
            Err("MaterialScene+character mixing is unsupported".into())
        }
        (CharacterProfile::Material, false, _) => {
            Err("Material character profile requires MaterialScene".into())
        }
        (CharacterProfile::Material, true, true) => {
            Err("Material character profile rejects legacy geometry".into())
        }
    }
}
#[derive(Clone, Copy)]
enum CharacterInput<'frame, 'data> {
    Legacy(&'frame CharacterFrame<'data>),
    Material(&'frame CharacterFrame<'data>),
    Player(Option<&'frame CharacterFrame<'data>>, Vec3),
}
impl<'frame, 'data> CharacterInput<'frame, 'data> {
    fn profile(self) -> CharacterProfile {
        match self {
            Self::Legacy(_) | Self::Player(..) => CharacterProfile::Legacy,
            Self::Material(_) => CharacterProfile::Material,
        }
    }
    fn frame(self) -> Option<&'frame CharacterFrame<'data>> {
        match self {
            Self::Legacy(frame) | Self::Material(frame) => Some(frame),
            Self::Player(frame, _) => frame,
        }
    }
    fn camera(
        self,
        eye: Vec3,
        target: Vec3,
        extent: [u32; 2],
    ) -> std::result::Result<Mat4, character::CharacterError> {
        match self {
            Self::Player(_, up) => validate_player_camera(eye, target, up, extent),
            Self::Legacy(_) | Self::Material(_) => character::validate_camera(eye, target, extent),
        }
    }
}
fn checked_live_allocation_count(parts: &[u32]) -> Result<u32> {
    parts.iter().try_fold(0u32, |sum, &part| {
        sum.checked_add(part)
            .ok_or_else(|| "Live device allocation count overflow".into())
    })
}
fn check_allocation_allowance(live: u32, additional: u32, max: u32) -> Result<u32> {
    let total = checked_live_allocation_count(&[live, additional])?;
    if total > max {
        return Err("No remaining device memory allocation allowance".into());
    }
    Ok(total)
}
static VALIDATION_ERRORS: AtomicUsize = AtomicUsize::new(0);
static VALIDATION_WARNINGS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _kind: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _user: *mut c_void,
) -> vk::Bool32 {
    if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        VALIDATION_ERRORS.fetch_add(1, Ordering::Relaxed);
    }
    if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::WARNING) {
        VALIDATION_WARNINGS.fetch_add(1, Ordering::Relaxed);
    }
    if !data.is_null() {
        // SAFETY: Vulkan owns the callback data for the duration of this call.
        let raw = unsafe { (*data).p_message };
        if !raw.is_null() {
            // SAFETY: the non-null diagnostic is a NUL-terminated Vulkan string.
            let message = unsafe { CStr::from_ptr(raw) };
            write_diagnostic(&mut std::io::stderr(), severity, message);
        }
    }
    vk::FALSE
}

// Losing stderr must not turn a recoverable diagnostic into an unwind
// through the Vulkan callback. Atomic totals still record the issue.
fn write_diagnostic(
    output: &mut impl std::io::Write,
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    message: &CStr,
) {
    let _ = writeln!(output, "Vulkan {severity:?}: {}", message.to_string_lossy());
}

#[test]
fn diagnostic_sink_failure_and_absent_text_are_nonfatal() {
    let severity = vk::DebugUtilsMessageSeverityFlagsEXT::INFO;
    write_diagnostic(&mut &mut [][..], severity, c"closed");
    let mut log = Vec::new();
    write_diagnostic(&mut log, severity, c"example");
    assert!(log.ends_with(b"example\n"));
    let empty = vk::DebugUtilsMessengerCallbackDataEXT::default();
    for data in [std::ptr::null(), &empty] {
        // SAFETY: data is either absent or live with a null message and
        // debug_callback ignores its user pointer.
        let result = unsafe {
            debug_callback(
                severity,
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL,
                data,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(result, vk::FALSE);
    }
}

struct InstanceContext {
    _entry: Entry,
    instance: ash::Instance,
    surface_api: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    debug: Option<(ash::ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
}
impl Drop for InstanceContext {
    fn drop(&mut self) {
        // SAFETY: device and all children were destroyed before their owning instance.
        unsafe {
            self.surface_api.destroy_surface(self.surface, None);
            if let Some((api, handle)) = &self.debug {
                api.destroy_debug_utils_messenger(*handle, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

struct DeviceContext {
    base: InstanceContext,
    device: ash::Device,
    swap_api: ash::khr::swapchain::Device,
    physical: vk::PhysicalDevice,
    queue: vk::Queue,
    family: u32,
    transfer: Option<(vk::Queue, u32)>,
    timeline: bool,
    programs: Programs,
    ledger: allocations::Ledger,
    budget_monitor: Option<allocations::Monitor>,
    transfers: std::cell::Cell<TransferStats>,
    frame_slots: usize,
    pending_upload: std::cell::RefCell<Option<(upload::Uploads, upload::Token)>>,
    #[cfg(test)]
    requested_api: u32,
    name: String,
    /// One means anisotropy was unavailable; otherwise the enabled device
    /// feature and physical sampler limit have both been checked.
    texture_anisotropy: f32,
    /// Full enabled hardware limit for explicit material requests. Unlike the
    /// preserved legacy policy this is not capped to eight or silently clamped.
    sampler_anisotropy_limit: f32,
    storage_buffer_class: bool,
    viewport_limits: inspect::ViewportLimits,
}
// Only use a genuinely dedicated transfer family. A combined family keeps
// the original single graphics queue and requires no ownership transfer.
fn dedicated_transfer(families: &[vk::QueueFamilyProperties], timeline: bool) -> Option<u32> {
    if !timeline {
        return None;
    }
    families
        .iter()
        .position(|q| {
            q.queue_count > 0
                && q.queue_flags.contains(vk::QueueFlags::TRANSFER)
                && !q
                    .queue_flags
                    .intersects(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
        })
        .and_then(|i| u32::try_from(i).ok())
}

#[test]
fn dedicated_queue_requires_timeline_support_and_a_separate_family() {
    let queue = |flags| vk::QueueFamilyProperties {
        queue_count: 1,
        queue_flags: flags,
        ..Default::default()
    };
    let t = vk::QueueFlags::TRANSFER;
    let choices = [
        queue(t | vk::QueueFlags::GRAPHICS),
        queue(t | vk::QueueFlags::COMPUTE),
        queue(t),
    ];
    assert_eq!(dedicated_transfer(&choices, false), None);
    assert_eq!(dedicated_transfer(&choices[..2], true), None);
    assert_eq!(dedicated_transfer(&choices, true), Some(2));
    assert_eq!(dedicated_transfer(&[], true), None);
}

// Rank only adapters which support this surface. A stable tie preserves the
// platform preference. This is a startup heuristic, not a throughput estimate.
fn adapter_rank(kind: vk::PhysicalDeviceType, local: u64, api: u32) -> (u8, u64, u32) {
    use vk::PhysicalDeviceType as Kind;
    (
        match kind {
            Kind::DISCRETE_GPU => 4,
            Kind::INTEGRATED_GPU => 3,
            Kind::VIRTUAL_GPU => 2,
            Kind::CPU => 0,
            _ => 1,
        },
        local,
        api,
    )
}

#[test]
fn adapter_preference_is_independent_of_enumeration_order() {
    use vk::PhysicalDeviceType as Kind;
    let cpu = adapter_rank(Kind::CPU, u64::MAX, vk::API_VERSION_1_3);
    let shared = adapter_rank(Kind::INTEGRATED_GPU, 16 << 30, vk::API_VERSION_1_3);
    let low = adapter_rank(Kind::DISCRETE_GPU, 4 << 30, vk::API_VERSION_1_3);
    let high = adapter_rank(Kind::DISCRETE_GPU, 8 << 30, vk::API_VERSION_1_2);
    for order in [[cpu, shared, low, high], [high, low, shared, cpu]] {
        assert_eq!(order.into_iter().max(), Some(high));
    }
    assert!(cpu < shared && shared < low);
}

impl Drop for DeviceContext {
    fn drop(&mut self) {
        // SAFETY: Renderer has already waited for all work and destroyed device children.
        unsafe {
            self.pending_upload.get_mut().take();
            self.programs.destroy(&self.device);
            self.device.destroy_device(None);
        }
    }
}

impl DeviceContext {
    // A copy records a transfer-to-fragment barrier or a matching acquire
    // on the graphics queue before any consumer can be submitted. Only the
    // staging resources need to survive. Keep at most one allocation queued.
    fn retire_upload(&self, before_next: bool) -> Result<()> {
        let mut pending = self.pending_upload.borrow_mut();
        if let Some((uploads, token)) = pending.as_mut() {
            if !uploads.poll(*token)? {
                if !before_next {
                    return Ok(());
                }
                if !uploads.wait(*token, u64::MAX)? {
                    return Err("Texture transfer timed out".into());
                }
                let mut stats = self.transfers.get();
                stats.waits += 1;
                self.transfers.set(stats);
            }
            pending.take();
        }
        Ok(())
    }
    fn new(window: &Window, validation: bool, memory_limit: Option<u64>) -> Result<Self> {
        // SAFETY: Vulkan calls below use live handles, initialized create structures, and no borrowed allocations outlive the calls.
        unsafe {
            let entry = Entry::load().map_err(|e| format!("Vulkan loader unavailable: {e}"))?;
            let display = window.display_handle()?.as_raw();
            let mut extensions = ash_window::enumerate_required_extensions(display)?.to_vec();
            let layers = if validation {
                let available = entry.enumerate_instance_layer_properties()?;
                if !available.iter().any(|l| {
                    CStr::from_ptr(l.layer_name.as_ptr()) == c"VK_LAYER_KHRONOS_validation"
                }) {
                    return Err("--validation requires VK_LAYER_KHRONOS_validation".into());
                }
                extensions.push(ash::ext::debug_utils::NAME.as_ptr());
                vec![c"VK_LAYER_KHRONOS_validation".as_ptr()]
            } else {
                vec![]
            };
            let api = entry
                .try_enumerate_instance_version()?
                .unwrap_or(vk::API_VERSION_1_0)
                .min(vk::API_VERSION_1_2);
            let app = vk::ApplicationInfo::default()
                .application_name(c"Native survival prototype")
                .engine_name(c"Native Rust Vulkan")
                .api_version(api);
            let info = vk::InstanceCreateInfo::default()
                .application_info(&app)
                .enabled_extension_names(&extensions)
                .enabled_layer_names(&layers);
            let instance = entry.create_instance(&info, None)?;
            let surface_api = ash::khr::surface::Instance::new(&entry, &instance);
            let mut base = InstanceContext {
                _entry: entry,
                instance,
                surface_api,
                surface: vk::SurfaceKHR::null(),
                debug: None,
            };
            if validation {
                let api = ash::ext::debug_utils::Instance::new(&base._entry, &base.instance);
                let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
                    .message_severity(
                        vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                            | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
                    )
                    .message_type(
                        vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                            | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                            | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
                    )
                    .pfn_user_callback(Some(debug_callback));
                let handle = api.create_debug_utils_messenger(&info, None)?;
                base.debug = Some((api, handle));
            }
            base.surface = ash_window::create_surface(
                &base._entry,
                &base.instance,
                display,
                window.window_handle()?.as_raw(),
                None,
            )?;
            let mut selected = None;
            let mut best = None;
            for physical in base.instance.enumerate_physical_devices()? {
                let exts = base
                    .instance
                    .enumerate_device_extension_properties(physical)?;
                if !exts
                    .iter()
                    .any(|e| CStr::from_ptr(e.extension_name.as_ptr()) == ash::khr::swapchain::NAME)
                {
                    continue;
                }
                for (i, q) in base
                    .instance
                    .get_physical_device_queue_family_properties(physical)
                    .iter()
                    .enumerate()
                {
                    if q.queue_count > 0
                        && q.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                        && base.surface_api.get_physical_device_surface_support(
                            physical,
                            i as u32,
                            base.surface,
                        )?
                    {
                        // Naga declares SPV_KHR_storage_buffer_storage_class for
                        // the held material table, including on 1.0 devices.
                        let storage_buffer_class = exts.iter().any(|e| {
                            CStr::from_ptr(e.extension_name.as_ptr())
                                == ash::khr::storage_buffer_storage_class::NAME
                        });
                        if base
                            .surface_api
                            .get_physical_device_surface_formats(physical, base.surface)?
                            .is_empty()
                            || base
                                .surface_api
                                .get_physical_device_surface_present_modes(physical, base.surface)?
                                .is_empty()
                        {
                            break;
                        }
                        let props = base.instance.get_physical_device_properties(physical);
                        let mem = base
                            .instance
                            .get_physical_device_memory_properties(physical);
                        let local = mem.memory_heaps[..mem.memory_heap_count as usize]
                            .iter()
                            .filter(|h| h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
                            .map(|h| h.size)
                            .max()
                            .unwrap_or_default();
                        let rank =
                            adapter_rank(props.device_type, local, api.min(props.api_version));
                        if best.is_none_or(|old| rank > old) {
                            best = Some(rank);
                            let budget = api.min(props.api_version) >= vk::API_VERSION_1_1
                                && exts.iter().any(|e| {
                                    CStr::from_ptr(e.extension_name.as_ptr())
                                        == ash::ext::memory_budget::NAME
                                });
                            selected = Some((physical, i as u32, storage_buffer_class, budget));
                        }
                        break;
                    }
                }
            }
            let (physical, family, storage_buffer_class, budget) =
                selected.ok_or("No Vulkan GPU supports graphics and presentation on one queue")?;
            let props = base.instance.get_physical_device_properties(physical);
            let ledger = allocations::Ledger::new(
                &base
                    .instance
                    .get_physical_device_memory_properties(physical),
                props.limits.max_memory_allocation_count,
                memory_limit,
            )?;
            let core = api.min(props.api_version);
            let mut timeline_features = vk::PhysicalDeviceTimelineSemaphoreFeatures::default();
            if core >= vk::API_VERSION_1_2 {
                base.instance.get_physical_device_features2(
                    physical,
                    &mut vk::PhysicalDeviceFeatures2::default().push_next(&mut timeline_features),
                );
            }
            let timeline = timeline_features.timeline_semaphore == vk::TRUE;
            let families = base
                .instance
                .get_physical_device_queue_family_properties(physical);
            let transfer = dedicated_transfer(&families, timeline);
            let priorities = [1.0];
            let mut queues = vec![
                vk::DeviceQueueCreateInfo::default()
                    .queue_family_index(family)
                    .queue_priorities(&priorities),
            ];
            if let Some(copy) = transfer {
                queues.push(
                    vk::DeviceQueueCreateInfo::default()
                        .queue_family_index(copy)
                        .queue_priorities(&priorities),
                );
            }
            let mut extensions = vec![ash::khr::swapchain::NAME.as_ptr()];
            if budget {
                extensions.push(ash::ext::memory_budget::NAME.as_ptr());
            }
            if storage_buffer_class {
                extensions.push(ash::khr::storage_buffer_storage_class::NAME.as_ptr());
            }
            let supported = base.instance.get_physical_device_features(physical);
            let anisotropy_enabled = supported.sampler_anisotropy == vk::TRUE;
            let features =
                vk::PhysicalDeviceFeatures::default().sampler_anisotropy(anisotropy_enabled);
            let mut info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_features(&features)
                .enabled_extension_names(&extensions);
            if timeline {
                info = info.push_next(&mut timeline_features);
            }
            let device = base.instance.create_device(physical, &info, None)?;
            let transfer = transfer.map(|f| (device.get_device_queue(f, 0), f));
            let queue = device.get_device_queue(family, 0);
            let budget_monitor =
                budget.then(|| allocations::Monitor::start(&base.instance, physical, &ledger));
            let swap_api = ash::khr::swapchain::Device::new(&base.instance, &device);
            let texture_anisotropy = if anisotropy_enabled {
                props.limits.max_sampler_anisotropy.clamp(1., 8.)
            } else {
                1.
            };
            let name = CStr::from_ptr(props.device_name.as_ptr())
                .to_string_lossy()
                .into_owned();
            let programs = match Programs::new(&device) {
                Ok(programs) => programs,
                Err(error) => {
                    device.destroy_device(None);
                    return Err(error.into());
                }
            };
            Ok(Self {
                base,
                device,
                swap_api,
                physical,
                queue,
                family,
                transfer,
                timeline,
                programs,
                ledger,
                budget_monitor,
                transfers: Default::default(),
                frame_slots: 1,
                pending_upload: Default::default(),
                #[cfg(test)]
                requested_api: api,
                name,
                storage_buffer_class: storage_buffer_class || core >= vk::API_VERSION_1_1,
                viewport_limits: inspect::ViewportLimits::new(&props.limits),
                texture_anisotropy,
                sampler_anisotropy_limit: if anisotropy_enabled {
                    props.limits.max_sampler_anisotropy
                } else {
                    1.
                },
            })
        }
    }

    fn memory_type(&self, bits: u32, flags: vk::MemoryPropertyFlags) -> Result<u32> {
        // SAFETY: physical device belongs to this live instance.
        let props = unsafe {
            self.base
                .instance
                .get_physical_device_memory_properties(self.physical)
        };
        (0..props.memory_type_count)
            .find(|i| {
                bits & (1 << i) != 0
                    && props.memory_types[*i as usize]
                        .property_flags
                        .contains(flags)
            })
            .ok_or_else(|| format!("No suitable GPU memory type for {flags:?}").into())
    }
}

pub struct DrawOutcome {
    pub presented: bool,
    pub needs_recreate: bool,
}

/// Completed uploads. Peak staging reports one active allocation including
/// Vulkan padding. Driver-internal allocations are outside this counter.
#[derive(Clone, Copy, Default, serde::Serialize)]
pub(crate) struct TransferStats {
    pub images: u64,
    pub batches: u64,
    pub submissions: u64,
    pub bytes: u64,
    pub max_staging_bytes: u64,
    pub deferred: u64,
    pub waits: u64,
    pub max_command_pools: usize,
}

#[derive(Clone, Copy, Default)]
pub struct UploadStats {
    pub(crate) textures: TransferStats,
    pub bytes: u64,
    pub scene_maps: u64,
    pub skipped_maps: u64,
    pub static_uploads: u64,
    pub dynamic_uploads: u64,
    pub overlapped_submissions: u64,
    pub captured_slot: Option<usize>,
}

#[derive(Default)]
pub(crate) struct Waits {
    pub fence: std::time::Duration,
    pub acquire: std::time::Duration,
    pub present: std::time::Duration,
}

pub struct Renderer {
    // Drop while ctx is live, after the renderer's device-idle teardown.
    frame: slots::Slot,
    other: Option<slots::Slot>,
    previous_independent: bool,
    track_waits: bool,
    completed_waits: Option<Waits>,
    ctx: DeviceContext,
    swapchain: vk::SwapchainKHR,
    images: Vec<vk::Image>,
    format: vk::Format,
    capture_enabled: bool,
    uncapped: bool,
    present_mode: vk::PresentModeKHR,
    readback: vk::Buffer,
    readback_memory: vk::DeviceMemory,
    readback_charge: Option<allocations::Charge>,
    extent: vk::Extent2D,
    views: Vec<vk::ImageView>,
    framebuffers: Vec<vk::Framebuffer>,
    render_pass: vk::RenderPass,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    outline: vk::Pipeline,
    ground: Option<Box<ground::GroundGpu>>,
    pages: Option<Box<catalog::Stream>>,
    particles: Option<particles::ParticleGpu>,
    // Particle frames drain both slots. A newly installed bank has no last
    // use yet and may be replaced repeatedly without growing this queue.
    retired_particles: allocations::Retire<particles::ParticleGpu>,
    last_submit: u64,
    particles_used: bool,
    bodies_pipeline: vk::Pipeline,
    ground_pipeline: vk::Pipeline,
    ground_mask: vk::Pipeline,
    halo: Option<Halo>,
    outline_unavailable: bool,
    overlay: Option<overlay::Pipeline>,
    background: Option<blur::Background>,
    background_unavailable: bool,
    health: health::Health,
    overlay_items: Vec<[u32; 32]>,
    portrait: Option<inspect::Cached>,
    overlay_plan: Option<overlay_clip::Plan>,
    overlay_blur: bool,
    finished: Vec<vk::Semaphore>,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<allocations::Charge>,
    depth: vk::Image,
    depth_format: vk::Format,
    depth_memory: vk::DeviceMemory,
    depth_charge: Option<allocations::Charge>,
    depth_view: vk::ImageView,
    uploaded_static_revision: Option<u64>,
    upload_stats: UploadStats,
    swapchain_builds: u64,
    textures: Option<Textures>,
    material: Option<MaterialGpu>,
    character: Option<character::CharacterGpu>,
    character_installations: u64,
    submission_failed: std::cell::Cell<bool>,
    #[cfg(test)]
    character_install_fault: Option<character::CharacterInstallFault>,
    #[cfg(test)]
    character_candidate_report: character::CandidateReport,
    visibility: Option<culling::Visibility>,
    culling_stats: culling::DrawStats,
    #[cfg(test)]
    texture_probe_lod: Option<f32>,
}

#[derive(Default)]
struct TextureInit<'a> {
    memory_limit: Option<u64>,
    material: Option<materials::Plan<'a>>,
    encoding: TextureEncoding,
    #[cfg(test)]
    probe_lod: Option<f32>,
}

impl Renderer {
    pub fn new(
        window: &Window,
        validation: bool,
        capture_enabled: bool,
        uncapped: bool,
        scene: Option<&native_assets::cache::SceneCache>,
        gpu_timing: bool,
    ) -> Result<Self> {
        Self::with_budget(
            window,
            validation,
            capture_enabled,
            uncapped,
            scene,
            gpu_timing,
            None,
        )
    }

    pub(crate) fn with_budget(
        window: &Window,
        validation: bool,
        capture_enabled: bool,
        uncapped: bool,
        scene: Option<&native_assets::cache::SceneCache>,
        gpu_timing: bool,
        memory_limit: Option<u64>,
    ) -> Result<Self> {
        Self::new_internal(
            window,
            validation,
            capture_enabled,
            uncapped,
            scene,
            gpu_timing,
            TextureInit {
                memory_limit,
                ..TextureInit::default()
            },
        )
    }

    /// Execute only the supported synthetic template from the shared validated
    /// contract. Unsupported readiness/semantics fail before GPU setup.
    #[allow(dead_code)]
    pub fn from_material_scene(
        window: &Window,
        validation: bool,
        capture_enabled: bool,
        uncapped: bool,
        scene: &native_assets::cache::materials::scene::MaterialScene,
        gpu_timing: bool,
    ) -> Result<Self> {
        let plan = materials::prepare(scene)?;
        Self::new_internal(
            window,
            validation,
            capture_enabled,
            uncapped,
            None,
            gpu_timing,
            TextureInit {
                material: Some(plan),
                ..TextureInit::default()
            },
        )
    }

    #[allow(dead_code)]
    pub fn material_stats(&self) -> MaterialStats {
        self.material
            .as_ref()
            .map_or_else(MaterialStats::default, |material| material.stats)
    }

    /// Successful requested allocations owned by MaterialGpu only; no GPU query.
    #[allow(
        dead_code,
        reason = "Optional GPU016 observability entry point awaiting root consumer"
    )]
    pub(crate) fn material_allocation_summary(
        &self,
    ) -> std::result::Result<Option<MaterialAllocationSummary>, AllocationAccountingError> {
        self.material
            .as_ref()
            .map(MaterialGpu::allocation_summary)
            .transpose()
    }

    #[cfg(test)]
    pub(crate) fn material_allocation_requirements_for_test(
        &self,
    ) -> std::result::Result<Option<MaterialAllocationSummary>, AllocationAccountingError> {
        self.material
            .as_ref()
            .map(MaterialGpu::queried_allocation_summary)
            .transpose()
    }

    #[allow(dead_code)]
    pub fn material_sampler_stats(&self) -> &[TextureSamplingStats] {
        self.material
            .as_ref()
            .map_or(&[], |material| material.sampling_stats.as_slice())
    }

    #[allow(dead_code)]
    pub fn material_light_stats(&self) -> LightStats {
        self.material
            .as_ref()
            .and_then(|material| material.lighting.as_ref())
            .map_or_else(LightStats::default, |lighting| lighting.stats)
    }

    #[cfg(test)]
    pub(crate) fn light_residency_for_test(&self) -> u64 {
        self.material
            .as_ref()
            .and_then(|material| material.lighting.as_ref())
            .map_or(0, |lighting| lighting.residency)
    }

    #[allow(dead_code)]
    pub fn draw_material(
        &mut self,
        eye: Vec3,
        target: Vec3,
        capture: Option<&Path>,
    ) -> Result<DrawOutcome> {
        if self.material.is_none() {
            return Err("Renderer has no MaterialScene".into());
        }
        self.draw_inner(None, eye, target, capture, false, None)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn new_texture_test(
        window: &Window,
        scene: &native_assets::cache::SceneCache,
        encoding: TextureEncoding,
        probe_lod: Option<f32>,
    ) -> Result<Self> {
        if probe_lod.is_some_and(|lod| !lod.is_finite() || lod < 0.) {
            return Err("Texture probe requires a finite nonnegative LOD".into());
        }
        Self::new_internal(
            window,
            true,
            true,
            true,
            Some(scene),
            false,
            TextureInit {
                material: None,
                memory_limit: None,
                encoding,
                probe_lod,
            },
        )
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn target_format_for_test(&self) -> vk::Format {
        self.format
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn texture_residency_for_test(&self) -> u64 {
        self.textures
            .as_ref()
            .map_or(0, |textures| textures.residency)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn texture_uploads_for_test(&self) -> u64 {
        self.textures
            .as_ref()
            .map_or(0, |textures| textures.uploads)
    }

    #[cfg(test)]
    pub(crate) fn material_residency_for_test(&self) -> Vec<(u64, u64)> {
        self.material.as_ref().map_or_else(Vec::new, |material| {
            material
                .resources
                .iter()
                .map(|texture| (texture.residency, texture.uploads))
                .collect()
        })
    }

    fn new_internal(
        window: &Window,
        validation: bool,
        capture_enabled: bool,
        uncapped: bool,
        scene: Option<&native_assets::cache::SceneCache>,
        gpu_timing: bool,
        texture_init: TextureInit<'_>,
    ) -> Result<Self> {
        let ctx = DeviceContext::new(window, validation, texture_init.memory_limit)?;
        let mut r = Self {
            frame: slots::Slot::new(&ctx, 0, gpu_timing)?,
            other: None,
            previous_independent: false,
            ctx,
            swapchain: vk::SwapchainKHR::null(),
            images: vec![],
            format: vk::Format::UNDEFINED,
            capture_enabled,
            uncapped,
            present_mode: vk::PresentModeKHR::FIFO,
            readback: vk::Buffer::null(),
            readback_memory: vk::DeviceMemory::null(),
            readback_charge: None,
            extent: vk::Extent2D::default(),
            views: vec![],
            framebuffers: vec![],
            render_pass: vk::RenderPass::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            outline: vk::Pipeline::null(),
            ground: None,
            pages: None,
            particles: None,
            retired_particles: allocations::Retire::new(1)?,
            last_submit: 0,
            particles_used: false,
            bodies_pipeline: vk::Pipeline::null(),
            ground_pipeline: vk::Pipeline::null(),
            ground_mask: vk::Pipeline::null(),
            halo: None,
            outline_unavailable: false,
            overlay: None,
            background: None,
            background_unavailable: false,
            health: health::Health::default(),
            overlay_items: Vec::new(),
            portrait: None,
            overlay_plan: None,
            overlay_blur: false,
            finished: vec![],
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            depth: vk::Image::null(),
            depth_format: vk::Format::UNDEFINED,
            depth_memory: vk::DeviceMemory::null(),
            depth_charge: None,
            depth_view: vk::ImageView::null(),
            uploaded_static_revision: None,
            upload_stats: UploadStats::default(),
            swapchain_builds: 0,
            textures: None,
            material: None,
            character: None,
            character_installations: 0,
            submission_failed: std::cell::Cell::new(false),
            #[cfg(test)]
            character_install_fault: None,
            #[cfg(test)]
            character_candidate_report: character::CandidateReport::default(),
            track_waits: false,
            completed_waits: None,
            visibility: None,
            culling_stats: culling::DrawStats::default(),
            #[cfg(test)]
            texture_probe_lod: texture_init.probe_lod,
        };
        // SAFETY: all handles are stored immediately so Drop also cleans partial initialization.
        unsafe {
            let d = &r.ctx.device;
            if texture_init.material.is_none() {
                r.buffer = d.create_buffer(
                    &vk::BufferCreateInfo::default()
                        .size(VERTEX_BUFFER_BYTES)
                        .usage(vk::BufferUsageFlags::VERTEX_BUFFER)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE),
                    None,
                )?;
                let req = d.get_buffer_memory_requirements(r.buffer);
                let kind = r.ctx.memory_type(
                    req.memory_type_bits,
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                )?;
                let info = vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(kind);
                let (memory, receipt) = r
                    .ctx
                    .ledger
                    .allocate(&info, || d.allocate_memory(&info, None))?;
                r.memory = memory;
                r.charge = Some(receipt);
                d.bind_buffer_memory(r.buffer, r.memory, 0)?;
            }
        }
        if let Some(plan) = texture_init.material {
            r.material = Some(MaterialGpu::new(&r.ctx, plan)?);
        } else {
            r.textures = Some(if texture_init.encoding == TextureEncoding::SrgbColor {
                Textures::new(&r.ctx, scene)?
            } else {
                Textures::new_with_encoding(&r.ctx, scene, texture_init.encoding)?
            });
        }
        r.recreate(window)?;
        Ok(r)
    }

    /// Optional native CPU draw consumer; source admission belongs to the caller.
    pub(crate) fn install_character(
        &mut self,
        plan: std::sync::Arc<CharacterPlan>,
    ) -> Result<CharacterHandle> {
        self.install_character_profile(plan, CharacterProfile::Legacy, None)
    }

    pub(crate) fn install_textured_character(
        &mut self,
        plan: std::sync::Arc<CharacterPlan>,
        surface: CharacterSurfaceInput<'_>,
    ) -> Result<CharacterHandle> {
        self.install_character_profile(plan, CharacterProfile::Legacy, Some(surface))
    }

    /// Explicit material-world composition; keeps legacy V1 admission unchanged.
    #[allow(
        dead_code,
        reason = "Optional GPU015 entry point awaiting root consumer"
    )]
    pub(crate) fn install_material_character(
        &mut self,
        plan: std::sync::Arc<CharacterPlan>,
    ) -> Result<CharacterHandle> {
        self.install_character_profile(plan, CharacterProfile::Material, None)
    }

    fn install_character_profile(
        &mut self,
        plan: std::sync::Arc<CharacterPlan>,
        profile: CharacterProfile,
        surface: Option<CharacterSurfaceInput<'_>>,
    ) -> Result<CharacterHandle> {
        // A wrong profile cannot consume a pending fault or touch prior counters.
        validate_character_profile(profile, self.material.is_some(), false)?;
        let next = self
            .character_installations
            .checked_add(1)
            .ok_or("Character installation counter overflow")?;
        // Reclaim banks before budgeting the candidate. A failed candidate
        // must not change the previous character's completion counters.
        self.wait_and_retire()?;
        let context = character::AllocationContext {
            other_live_allocations: self.character_other_allocations()?,
            old_character_allocations: self.character.as_ref().map_or(0, |g| g.allocation_count()),
            old_character_allocation_bytes: self
                .character
                .as_ref()
                .map_or(0, |g| g.allocation_bytes()),
            old_character_logical_bytes: self.character.as_ref().map_or(0, |g| g.logical_bytes()),
        };
        let mut report = character::CandidateReport::default();
        let candidate = match surface {
            Some(surface) => character::CharacterGpu::new_textured(
                &self.ctx,
                plan,
                self.render_pass,
                self.format,
                context,
                &mut report,
                surface,
            ),
            #[cfg(test)]
            None if self.character_install_fault.is_some() => {
                character::CharacterGpu::new_with_fault(
                    &self.ctx,
                    plan,
                    self.render_pass,
                    self.format,
                    context,
                    &mut report,
                    self.character_install_fault.take().expect("checked fault"),
                )
            }
            None => character::CharacterGpu::new(
                &self.ctx,
                plan,
                self.render_pass,
                self.format,
                context,
                &mut report,
            ),
        };
        #[cfg(test)]
        {
            self.character_candidate_report = report;
        }
        let candidate = candidate?;
        let handle = candidate.handle().clone();
        self.character = Some(candidate);
        self.character_installations = next;
        Ok(handle)
    }

    // Completed texture constructors have freed staging. Count actual live
    // handles in every owner, including each material image and optional light.
    fn character_other_allocations(&self) -> Result<u32> {
        checked_live_allocation_count(&[
            u32::from(self.memory != vk::DeviceMemory::null()),
            u32::from(self.depth_memory != vk::DeviceMemory::null()),
            u32::from(self.readback_memory != vk::DeviceMemory::null()),
            self.textures
                .as_ref()
                .map_or(0, Textures::live_memory_allocation_count),
            self.overlay
                .as_ref()
                .map_or(0, overlay::Pipeline::live_memory_allocation_count),
            self.ground
                .as_deref()
                .map_or(0, ground::GroundGpu::allocation_count),
            self.pages
                .as_deref()
                .map_or(0, catalog::Stream::allocations),
            self.particles
                .as_ref()
                .map_or(0, particles::ParticleGpu::allocations),
            u32::from(self.background.is_some()),
            self.health.allocations(),
            if self.halo.is_some() {
                Halo::ALLOCATION_COUNT
            } else {
                0
            },
            self.material
                .as_ref()
                .map_or(Ok(0), MaterialGpu::live_memory_allocation_count)?,
            self.character
                .as_ref()
                .map_or(0, |gpu| gpu.texture_allocation_count()),
        ])
    }
    fn allocation_room(&self, additional: u32) -> Result<()> {
        // SAFETY: ctx keeps the instance that enumerated this physical device alive.
        let limit = unsafe {
            self.ctx
                .base
                .instance
                .get_physical_device_properties(self.ctx.physical)
        }
        .limits
        .max_memory_allocation_count;
        let live = checked_live_allocation_count(&[
            self.character_other_allocations()?,
            self.character
                .as_ref()
                .map_or(0, |gpu| gpu.allocation_count()),
        ])?;
        check_allocation_allowance(live, additional, limit)
            .map_err(|_| allocations::Error::CountLimit)?;
        Ok(())
    }

    /// Completes preceding work on the existing frame fence, without device idle.
    fn wait_and_retire(&mut self) -> Result<()> {
        submission::FrameGuard::check(&self.submission_failed)?;
        // SAFETY: this live fence belongs to ctx.device. Exclusive access to
        // the renderer prevents a reset or destroy during the wait. Failed
        // submissions are rejected above before the fence can be used again.
        unsafe {
            self.ctx
                .device
                .wait_for_fences(&[self.frame.fence], true, u64::MAX)?;
            if let Some(other) = &self.other {
                self.ctx
                    .device
                    .wait_for_fences(&[other.fence], true, u64::MAX)?;
            }
        }
        self.retired_particles.complete(self.last_submit, |bank| {
            // SAFETY: both slot fences cover the last submitted use,
            // including the final submission of any retired bank.
            unsafe { bank.release_completed() }
        })?;
        self.particles_used = false;
        Ok(())
    }
    pub(crate) fn finish_character(&mut self) -> Result<()> {
        self.wait_and_retire()?;
        if let Some(gpu) = &mut self.character {
            gpu.note_completion();
        }
        Ok(())
    }
    #[allow(dead_code)]
    pub(crate) fn remove_character(&mut self) -> Result<()> {
        self.finish_character()?;
        self.character.take();
        self.particles.take();
        Ok(())
    }
    pub(crate) fn character_stats(&self) -> character::CharacterStats {
        self.character
            .as_ref()
            .map_or_else(character::CharacterStats::default, |g| g.stats())
    }
    #[allow(dead_code)]
    pub(crate) fn character_installations(&self) -> u64 {
        self.character_installations
    }
    pub(crate) fn draw_with_character(
        &mut self,
        geometry: Option<&SceneGeometry>,
        eye: Vec3,
        target: Vec3,
        capture: Option<&Path>,
        frame: &CharacterFrame<'_>,
    ) -> Result<DrawOutcome> {
        self.draw_inner(
            geometry,
            eye,
            target,
            capture,
            true,
            Some(CharacterInput::Legacy(frame)),
        )
    }
    /// Draw the body, its first-person subset, or neither. Both views share one installation.
    pub(crate) fn draw_player_view(
        &mut self,
        geometry: &SceneGeometry,
        eye: Vec3,
        target: Vec3,
        up: Vec3,
        capture: Option<&Path>,
        frame: Option<&CharacterFrame<'_>>,
    ) -> Result<DrawOutcome> {
        self.draw_inner(
            Some(geometry),
            eye,
            target,
            capture,
            true,
            Some(CharacterInput::Player(frame, up)),
        )
    }
    #[allow(
        dead_code,
        reason = "Optional GPU015 entry point awaiting root consumer"
    )]
    pub(crate) fn draw_material_with_character(
        &mut self,
        eye: Vec3,
        target: Vec3,
        capture: Option<&Path>,
        frame: &CharacterFrame<'_>,
    ) -> Result<DrawOutcome> {
        self.draw_inner(
            None,
            eye,
            target,
            capture,
            false,
            Some(CharacterInput::Material(frame)),
        )
    }
    #[cfg(test)]
    pub(crate) fn character_live_allocation_counts_for_test(&self) -> Result<serde_json::Value> {
        let material = self
            .material
            .as_ref()
            .map_or(Ok(0), MaterialGpu::live_memory_allocation_count)?;
        let renderer = checked_live_allocation_count(&[
            u32::from(self.memory != vk::DeviceMemory::null()),
            u32::from(self.depth_memory != vk::DeviceMemory::null()),
            u32::from(self.readback_memory != vk::DeviceMemory::null()),
            self.textures
                .as_ref()
                .map_or(0, Textures::live_memory_allocation_count),
            self.overlay
                .as_ref()
                .map_or(0, overlay::Pipeline::live_memory_allocation_count),
            self.ground
                .as_deref()
                .map_or(0, ground::GroundGpu::allocation_count),
            self.pages
                .as_deref()
                .map_or(0, catalog::Stream::allocations),
            self.particles
                .as_ref()
                .map_or(0, particles::ParticleGpu::allocations),
            u32::from(self.background.is_some()),
            self.health.allocations(),
            if self.halo.is_some() {
                Halo::ALLOCATION_COUNT
            } else {
                0
            },
        ])?;
        let character = checked_live_allocation_count(&[
            self.character.as_ref().map_or(0, |g| g.allocation_count()),
            self.character
                .as_ref()
                .map_or(0, |g| g.texture_allocation_count()),
        ])?;
        let total = checked_live_allocation_count(&[renderer, material, character])?;
        // SAFETY: The test holds the live context that enumerated this physical device.
        let max = unsafe {
            self.ctx
                .base
                .instance
                .get_physical_device_properties(self.ctx.physical)
        }
        .limits
        .max_memory_allocation_count;
        Ok(
            serde_json::json!({"renderer":renderer,"material":material,"character":character,"total":total,"max":max}),
        )
    }
    #[cfg(test)]
    pub(crate) fn fail_next_character_install_for_test(&mut self, allocation: u32) {
        self.character_install_fault = Some(character::CharacterInstallFault::BeforeAllocation(
            allocation,
        ));
    }
    #[cfg(test)]
    pub(crate) fn character_candidate_report_for_test(&self) -> &character::CandidateReport {
        &self.character_candidate_report
    }
    #[cfg(test)]
    pub(crate) fn character_snapshot_for_test(&mut self) -> Result<character::CharacterSnapshot> {
        self.finish_character()?;
        self.character
            .as_ref()
            .ok_or("No character installed")?
            .snapshot()
    }
    #[cfg(test)]
    pub(crate) fn character_device_for_test(&self) -> serde_json::Value {
        // SAFETY: The test holds the live context that enumerated this physical device.
        let p = unsafe {
            self.ctx
                .base
                .instance
                .get_physical_device_properties(self.ctx.physical)
        };
        serde_json::json!({"device":self.ctx.name,"driver_raw":p.driver_version,"api_requested":format!("{}.{}", vk::api_version_major(self.ctx.requested_api), vk::api_version_minor(self.ctx.requested_api)),
            "timeline":self.ctx.timeline,"transfer_family":self.ctx.transfer.map(|(_, family)| family),"physical_api":p.api_version,
            "format":format!("{:?}",self.format),"queue_family":self.ctx.family,"max_memory_allocations":p.limits.max_memory_allocation_count,
            "max_push_constants":p.limits.max_push_constants_size,"validation_errors":Self::validation_errors(),"validation_warnings":Self::validation_warnings(),
            "compute_required":false,"ordinary_renderer_device":true})
    }
    pub(crate) fn validation_warnings() -> usize {
        VALIDATION_WARNINGS.load(Ordering::Relaxed)
    }

    pub(crate) fn character_cleanup_losses() -> usize {
        character::cleanup_device_losses()
    }

    #[cfg(test)]
    pub(crate) fn character_cleanup_losses_for_test() -> usize {
        Self::character_cleanup_losses()
    }

    pub fn device_name(&self) -> &str {
        &self.ctx.name
    }
    pub(crate) fn measure_waits(&mut self, enabled: bool) {
        self.track_waits = enabled;
        self.completed_waits = None;
    }

    pub(crate) fn take_waits(&mut self) -> Option<Waits> {
        self.completed_waits.take()
    }

    pub fn upload_stats(&self) -> UploadStats {
        UploadStats {
            textures: self.ctx.transfers.get(),
            ..self.upload_stats
        }
    }
    /// Select the number of frames before allocating mutable streams.
    pub(crate) fn enable_second_frame(&mut self) -> Result<()> {
        if self.other.is_none() {
            if self.character.is_some()
                || self.overlay.is_some()
                || self.particles.is_some()
                || self.ground.is_some()
            {
                return Err("Select frame slots before installing draw resources".into());
            }
            self.other = Some(slots::Slot::new(&self.ctx, 1, self.frame.timing.is_some())?);
            self.ctx.frame_slots = 2;
        }
        Ok(())
    }

    pub(crate) fn set_workers(&mut self, pool: native_engine::Workers) {
        self.visibility = culling::Visibility::new(pool).ok();
    }
    pub(crate) fn visibility_stats(&self) -> (culling::DrawStats, usize) {
        (
            self.culling_stats,
            self.visibility
                .as_ref()
                .map_or(0, culling::Visibility::scratch_bytes),
        )
    }
    pub(crate) fn update_budget(&mut self, force: bool) {
        let ctx = &mut self.ctx;
        if let Some(monitor) = &mut ctx.budget_monitor {
            monitor.refresh(&ctx.base.instance, ctx.physical, &ctx.ledger, force);
        }
    }
    pub(crate) fn allocation_ledger(&self) -> allocations::Ledger {
        self.ctx.ledger.clone()
    }
    pub fn texture_stats(&self) -> TextureStats {
        self.textures
            .as_ref()
            .map_or_else(TextureStats::default, |textures| textures.stats)
    }
    /// Last completed GPU render sample, excluding capture/acquire/presentation.
    /// Opt-in measurement uses a TOP_OF_PIPE acquire wait, which may change
    /// vertex scheduling versus the normal COLOR_ATTACHMENT_OUTPUT wait.
    /// Unsupported timestamp queues return None.
    /// Use take_gpu_frame_time_ms when accumulating samples to avoid duplicates.
    pub fn gpu_frame_time_ms(&self) -> Option<f64> {
        self.frame.timing.as_ref()?.last_completed_ms()
    }
    pub fn take_gpu_frame_time_ms(&mut self) -> Option<f64> {
        let last = self.gpu_frame_time_ms();
        self.frame.timing.as_mut()?.take_completed_ms().and(last)
    }
    pub fn swapchain_builds(&self) -> u64 {
        self.swapchain_builds
    }
    pub fn present_mode(&self) -> vk::PresentModeKHR {
        self.present_mode
    }
    /// Prepare at installation or after resize, before input may open the menu.
    pub(crate) fn prepare_overlay(
        &mut self,
        capacity: usize,
        width: u32,
        height: u32,
        rgba: &[u8],
        with_menu_blur: bool,
    ) -> Result<()> {
        if self.overlay.is_none() {
            // The image and its temporary staging buffer coexist during upload.
            self.allocation_room(2)?;
            self.overlay = Some(overlay::Pipeline::with_slots(
                &self.ctx,
                self.render_pass,
                width,
                height,
                rgba,
                self.ctx.frame_slots,
            )?);
        }
        if with_menu_blur && self.background.is_none() && !self.background_unavailable {
            self.background = self.ctx.ledger.optional(blur::Background::new(self))?;
            if self.background.is_none() {
                self.background_unavailable = true;
                eprintln!(
                    "Menu blur unavailable for {:?}, keeping scene at full resolution",
                    self.format
                );
            }
        }
        self.portrait = None;
        self.overlay_plan = None;
        self.overlay_items.clear();
        self.overlay_items.try_reserve(capacity)?;
        Ok(())
    }

    pub(crate) fn overlay_items(&mut self, blur: bool) -> &mut Vec<[u32; 32]> {
        // Any mutable access starts a different packet list, including
        // gesture-menu frames that take over the dashboard's storage.
        self.portrait = None;
        self.overlay_plan = None;
        self.overlay_blur = blur;
        &mut self.overlay_items
    }

    pub fn dimensions(&self) -> [u32; 2] {
        [self.extent.width, self.extent.height]
    }
    pub fn validation_errors() -> usize {
        VALIDATION_ERRORS.load(Ordering::Relaxed)
    }

    pub fn recreate(&mut self, window: &Window) -> Result<()> {
        self.update_budget(true);
        submission::FrameGuard::check(&self.submission_failed)?;
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        // SAFETY: wait-idle makes swapchain resources unused before destroying/replacing them.
        unsafe {
            self.ctx.device.device_wait_idle()?;
            self.retired_particles
                .complete(self.last_submit, |bank| bank.release_completed())?;
            self.particles_used = false;
            if let Some(gpu) = &mut self.character {
                gpu.note_completion();
            }
            if let Some(timing) = &mut self.frame.timing {
                timing.discard();
            }
            if let Some(timing) = self.other.as_mut().and_then(|f| f.timing.as_mut()) {
                timing.discard();
            }
            self.previous_independent = false;
            self.destroy_swapchain();
            let b = &self.ctx.base;
            let caps = b
                .surface_api
                .get_physical_device_surface_capabilities(self.ctx.physical, b.surface)?;
            let formats = b
                .surface_api
                .get_physical_device_surface_formats(self.ctx.physical, b.surface)?;
            let format = formats
                .iter()
                .copied()
                .find(|f| f.format == vk::Format::B8G8R8A8_SRGB)
                .or_else(|| formats.iter().copied().find(|f| capture_format(f.format)))
                .or_else(|| formats.first().copied())
                .ok_or("Surface has no formats")?;
            let format = if format.format == vk::Format::UNDEFINED {
                vk::SurfaceFormatKHR {
                    format: vk::Format::B8G8R8A8_SRGB,
                    color_space: format.color_space,
                }
            } else {
                format
            };
            self.format = format.format;
            let mut usage = vk::ImageUsageFlags::COLOR_ATTACHMENT;
            if self.capture_enabled {
                if !caps
                    .supported_usage_flags
                    .contains(vk::ImageUsageFlags::TRANSFER_SRC)
                {
                    return Err(
                        "This surface does not support --capture (TRANSFER_SRC swapchain usage)"
                            .into(),
                    );
                }
                if !capture_format(self.format) {
                    return Err(format!(
                        "--capture requires an RGBA8 or BGRA8 swapchain, got {:?}",
                        self.format
                    )
                    .into());
                }
                usage |= vk::ImageUsageFlags::TRANSFER_SRC;
            }
            self.extent = if caps.current_extent.width != u32::MAX {
                caps.current_extent
            } else {
                vk::Extent2D {
                    width: size
                        .width
                        .clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                    height: size
                        .height
                        .clamp(caps.min_image_extent.height, caps.max_image_extent.height),
                }
            };
            let count = if caps.max_image_count == 0 {
                caps.min_image_count + 1
            } else {
                (caps.min_image_count + 1).min(caps.max_image_count)
            };
            let alpha = [
                vk::CompositeAlphaFlagsKHR::OPAQUE,
                vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
                vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
                vk::CompositeAlphaFlagsKHR::INHERIT,
            ]
            .into_iter()
            .find(|f| caps.supported_composite_alpha.contains(*f))
            .ok_or("No surface composite alpha mode")?;
            self.present_mode = if self.uncapped {
                let available = b
                    .surface_api
                    .get_physical_device_surface_present_modes(self.ctx.physical, b.surface)?;
                [
                    vk::PresentModeKHR::IMMEDIATE,
                    vk::PresentModeKHR::MAILBOX,
                    vk::PresentModeKHR::FIFO,
                ]
                .into_iter()
                .find(|mode| available.contains(mode))
                .ok_or("Surface has no supported presentation mode")?
            } else {
                vk::PresentModeKHR::FIFO
            };
            let info = vk::SwapchainCreateInfoKHR::default()
                .surface(b.surface)
                .min_image_count(count)
                .image_format(format.format)
                .image_color_space(format.color_space)
                .image_extent(self.extent)
                .image_array_layers(1)
                .image_usage(usage)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(caps.current_transform)
                .composite_alpha(alpha)
                .present_mode(self.present_mode)
                .clipped(!self.capture_enabled);
            self.swapchain = self.ctx.swap_api.create_swapchain(&info, None)?;
            let d = &self.ctx.device;
            self.images = self.ctx.swap_api.get_swapchain_images(self.swapchain)?;
            for image in &self.images {
                self.views.push(
                    d.create_image_view(
                        &vk::ImageViewCreateInfo::default()
                            .image(*image)
                            .view_type(vk::ImageViewType::TYPE_2D)
                            .format(format.format)
                            .subresource_range(color_range()),
                        None,
                    )?,
                );
                self.finished
                    .push(d.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?);
            }
            if self.capture_enabled {
                let bytes = u64::from(self.extent.width) * u64::from(self.extent.height) * 4;
                self.readback = d.create_buffer(
                    &vk::BufferCreateInfo::default()
                        .size(bytes)
                        .usage(vk::BufferUsageFlags::TRANSFER_DST)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE),
                    None,
                )?;
                let requirements = d.get_buffer_memory_requirements(self.readback);
                self.allocation_room(1)?;
                let info = vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(self.ctx.memory_type(
                        requirements.memory_type_bits,
                        vk::MemoryPropertyFlags::HOST_VISIBLE
                            | vk::MemoryPropertyFlags::HOST_COHERENT,
                    )?);
                let (memory, receipt) = self
                    .ctx
                    .ledger
                    .allocate(&info, || d.allocate_memory(&info, None))?;
                self.readback_memory = memory;
                self.readback_charge = Some(receipt);
                d.bind_buffer_memory(self.readback, self.readback_memory, 0)?;
            }
            let depth_format = [vk::Format::D32_SFLOAT, vk::Format::D16_UNORM]
                .into_iter()
                .find(|f| {
                    b.instance
                        .get_physical_device_format_properties(self.ctx.physical, *f)
                        .optimal_tiling_features
                        .contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT)
                })
                .ok_or("No supported depth buffer format")?;
            self.depth = d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(depth_format)
                    .extent(vk::Extent3D {
                        width: self.extent.width,
                        height: self.extent.height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )?;
            let req = d.get_image_memory_requirements(self.depth);
            self.allocation_room(1)?;
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(
                    self.ctx
                        .memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)?,
                );
            let (memory, receipt) = self
                .ctx
                .ledger
                .allocate(&info, || d.allocate_memory(&info, None))?;
            self.depth_memory = memory;
            self.depth_charge = Some(receipt);
            d.bind_image_memory(self.depth, self.depth_memory, 0)?;
            self.depth_view = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(self.depth)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(depth_format)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::DEPTH)
                            .level_count(1)
                            .layer_count(1),
                    ),
                None,
            )?;
            self.depth_format = depth_format;
            self.render_pass = self.create_render_pass(vk::ImageLayout::PRESENT_SRC_KHR)?;
            for view in &self.views {
                let attachments = [*view, self.depth_view];
                self.framebuffers.push(
                    d.create_framebuffer(
                        &vk::FramebufferCreateInfo::default()
                            .render_pass(self.render_pass)
                            .attachments(&attachments)
                            .width(self.extent.width)
                            .height(self.extent.height)
                            .layers(1),
                        None,
                    )?,
                );
            }
            self.create_pipeline()?;
            if let Some(gpu) = &mut self.character {
                gpu.recreate_pipeline(&self.ctx, self.render_pass, self.format)?;
            }
            if let Some(gpu) = &mut self.particles {
                gpu.recreate(&self.ctx.device, self.render_pass)?;
            }
            self.swapchain_builds += 1;
        }
        Ok(())
    }

    // Keep the presentation and reduced scene passes compatible with the
    // same scene, material and character pipelines.
    fn create_render_pass(&self, color_final: vk::ImageLayout) -> Result<vk::RenderPass> {
        self.create_pass(Pass::Scene, color_final)
    }

    fn create_pass(&self, pass: Pass, color_final: vk::ImageLayout) -> Result<vk::RenderPass> {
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

    fn create_pipeline(&mut self) -> Result<()> {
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

    fn create_ground_pipeline(&mut self, pass: Option<vk::RenderPass>) -> Result<()> {
        self.create_scene_pipeline(Program::Ground, pass, true)
    }

    fn create_scene_pipeline(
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

    /// Presentation success and the need to recreate are independent on SUBOPTIMAL surfaces.
    pub fn draw(
        &mut self,
        geometry: &SceneGeometry,
        eye: Vec3,
        target: Vec3,
        capture: Option<&Path>,
    ) -> Result<DrawOutcome> {
        self.draw_inner(Some(geometry), eye, target, capture, true, None)
    }

    // Test-only control: no new product CLI, environment or report contract.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn draw_for_culling_test(
        &mut self,
        geometry: &SceneGeometry,
        eye: Vec3,
        target: Vec3,
        capture: Option<&Path>,
        enabled: bool,
    ) -> Result<DrawOutcome> {
        self.draw_inner(Some(geometry), eye, target, capture, enabled, None)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn culling_stats_for_test(&self) -> culling::DrawStats {
        self.culling_stats
    }

    fn draw_inner(
        &mut self,
        geometry: Option<&SceneGeometry>,
        eye: Vec3,
        target: Vec3,
        capture: Option<&Path>,
        culling_enabled: bool,
        character_input: Option<CharacterInput<'_, '_>>,
    ) -> Result<DrawOutcome> {
        if let Some(input) = character_input {
            validate_character_profile(
                input.profile(),
                self.material.is_some(),
                geometry.is_some(),
            )?;
        }
        self.update_budget(false);
        let character_frame = character_input.and_then(CharacterInput::frame);
        submission::FrameGuard::check(&self.submission_failed)?;
        let checked_vp = if let Some(input) = character_input {
            let vp = input.camera(eye, target, self.dimensions())?;
            if let Some(frame) = character_frame {
                self.character
                    .as_ref()
                    .ok_or("No character installed")?
                    .validate_frame(frame, &vp)?;
            }
            Some(vp)
        } else {
            None
        };
        if self.material.is_some() && geometry.is_some() {
            return Err("Use draw_material for a MaterialScene renderer".into());
        }
        self.ctx.retire_upload(false)?;
        let static_vertices = geometry.map_or(&[][..], SceneGeometry::upload_vertices);
        let body_instances = geometry.map_or(&[][..], SceneGeometry::body_instances);
        let static_bytes = mem::size_of_val(static_vertices);
        let dynamic_bytes = mem::size_of_val(body_instances);
        let bytes = static_bytes
            .checked_add(dynamic_bytes)
            .ok_or("Vertex buffer size overflow")?;
        let floor_vertices = geometry.map_or(0, SceneGeometry::floor_vertices);
        if bytes as u64 > VERTEX_BUFFER_BYTES || static_vertices.len() < floor_vertices {
            return Err("Scene exceeds native vertex buffer capacity".into());
        }
        let upload_static =
            geometry.is_some_and(|g| self.uploaded_static_revision != Some(g.static_revision()));
        if capture.is_some() && !self.capture_enabled {
            return Err("Renderer was not initialized for frame capture".into());
        }
        // Naga's SPIR-V backend flips clip Y; glam uses Vulkan's 0..1 depth convention.
        let view_projection = checked_vp.unwrap_or_else(|| {
            Mat4::perspective_rh(
                65_f32.to_radians(),
                self.extent.width as f32 / self.extent.height as f32,
                0.05,
                300.,
            ) * Mat4::look_at_rh(eye, target, Vec3::Y)
        });
        if !body_instances.is_empty() && self.bodies_pipeline == vk::Pipeline::null() {
            if self.material.is_some() || static_vertices.len() < crate::scene::BODY_VERTICES {
                return Err("Missing body prototype".into());
            }
            self.create_scene_pipeline(Program::Bodies, None, true)?;
        }
        let ground_color = if let (Some(_), Some(gpu)) = (geometry, &mut self.ground) {
            let color = gpu.prepare(view_projection);
            if self.ground_pipeline == vk::Pipeline::null() {
                self.create_ground_pipeline(None)?;
            }
            color
        } else {
            None
        };
        self.sync_pages()?;
        let selected = geometry.and_then(|g| {
            if let Some(color) = ground_color {
                Some((None, &g.highlight, color))
            } else {
                g.outline_range()
                    .map(|range| (Some(range), &g.highlight, [0., 1., 0.]))
            }
        });
        if let Some((_, style, _)) = &selected
            && self.halo.is_none()
            && !self.outline_unavailable
        {
            let request = style.quality.filter();
            let low = crate::highlight::Quality::Low.filter();
            let ledger = &self.ctx.ledger;
            let mut halo = ledger.optional(Halo::new(self, request))?;
            if halo.is_none() && request.factor < low.factor {
                halo = ledger.optional(Halo::new(self, low))?;
            }
            if let Some(halo) = halo {
                self.create_scene_pipeline(Program::Outline, Some(halo.mask.pass), false)?;
                self.halo = Some(halo);
            } else {
                eprintln!("Outline targets unsupported. Keeping interaction and prompt.");
                self.outline_unavailable = true;
            }
        }
        if ground_color.is_some()
            && self.ground_mask == vk::Pipeline::null()
            && let Some(halo) = &self.halo
        {
            self.create_ground_pipeline(Some(halo.mask.pass))?;
        }
        let guard = submission::FrameGuard::new(&self.submission_failed)?;
        // An independent draw can only overlap another independent draw.
        // On changes to static data, after readback, or on a switch to a
        // single mutable stream, wait for both slots before writing anything.
        let independent = self.other.is_some()
            && !upload_static
            && geometry.is_some()
            // The overlay, particle, item and pose streams are slot-local.
            // Full-frame postprocess targets are shared across frame slots.
            && !self.overlay_blur
            && self.character.as_ref().is_none_or(|gpu| gpu.can_overlap())
            && selected.is_none()
            && self.health.blend == 0.
            && self.health.tint.is_none()
            && slots::offset(VERTEX_BUFFER_BYTES as usize, static_bytes, dynamic_bytes, 0)
                .is_some();
        let overlap = independent && self.previous_independent;
        self.previous_independent = false;
        if overlap && let Some(other) = &mut self.other {
            mem::swap(&mut self.frame, other);
        }
        let instance_start = if independent {
            slots::offset(
                VERTEX_BUFFER_BYTES as usize,
                static_bytes,
                dynamic_bytes,
                self.frame.index,
            )
            .ok_or("Invalid vertex slot")?
        } else {
            static_bytes
        };
        // SAFETY: the selected slot owns its pool, commands, timestamps and
        // acquire semaphore. Overlapping draws only write disjoint coherent
        // ranges. The shared depth image is ordered by the external subpass
        // dependency covering early and late fragment tests on this queue.
        // Presentation semaphores are per swapchain image and reused only after reacquiring that image.
        unsafe {
            let d = &self.ctx.device;
            let start = self.track_waits.then(std::time::Instant::now);
            if !overlap && let Some(other) = &mut self.other {
                d.wait_for_fences(&[other.fence], true, u64::MAX)?;
                if let Some(timing) = &mut other.timing {
                    // Inactive slots do not report samples in a later run.
                    timing.discard();
                }
            }
            d.wait_for_fences(&[self.frame.fence], true, u64::MAX)?;
            let fence = start.map(|t| t.elapsed());
            // In overlap mode the immediately preceding submission may
            // still be reading the other slot. All older work is complete.
            let completed = self.last_submit.saturating_sub(u64::from(overlap));
            if let Some(s) = self.pages.as_mut() {
                s.completed(completed);
            }
            self.retired_particles
                .complete(completed, |bank| bank.release_completed())?;
            if !overlap {
                self.particles_used = false;
                if let Some(gpu) = &mut self.character {
                    gpu.note_completion();
                }
            }
            if let Some(timing) = &mut self.frame.timing {
                timing.collect_completed()?;
            }
            if geometry.is_some()
                && let Some(ground) = &mut self.ground
            {
                ground.upload(self.frame.index)?;
            }
            // A frame using mutable streams waited for all prior reads. No batch persists
            // across a skipped frame or an out-of-date swapchain.
            let first = character_frame.is_some_and(|f| f.viewmodel_count().is_some());
            let held = character_frame.map_or(&[][..], |f| f.particles);
            let portrait = character_frame.map_or(&[][..], |f| f.portrait);
            let portrait_end = self.portrait_end(portrait.len())?;
            let (third, hands) = if first {
                (&[][..], held)
            } else {
                (held, &[][..])
            };
            let extent = self.dimensions();
            let world = if let (Some(_), Some(gpu)) = (geometry, &mut self.ground) {
                gpu.project(
                    view_projection,
                    eye,
                    extent,
                    third,
                    character_frame.map_or(0., |f| f.particle_depth),
                )?
            } else {
                third
            };
            let ground_count = world.len() - third.len();
            let particles = if !world.is_empty() || !hands.is_empty() || !portrait.is_empty() {
                let gpu = self
                    .particles
                    .as_ref()
                    .ok_or("Missing particle resources")?;
                Some(gpu.stage(self.frame.index, world, hands, portrait)?)
            } else {
                None
            };
            let start = self.track_waits.then(std::time::Instant::now);
            let (index, suboptimal) = match self.ctx.swap_api.acquire_next_image(
                self.swapchain,
                u64::MAX,
                self.frame.acquire,
                vk::Fence::null(),
            ) {
                Ok(v) => v,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    guard.completed();
                    return Ok(DrawOutcome {
                        presented: false,
                        needs_recreate: true,
                    });
                }
                Err(e) => return Err(e.into()),
            };
            let acquire = start.map(|t| t.elapsed());
            if let Some(frame) = character_frame {
                self.character
                    .as_mut()
                    .ok_or("No character installed")?
                    .upload_positions(
                        self.frame.index,
                        frame,
                        &checked_vp.ok_or("Missing checked character VP")?,
                    )?;
            }
            // Static-only imports keep their vertex storage across frames
            // and swapchain rebuilds. Map only if this command writes data.
            if dynamic_bytes != 0 || (upload_static && static_bytes != 0) {
                let mapped = d.map_memory(
                    self.memory,
                    0,
                    (instance_start + dynamic_bytes) as u64,
                    vk::MemoryMapFlags::empty(),
                )?;
                self.upload_stats.scene_maps += 1;
                if upload_static && static_bytes != 0 {
                    ptr::copy_nonoverlapping(
                        static_vertices.as_ptr().cast::<u8>(),
                        mapped.cast::<u8>(),
                        static_bytes,
                    );
                    self.upload_stats.bytes += static_bytes as u64;
                    self.upload_stats.static_uploads += 1;
                }
                if dynamic_bytes != 0 {
                    ptr::copy_nonoverlapping(
                        body_instances.as_ptr().cast::<u8>(),
                        mapped.cast::<u8>().add(instance_start),
                        dynamic_bytes,
                    );
                    self.upload_stats.bytes += dynamic_bytes as u64;
                    self.upload_stats.dynamic_uploads += 1;
                }
                d.unmap_memory(self.memory);
            } else if bytes != 0 {
                self.upload_stats.skipped_maps += 1;
            }
            if upload_static {
                self.uploaded_static_revision = geometry.map(SceneGeometry::static_revision);
            }
            d.reset_command_pool(self.frame.pool, vk::CommandPoolResetFlags::empty())?;
            d.begin_command_buffer(self.frame.command, &vk::CommandBufferBeginInfo::default())?;
            if character_frame.is_some() {
                self.character
                    .as_ref()
                    .ok_or("No character installed")?
                    .host_dependency(self.frame.command);
            }
            if let Some(p) = &particles {
                p.host_dependency(d, self.frame.command);
            }
            if let Some(timing) = &self.frame.timing {
                timing.begin(self.frame.command);
            }
            let begin = |pass, framebuffer, extent: vk::Extent2D, color: [f32; 4]| {
                let clear = [
                    vk::ClearValue {
                        color: vk::ClearColorValue { float32: color },
                    },
                    vk::ClearValue {
                        depth_stencil: vk::ClearDepthStencilValue {
                            depth: 1.,
                            stencil: 0,
                        },
                    },
                ];
                let area = vk::Rect2D {
                    offset: vk::Offset2D::default(),
                    extent,
                };
                d.cmd_begin_render_pass(
                    self.frame.command,
                    &vk::RenderPassBeginInfo::default()
                        .render_pass(pass)
                        .framebuffer(framebuffer)
                        .render_area(area)
                        .clear_values(&clear),
                    vk::SubpassContents::INLINE,
                );
                d.cmd_set_viewport(
                    self.frame.command,
                    0,
                    &[vk::Viewport {
                        x: 0.,
                        y: 0.,
                        width: extent.width as f32,
                        height: extent.height as f32,
                        min_depth: 0.,
                        max_depth: 1.,
                    }],
                );
                d.cmd_set_scissor(self.frame.command, 0, &[area]);
            };
            let sky = [0.36, 0.60, 0.79, 1.];
            let present = || {
                begin(
                    self.render_pass,
                    self.framebuffers[index as usize],
                    self.extent,
                    sky,
                )
            };
            // Closed menus produce no packets. Culling and projection always
            // use the actual display aspect, including odd sizes.
            let background = self
                .background
                .as_ref()
                .filter(|_| self.overlay_blur && !self.overlay_items.is_empty());
            let gray = self.health.active();
            let scene_target = background.or(gray);
            let (pass, framebuffer, extent) = scene_target.map_or(
                (
                    self.render_pass,
                    self.framebuffers[index as usize],
                    self.extent,
                ),
                |bg| (bg.pass, bg.framebuffer, bg.extent),
            );
            let effect = selected.zip(self.halo.as_ref());
            begin(
                effect.as_ref().map_or(pass, |(_, h)| h.pause),
                framebuffer,
                extent,
                sky,
            );
            d.cmd_bind_pipeline(
                self.frame.command,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline,
            );
            if self.material.is_none() {
                d.cmd_bind_descriptor_sets(
                    self.frame.command,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipeline_layout,
                    0,
                    &[self.textures.as_ref().ok_or("Missing scene textures")?.set],
                    &[],
                );
            }
            if self.material.is_none() {
                d.cmd_bind_vertex_buffers(self.frame.command, 0, &[self.buffer], &[0]);
            }
            let matrix = view_projection.to_cols_array();
            if let Some(material) = &self.material {
                material.record(self.frame.command, self.pipeline_layout, &matrix);
            } else if let Some(geometry) = geometry {
                let push = std::slice::from_raw_parts(matrix.as_ptr().cast::<u8>(), 64);
                d.cmd_push_constants(
                    self.frame.command,
                    self.pipeline_layout,
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    push,
                );
                // Preserve the original primitive order: floor, dynamic bodies, then
                // obstacles. This also preserves depth ties between touching faces.
                if floor_vertices != 0 {
                    d.cmd_draw(self.frame.command, floor_vertices as u32, 1, 0, 0);
                }
                if !body_instances.is_empty() {
                    // Set both base addresses explicitly. The prototype follows
                    // the last obstacle. Neither input needs a first-vertex bias.
                    d.cmd_bind_pipeline(
                        self.frame.command,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.bodies_pipeline,
                    );
                    d.cmd_bind_vertex_buffers(
                        self.frame.command,
                        0,
                        &[self.buffer, self.buffer],
                        &[
                            mem::size_of_val(geometry.static_vertices()) as u64,
                            instance_start as u64,
                        ],
                    );
                    d.cmd_draw(
                        self.frame.command,
                        crate::scene::BODY_VERTICES as u32,
                        body_instances.len() as u32,
                        0,
                        0,
                    );
                    d.cmd_bind_vertex_buffers(self.frame.command, 0, &[self.buffer], &[0]);
                    d.cmd_bind_pipeline(
                        self.frame.command,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline,
                    );
                }
                let emit = |range: std::ops::Range<u32>| {
                    d.cmd_draw(
                        self.frame.command,
                        range.end - range.start,
                        1,
                        range.start,
                        0,
                    )
                };
                self.culling_stats = match &mut self.visibility {
                    Some(v) => {
                        v.for_each_object_draw(geometry, view_projection, culling_enabled, emit)
                    }
                    None => culling::for_each_object_draw(
                        geometry,
                        view_projection,
                        culling_enabled,
                        emit,
                    ),
                };
                if let Some(ground) = &self.ground {
                    ground.record(self, false);
                }
                if let Some(((range, style, color), halo)) = effect {
                    // Preserve scene colour and depth. Only visible fragments
                    // contribute to the mask. Hands and HUD are drawn later.
                    d.cmd_end_render_pass(self.frame.command);
                    begin(halo.mask.pass, halo.mask.framebuffer, extent, [0.; 4]);
                    if let Some(range) = range {
                        d.cmd_bind_pipeline(
                            self.frame.command,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.outline,
                        );
                        if self.ground.is_some() {
                            // The item draw uses its own atlas and two input streams.
                            d.cmd_bind_descriptor_sets(
                                self.frame.command,
                                vk::PipelineBindPoint::GRAPHICS,
                                self.pipeline_layout,
                                0,
                                &[self.textures.as_ref().ok_or("Missing scene textures")?.set],
                                &[],
                            );
                            d.cmd_bind_vertex_buffers(self.frame.command, 0, &[self.buffer], &[0]);
                        }
                        d.cmd_draw(
                            self.frame.command,
                            range.end - range.start,
                            1,
                            range.start,
                            0,
                        );
                    } else if let Some(ground) = &self.ground {
                        ground.record(self, true);
                    }
                    d.cmd_end_render_pass(self.frame.command);
                    let blurred = halo.blur(self.frame.command, extent, begin);
                    begin(
                        halo.resume(scene_target.is_some()),
                        framebuffer,
                        extent,
                        sky,
                    );
                    halo.composite(self.frame.command, extent, blurred, style.alpha, color);
                }
            }
            // Only the base camera has menu depth of field. Body and world
            // particles belong to that camera, even in a first-person frame.
            let draw_model = |frame| {
                self.character
                    .as_ref()
                    .ok_or("No character installed")?
                    .record(self.frame.command, view_projection, frame)
            };
            if let Some(body) = character_frame.filter(|_| !first) {
                draw_model(body)?;
                if let Some(s) = &self.pages {
                    s.held(self)
                }
            }
            if let Some(p) = &particles {
                p.record(self.frame.command, false)?;
            }
            if let Some(bg) = background {
                d.cmd_end_render_pass(self.frame.command);
                bg.make_readable(self.frame.command);
                // Both destinations clear full-size depth before drawing hands.
                if let Some(target) = gray {
                    begin(target.pass, target.framebuffer, target.extent, sky);
                } else {
                    present();
                }
                bg.draw(self.frame.command);
            }
            if let Some(hands) = character_frame.filter(|_| first) {
                if background.is_none() {
                    // Without a pass boundary, discard world depth explicitly.
                    let clear = vk::ClearAttachment::default()
                        .aspect_mask(vk::ImageAspectFlags::DEPTH)
                        .clear_value(vk::ClearValue {
                            depth_stencil: vk::ClearDepthStencilValue {
                                depth: 1.,
                                stencil: 0,
                            },
                        });
                    let rect = vk::ClearRect::default()
                        .rect(vk::Rect2D::default().extent(self.extent))
                        .layer_count(1);
                    d.cmd_clear_attachments(self.frame.command, &[clear], &[rect]);
                }
                draw_model(hands)?;
                if let Some(s) = &self.pages {
                    s.held(self)
                }
                if let Some(p) = &particles {
                    p.record(self.frame.command, true)?;
                }
            }
            if let Some(target) = gray {
                d.cmd_end_render_pass(self.frame.command);
                target.make_readable(self.frame.command);
                present();
                let mut params = [0.; 8];
                params[0] = self.health.blend;
                target.sample(self.frame.command, &[target.set], Some(params));
            }
            if let Some(overlay) = &self.overlay {
                if let Some(tint) = &self.health.tint {
                    overlay.record_slot(
                        self.frame.index,
                        self.frame.command,
                        std::slice::from_ref(tint),
                        (self.extent, None),
                        None,
                        None,
                    )?;
                }
                // Blur renders the scene at a reduced extent. The overlay always
                // targets the final framebuffer, including its depth attachment.
                overlay.record_slot(
                    self.frame.index,
                    self.frame.command,
                    &self.overlay_items,
                    (self.extent, self.pages.as_deref()),
                    portrait_end.zip(particles.as_ref()),
                    self.overlay_plan.as_ref(),
                )?;
            }
            drop(particles);
            d.cmd_end_render_pass(self.frame.command);
            if let Some(timing) = &self.frame.timing {
                timing.end(self.frame.command);
            }
            if capture.is_some() {
                self.record_capture(index);
            }
            d.end_command_buffer(self.frame.command)?;
            let wait = [self.frame.acquire];
            let signal = [self.finished[index as usize]];
            let commands = [self.frame.command];
            // Timing is opt-in. The stronger acquire wait ensures its TOP
            // timestamp starts after image availability rather than including
            // a GPU wait for presentation. Normal rendering keeps its existing
            // COLOR_ATTACHMENT_OUTPUT wait and has no timing queries at all.
            let stages = [if self.frame.timing.is_some() {
                vk::PipelineStageFlags::TOP_OF_PIPE
            } else {
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
            }];
            let submit = vk::SubmitInfo::default()
                .wait_semaphores(&wait)
                .wait_dst_stage_mask(&stages)
                .command_buffers(&commands)
                .signal_semaphores(&signal);
            let serial = self
                .last_submit
                .checked_add(1)
                .ok_or("Graphics submission serial exhausted")?;
            d.reset_fences(&[self.frame.fence])?;
            d.queue_submit(self.ctx.queue, &[submit], self.frame.fence)?;
            self.last_submit = serial;
            // The readback target is unique. Even a failed present must
            // drain this submission before reusing the target.
            self.previous_independent = independent && capture.is_none();
            self.upload_stats.overlapped_submissions += u64::from(overlap);
            self.particles_used = self.particles.is_some();
            if let Some(gpu) = &mut self.particles {
                gpu.note_ground(ground_count);
            }
            if let Some(frame) = character_frame {
                self.character
                    .as_mut()
                    .ok_or("No character installed")?
                    .note_submission(frame)?;
                if let Some(gpu) = &mut self.particles {
                    gpu.note_submission(
                        frame.viewmodel_count().is_some(),
                        frame.particles.len(),
                        portrait.len(),
                    );
                }
            }
            if let Some(timing) = &mut self.frame.timing {
                timing.submitted();
            }
            let swaps = [self.swapchain];
            let indices = [index];
            let info = vk::PresentInfoKHR::default()
                .wait_semaphores(&signal)
                .swapchains(&swaps)
                .image_indices(&indices);
            let start = self.track_waits.then(std::time::Instant::now);
            let presented = self.ctx.swap_api.queue_present(self.ctx.queue, &info);
            if let (Some(fence), Some(acquire), Some(start)) = (fence, acquire, start) {
                self.completed_waits = Some(Waits {
                    fence,
                    acquire,
                    present: start.elapsed(),
                });
            }
            let outcome = match presented {
                Ok(present_suboptimal) => {
                    if let Some(path) = capture {
                        self.write_capture(path)?;
                        self.upload_stats.captured_slot = Some(self.frame.index);
                        if let Some(gpu) = &mut self.character {
                            gpu.note_completion();
                        }
                    }
                    Ok(DrawOutcome {
                        presented: true,
                        needs_recreate: suboptimal || present_suboptimal,
                    })
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(DrawOutcome {
                    presented: false,
                    needs_recreate: true,
                }),
                Err(e) => Err(e.into()),
            };
            if outcome.is_ok() {
                guard.completed();
            }
            outcome
        }
    }

    fn record_capture(&self, image_index: u32) {
        // SAFETY: the acquired image is owned by this frame. Its color writes precede
        // transfer reads; copy completion is made visible to the host before mapping.
        unsafe {
            let d = &self.ctx.device;
            let to_transfer = [vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                .old_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(self.images[image_index as usize])
                .subresource_range(color_range())];
            d.cmd_pipeline_barrier(
                self.frame.command,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &to_transfer,
            );
            let region = [vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: self.extent.width,
                    height: self.extent.height,
                    depth: 1,
                })];
            d.cmd_copy_image_to_buffer(
                self.frame.command,
                self.images[image_index as usize],
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                self.readback,
                &region,
            );
            let host_read = [vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .buffer(self.readback)
                .offset(0)
                .size(vk::WHOLE_SIZE)];
            d.cmd_pipeline_barrier(
                self.frame.command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[],
                &host_read,
                &[],
            );
            let to_present = [vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_READ)
                .old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(self.images[image_index as usize])
                .subresource_range(color_range())];
            d.cmd_pipeline_barrier(
                self.frame.command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &to_present,
            );
        }
    }

    fn write_capture(&self, path: &Path) -> Result<()> {
        let bytes = u64::from(self.extent.width) * u64::from(self.extent.height) * 4;
        let length = usize::try_from(bytes)?;
        let mut pixels = vec![0_u8; length];
        // SAFETY: fence completion covers the transfer and HOST_READ barrier.
        // HOST_COHERENT memory needs no invalidate. Always unmap before fallible I/O.
        unsafe {
            let d = &self.ctx.device;
            d.wait_for_fences(&[self.frame.fence], true, u64::MAX)?;
            let mapped =
                d.map_memory(self.readback_memory, 0, bytes, vk::MemoryMapFlags::empty())?;
            ptr::copy_nonoverlapping(mapped.cast::<u8>(), pixels.as_mut_ptr(), length);
            d.unmap_memory(self.readback_memory);
        }
        if matches!(
            self.format,
            vk::Format::B8G8R8A8_SRGB | vk::Format::B8G8R8A8_UNORM
        ) {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        let file = std::fs::File::create(path)?;
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(file),
            self.extent.width,
            self.extent.height,
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&pixels)?;
        writer.finish()?;
        Ok(())
    }

    fn destroy_swapchain(&mut self) {
        self.halo.take();
        self.outline_unavailable = false;
        self.background.take();
        self.background_unavailable = false;
        self.health = health::Health::default();
        self.overlay.take();
        self.portrait = None;
        self.overlay_plan = None;
        self.overlay_items.clear();
        if let Some(gpu) = &mut self.particles {
            gpu.release();
        }
        if let Some(gpu) = &mut self.character {
            gpu.release_pipeline();
        }
        // SAFETY: caller ensures device idle; null handles are valid for Vulkan destruction functions.
        unsafe {
            let d = &self.ctx.device;
            d.destroy_buffer(self.readback, None);
            self.readback = vk::Buffer::null();
            d.free_memory(self.readback_memory, None);
            self.readback_charge.take();
            self.readback_memory = vk::DeviceMemory::null();
            for fb in self.framebuffers.drain(..) {
                d.destroy_framebuffer(fb, None);
            }
            d.destroy_pipeline(self.bodies_pipeline, None);
            self.bodies_pipeline = vk::Pipeline::null();
            d.destroy_pipeline(self.ground_pipeline, None);
            d.destroy_pipeline(self.ground_mask, None);
            self.ground_pipeline = vk::Pipeline::null();
            self.ground_mask = vk::Pipeline::null();
            d.destroy_pipeline(self.outline, None);
            self.outline = vk::Pipeline::null();
            d.destroy_pipeline(self.pipeline, None);
            self.pipeline = vk::Pipeline::null();
            d.destroy_pipeline_layout(self.pipeline_layout, None);
            self.pipeline_layout = vk::PipelineLayout::null();
            d.destroy_render_pass(self.render_pass, None);
            self.render_pass = vk::RenderPass::null();
            d.destroy_image_view(self.depth_view, None);
            self.depth_view = vk::ImageView::null();
            d.destroy_image(self.depth, None);
            self.depth = vk::Image::null();
            d.free_memory(self.depth_memory, None);
            self.depth_charge.take();
            self.depth_memory = vk::DeviceMemory::null();
            for view in self.views.drain(..) {
                d.destroy_image_view(view, None);
            }
            for sem in self.finished.drain(..) {
                d.destroy_semaphore(sem, None);
            }
            self.ctx.swap_api.destroy_swapchain(self.swapchain, None);
            self.swapchain = vk::SwapchainKHR::null();
            self.images.clear();
        }
    }
}
impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: children are destroyed after idle and before the device; command buffers are freed with the pool.
        unsafe {
            character::idle_before_cleanup(self.ctx.device.device_wait_idle());
            self.retired_particles
                .drain_after_idle(|bank| bank.release_completed());
            self.character.take();
            self.particles.take();
            self.destroy_swapchain();
            self.pages.take();
            self.ground.take();
            self.textures.take();
            self.material.take();
            let d = &self.ctx.device;
            d.destroy_buffer(self.buffer, None);
            d.free_memory(self.memory, None);
            self.charge.take();
        }
    }
}
fn color_range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .level_count(1)
        .layer_count(1)
}

fn capture_format(format: vk::Format) -> bool {
    matches!(
        format,
        vk::Format::B8G8R8A8_SRGB
            | vk::Format::B8G8R8A8_UNORM
            | vk::Format::R8G8B8A8_SRGB
            | vk::Format::R8G8B8A8_UNORM
    )
}
