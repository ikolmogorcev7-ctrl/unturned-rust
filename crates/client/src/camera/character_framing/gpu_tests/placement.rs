//! GPU-019 captures an authored mesh and a fixed world triangle in one render pass.
mod reference;

use super::{TestWindow, capture_directory, pump};
use crate::{
    renderer::{CharacterMeshInput, CharacterPlan, Renderer},
    scene::SceneGeometry,
};
use glam::Vec3;
use native_assets::{
    cache::{RenderVertex, SCHEMA, SceneCache, Terrain},
    source::sha256,
};
use native_engine::rig::Affine;
use reference::{CHARACTER_TINT, Control, EXTENT, LOCAL, PHASES, WORLD};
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
const WORLD_COLOR: [f32; 3] = [0.125, 0.25, 0.75];
const MAX_ATTEMPTS: usize = 3;
const MAX_PNG_BYTES: u64 = 256 * 1024;
const MAX_REPORT_BYTES: usize = 64 * 1024;
const WORKER_ENV: &str = "GPU019_PLACEMENT_WORKER";
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(120);

fn world_geometry() -> SceneGeometry {
    // SceneGeometry validates the canonical terrain triangle order. This 2x2
    // tile is well below the camera frustum in every phase. The blue triangle
    // is the only visible scene primitive and never receives the character model.
    let terrain = Terrain {
        origin: [-1., -1.],
        spacing: 1.,
        dimensions: [2, 2],
        heights: vec![-100.; 4],
    };
    let mut vertices: Vec<_> = [(0, 0), (0, 1), (1, 1), (0, 0), (1, 1), (1, 0)]
        .map(|(x, z)| RenderVertex {
            position: terrain.vertex(x, z).unwrap(),
            color: [0.; 3],
            uv: [0.; 2],
            texture: -1,
        })
        .into();
    vertices.extend(WORLD.map(|position| RenderVertex {
        position,
        color: WORLD_COLOR,
        uv: [0.; 2],
        texture: -1,
    }));
    SceneGeometry::from_cache(&SceneCache {
        schema: SCHEMA,
        map: "authored-gpu019-placement".into(),
        sdk_revision: "synthetic".into(),
        source_version: "synthetic".into(),
        rights_status: "author-created test geometry".into(),
        sources: vec![],
        terrain,
        spawn: [0., -100., 0.],
        yaw_degrees: 0.,
        vertices,
        terrain_vertices: 6,
        texture_side: 1,
        textures: vec![],
        instances: vec![],
        box_colliders: vec![],
        triangle_colliders: vec![],
        ladders: vec![],
        diagnostics: vec![],
    })
    .unwrap()
}

fn output_dir() -> PathBuf {
    let root = std::env::var_os("UNTURNED_AGENT_OUTPUTS").map(PathBuf::from);
    #[cfg(windows)]
    let root = root.expect("run the GPU019 capture through tools/dev.ps1 -Gpu");
    #[cfg(not(windows))]
    let root = root.unwrap_or_else(std::env::temp_dir);
    let requested =
        std::env::var_os("GPU019_OUTPUT_DIR").map_or_else(|| root.join("gpu019"), PathBuf::from);
    capture_directory(&root, Some(&requested)).expect("resolve GPU019 capture directory")
}

struct CheckedImage {
    png: Vec<u8>,
    pixels: Vec<u8>,
    evidence: Value,
}

fn check_image(
    path: &Path,
    extent: [u32; 2],
    phase_index: usize,
    controls: &[Control],
) -> CheckedImage {
    let encoded_bytes = fs::metadata(path).unwrap().len();
    assert!((1..=MAX_PNG_BYTES).contains(&encoded_bytes));
    let png = fs::read(path).unwrap();
    assert_eq!(png.len() as u64, encoded_bytes);
    let mut reader = png::Decoder::new(Cursor::new(&png)).read_info().unwrap();
    assert_eq!([reader.info().width, reader.info().height], extent);
    let raw_bytes = extent[0] as usize * extent[1] as usize * 4;
    assert_eq!(reader.output_buffer_size(), Some(raw_bytes));
    let mut pixels = vec![0; raw_bytes];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    assert_eq!(info.buffer_size(), raw_bytes);

    let mut patches = Vec::new();
    let mut max_rgb_error = 0;
    for control in controls {
        let surface = control.expected[phase_index];
        let expected = surface.expected_rgba();
        let tolerance = surface.rgb_tolerance();
        let [cx, cy] = control.center;
        let mut patch_error = 0;
        let mut center = [0; 4];
        for y in cy - 1..=cy + 1 {
            for x in cx - 1..=cx + 1 {
                let offset = ((y * extent[0] + x) * 4) as usize;
                let actual: [u8; 4] = pixels[offset..offset + 4].try_into().unwrap();
                let error = (0..3)
                    .map(|channel| actual[channel].abs_diff(expected[channel]))
                    .max()
                    .unwrap();
                patch_error = patch_error.max(error);
                assert!(
                    error <= tolerance && actual[3] == expected[3],
                    "phase {} patch {} pixel ({x},{y}) expected {expected:?} (RGB tolerance {tolerance}), got {actual:?}",
                    PHASES[phase_index].label,
                    control.label,
                );
                if [x, y] == control.center {
                    center = actual;
                }
            }
        }
        max_rgb_error = max_rgb_error.max(patch_error);
        patches.push(json!({
            "label": control.label, "center": control.center,
            "surface": format!("{surface:?}"), "expected_rgba": expected, "actual_center_rgba": center,
            "rgb_tolerance": tolerance, "max_rgb_error": patch_error
        }));
    }

    CheckedImage {
        evidence: json!({
            "path": path, "png_sha256": sha256(&png), "png_bytes": png.len(),
            "rgba_sha256": sha256(&pixels), "dimensions": extent, "rgba_bytes": raw_bytes,
            "measured_pixels": controls.len() * 9, "max_rgb_error": max_rgb_error, "patches": patches
        }),
        png,
        pixels,
    }
}

#[test]
#[ignore = "requires a Vulkan window, Khronos/sync validation and tools/dev.ps1 -Gpu"]
fn captures_character_placement_in_world() {
    match std::env::var(WORKER_ENV).as_deref() {
        Ok("capture") => capture_in_worker(),
        Ok("fail") => panic!("deliberate GPU019 worker failure"),
        Ok("stall") => thread::sleep(Duration::from_secs(60)),
        Err(std::env::VarError::NotPresent) => {
            let directory = output_dir();
            let (stdout, stderr) = run_worker(&directory, "capture", CAPTURE_TIMEOUT)
                .unwrap_or_else(|error| panic!("{error}"));
            println!("{stdout}");
            assert!(stdout.contains("test result: ok. 1 passed;"));
            assert_eq!(stdout.matches("GPU019_RECEIPT=").count(), 1);
            assert!(
                !stderr.contains("Vulkan ERROR") && !stderr.contains("Vulkan WARNING"),
                "{stderr}"
            );
        }
        _ => panic!("invalid {WORKER_ENV} value"),
    }
}

fn wait_for_worker(child: &mut Child, timeout: Duration) -> io::Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            result => {
                let error = result.err().unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::TimedOut, "GPU019 worker timed out")
                });
                // This handle belongs to the single test child. Reap it before
                // returning so the wrapper can release the shared GPU lock.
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
    let test = format!("{module}::captures_character_placement_in_world");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &test,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(WORKER_ENV, mode)
        .env("GPU019_OUTPUT_DIR", directory)
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).unwrap())
        .stderr(File::create(&stderr_path).unwrap())
        .spawn()
        .map_err(|error| format!("start GPU019 worker: {error}"))?;
    let status = wait_for_worker(&mut child, timeout);
    let logs = |path| {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(64 * 1024).read_to_end(&mut bytes))
            .unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let stdout = logs(&stdout_path);
    let stderr = logs(&stderr_path);
    match status {
        Ok(status) if status.success() => Ok((stdout, stderr)),
        Ok(status) => Err(format!(
            "GPU019 worker failed with {status}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        )),
        Err(error) => Err(format!("{error}\nstdout:\n{stdout}\nstderr:\n{stderr}")),
    }
}

#[test]
fn worker_failure_and_timeout_are_reported() {
    let failure = tempfile::tempdir().unwrap();
    let error = run_worker(failure.path(), "fail", Duration::from_secs(10)).unwrap_err();
    assert!(error.contains("GPU019 worker failed"), "{error}");
    assert!(
        error.contains("deliberate GPU019 worker failure"),
        "{error}"
    );

    let stall = tempfile::tempdir().unwrap();
    let error = run_worker(stall.path(), "stall", Duration::from_millis(300)).unwrap_err();
    assert!(error.contains("GPU019 worker timed out"), "{error}");
}

fn capture_in_worker() {
    for name in ["VK_LAYER_VALIDATE_SYNC", "VK_VALIDATION_VALIDATE_SYNC"] {
        assert_eq!(std::env::var(name).as_deref(), Ok("1"), "set {name}=1");
    }
    let backend = std::env::var("GPU019_BACKEND").ok();
    if backend.as_deref() == Some("hardware") {
        for name in ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES"] {
            assert!(
                std::env::var_os(name).is_none(),
                "remove {name} for the hardware run"
            );
        }
    }
    assert_eq!(Renderer::validation_errors(), 0);
    assert_eq!(Renderer::validation_warnings(), 0);
    assert_eq!(Renderer::character_cleanup_losses_for_test(), 0);
    let directory = output_dir();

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
        assert!(Instant::now() < deadline, "GPU019 window creation timeout");
        thread::sleep(Duration::from_millis(2));
    }
    let mut renderer = Renderer::new(
        window.window.as_ref().unwrap(),
        true,
        true,
        true,
        None,
        false,
    )
    .unwrap();
    let extent = renderer.dimensions();
    assert_eq!(extent, EXTENT);
    let device = renderer.character_device_for_test();
    assert!(matches!(
        device["format"].as_str(),
        Some("R8G8B8A8_SRGB" | "B8G8R8A8_SRGB")
    ));

    // Each frame borrows the same local positions. Only these explicitly
    // authored camera/model inputs vary over the sequence.
    let positions: [&[[f32; 3]]; 1] = [&LOCAL];
    let world = world_geometry();
    let static_bytes = std::mem::size_of_val(world.static_vertices()) as u64;
    assert_eq!(world.static_vertices().len(), 9);
    assert!(world.dynamic_vertices().is_empty());
    let plan = Arc::new(
        CharacterPlan::new(
            [0x19; 32],
            &[CharacterMeshInput {
                vertex_count: LOCAL.len(),
                indices: &INDICES,
                tint: CHARACTER_TINT,
            }],
        )
        .unwrap(),
    );
    let handle = renderer.install_character(plan).unwrap();
    let installed = renderer.character_stats();
    assert_eq!(installed.mesh_count, 1);
    assert_eq!(installed.buffer_count, 2);
    assert_eq!(installed.index_uploads, 1);
    assert_eq!(installed.index_upload_bytes, 12);
    assert_eq!(installed.position_payload_bytes, 36);
    assert_eq!(installed.position_frame_uploads, 0);
    assert_eq!(installed.pipeline_generation, 1);
    assert!(installed.logical_bytes <= installed.allocation_bytes);
    assert!(installed.allocation_bytes <= 32 * 1024 * 1024);
    let scene_before = renderer.upload_stats();
    let [a, b, c, return_a] = &PHASES;
    assert_eq!(a.model_rows, b.model_rows);
    assert_ne!((a.eye, a.target), (b.eye, b.target));
    assert_ne!(b.eye[0], b.target[0], "B must have an oblique camera");
    assert_eq!((b.eye, b.target), (c.eye, c.target));
    assert_ne!(b.model_rows, c.model_rows);
    assert_eq!(
        (a.eye, a.target, a.model_rows),
        (return_a.eye, return_a.target, return_a.model_rows)
    );
    let controls = reference::controls(extent);
    let predictions: Vec<_> = PHASES
        .iter()
        .enumerate()
        .map(|(i, phase)| {
            json!({
                "label": phase.label, "eye": phase.eye, "target": phase.target,
                "model_rows": phase.model_rows,
                "projected_character_then_world_xy_ndc_z": reference::projected_triangles(i, extent)
            })
        })
        .collect();
    let control_report: Vec<_> = controls
        .iter()
        .map(|control| {
            json!({
                "label": control.label, "center": control.center,
                "surfaces_abca": control.expected.map(|surface| format!("{surface:?}")),
                "minimum_edge_margin_px": control.edge_margin_px,
                "minimum_depth_margin_ndc": control.depth_margin_ndc
            })
        })
        .collect();
    println!(
        "GPU019_PREDICTED_JSON={}",
        json!({"dimensions": extent, "phases": predictions, "controls": control_report})
    );

    let mut frames = Vec::new();
    let mut first = None::<CheckedImage>;
    let mut recreates = 0;
    let mut submissions = 0;
    for (phase_index, phase) in PHASES.iter().enumerate() {
        let models = [Affine::from_rows(phase.model_rows).unwrap()];
        let frame = handle
            .frame(19 + phase_index as u64, &positions, &models)
            .unwrap();
        let mut captured = None;
        let mut attempts = Vec::new();
        for attempt in 1..=MAX_ATTEMPTS {
            pump(&mut events, &mut window);
            let physical = window.window.as_ref().unwrap().inner_size();
            assert_eq!(renderer.dimensions(), extent);
            assert_eq!([physical.width, physical.height], extent);
            let path = directory.join(format!("placement-{phase_index}-attempt-{attempt}.png"));
            assert!(!path.exists());
            let outcome = renderer
                .draw_with_character(
                    Some(&world),
                    Vec3::from_array(phase.eye),
                    Vec3::from_array(phase.target),
                    Some(&path),
                    &frame,
                )
                .unwrap();
            let submitted = renderer.character_stats().submitted_frames - submissions;
            assert!(
                submitted <= 1,
                "an attempt may submit only one character frame"
            );
            submissions += submitted;
            attempts.push(json!({
                "attempt": attempt, "presented": outcome.presented,
                "needs_recreate": outcome.needs_recreate, "submitted": submitted
            }));
            if outcome.presented {
                assert_eq!(
                    submitted, 1,
                    "a presented capture must submit its character frame"
                );
                renderer.finish_character().unwrap();
                captured = Some(check_image(&path, extent, phase_index, &controls));
                break;
            }
            assert!(
                outcome.needs_recreate,
                "GPU019 present failed without recreation request"
            );
            renderer.recreate(window.window.as_ref().unwrap()).unwrap();
            recreates += 1;
        }
        let checked = captured.expect("GPU019 never presented within three attempts");
        let stats = renderer.character_stats();
        assert_eq!(renderer.character_installations(), 1);
        assert_eq!(stats.index_uploads, installed.index_uploads);
        assert_eq!(stats.index_upload_bytes, installed.index_upload_bytes);
        assert_eq!(stats.allocation_bytes, installed.allocation_bytes);
        assert_eq!(stats.buffer_count, installed.buffer_count);
        assert_eq!(
            stats.pipeline_generation,
            installed.pipeline_generation + recreates
        );
        assert_eq!(stats.submitted_frames, submissions);
        assert_eq!(stats.completed_frames, submissions);
        assert_eq!(stats.submitted_draws, stats.submitted_frames);
        assert_eq!(stats.completed_draws, stats.submitted_draws);
        assert_eq!(stats.position_frame_uploads, stats.submitted_frames);
        assert_eq!(stats.position_buffer_uploads, stats.position_frame_uploads);
        assert_eq!(
            stats.position_upload_bytes,
            36 * stats.position_frame_uploads
        );
        let scene = renderer.upload_stats();
        assert_eq!(scene.static_uploads, scene_before.static_uploads + 1);
        assert_eq!(scene.dynamic_uploads, scene_before.dynamic_uploads);
        assert_eq!(scene.bytes, scene_before.bytes + static_bytes);
        frames.push(json!({
            "phase": phase.label, "attempts": attempts, "image": checked.evidence,
            "character_stats": stats,
            "scene_uploads": {"static": scene.static_uploads, "dynamic": scene.dynamic_uploads, "bytes": scene.bytes}
        }));
        if let Some(first) = &first {
            if phase_index == PHASES.len() - 1 {
                assert!(checked.png == first.png, "return to A changed encoded PNG");
                assert!(
                    checked.pixels == first.pixels,
                    "return to A changed decoded pixels"
                );
                assert_eq!(checked.evidence["patches"], first.evidence["patches"]);
            } else {
                assert!(
                    checked.pixels != first.pixels,
                    "phase {} still shows A",
                    phase.label
                );
                assert_ne!(
                    &checked.evidence["rgba_sha256"],
                    &frames[phase_index - 1]["image"]["rgba_sha256"],
                    "phase {} still shows the preceding frame",
                    phase.label
                );
            }
        } else {
            first = Some(checked);
        }
    }

    drop(renderer);
    let validation_errors = Renderer::validation_errors();
    let validation_warnings = Renderer::validation_warnings();
    let cleanup_losses = Renderer::character_cleanup_losses_for_test();
    assert_eq!(
        (validation_errors, validation_warnings, cleanup_losses),
        (0, 0, 0)
    );
    let report = json!({
        "task": "GPU-019", "output_directory": directory, "run_label": backend, "device": device,
        "dimensions": extent, "installed": installed, "recreates": recreates, "submissions": submissions,
        "camera_and_model_predictions": predictions, "controls": control_report, "frames": frames,
        "return_a": {"encoded_png_equal": true, "decoded_rgba_equal": true, "checked_patches_equal": true},
        "validation_after_drop": {"errors": validation_errors, "warnings": validation_warnings, "character_cleanup_losses": cleanup_losses},
        "required_validation_layer": "VK_LAYER_KHRONOS_validation",
        "sync_validation_env": {"VK_LAYER_VALIDATE_SYNC": "1", "VK_VALIDATION_VALIDATE_SYNC": "1"}
    });
    let bytes = serde_json::to_vec_pretty(&report).unwrap();
    assert!(bytes.len() <= MAX_REPORT_BYTES);
    let path = directory.join("placement-receipt.json");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap()
        .write_all(&bytes)
        .unwrap();
    println!("GPU019_RECEIPT={}", path.display());
}
