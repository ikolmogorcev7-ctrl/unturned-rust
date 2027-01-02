//! GPU-021 tests that one coherent CPU pose supplies both Vulkan draws.
mod reference;

use super::{TestWindow, capture_directory, pump};
use crate::renderer::{CharacterMeshInput, CharacterPlan, Renderer};
use glam::Vec3;
use native_assets::source::sha256;
use reference::{Control, EXTENT, EYE, Fixture, TARGET, TINTS};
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

const INDICES: [u32; 3] = [0, 1, 2];
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(120);
const WORKER_ENV: &str = "GPU021_DEFORMATION_WORKER";
const RECEIPT_PREFIX: &str = "GPU021_RECEIPT=";
const MAX_ATTEMPTS: usize = 3;
const MAX_PNG_BYTES: u64 = 256 * 1024;
const MAX_METADATA_BYTES: usize = 64 * 1024;

#[test]
#[ignore = "requires a Vulkan window, Khronos/sync validation and tools/dev.ps1 -Gpu"]
fn captures_transactional_two_mesh_deformation() {
    match std::env::var(WORKER_ENV).as_deref() {
        Ok("capture") => capture_in_worker(),
        Ok("fail") => panic!("deliberate GPU021 worker failure"),
        Ok("stall") => thread::sleep(Duration::from_secs(60)),
        Err(std::env::VarError::NotPresent) => {
            let directory = output_dir();
            let (stdout, stderr) = run_worker(&directory, "capture", CAPTURE_TIMEOUT)
                .unwrap_or_else(|error| panic!("{error}"));
            println!("{stdout}");
            assert!(stdout.contains("test result: ok. 1 passed;"));
            let mut receipts = stdout.lines().filter_map(|line| {
                line.split_once(RECEIPT_PREFIX)
                    .map(|(_, path)| Path::new(path))
            });
            let receipt = receipts.next().expect("GPU021 worker receipt");
            assert!(receipts.next().is_none());
            assert!(receipt.starts_with(&directory) && receipt.is_file());
            assert!(
                !stderr.contains("Vulkan ERROR") && !stderr.contains("Vulkan WARNING"),
                "{stderr}"
            );
        }
        _ => panic!("invalid {WORKER_ENV} value"),
    }
}

fn output_dir() -> PathBuf {
    let root = std::env::var_os("UNTURNED_AGENT_OUTPUTS").map(PathBuf::from);
    #[cfg(windows)]
    let root = root.expect("run the GPU021 capture through tools/dev.ps1 -Gpu");
    #[cfg(not(windows))]
    let root = root.unwrap_or_else(std::env::temp_dir);
    let requested =
        std::env::var_os("GPU021_OUTPUT_DIR").map_or_else(|| root.join("gpu021"), PathBuf::from);
    capture_directory(&root, Some(&requested)).expect("resolve GPU021 capture directory")
}

fn wait_for_worker(child: &mut Child, timeout: Duration) -> io::Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            result => {
                let error = result.err().unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::TimedOut, "GPU021 worker timed out")
                });
                // Reap only this test process before letting the wrapper release the GPU lock.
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

fn run_worker(directory: &Path, mode: &str, timeout: Duration) -> Result<(String, String), String> {
    let stdout_path = directory.join("worker-stdout.log");
    let stderr_path = directory.join("worker-stderr.log");
    let module = module_path!().split_once("::").unwrap().1;
    let test = format!("{module}::captures_transactional_two_mesh_deformation");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &test,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(WORKER_ENV, mode)
        .env("GPU021_OUTPUT_DIR", directory)
        .stdin(Stdio::null())
        .stdout(File::create_new(&stdout_path).unwrap())
        .stderr(File::create_new(&stderr_path).unwrap())
        .spawn()
        .map_err(|error| format!("start GPU021 worker: {error}"))?;
    let status = wait_for_worker(&mut child, timeout);
    let read_log = |path| {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(MAX_METADATA_BYTES as u64).read_to_end(&mut bytes))
            .unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let stdout = read_log(&stdout_path);
    let stderr = read_log(&stderr_path);
    match status {
        Ok(status) if status.success() => Ok((stdout, stderr)),
        Ok(status) => Err(format!(
            "GPU021 worker failed with {status}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        )),
        Err(error) => Err(format!("{error}\nstdout:\n{stdout}\nstderr:\n{stderr}")),
    }
}

#[test]
fn worker_failure_and_timeout_are_reported() {
    let failure = tempfile::tempdir().unwrap();
    let error = run_worker(failure.path(), "fail", Duration::from_secs(10)).unwrap_err();
    assert!(error.contains("GPU021 worker failed"), "{error}");
    assert!(
        error.contains("deliberate GPU021 worker failure"),
        "{error}"
    );

    let stall = tempfile::tempdir().unwrap();
    let error = run_worker(stall.path(), "stall", Duration::from_millis(300)).unwrap_err();
    assert!(error.contains("GPU021 worker timed out"), "{error}");
}

struct CapturedImage {
    png: Vec<u8>,
    rgba: Vec<u8>,
}

impl CapturedImage {
    fn read(path: &Path) -> Self {
        let bytes = fs::metadata(path).unwrap().len();
        assert!((1..=MAX_PNG_BYTES).contains(&bytes));
        let png = fs::read(path).unwrap();
        assert_eq!(png.len() as u64, bytes);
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

    fn check(&self, controls: &[Control], pose: usize, phase: &str) -> Value {
        let mut max_rgb_error = 0;
        let mut patches = Vec::new();
        for control in controls {
            let [cx, cy] = control.center;
            let expected = control.expected[pose];
            let tolerance = control.rgb_tolerance[pose];
            let mut patch_error = 0;
            for y in cy - 1..=cy + 1 {
                for x in cx - 1..=cx + 1 {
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
            "measured_pixels": controls.len() * 9, "max_rgb_error": max_rgb_error, "patches": patches
        })
    }
}

fn validation_counts() -> [usize; 3] {
    [
        Renderer::validation_errors(),
        Renderer::validation_warnings(),
        Renderer::character_cleanup_losses_for_test(),
    ]
}

fn capture_in_worker() {
    for name in ["VK_LAYER_VALIDATE_SYNC", "VK_VALIDATION_VALIDATE_SYNC"] {
        assert_eq!(std::env::var(name).as_deref(), Ok("1"), "set {name}=1");
    }
    let backend = std::env::var("GPU021_BACKEND").ok();
    if backend.as_deref() == Some("hardware") {
        for name in ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES"] {
            assert!(
                std::env::var_os(name).is_none(),
                "remove {name} for the hardware run"
            );
        }
    }
    assert_eq!(validation_counts(), [0; 3]);
    let directory = output_dir();
    let controls = reference::controls();
    let reference_triangles = [
        reference::projected_triangles(0),
        reference::projected_triangles(1),
    ];

    let mut builder = winit::event_loop::EventLoop::builder();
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
    let mut window = TestWindow::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.window.is_none() {
        pump(&mut events, &mut window);
        assert!(
            Instant::now() < deadline,
            "GPU021 window creation timed out"
        );
        thread::sleep(Duration::from_millis(2));
    }

    let mut fixture = Fixture::new();
    fixture.publish_a();
    let first = fixture.published();
    let vertex_counts = first.positions.map(<[_]>::len);
    assert_eq!(vertex_counts, [3, 4]);
    let mesh_input = std::array::from_fn::<_, 2, _>(|mesh| CharacterMeshInput {
        vertex_count: vertex_counts[mesh],
        indices: &INDICES,
        tint: TINTS[mesh],
    });
    let plan = Arc::new(CharacterPlan::new([0x21; 32], &mesh_input).unwrap());
    let mut renderer = Renderer::new(
        window.window.as_ref().unwrap(),
        true,
        true,
        true,
        None,
        false,
    )
    .unwrap();
    assert_eq!(renderer.dimensions(), EXTENT);
    let device = renderer.character_device_for_test();
    assert!(matches!(
        device["format"].as_str(),
        Some("R8G8B8A8_SRGB" | "B8G8R8A8_SRGB")
    ));
    let handle = renderer.install_character(plan).unwrap();
    let initial_resident = renderer.character_snapshot_for_test().unwrap();
    let installed = initial_resident.stats;
    assert!(initial_resident.pipeline_ready);
    assert_eq!(installed.mesh_count, 2);
    assert_eq!(installed.buffer_count, 4);
    assert_eq!(installed.index_uploads, 2);
    assert_eq!(installed.index_payload_bytes, 24);
    assert_eq!(installed.index_upload_bytes, 24);
    assert_eq!(installed.position_payload_bytes, 84);
    assert_eq!(installed.position_frame_uploads, 0);
    assert_eq!(installed.pipeline_generation, 1);
    assert_eq!(installed.logical_bytes, 620);
    assert!((installed.logical_bytes..=32 * 1024 * 1024).contains(&installed.allocation_bytes));
    let index_bytes: Vec<_> = INDICES.into_iter().flat_map(u32::to_ne_bytes).collect();
    for mesh in &initial_resident.meshes {
        let start = mesh.index.payload_offset;
        assert_eq!(
            &mesh.index.guarded_bytes[start..start + mesh.index.payload_bytes],
            index_bytes
        );
    }

    let mut frames = Vec::new();
    let mut first_pixels: [Option<CapturedImage>; 2] = [None, None];
    let mut b_resident = None;
    let mut rejected_update = None;
    let mut recreates = 0;
    let mut submissions = 0;
    for (phase_index, (phase, pose, revision)) in [
        ("A", 0, 1),
        ("B", 1, 2),
        ("B-after-rejection", 1, 2),
        ("A-restored", 0, 3),
    ]
    .into_iter()
    .enumerate()
    {
        match phase_index {
            0 => {}
            1 => fixture.publish_b(),
            2 => {
                let stats_before = renderer.character_stats();
                let error = fixture.reject_update();
                // The failing CPU calculation itself reaches no renderer entrypoint.
                assert_eq!(renderer.character_stats(), stats_before);
                let still_resident = renderer.character_snapshot_for_test().unwrap();
                assert_eq!(Some(&still_resident), b_resident.as_ref());
                rejected_update = Some(json!({
                    "error": format!("{error:?}"),
                    "published_revision": fixture.published().revision,
                    "submitted_frames_before_and_after_error": stats_before.submitted_frames,
                    "index_and_position_buffers_unchanged": true,
                    "renderer_stats_unchanged": true,
                }));
            }
            3 => fixture.publish_a(),
            _ => unreachable!(),
        }

        let published = fixture.published();
        assert_eq!(published.revision, revision);
        let frame = handle
            .frame(published.revision, &published.positions, &published.worlds)
            .unwrap();
        let mut captured = None;
        let mut attempts = Vec::new();
        for attempt in 1..=MAX_ATTEMPTS {
            pump(&mut events, &mut window);
            let physical = window.window.as_ref().unwrap().inner_size();
            assert_eq!(renderer.dimensions(), EXTENT);
            assert_eq!([physical.width, physical.height], EXTENT);
            let path = directory.join(format!("deformation-{phase_index}-attempt-{attempt}.png"));
            assert!(!path.exists());
            let outcome = renderer
                .draw_with_character(
                    None,
                    Vec3::from_array(EYE),
                    Vec3::from_array(TARGET),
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
                renderer.recreate(window.window.as_ref().unwrap()).unwrap();
                recreates += 1;
            }
        }
        let path = captured.expect("GPU021 never presented within three attempts");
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
        for (mesh_index, (current, baseline)) in resident
            .meshes
            .iter()
            .zip(&initial_resident.meshes)
            .enumerate()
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
            let bytes: Vec<_> = published.positions[mesh_index]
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
        let comparison = image.check(&controls, pose, phase);
        frames.push(json!({
            "phase": phase, "pose_revision": published.revision, "attempts": attempts,
            "image": path, "png_bytes": image.png.len(),
            "png_sha256": sha256(&image.png), "rgba_sha256": sha256(&image.rgba),
            "comparison": comparison, "character_stats": stats,
        }));
        if let Some(first) = &first_pixels[pose] {
            assert!(image.png == first.png, "{phase} changed the expected PNG");
            assert!(
                image.rgba == first.rgba,
                "{phase} changed the expected pixels"
            );
        } else {
            if let Some(a) = &first_pixels[0] {
                assert!(image.rgba != a.rgba, "B still shows A");
            }
            first_pixels[pose] = Some(image);
        }
        if phase_index == 1 {
            b_resident = Some(resident);
        }
    }

    drop(renderer);
    let [errors, warnings, cleanup_losses] = validation_counts();
    assert_eq!([errors, warnings, cleanup_losses], [0; 3]);
    let control_report: Vec<_> = controls
        .iter()
        .map(|control| json!({
            "label": control.label, "center": control.center, "expected_rgba_a_b": control.expected,
            "rgb_tolerance_a_b": control.rgb_tolerance,
            "minimum_edge_margin_px": control.minimum_edge_margin_px
        }))
        .collect();
    let report = json!({
        "task": "GPU-021", "backend": backend, "device": device, "extent": EXTENT,
        "eye": EYE, "target": TARGET, "vertex_counts": vertex_counts, "indices_per_mesh": INDICES,
        "projected_triangles_a_b_xy_ndc_depth": reference_triangles, "controls": control_report,
        "installed": installed, "submissions": submissions, "swapchain_recreates": recreates,
        "frames": frames, "rejected_cpu_update": rejected_update.expect("GPU021 failure phase"),
        "b_after_rejection_equal": {"encoded_png": true, "decoded_rgba": true},
        "a_restored_equal": {"encoded_png": true, "decoded_rgba": true},
        "worker_timeout_secs": CAPTURE_TIMEOUT.as_secs(),
        "validation_after_drop": {"errors": errors, "warnings": warnings, "device_losses": cleanup_losses},
        "required_validation_layer": "VK_LAYER_KHRONOS_validation",
        "sync_validation_env": {"VK_LAYER_VALIDATE_SYNC": "1", "VK_VALIDATION_VALIDATE_SYNC": "1"}
    });
    let bytes = serde_json::to_vec_pretty(&report).unwrap();
    assert!(bytes.len() <= MAX_METADATA_BYTES);
    let path = directory.join("deformation-receipt.json");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap()
        .write_all(&bytes)
        .unwrap();
    println!("{RECEIPT_PREFIX}{}", path.display());
}
