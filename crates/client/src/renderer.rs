//! Small native Vulkan renderer. All GPU handles have one owner and are released in reverse order.
#[path = "renderer/allocations.rs"]
pub(crate) mod allocations;
#[path = "renderer/blur.rs"]
mod blur;
#[path = "renderer/effect_retry.rs"]
mod effect_retry;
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
#[path = "renderer/frame.rs"]
mod frame;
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
#[path = "renderer/materials.rs"]
mod materials;
#[path = "renderer/overlay.rs"]
mod overlay;
#[path = "renderer/overlay_clip.rs"]
pub(crate) mod overlay_clip;
#[path = "renderer/pipelines.rs"]
mod pipelines;
#[path = "renderer/readback.rs"]
mod readback;
#[cfg(test)]
#[path = "renderer/skin_draw_gpu.rs"]
mod skin_draw_gpu;
#[cfg(test)]
#[path = "renderer/skin_probe_gpu.rs"]
mod skin_probe_gpu;
#[path = "renderer/slots.rs"]
mod slots;
#[path = "renderer/swapchain.rs"]
mod swapchain;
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
use crate::projection::CameraPose;
#[cfg_attr(test, allow(unused_imports))]
pub(crate) use character::CharacterMeshInput;
pub(crate) use character::validate_player_camera;
pub(crate) use character::{CharacterFrame, CharacterHandle, CharacterPlan};
use glam::{Mat4, Vec3};
use gpu_timing::GpuTiming;
#[cfg(test)]
pub use lighting::LightStats;
use materials::MaterialGpu;
#[cfg(test)]
pub use materials::MaterialStats;
#[cfg(test)]
pub(crate) use materials::{AllocationAccountingError, MaterialAllocationSummary};
pub(crate) use pipelines::PipelineCulling;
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
#[cfg(test)]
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
    #[cfg(test)]
    Material,
}
fn validate_character_profile(
    profile: CharacterProfile,
    has_material: bool,
    has_legacy_geometry: bool,
) -> Result<()> {
    match (profile, has_material, has_legacy_geometry) {
        (CharacterProfile::Legacy, false, _) => Ok(()),
        #[cfg(test)]
        (CharacterProfile::Material, true, false) => Ok(()),
        (CharacterProfile::Legacy, true, _) => {
            Err("MaterialScene+character mixing is unsupported".into())
        }
        #[cfg(test)]
        (CharacterProfile::Material, false, _) => {
            Err("Material character profile requires MaterialScene".into())
        }
        #[cfg(test)]
        (CharacterProfile::Material, true, true) => {
            Err("Material character profile rejects legacy geometry".into())
        }
    }
}
#[derive(Clone, Copy)]
enum CharacterInput<'frame, 'data> {
    Legacy(&'frame CharacterFrame<'data>),
    #[cfg(test)]
    Material(&'frame CharacterFrame<'data>),
    Player(Option<&'frame CharacterFrame<'data>>),
}
impl<'frame, 'data> CharacterInput<'frame, 'data> {
    fn profile(self) -> CharacterProfile {
        match self {
            Self::Legacy(_) | Self::Player(..) => CharacterProfile::Legacy,
            #[cfg(test)]
            Self::Material(_) => CharacterProfile::Material,
        }
    }
    fn frame(self) -> Option<&'frame CharacterFrame<'data>> {
        match self {
            Self::Legacy(frame) => Some(frame),
            #[cfg(test)]
            Self::Material(frame) => Some(frame),
            Self::Player(frame) => frame,
        }
    }
    fn camera(
        self,
        pose: CameraPose,
        extent: [u32; 2],
    ) -> std::result::Result<Mat4, character::CharacterError> {
        match self {
            Self::Player(_) => validate_player_camera(pose, extent),
            Self::Legacy(_) => character::validate_camera(pose, extent),
            #[cfg(test)]
            Self::Material(_) => character::validate_camera(pose, extent),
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
    versions: DeviceVersions,
    /// One means anisotropy was unavailable; otherwise the enabled device
    /// feature and physical sampler limit have both been checked.
    texture_anisotropy: f32,
    /// Full enabled hardware limit for explicit material requests. Unlike the
    /// preserved legacy policy this is not capped to eight or silently clamped.
    sampler_anisotropy_limit: f32,
    storage_buffer_class: bool,
    viewport_limits: inspect::ViewportLimits,
}
/// Model and driver of the device actually used. No adapter serial numbers.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub(crate) struct DeviceVersions {
    vendor: u32,
    device: u32,
    driver: u32,
    api: u32,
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
                versions: DeviceVersions {
                    vendor: props.vendor_id,
                    device: props.device_id,
                    driver: props.driver_version,
                    api: props.api_version,
                },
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
    pub post_frames: [u64; 4],
    pub post_overlaps: [u64; 4],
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
    pipeline_culling: PipelineCulling,
    outline: vk::Pipeline,
    ground: Option<Box<ground::GroundGpu>>,
    pages: Option<Box<catalog::Stream>>,
    particles: Option<particles::ParticleGpu>,
    // Particle frames drain both slots. A newly installed bank has no last
    // use yet and may be replaced repeatedly without growing this queue.
    retired_particles: allocations::Retire<particles::ParticleGpu>,
    last_submit: u64,
    timed_presents: u64,
    particles_used: bool,
    bodies_pipeline: vk::Pipeline,
    ground_pipeline: vk::Pipeline,
    ground_mask: vk::Pipeline,
    halo: Option<Halo>,
    outline_retry: effect_retry::Retry,
    overlay: Option<overlay::Pipeline>,
    background: Option<blur::Background>,
    background_retry: effect_retry::Retry,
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

enum SceneSource<'a> {
    Cache(Option<&'a native_assets::cache::SceneCache>),
    #[cfg(test)]
    Synthetic(&'a native_assets::cache::materials::scene::MaterialScene),
}

impl<'a> SceneSource<'a> {
    fn prepare(
        self,
    ) -> Result<(
        Option<&'a native_assets::cache::SceneCache>,
        Option<materials::Plan<'a>>,
    )> {
        let (cache, material) = match self {
            Self::Cache(cache) => (cache, None),
            #[cfg(test)]
            Self::Synthetic(input) => (None, Some(input)),
        };
        Ok((cache, material.map(materials::prepare).transpose()?))
    }
}

#[derive(Default)]
struct TextureInit {
    memory_limit: Option<u64>,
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
            SceneSource::Cache(scene),
            gpu_timing,
            TextureInit {
                memory_limit,
                ..TextureInit::default()
            },
        )
    }
}

// Only verification targets can supply a synthetic scene or use its draw API.
#[cfg(test)]
impl Renderer {
    /// Execute only the supported synthetic template from the shared validated
    /// contract. Unsupported readiness/semantics fail before GPU setup.
    pub fn from_material_scene(
        window: &Window,
        validation: bool,
        capture_enabled: bool,
        uncapped: bool,
        scene: &native_assets::cache::materials::scene::MaterialScene,
        gpu_timing: bool,
    ) -> Result<Self> {
        Self::new_internal(
            window,
            validation,
            capture_enabled,
            uncapped,
            SceneSource::Synthetic(scene),
            gpu_timing,
            TextureInit::default(),
        )
    }

    pub fn material_stats(&self) -> MaterialStats {
        self.material
            .as_ref()
            .map_or_else(MaterialStats::default, |material| material.stats)
    }

    /// Successful requested allocations owned by MaterialGpu only; no GPU query.
    pub(crate) fn material_allocation_summary(
        &self,
    ) -> std::result::Result<Option<MaterialAllocationSummary>, AllocationAccountingError> {
        self.material
            .as_ref()
            .map(MaterialGpu::allocation_summary)
            .transpose()
    }

    pub(crate) fn material_allocation_requirements_for_test(
        &self,
    ) -> std::result::Result<Option<MaterialAllocationSummary>, AllocationAccountingError> {
        self.material
            .as_ref()
            .map(MaterialGpu::queried_allocation_summary)
            .transpose()
    }

    pub fn material_sampler_stats(&self) -> &[TextureSamplingStats] {
        self.material
            .as_ref()
            .map_or(&[], |material| material.sampling_stats.as_slice())
    }

    pub fn material_light_stats(&self) -> LightStats {
        self.material
            .as_ref()
            .and_then(|material| material.lighting.as_ref())
            .map_or_else(LightStats::default, |lighting| lighting.stats)
    }

    pub(crate) fn light_residency_for_test(&self) -> u64 {
        self.material
            .as_ref()
            .and_then(|material| material.lighting.as_ref())
            .map_or(0, |lighting| lighting.residency)
    }

    pub fn draw_material(
        &mut self,
        eye: Vec3,
        target: Vec3,
        capture: Option<&Path>,
    ) -> Result<DrawOutcome> {
        if self.material.is_none() {
            return Err("Renderer has no MaterialScene".into());
        }
        self.draw_inner(
            None,
            CameraPose::observer(eye, target),
            capture,
            false,
            None,
        )
    }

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
            SceneSource::Cache(Some(scene)),
            false,
            TextureInit {
                memory_limit: None,
                encoding,
                probe_lod,
            },
        )
    }

    #[allow(dead_code)]
    pub(crate) fn target_format_for_test(&self) -> vk::Format {
        self.format
    }

    #[allow(dead_code)]
    pub(crate) fn texture_residency_for_test(&self) -> u64 {
        self.textures
            .as_ref()
            .map_or(0, |textures| textures.residency)
    }

    #[allow(dead_code)]
    pub(crate) fn texture_uploads_for_test(&self) -> u64 {
        self.textures
            .as_ref()
            .map_or(0, |textures| textures.uploads)
    }

    pub(crate) fn material_residency_for_test(&self) -> Vec<(u64, u64)> {
        self.material.as_ref().map_or_else(Vec::new, |material| {
            material
                .resources
                .iter()
                .map(|texture| (texture.residency, texture.uploads))
                .collect()
        })
    }
}

impl Renderer {
    fn new_internal(
        window: &Window,
        validation: bool,
        capture_enabled: bool,
        uncapped: bool,
        source: SceneSource<'_>,
        gpu_timing: bool,
        texture_init: TextureInit,
    ) -> Result<Self> {
        let (scene, plan) = source.prepare()?;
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
            pipeline_culling: PipelineCulling::default(),
            outline: vk::Pipeline::null(),
            ground: None,
            pages: None,
            particles: None,
            retired_particles: allocations::Retire::new(1)?,
            last_submit: 0,
            timed_presents: 0,
            particles_used: false,
            bodies_pipeline: vk::Pipeline::null(),
            ground_pipeline: vk::Pipeline::null(),
            ground_mask: vk::Pipeline::null(),
            halo: None,
            outline_retry: Default::default(),
            overlay: None,
            background: None,
            background_retry: Default::default(),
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
            if plan.is_none() {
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
        if let Some(plan) = plan {
            let material = MaterialGpu::new(&r.ctx, plan)?;
            // Check the synthetic owners once before publishing their handles.
            if material.allocation_summary()?.tracked_material.allocations
                != material.live_memory_allocation_count()?
            {
                return Err("Material allocation count disagrees with live handles".into());
            }
            r.material = Some(material);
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
    #[cfg(test)]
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
            // Both slots have completed, including an optional preview's last frame.
            self.collect_idle_gpu_times()?;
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
            CameraPose::observer(eye, target),
            capture,
            true,
            Some(CharacterInput::Legacy(frame)),
        )
    }
    /// Draw the body, its first-person subset, or neither. Both views share one installation.
    pub(crate) fn draw_player_view(
        &mut self,
        geometry: &SceneGeometry,
        pose: CameraPose,
        capture: Option<&Path>,
        frame: Option<&CharacterFrame<'_>>,
    ) -> Result<DrawOutcome> {
        self.draw_inner(
            Some(geometry),
            pose,
            capture,
            true,
            Some(CharacterInput::Player(frame)),
        )
    }
    #[cfg(test)]
    pub(crate) fn draw_material_with_character(
        &mut self,
        eye: Vec3,
        target: Vec3,
        capture: Option<&Path>,
        frame: &CharacterFrame<'_>,
    ) -> Result<DrawOutcome> {
        self.draw_inner(
            None,
            CameraPose::observer(eye, target),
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

    pub(crate) fn device_versions(&self) -> DeviceVersions {
        self.ctx.versions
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
    /// Caller has waited for both slot fences or device idle.
    unsafe fn collect_idle_gpu_times(&mut self) -> Result<()> {
        for slot in std::iter::once(&mut self.frame).chain(self.other.as_mut()) {
            if let Some(timing) = &mut slot.timing {
                // SAFETY: the caller has established completion for both pools.
                unsafe { timing.collect_completed()? };
            }
        }
        Ok(())
    }

    /// True when timestamp queries were actually allocated for this renderer.
    pub(crate) fn gpu_timing_active(&self) -> bool {
        self.frame.timing.is_some()
    }

    /// Only consumes host results, including the inactive slot on a transition.
    pub(crate) fn drain_gpu_times(&mut self, samples: &mut crate::profiling::Samples) {
        if let Some(timing) = &mut self.frame.timing {
            let other = self.other.as_mut().and_then(|s| s.timing.as_mut());
            timing.frames.drain(other.map(|t| &mut t.frames), samples);
        }
    }

    /// Shutdown only. Reuse the guarded fences if the final draw(s) have not
    /// already been retired by preview completion or a swapchain rebuild.
    pub(crate) fn finish_gpu_times(
        &mut self,
        samples: &mut crate::profiling::Samples,
    ) -> Result<()> {
        if std::iter::once(&self.frame)
            .chain(self.other.as_ref())
            .any(|slot| slot.timing.as_ref().is_some_and(|t| t.frames.pending()))
        {
            self.wait_and_retire()?;
        }
        self.drain_gpu_times(samples);
        Ok(())
    }

    #[cfg(test)]
    pub fn take_gpu_frame_time_ms(&mut self) -> Option<f64> {
        self.frame.timing.as_mut()?.frames.take_raw_ms()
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
        if with_menu_blur
            && self.background.is_none()
            && self.background_retry.ready(self.last_submit)
        {
            let result = blur::Background::new(self);
            let pressure = result.is_err();
            self.background = self.ctx.ledger.optional(result)?;
            if self.background.is_none() {
                self.background_retry
                    .failed(self.last_submit, pressure, "Menu blur");
            } else {
                self.background_retry.recovered("Menu blur");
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

    /// Presentation success and the need to recreate are independent on SUBOPTIMAL surfaces.
    pub fn draw(
        &mut self,
        geometry: &SceneGeometry,
        pose: CameraPose,
        capture: Option<&Path>,
    ) -> Result<DrawOutcome> {
        self.draw_inner(Some(geometry), pose, capture, true, None)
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
        self.draw_inner(
            Some(geometry),
            CameraPose::observer(eye, target),
            capture,
            enabled,
            None,
        )
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn culling_stats_for_test(&self) -> culling::DrawStats {
        self.culling_stats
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
