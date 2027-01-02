//! Explicit opt-in only. A real device and sync validation, no surface.
//! Neither the ordinary tests nor the client constructor call this probe.
#[path = "frame_probe.rs"]
mod frame_probe;

use super::{Config, Image, Queue, Result, Uploads, staging::select_memory};
use ash::{Entry, vk};
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};

const COUNT: usize = 6;
const SIZE: usize = 200; // 2 layers * (7*3 + 3*1 + 1*1) * 4
const TIMEOUT: u64 = 30_000_000_000;

unsafe extern "system" fn report(
    _: vk::DebugUtilsMessageSeverityFlagsEXT,
    _: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    user: *mut c_void,
) -> vk::Bool32 {
    // SAFETY: the test keeps this counter alive until instance destruction.
    // The callback reads only the current validation message.
    unsafe {
        if !user.is_null() {
            (*user.cast::<AtomicUsize>()).fetch_add(1, Ordering::Relaxed);
        }
        if !data.is_null() && !(*data).p_message.is_null() {
            use std::io::Write as _;
            let _ = writeln!(
                std::io::stderr(),
                "GPU-073 validation: {:?}",
                CStr::from_ptr((*data).p_message)
            );
        }
    }
    vk::FALSE
}

struct Context<'a> {
    _entry: Entry,
    instance: ash::Instance,
    debug: ash::ext::debug_utils::Instance,
    messenger: vk::DebugUtilsMessengerEXT,
    _validation: &'a AtomicUsize,
}

impl<'a> Context<'a> {
    fn new(validation: &'a AtomicUsize, version: u32) -> Result<Self> {
        // SAFETY: the dynamic loader outlives every handle. The layer and
        // extensions are mandatory; creation errors fail this ignored test.
        unsafe {
            let entry = Entry::load()?;
            let layers = [c"VK_LAYER_KHRONOS_validation".as_ptr()];
            let extensions = [
                ash::ext::debug_utils::NAME.as_ptr(),
                ash::ext::validation_features::NAME.as_ptr(),
            ];
            let features = [vk::ValidationFeatureEnableEXT::SYNCHRONIZATION_VALIDATION];
            let mut sync =
                vk::ValidationFeaturesEXT::default().enabled_validation_features(&features);
            let mut debug_info = vk::DebugUtilsMessengerCreateInfoEXT::default()
                .message_severity(
                    vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                        | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
                )
                .message_type(
                    vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                        | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                        | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
                )
                .pfn_user_callback(Some(report))
                .user_data(std::ptr::from_ref(validation).cast_mut().cast());
            let app = vk::ApplicationInfo::default()
                .application_name(c"GPU073")
                .api_version(version);
            let create = vk::InstanceCreateInfo::default()
                .application_info(&app)
                .enabled_layer_names(&layers)
                .enabled_extension_names(&extensions)
                .push_next(&mut sync)
                .push_next(&mut debug_info);
            let instance = entry.create_instance(&create, None)?;
            debug_info.p_next = std::ptr::null();
            let debug = ash::ext::debug_utils::Instance::new(&entry, &instance);
            let mut ctx = Self {
                _entry: entry,
                instance,
                debug,
                messenger: vk::DebugUtilsMessengerEXT::null(),
                _validation: validation,
            };
            ctx.messenger = ctx.debug.create_debug_utils_messenger(&debug_info, None)?;
            Ok(ctx)
        }
    }
}
impl Drop for Context<'_> {
    fn drop(&mut self) {
        // SAFETY: the nested probe has already destroyed its device.
        unsafe {
            if self.messenger != vk::DebugUtilsMessengerEXT::null() {
                self.debug
                    .destroy_debug_utils_messenger(self.messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

struct Device(ash::Device);
impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the probe is synchronous at teardown, all children gone.
        unsafe {
            self.0.destroy_device(None);
        }
    }
}

struct Resources<'a> {
    d: &'a ash::Device,
    images: [vk::Image; COUNT],
    memory: [vk::DeviceMemory; COUNT],
    buffer: vk::Buffer,
    readback: vk::DeviceMemory,
    coherent: bool,
    pool: vk::CommandPool,
    fence: vk::Fence,
    pending: bool,
}
impl<'a> Resources<'a> {
    fn new(
        d: &'a ash::Device,
        props: &vk::PhysicalDeviceMemoryProperties,
        gfx: u32,
    ) -> Result<Self> {
        let mut r = Self {
            d,
            images: [vk::Image::null(); COUNT],
            memory: [vk::DeviceMemory::null(); COUNT],
            buffer: vk::Buffer::null(),
            readback: vk::DeviceMemory::null(),
            coherent: false,
            pool: vk::CommandPool::null(),
            fence: vk::Fence::null(),
            pending: false,
        };
        // SAFETY: native synthetic inputs only. Resources owns every handle
        // immediately, even when creation of a later image or its memory fails.
        unsafe {
            for i in 0..COUNT {
                let info = vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format(i))
                    .extent(vk::Extent3D {
                        width: 7,
                        height: 3,
                        depth: 1,
                    })
                    .mip_levels(3)
                    .array_layers(2)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .usage(
                        vk::ImageUsageFlags::TRANSFER_DST
                            | vk::ImageUsageFlags::TRANSFER_SRC
                            | vk::ImageUsageFlags::SAMPLED,
                    );
                r.images[i] = d.create_image(&info, None)?;
                let req = d.get_image_memory_requirements(r.images[i]);
                if req.size > 8 << 20 || req.memory_type_bits == 0 {
                    return Err("Probe image memory".into());
                }
                let alloc = vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(req.memory_type_bits.trailing_zeros());
                r.memory[i] = d.allocate_memory(&alloc, None)?;
                d.bind_image_memory(r.images[i], r.memory[i], 0)?;
            }
            r.buffer = d.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size((COUNT * SIZE) as u64)
                    .usage(vk::BufferUsageFlags::TRANSFER_DST)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = d.get_buffer_memory_requirements(r.buffer);
            if req.size > 8 << 20 {
                return Err("Probe readback memory".into());
            }
            let (index, coherent) = select_memory(props, req.memory_type_bits)?;
            r.coherent = coherent;
            r.readback = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(index),
                None,
            )?;
            d.bind_buffer_memory(r.buffer, r.readback, 0)?;
            r.pool = d.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(gfx),
                None,
            )?;
            r.fence = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
        }
        Ok(r)
    }

    fn verify(&mut self, graphics: vk::Queue, expected: &[u8]) -> Result<()> {
        let d = self.d;
        // SAFETY: all upload tokens have completed on this queue. Read
        // individual layers using fixed offsets independent of the planner.
        unsafe {
            let cmd = d.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(self.pool)
                    .command_buffer_count(1)
                    .level(vk::CommandBufferLevel::PRIMARY),
            )?[0];
            d.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default())?;
            for (i, &image) in self.images.iter().enumerate() {
                let barrier = vk::ImageMemoryBarrier::default()
                    .image(image)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                    .src_access_mask(vk::AccessFlags::MEMORY_WRITE | vk::AccessFlags::MEMORY_READ)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .level_count(3)
                            .layer_count(2),
                    );
                d.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::ALL_COMMANDS,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[barrier],
                );
                for (mip, width, height, base, stride) in
                    [(0, 7, 3, 0, 84), (1, 3, 1, 168, 12), (2, 1, 1, 192, 4)]
                {
                    for layer in 0..2 {
                        let region = vk::BufferImageCopy::default()
                            .buffer_offset((i * SIZE) as u64 + u64::from(base + layer * stride))
                            .image_extent(vk::Extent3D {
                                width,
                                height,
                                depth: 1,
                            })
                            .image_subresource(
                                vk::ImageSubresourceLayers::default()
                                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                                    .mip_level(mip)
                                    .base_array_layer(layer)
                                    .layer_count(1),
                            );
                        d.cmd_copy_image_to_buffer(
                            cmd,
                            image,
                            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                            self.buffer,
                            &[region],
                        );
                    }
                }
            }
            let host = vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ);
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[host],
                &[],
                &[],
            );
            d.end_command_buffer(cmd)?;
            d.queue_submit(
                graphics,
                &[vk::SubmitInfo::default().command_buffers(&[cmd])],
                self.fence,
            )?;
            self.pending = true;
            d.wait_for_fences(&[self.fence], true, TIMEOUT)?;
            self.pending = false;
            let ptr = d.map_memory(
                self.readback,
                0,
                vk::WHOLE_SIZE,
                vk::MemoryMapFlags::empty(),
            )?;
            let result = if self.coherent {
                Ok(())
            } else {
                d.invalidate_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                    .memory(self.readback)
                    .size(vk::WHOLE_SIZE)])
            };
            let equal = result.is_ok()
                && !ptr.is_null()
                && std::slice::from_raw_parts(ptr.cast::<u8>(), COUNT * SIZE) == expected;
            d.unmap_memory(self.readback);
            result?;
            if !equal {
                return Err("Upload readback mismatch".into());
            }
        }
        Ok(())
    }
}
impl Drop for Resources<'_> {
    fn drop(&mut self) {
        // SAFETY: Uploads drops first. The extra fence covers readback if
        // its explicit wait failed. Do not free pending work on unknown errors.
        unsafe {
            let d = self.d;
            if self.pending {
                super::super::character::idle_before_cleanup(d.wait_for_fences(
                    &[self.fence],
                    true,
                    u64::MAX,
                ));
            }
            d.destroy_fence(self.fence, None);
            d.destroy_command_pool(self.pool, None);
            d.destroy_buffer(self.buffer, None);
            d.free_memory(self.readback, None);
            for i in 0..COUNT {
                d.destroy_image(self.images[i], None);
                d.free_memory(self.memory[i], None);
            }
        }
    }
}
fn format(i: usize) -> vk::Format {
    if i & 1 == 0 {
        vk::Format::R8G8B8A8_UNORM
    } else {
        vk::Format::R8G8B8A8_SRGB
    }
}

fn probe(context: &Context<'_>, timeline: bool) -> Result<()> {
    let instance = &context.instance;
    // SAFETY: the live instance and selected physical device have matching
    // versions. The timeline query is only used on the 1.2 path.
    let devices = unsafe { instance.enumerate_physical_devices()? };
    let mut selected = None;
    for physical in devices {
        // SAFETY: enumerated above. All outputs live through the queries.
        let (props, families, memory) = unsafe {
            (
                instance.get_physical_device_properties(physical),
                instance.get_physical_device_queue_family_properties(physical),
                instance.get_physical_device_memory_properties(physical),
            )
        };
        let Some(gfx) = families
            .iter()
            .position(|q| q.queue_count != 0 && q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        else {
            continue;
        };
        if timeline {
            if props.api_version < vk::API_VERSION_1_2 {
                continue;
            }
            let mut features = vk::PhysicalDeviceTimelineSemaphoreFeatures::default();
            // SAFETY: chain lives through the 1.2 feature query.
            unsafe {
                instance.get_physical_device_features2(
                    physical,
                    &mut vk::PhysicalDeviceFeatures2::default().push_next(&mut features),
                );
            }
            if features.timeline_semaphore == 0 {
                continue;
            }
        }
        let transfer = families
            .iter()
            .enumerate()
            .find(|(i, q)| {
                *i != gfx
                    && q.queue_count != 0
                    && q.queue_flags.contains(vk::QueueFlags::TRANSFER)
                    && !q.queue_flags.contains(vk::QueueFlags::GRAPHICS)
            })
            .map(|(i, _)| i as u32)
            .filter(|_| timeline);
        selected = Some((physical, props, memory, gfx as u32, transfer));
        break;
    }
    let (physical, props, memory, gfx, transfer) =
        selected.ok_or("Required upload test profile unavailable")?;
    let priority = [1.];
    let queue = |family| {
        vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&priority)
    };
    let mut requests = vec![queue(gfx)];
    if let Some(f) = transfer {
        requests.push(queue(f));
    }
    let mut feature =
        vk::PhysicalDeviceTimelineSemaphoreFeatures::default().timeline_semaphore(true);
    let mut create = vk::DeviceCreateInfo::default().queue_create_infos(&requests);
    if timeline {
        create = create.push_next(&mut feature);
    }
    // SAFETY: queue families and feature checked above, borrowed nodes live.
    let device = Device(unsafe { instance.create_device(physical, &create, None)? });
    let d = &device.0;
    super::super::programs::exercise_cache(d)?;
    // SAFETY: each requested family enables index zero.
    let get = |family| Queue {
        // SAFETY: Both candidate families were requested on this device with at least one queue.
        handle: unsafe { d.get_device_queue(family, 0) },
        family,
    };
    let graphics = get(gfx);
    let remaining = props
        .limits
        .max_memory_allocation_count
        .checked_sub(COUNT as u32 + 1)
        .filter(|n| *n > 0)
        .ok_or("Probe allocation count")?;
    let mut resources = Resources::new(d, &memory, gfx)?;
    let config = Config {
        graphics,
        transfer: transfer.map(get),
        timeline,
        slots: 2,
        bytes_per_slot: 400,
        budget_bytes: 8 << 20,
        available_allocations: remaining,
    };
    let pixels: Vec<u8> = (0..SIZE * COUNT).map(|i| (i * 37 + i / 7) as u8).collect();
    use super::super::allocations::Ledger;
    // Force admission failure *after* obtaining the buffer requirements.
    // The test device must still be usable and no memory charge may escape.
    let tiny = Ledger::new(&memory, remaining, Some(1))?;
    // SAFETY: same live queues and device as the actual upload below, no
    // work has yet been submitted. Dropping the Result covers either path.
    let denied = unsafe { Uploads::new(d, &memory, &props.limits, config, &tiny) };
    assert!(denied.is_err());
    let refused = tiny.snapshot().total;
    assert_eq!(
        (refused.current_bytes, refused.peak_count, refused.errors),
        (0, 0, 1)
    );
    let ledger = Ledger::new(&memory, 1, Some(config.budget_bytes))?;
    // SAFETY: this test is the sole queue user. Resources is declared first,
    // so the uploader retires its work before any image or device is dropped.
    let mut uploader = unsafe { Uploads::new(d, &memory, &props.limits, config, &ledger)? };
    let mut tokens = Vec::new();
    for pair in 0..3 {
        if pair == 2 && !uploader.wait(tokens[0], TIMEOUT)? {
            return Err("First batch timeout".into());
        }
        let mut batch = None;
        for i in 2 * pair..2 * pair + 2 {
            let input = Image {
                image: resources.images[i],
                format: format(i),
                width: 7,
                height: 3,
                layers: 2,
                mip_levels: 3,
                bytes: &pixels[SIZE * i..SIZE * (i + 1)],
            };
            // SAFETY: fresh, bound matching images. Each is enqueued once.
            let token = unsafe { uploader.enqueue(input)? }.ok_or("Unexpected backpressure")?;
            if batch.is_some_and(|t| t != token) || uploader.poll(token)? {
                return Err("Broken batch token".into());
            }
            batch = Some(token);
        }
        if uploader.flush()? != batch {
            return Err("Unexpected flush".into());
        }
        tokens.push(batch.ok_or("Missing upload token")?);
    }
    for t in tokens {
        if !uploader.wait(t, TIMEOUT)? || !uploader.poll(t)? {
            return Err("Upload timeout".into());
        }
    }
    let stats = uploader.stats();
    if stats.images != 6
        || stats.batches != 3
        || stats.bytes != 1200
        || stats.submits != if transfer.is_some() { 6 } else { 3 }
        || stats.pools != if transfer.is_some() { 4 } else { 2 }
    {
        return Err("Upload statistics mismatch".into());
    }
    // SAFETY: Vulkan specifies a null-terminated device name.
    let name = unsafe { CStr::from_ptr(props.device_name.as_ptr()) };
    eprintln!(
        "GPU073 {name:?} {:?} driver={} graphics={gfx} transfer={transfer:?} timeline={timeline} {stats:?}",
        props.device_type, props.driver_version
    );
    let actual = ledger.snapshot().total;
    assert_eq!(actual.current_count, 1);
    assert!(actual.current_bytes >= 800);
    let mut retired = super::super::allocations::Retire::new(1)?;
    retired.push(1, uploader).map_err(|(e, _)| e)?;
    assert_eq!(retired.complete(0, drop)?, 0);
    assert_eq!(ledger.snapshot().total, actual);
    assert_eq!(retired.complete(1, drop)?, 1);
    let after = ledger.snapshot().total;
    assert_eq!((after.current_count, after.current_bytes), (0, 0));
    assert_eq!(after.peak_bytes, actual.current_bytes);
    eprintln!("staging before retirement {actual:?}, after {after:?}");
    // The same one-allocation budget must be reusable with identical costs.
    for _ in 0..8 {
        // SAFETY: previous uploader has been retired and no commands from
        // these short-lived owners are submitted. Device is still live.
        let again = unsafe { Uploads::new(d, &memory, &props.limits, config, &ledger)? };
        assert_eq!(ledger.snapshot().total, actual);
        drop(again);
        assert_eq!(ledger.snapshot().total, after);
    }
    resources.verify(graphics.handle, &pixels)
}

fn run(timeline: bool) -> Result<()> {
    let issues = AtomicUsize::new(0);
    {
        let version = if timeline {
            vk::API_VERSION_1_2
        } else {
            vk::API_VERSION_1_0
        };
        let context = Context::new(&issues, version)?;
        probe(&context, timeline)?;
    }
    assert_eq!(
        issues.load(Ordering::Relaxed),
        0,
        "validation through teardown"
    );
    Ok(())
}

#[test]
#[ignore = "GPU-073 headless Vulkan 1.0, requires GPU lock and validation"]
fn graphics_fence_roundtrip() -> Result<()> {
    run(false)
}

#[test]
#[ignore = "GPU-073 headless Vulkan 1.2, requires GPU lock, timeline and validation"]
fn timeline_roundtrip() -> Result<()> {
    run(true)
}
