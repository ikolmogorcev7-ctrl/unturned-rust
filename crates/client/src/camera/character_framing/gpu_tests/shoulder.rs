//! GPU-023 checks a moving figure from both shoulders in a wide viewport.
mod reference;

use super::capture_directory;
use crate::renderer::{CharacterMeshInput, CharacterPlan, Renderer};
use glam::Vec3;
use native_assets::source::sha256;
use native_engine::rig::Affine;
use reference::{Control, EXTENT, INDICES, PATCH_RADIUS, PHASES, TINTS};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::pump_events::EventLoopExtPumpEvents,
    window::{Window, WindowId},
};

const CAPTURE_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_ATTEMPTS: usize = 3;
const MAX_REQUEST_BYTES: u64 = 8 * 1024;
const MAX_PNG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_REPORT_BYTES: u64 = 64 * 1024;
const RECEIPT_FILENAME: &str = "shoulder-receipt.json";
const RECEIPT_PREFIX: &str = "GPU023_RECEIPT=";
const TITLE: &str = "Automated test";
const PATCH_PIXELS: usize = (2 * PATCH_RADIUS as usize + 1).pow(2);

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Backend {
    Hardware,
    Software,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CaptureRequest {
    directory: PathBuf,
    backend: Backend,
}

#[test]
#[ignore = "requires a Vulkan window, Khronos/sync validation and tools/dev.ps1 -Gpu"]
fn captures_moving_figure_from_both_shoulders() {
    let backend = match std::env::var("GPU023_BACKEND").as_deref() {
        Ok("hardware") => Backend::Hardware,
        Ok("software") => Backend::Software,
        _ => panic!("set GPU023_BACKEND to hardware or software"),
    };
    let root = output_root();
    let requested =
        std::env::var_os("GPU023_OUTPUT_DIR").map_or_else(|| root.join("gpu023"), PathBuf::from);
    let directory =
        capture_directory(&root, Some(&requested)).expect("create GPU023 run directory");
    let request = CaptureRequest { directory, backend };

    // This test always supervises a distinct test. Inherited environment
    // variables cannot enter the capture worker or either CPU probe directly.
    let input = serde_json::to_vec(&request).unwrap();
    assert!(input.len() as u64 <= MAX_REQUEST_BYTES);
    let (stdout, stderr) = run_worker(
        &request.directory,
        "gpu023_capture_worker",
        CAPTURE_TIMEOUT,
        Some(&input),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    println!("{stdout}");
    assert_eq!(
        stdout
            .lines()
            .filter(|line| line.starts_with("test result: ok. 1 passed;"))
            .count(),
        1,
        "expected the exact child test to run once"
    );
    assert!(
        !stderr.contains("Vulkan ERROR") && !stderr.contains("Vulkan WARNING"),
        "{stderr}"
    );
    let mut receipts = stdout.lines().filter_map(|line| {
        line.split_once(RECEIPT_PREFIX)
            .map(|(_, path)| Path::new(path))
    });
    let receipt_path = request.directory.join(RECEIPT_FILENAME);
    assert_eq!(receipts.next(), Some(receipt_path.as_path()));
    assert!(receipts.next().is_none());
    verify_receipt(&request, &receipt_path);
}

#[test]
#[ignore = "GPU023 capture worker; invoke the supervising test through tools/dev.ps1 -Gpu"]
fn gpu023_capture_worker() {
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_REQUEST_BYTES + 1)
        .read_to_end(&mut input)
        .unwrap();
    assert!(input.len() as u64 <= MAX_REQUEST_BYTES);
    let request: CaptureRequest = serde_json::from_slice(&input)
        .expect("GPU023 capture worker requires the supervising test's stdin request");
    let root = fs::canonicalize(output_root()).unwrap();
    assert!(request.directory.is_dir());
    assert_eq!(
        request.directory,
        fs::canonicalize(&request.directory).unwrap()
    );
    assert!(request.directory != root && request.directory.starts_with(root));
    capture(&request);
}

fn output_root() -> PathBuf {
    let root = std::env::var_os("UNTURNED_AGENT_OUTPUTS").map(PathBuf::from);
    #[cfg(windows)]
    let root = root.expect("run the GPU023 capture through tools/dev.ps1 -Gpu");
    #[cfg(not(windows))]
    let root = root.unwrap_or_else(std::env::temp_dir);
    root
}

fn wait_for_worker(child: &mut Child, deadline: Instant) -> io::Result<ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            result => {
                let error = result.err().unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::TimedOut, "GPU023 worker timed out")
                });
                // Stop and reap only our test process before the wrapper releases the GPU lock.
                if let Err(kill_error) = child.kill()
                    && child.try_wait()?.is_none()
                {
                    return Err(io::Error::other(format!(
                        "{error}; could not stop worker: {kill_error}"
                    )));
                }
                child.wait()?;
                return Err(error);
            }
        }
    }
}

fn run_worker(
    directory: &Path,
    test_name: &str,
    timeout: Duration,
    input: Option<&[u8]>,
) -> Result<(String, String), String> {
    let stdout_path = directory.join("worker-stdout.log");
    let stderr_path = directory.join("worker-stderr.log");
    let module = module_path!().split_once("::").unwrap().1;
    let test = format!("{module}::{test_name}");
    let stdin = if let Some(input) = input {
        let path = directory.join("worker-request.json");
        File::create_new(&path)
            .and_then(|mut file| file.write_all(input))
            .map_err(|error| format!("write GPU023 worker request: {error}"))?;
        Stdio::from(File::open(path).map_err(|error| format!("open GPU023 request: {error}"))?)
    } else {
        Stdio::null()
    };
    let deadline = Instant::now() + timeout;
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &test,
            "--nocapture",
            "--test-threads=1",
        ])
        .stdin(stdin)
        .stdout(File::create_new(&stdout_path).unwrap())
        .stderr(File::create_new(&stderr_path).unwrap())
        .spawn()
        .map_err(|error| format!("start GPU023 worker: {error}"))?;
    let status = wait_for_worker(&mut child, deadline);
    let read_log = |path| -> io::Result<String> {
        let bytes = read_bounded(path, MAX_REPORT_BYTES)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    };
    let stdout = read_log(&stdout_path).map_err(|error| format!("read worker stdout: {error}"))?;
    let stderr = read_log(&stderr_path).map_err(|error| format!("read worker stderr: {error}"))?;
    match status {
        Ok(status) if status.success() => Ok((stdout, stderr)),
        Ok(status) => Err(format!(
            "GPU023 worker failed with {status}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        )),
        Err(error) => Err(format!("{error}\nstdout:\n{stdout}\nstderr:\n{stderr}")),
    }
}

#[test]
#[ignore = "GPU023 child-process failure probe"]
fn gpu023_failure_worker() {
    panic!("deliberate GPU023 worker failure");
}

#[test]
#[ignore = "GPU023 child-process timeout probe"]
fn gpu023_timeout_worker() {
    thread::sleep(Duration::from_secs(60));
    panic!("deliberate GPU023 timeout worker was not stopped");
}

#[test]
fn worker_failure_and_timeout_are_reported() {
    let missing_request = tempfile::tempdir().unwrap();
    let error = run_worker(
        missing_request.path(),
        "gpu023_capture_worker",
        Duration::from_secs(10),
        None,
    )
    .unwrap_err();
    assert!(
        error.contains("requires the supervising test's stdin request"),
        "{error}"
    );

    let failure = tempfile::tempdir().unwrap();
    let error = run_worker(
        failure.path(),
        "gpu023_failure_worker",
        Duration::from_secs(10),
        None,
    )
    .unwrap_err();
    assert!(error.contains("GPU023 worker failed"), "{error}");
    assert!(
        error.contains("deliberate GPU023 worker failure"),
        "{error}"
    );

    let stall = tempfile::tempdir().unwrap();
    let error = run_worker(
        stall.path(),
        "gpu023_timeout_worker",
        Duration::from_millis(300),
        None,
    )
    .unwrap_err();
    assert!(error.contains("GPU023 worker timed out"), "{error}");
}

fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "GPU023 output exceeds size limit",
        ));
    }
    Ok(bytes)
}

fn verify_receipt(request: &CaptureRequest, path: &Path) {
    assert_eq!(path, fs::canonicalize(path).unwrap());
    let report: Value = serde_json::from_slice(&read_bounded(path, MAX_REPORT_BYTES).unwrap())
        .expect("parse GPU023 receipt");
    assert_eq!(report["task"], "GPU-023");
    assert_eq!(report["extent"], json!(EXTENT));
    assert_eq!(report["backend"], json!(request.backend));
    assert_eq!(
        report["window"],
        json!({ "title": TITLE, "requested_activation": false })
    );
    assert_eq!(report["installations"], 1);
    assert_eq!(report["worker_timeout_secs"], CAPTURE_TIMEOUT.as_secs());
    assert_eq!(
        report["validation_after_drop"],
        json!({"errors": 0, "warnings": 0, "device_losses": 0})
    );
    assert_eq!(
        report["a_restored_equal"],
        json!({"encoded_png": true, "decoded_rgba": true})
    );
    match request.backend {
        Backend::Hardware => assert!(matches!(
            report["device_type"].as_str(),
            Some("DISCRETE_GPU" | "INTEGRATED_GPU")
        )),
        Backend::Software => assert_eq!(report["device_type"], "CPU"),
    }
    let controls = reference::controls();
    assert_eq!(report["controls"].as_array().unwrap().len(), controls.len());
    let frames = report["frames"].as_array().expect("GPU023 frames");
    assert_eq!(frames.len(), PHASES.len());
    let mut first: Option<CapturedImage> = None;
    for (phase_index, (frame, phase)) in frames.iter().zip(&PHASES).enumerate() {
        assert_eq!(frame["phase"], phase.label);
        assert_eq!(frame["eye"], json!(phase.eye));
        assert_eq!(frame["target"], json!(phase.target));
        assert_eq!(
            frame["attempts"].as_array().unwrap().last().unwrap()["presented"],
            true
        );
        let image_path = Path::new(frame["image"].as_str().expect("captured GPU023 image path"));
        assert_eq!(image_path.parent(), Some(request.directory.as_path()));
        assert_eq!(image_path, fs::canonicalize(image_path).unwrap());
        let image = CapturedImage::read(image_path);
        assert_eq!(frame["png_bytes"], image.png.len());
        assert_eq!(frame["png_sha256"], sha256(&image.png));
        assert_eq!(frame["rgba_sha256"], sha256(&image.rgba));
        assert_eq!(
            frame["comparison"],
            image.check(&controls, phase_index, phase.label)
        );
        match (phase_index, &first) {
            (0, _) => first = Some(image),
            (1, Some(initial)) => assert!(image.rgba != initial.rgba),
            (_, Some(initial)) => {
                assert!(image.png == initial.png && image.rgba == initial.rgba);
            }
            _ => unreachable!(),
        }
    }
}

struct CapturedImage {
    png: Vec<u8>,
    rgba: Vec<u8>,
}

impl CapturedImage {
    fn read(path: &Path) -> Self {
        let png = read_bounded(path, MAX_PNG_BYTES).unwrap();
        let mut reader = png::Decoder::new(Cursor::new(&png)).read_info().unwrap();
        assert_eq!([reader.info().width, reader.info().height], EXTENT);
        let rgba_bytes = (EXTENT[0] * EXTENT[1] * 4) as usize;
        assert_eq!(reader.output_buffer_size(), Some(rgba_bytes));
        let mut rgba = vec![0; rgba_bytes];
        let frame = reader.next_frame(&mut rgba).unwrap();
        assert_eq!(frame.color_type, png::ColorType::Rgba);
        assert_eq!(frame.bit_depth, png::BitDepth::Eight);
        assert_eq!(frame.buffer_size(), rgba_bytes);
        Self { png, rgba }
    }

    fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let offset = ((y * EXTENT[0] + x) * 4) as usize;
        self.rgba[offset..offset + 4].try_into().unwrap()
    }

    fn check(&self, controls: &[Control], phase_index: usize, phase: &str) -> Value {
        let mut max_rgb_error = 0;
        let mut patches = Vec::new();
        for control in controls {
            let [cx, cy] = control.center;
            let expected = control.expected[phase_index];
            let tolerance = control.rgb_tolerance[phase_index];
            let mut patch_error = 0;
            for y in cy - PATCH_RADIUS..=cy + PATCH_RADIUS {
                for x in cx - PATCH_RADIUS..=cx + PATCH_RADIUS {
                    let actual = self.pixel(x, y);
                    let rgb_error = actual[..3]
                        .iter()
                        .zip(&expected[..3])
                        .map(|(actual, expected)| actual.abs_diff(*expected))
                        .max()
                        .unwrap();
                    assert!(
                        rgb_error <= tolerance && actual[3] == expected[3],
                        "{phase} {} [{x},{y}]: expected {expected:?} (RGB tolerance {tolerance}), got {actual:?}",
                        control.label
                    );
                    patch_error = patch_error.max(rgb_error);
                }
            }
            max_rgb_error = max_rgb_error.max(patch_error);
            patches.push(json!({
                "label": control.label, "center": control.center,
                "expected_rgba": expected, "actual_center_rgba": self.pixel(cx, cy),
                "rgb_tolerance": tolerance, "max_rgb_error": patch_error
            }));
        }
        json!({
            "measured_pixels": controls.len() * PATCH_PIXELS,
            "max_rgb_error": max_rgb_error, "patches": patches
        })
    }
}

#[derive(Default)]
struct ShoulderWindow(Option<Window>);

impl ApplicationHandler for ShoulderWindow {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.0.is_none() {
            self.0 = Some(
                events
                    .create_window(
                        Window::default_attributes()
                            .with_title(TITLE)
                            .with_inner_size(PhysicalSize::new(EXTENT[0], EXTENT[1]))
                            .with_active(false),
                    )
                    .unwrap(),
            );
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

fn create_window() -> (EventLoop<()>, ShoulderWindow) {
    let mut builder = EventLoop::builder();
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        builder.with_any_thread(true);
    }
    #[cfg(target_os = "linux")]
    {
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_any_thread(true);
    }
    let mut events = builder.build().unwrap();
    let mut window = ShoulderWindow::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.0.is_none() {
        events.pump_app_events(Some(Duration::ZERO), &mut window);
        assert!(
            Instant::now() < deadline,
            "GPU023 window creation timed out"
        );
        thread::sleep(Duration::from_millis(2));
    }
    (events, window)
}

fn validation_counts() -> [usize; 3] {
    [
        Renderer::validation_errors(),
        Renderer::validation_warnings(),
        Renderer::character_cleanup_losses_for_test(),
    ]
}

fn verify_device_type(selected: &Value, backend: Backend) -> ash::vk::PhysicalDeviceType {
    use ash::{Entry, vk};
    use std::ffi::CStr;

    let name = selected["device"]
        .as_str()
        .expect("renderer Vulkan device name");
    // SAFETY: Creation structures are initialized. The loader and instance
    // remain alive during enumeration and physical-device property queries.
    let properties = unsafe {
        let entry = Entry::load().expect("load Vulkan for device verification");
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_0);
        let create = vk::InstanceCreateInfo::default().application_info(&app);
        let instance = entry
            .create_instance(&create, None)
            .expect("Vulkan verification instance");
        let properties = instance.enumerate_physical_devices().map(|devices| {
            devices
                .into_iter()
                .map(|physical| instance.get_physical_device_properties(physical))
                .collect::<Vec<_>>()
        });
        instance.destroy_instance(None);
        properties
    }
    .expect("enumerate Vulkan verification devices");

    let mut matching = properties.iter().filter(|p| {
        // SAFETY: Vulkan specifies a NUL-terminated device_name array.
        let candidate = unsafe { CStr::from_ptr(p.device_name.as_ptr()) }.to_string_lossy();
        candidate == name
            && selected["driver_raw"].as_u64() == Some(u64::from(p.driver_version))
            && selected["physical_api"].as_u64() == Some(u64::from(p.api_version))
            && selected["max_memory_allocations"].as_u64()
                == Some(u64::from(p.limits.max_memory_allocation_count))
            && selected["max_push_constants"].as_u64()
                == Some(u64::from(p.limits.max_push_constants_size))
    });
    let kind = matching
        .next()
        .expect("identify the renderer's Vulkan device")
        .device_type;
    assert!(
        matching.next().is_none(),
        "ambiguous Vulkan device identity: {selected}"
    );
    match backend {
        Backend::Hardware => assert!(
            matches!(
                kind,
                vk::PhysicalDeviceType::DISCRETE_GPU | vk::PhysicalDeviceType::INTEGRATED_GPU
            ),
            "unexpected hardware device {name} ({kind:?})"
        ),
        Backend::Software => assert!(
            kind == vk::PhysicalDeviceType::CPU && name.contains("SwiftShader"),
            "unexpected software device {name} ({kind:?})"
        ),
    }
    kind
}

fn capture(request: &CaptureRequest) {
    for name in ["VK_LAYER_VALIDATE_SYNC", "VK_VALIDATION_VALIDATE_SYNC"] {
        assert_eq!(std::env::var(name).as_deref(), Ok("1"), "set {name}=1");
    }
    if matches!(request.backend, Backend::Hardware) {
        for name in ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES"] {
            assert!(
                std::env::var_os(name).is_none(),
                "remove {name} for the hardware run"
            );
        }
    }
    assert_eq!(validation_counts(), [0; 3]);
    let controls = reference::controls();
    let (mut events, mut window) = create_window();
    let mesh_input = std::array::from_fn::<_, 2, _>(|slot| CharacterMeshInput {
        vertex_count: PHASES[0].positions[slot].len(),
        indices: &INDICES[slot],
        tint: TINTS[slot],
    });
    let plan = Arc::new(CharacterPlan::new([0x23; 32], &mesh_input).unwrap());
    let mut renderer =
        Renderer::new(window.0.as_ref().unwrap(), true, true, true, None, false).unwrap();
    assert_eq!(renderer.dimensions(), EXTENT);
    let device = renderer.character_device_for_test();
    assert!(matches!(
        device["format"].as_str(),
        Some("R8G8B8A8_SRGB" | "B8G8R8A8_SRGB")
    ));
    let device_type = verify_device_type(&device, request.backend);
    let handle = renderer.install_character(plan).unwrap();
    let initial_resident = renderer.character_snapshot_for_test().unwrap();
    let installed = initial_resident.stats;
    assert!(initial_resident.pipeline_ready);
    assert_eq!(installed.mesh_count, 2);
    assert_eq!(installed.buffer_count, 4);
    assert_eq!(installed.index_uploads, 2);
    assert_eq!(installed.index_upload_bytes, 96);
    assert_eq!(installed.index_payload_bytes, 96);
    assert_eq!(installed.position_payload_bytes, 96);
    assert_eq!(installed.position_frame_uploads, 0);
    assert_eq!(installed.pipeline_generation, 1);
    assert_eq!(installed.logical_bytes, 704);
    assert!((installed.logical_bytes..=32 * 1024 * 1024).contains(&installed.allocation_bytes));
    for (mesh, indices) in initial_resident.meshes.iter().zip(INDICES) {
        let start = mesh.index.payload_offset;
        let bytes: Vec<_> = indices.into_iter().flat_map(u32::to_ne_bytes).collect();
        assert_eq!(
            &mesh.index.guarded_bytes[start..start + mesh.index.payload_bytes],
            bytes
        );
    }

    let mut first: Option<CapturedImage> = None;
    let mut frames = Vec::new();
    let mut recreates = 0;
    let mut submissions = 0;
    for (phase_index, phase) in PHASES.iter().enumerate() {
        let positions = phase
            .positions
            .each_ref()
            .map(|vertices| vertices.as_slice());
        let models = [Affine::from_rows(phase.model_rows).unwrap(); 2];
        let revision = phase_index as u64 + 1;
        let frame = handle.frame(revision, &positions, &models).unwrap();
        let mut captured = None;
        let mut attempts = Vec::new();
        for attempt in 1..=MAX_ATTEMPTS {
            events.pump_app_events(Some(Duration::ZERO), &mut window);
            let physical = window.0.as_ref().unwrap().inner_size();
            assert_eq!(renderer.dimensions(), EXTENT);
            assert_eq!([physical.width, physical.height], EXTENT);
            let path = request
                .directory
                .join(format!("shoulder-{phase_index}-attempt-{attempt}.png"));
            assert!(!path.exists());
            let outcome = renderer
                .draw_with_character(
                    None,
                    Vec3::from_array(phase.eye),
                    Vec3::from_array(phase.target),
                    Some(&path),
                    &frame,
                )
                .unwrap();
            let submitted = renderer.character_stats().submitted_frames - submissions;
            assert!(submitted <= 1);
            submissions += submitted;
            attempts.push(json!({
                "attempt": attempt, "presented": outcome.presented,
                "needs_recreate": outcome.needs_recreate, "submitted": submitted
            }));
            if outcome.presented {
                assert_eq!(submitted, 1);
                captured = Some(path);
                break;
            }
            assert!(
                outcome.needs_recreate,
                "present failed without recreation request"
            );
            if attempt < MAX_ATTEMPTS {
                renderer.recreate(window.0.as_ref().unwrap()).unwrap();
                recreates += 1;
            }
        }
        let path = captured.expect("GPU023 never presented within three attempts");
        let resident = renderer.character_snapshot_for_test().unwrap();
        let stats = resident.stats;
        assert!(resident.pipeline_ready);
        assert_eq!(renderer.character_installations(), 1);
        assert_eq!(stats.index_uploads, installed.index_uploads);
        assert_eq!(stats.index_upload_bytes, installed.index_upload_bytes);
        assert_eq!(stats.buffer_count, installed.buffer_count);
        assert_eq!(stats.logical_bytes, installed.logical_bytes);
        assert_eq!(stats.allocation_bytes, installed.allocation_bytes);
        assert_eq!(
            stats.pipeline_generation,
            installed.pipeline_generation + recreates
        );
        assert_eq!(stats.submitted_frames, submissions);
        assert_eq!(stats.completed_frames, submissions);
        assert_eq!(stats.submitted_draws, submissions * 2);
        assert_eq!(stats.completed_draws, submissions * 2);
        assert_eq!(stats.position_frame_uploads, submissions);
        assert_eq!(stats.position_buffer_uploads, submissions * 2);
        assert_eq!(
            stats.position_upload_bytes,
            submissions * installed.position_payload_bytes
        );
        for ((current, baseline), authored) in resident
            .meshes
            .iter()
            .zip(&initial_resident.meshes)
            .zip(positions)
        {
            assert_eq!(current.index, baseline.index);
            assert_eq!(
                current.position.buffer_handle,
                baseline.position.buffer_handle
            );
            assert_eq!(
                current.position.memory_handle,
                baseline.position.memory_handle
            );
            let start = current.position.payload_offset;
            let end = start + current.position.payload_bytes;
            let bytes: Vec<_> = authored
                .iter()
                .flatten()
                .flat_map(|component| component.to_ne_bytes())
                .collect();
            assert_eq!(&current.position.guarded_bytes[start..end], bytes);
            assert_eq!(
                &current.position.guarded_bytes[..start],
                &baseline.position.guarded_bytes[..start]
            );
            assert_eq!(
                &current.position.guarded_bytes[end..],
                &baseline.position.guarded_bytes[end..]
            );
        }

        let image = CapturedImage::read(&path);
        let comparison = image.check(&controls, phase_index, phase.label);
        frames.push(json!({
            "phase": phase.label, "pose_revision": revision, "attempts": attempts,
            "eye": phase.eye, "target": phase.target, "model_rows": phase.model_rows,
            "positions": phase.positions,
            "projected_vertices_xy_ndc_depth": reference::projected_vertices(phase_index),
            "image": path, "png_bytes": image.png.len(),
            "png_sha256": sha256(&image.png), "rgba_sha256": sha256(&image.rgba),
            "comparison": comparison, "character_stats": stats,
        }));
        match (phase_index, &first) {
            (0, _) => first = Some(image),
            (1, Some(initial)) => assert!(image.rgba != initial.rgba, "left still shows right"),
            (_, Some(initial)) => {
                assert!(
                    image.png == initial.png,
                    "restored right view changed its PNG"
                );
                assert!(
                    image.rgba == initial.rgba,
                    "restored right view changed its pixels"
                );
            }
            _ => unreachable!(),
        }
    }

    let installations = renderer.character_installations();
    drop(renderer);
    drop(window);
    drop(events);
    let [errors, warnings, cleanup_losses] = validation_counts();
    assert_eq!([errors, warnings, cleanup_losses], [0; 3]);
    let report = json!({
        "task": "GPU-023", "backend": request.backend, "device": device,
        "device_type": format!("{device_type:?}"), "extent": EXTENT,
        "window": {"title": TITLE, "requested_activation": false},
        "indices_per_mesh": INDICES, "controls": controls, "installed": installed,
        "installations": installations, "submissions": submissions,
        "swapchain_recreates": recreates, "frames": frames,
        "a_restored_equal": {"encoded_png": true, "decoded_rgba": true},
        "worker_timeout_secs": CAPTURE_TIMEOUT.as_secs(),
        "validation_after_drop": {"errors": errors, "warnings": warnings, "device_losses": cleanup_losses},
        "required_validation_layer": "VK_LAYER_KHRONOS_validation",
        "sync_validation_env": {"VK_LAYER_VALIDATE_SYNC": "1", "VK_VALIDATION_VALIDATE_SYNC": "1"}
    });
    let bytes = serde_json::to_vec_pretty(&report).unwrap();
    assert!(bytes.len() as u64 <= MAX_REPORT_BYTES);
    let path = request.directory.join(RECEIPT_FILENAME);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap()
        .write_all(&bytes)
        .unwrap();
    println!("{RECEIPT_PREFIX}{}", path.display());
}
