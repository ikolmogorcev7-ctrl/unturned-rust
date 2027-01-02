//! GPU-029. One live Renderer, one immutable mesh plan, three installations.
//! Only the ignored test opens a window. Its supervisor keeps the GPU lock
//! bounded even if a driver stalls during presentation or teardown.
mod dashboard_frames;
mod equipped;
mod ground_steam;
mod icons;
mod inspect;
mod lit;
mod portrait_steam;
mod reference;
mod selection;
mod steam;
mod switching;
mod viewport;
mod visits;

use crate::renderer::{
    CharacterHandle, CharacterMeshInput, CharacterPlan, CharacterSurfaceInput, Renderer,
};
use glam::Vec3;
use native_assets::source::sha256;
use native_engine::rig::Affine;
use reference::{Appearance, EXTENT, TINT};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Cursor, Read},
    path::Path,
    process::{Command, Stdio},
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

const GENERATION: [u8; 32] = [0x29; 32];
const INDICES: [u32; 6] = [0, 1, 2, 0, 2, 3];
const QUAD: [[f32; 3]; 4] = [
    [-1.5, 1., 0.],
    [1.5, 1., 0.],
    [1.5, -1., 0.],
    [-1.5, -1., 0.],
];
const EYE: Vec3 = Vec3::new(0., 0., 3.);

struct Surface {
    width: u32,
    height: u32,
    uv: [[u8; 4]; 8],
    pixels: Vec<u8>,
}

impl Surface {
    fn tiles(size: u32, uv: [f32; 8], colors: [[u8; 3]; 6]) -> Self {
        let (width, height) = (3 * size, 2 * size);
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let rgb = colors[(3 * (y / size) + x / size) as usize];
                pixels.extend_from_slice(&rgb);
                pixels.push(255);
            }
        }
        Self {
            width,
            height,
            uv: uv.map(f32::to_ne_bytes),
            pixels,
        }
    }

    fn input(&self) -> CharacterSurfaceInput<'_> {
        CharacterSurfaceInput {
            table_bytes: 0,
            generation: GENERATION,
            uv0_native_bytes: self.uv.as_flattened(),
            width: self.width,
            height: self.height,
            pixels: &self.pixels,
        }
    }
}

fn first() -> Surface {
    Surface::tiles(
        2,
        [0., 0., 1., 0., 1., 1., 0., 1.],
        [
            [220, 32, 48],
            [16, 192, 64],
            [40, 72, 232],
            [248, 176, 24],
            [168, 48, 208],
            [24, 200, 208],
        ],
    )
}

fn second() -> Surface {
    Surface::tiles(
        3,
        [1., 1., 0., 1., 0., 0., 1., 0.],
        [
            [8, 128, 136],
            [112, 16, 144],
            [176, 120, 8],
            [120, 136, 248],
            [88, 232, 152],
            [240, 96, 128],
        ],
    )
}

struct TestWindow(Option<Window>, [u32; 2]);

impl ApplicationHandler for TestWindow {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.0.is_none() {
            let attributes = Window::default_attributes()
                .with_title("Automated test")
                .with_active(false)
                .with_resizable(false)
                .with_inner_size(PhysicalSize::new(self.1[0], self.1[1]));
            self.0 = Some(events.create_window(attributes).unwrap());
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

fn create_window(extent: [u32; 2]) -> (EventLoop<()>, TestWindow) {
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
    let mut window = TestWindow(None, extent);
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.0.is_none() {
        events.pump_app_events(Some(Duration::from_millis(5)), &mut window);
        assert!(Instant::now() < deadline, "GPU029 window timeout");
    }
    (events, window)
}

fn read_bounded(path: &Path) -> Vec<u8> {
    const LIMIT: u64 = 256 * 1024;
    let mut bytes = Vec::new();
    File::open(path)
        .unwrap()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(!bytes.is_empty() && bytes.len() as u64 <= LIMIT, "{path:?}");
    bytes
}

fn read_capture(path: &Path) -> (Vec<u8>, Vec<u8>) {
    let bytes = read_bounded(path);
    let mut reader = png::Decoder::new(Cursor::new(&bytes)).read_info().unwrap();
    assert_eq!([reader.info().width, reader.info().height], EXTENT);
    assert!(reader.info().animation_control.is_none());
    let mut rgba = vec![0; (EXTENT[0] * EXTENT[1] * 4) as usize];
    assert_eq!(reader.output_buffer_size(), Some(rgba.len()));
    let frame = reader.next_frame(&mut rgba).unwrap();
    assert_eq!(frame.buffer_size(), rgba.len());
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    assert_eq!(frame.bit_depth, png::BitDepth::Eight);
    reader.finish().unwrap();
    (bytes, rgba)
}

fn inspect(path: &Path, appearance: Appearance) -> Value {
    let (bytes, rgba) = read_capture(path);
    let error = reference::check(&rgba, appearance);
    json!({"png_sha256":sha256(&bytes), "rgba_sha256":sha256(&rgba),
           "pixels":reference::PIXELS, "max_rgb_error":error})
}

fn verify_guarded(bytes: &[u8], payload: &[u8]) {
    assert_eq!(bytes.len(), payload.len() + 128);
    assert_eq!(&bytes[..64], &[0xa5; 64]);
    assert_eq!(&bytes[64..64 + payload.len()], payload);
    assert_eq!(&bytes[64 + payload.len()..], &[0xa5; 64]);
}

fn resident(renderer: &mut Renderer, appearance: Appearance, draws: u64, pipeline: u64) {
    let snap = renderer.character_snapshot_for_test().unwrap();
    assert!(snap.pipeline_ready);
    let s = snap.stats;
    // Image transfer includes 6x4+3x2+1x1 or 9x6+4x3+2x1+1x1 texels.
    let (installs, upload, surface) = match appearance {
        Appearance::First => (1, 124, Some(first())),
        Appearance::Second => (2, 276, Some(second())),
        Appearance::Tint => (3, 0, None),
    };
    let textured = u64::from(surface.is_some());
    assert_eq!(renderer.character_installations(), installs);
    assert_eq!(s.pipeline_generation, pipeline);
    assert_eq!(s.mesh_count, 1);
    assert_eq!(s.index_payload_bytes, 24);
    assert_eq!(s.position_payload_bytes, 48);
    assert_eq!((s.index_uploads, s.index_upload_bytes), (1, 24));
    assert_eq!((s.uv_uploads, s.uv_upload_bytes), (textured, 32 * textured));
    assert_eq!(
        (s.texture_uploads, s.texture_upload_bytes),
        (textured, upload)
    );
    assert_eq!(s.texture_allocation_bytes > 0, surface.is_some());
    assert_eq!(u64::from(s.buffer_count), 2 + textured);
    assert_eq!(s.guard_bytes, 128 * (2 + textured));
    assert_eq!(s.logical_bytes, 328 + 160 * textured);
    assert!(s.allocation_bytes >= s.logical_bytes);
    let live = renderer
        .character_live_allocation_counts_for_test()
        .unwrap();
    assert_eq!(live["character"], 2 + 2 * textured);
    assert_eq!(s.position_frame_uploads, draws);
    assert_eq!(s.position_buffer_uploads, draws);
    assert_eq!(s.position_upload_bytes, 48 * draws);
    assert_eq!((s.submitted_frames, s.completed_frames), (draws, draws));
    assert_eq!((s.submitted_draws, s.completed_draws), (draws, draws));

    assert_eq!(snap.meshes.len(), 1);
    let mesh = &snap.meshes[0];
    verify_guarded(
        &mesh.index.guarded_bytes,
        INDICES.map(u32::to_ne_bytes).as_flattened(),
    );
    let positions = if draws == 0 { [[0.; 3]; 4] } else { QUAD };
    let bytes = positions.map(|p| p.map(f32::to_ne_bytes));
    verify_guarded(
        &mesh.position.guarded_bytes,
        bytes.as_flattened().as_flattened(),
    );
    if let Some(surface) = surface {
        verify_guarded(&snap.uv0.unwrap().guarded_bytes, surface.uv.as_flattened());
    } else {
        assert!(snap.uv0.is_none());
    }
}

fn recreate(renderer: &mut Renderer, window: &Window) {
    recreate_with(renderer, window, |_| {});
}

fn recreate_with(renderer: &mut Renderer, window: &Window, prepare: impl FnOnce(&mut Renderer)) {
    let builds = renderer.swapchain_builds();
    let mut expected = renderer.character_stats();
    expected.pipeline_generation += 1;
    let live = renderer
        .character_live_allocation_counts_for_test()
        .unwrap();
    renderer.recreate(window).unwrap();
    prepare(renderer);
    assert_eq!(renderer.dimensions(), EXTENT);
    assert_eq!(renderer.swapchain_builds(), builds + 1);
    assert_eq!(renderer.character_stats(), expected);
    assert_eq!(
        renderer
            .character_live_allocation_counts_for_test()
            .unwrap(),
        live
    );
}

fn reject_handle(renderer: &mut Renderer, old: &CharacterHandle, expected: &str) {
    let stats = renderer.character_stats();
    let count = renderer.character_installations();
    let frame = old.frame(1, &[&QUAD], &[Affine::IDENTITY]).unwrap();
    let result = renderer.draw_with_character(None, EYE, Vec3::ZERO, None, &frame);
    assert_eq!(
        result.err().expect("obsolete handle accepted").to_string(),
        expected
    );
    assert_eq!(renderer.character_stats(), stats);
    assert_eq!(renderer.character_installations(), count);
}

const STALE: &str = "character handle is stale, foreign or reinstalled";
const PHASES: [(&str, Appearance); 8] = [
    ("initial", Appearance::First),
    ("recreate-a", Appearance::First),
    ("reject-generation", Appearance::First),
    ("reject-uv", Appearance::First),
    ("reject-alpha", Appearance::First),
    ("replaced", Appearance::Second),
    ("recreate-b", Appearance::Second),
    ("tint", Appearance::Tint),
];

struct Captures<'a> {
    events: &'a mut EventLoop<()>,
    window: &'a mut TestWindow,
    dir: &'a Path,
    frames: Vec<Value>,
}

impl Captures<'_> {
    fn draw(&mut self, r: &mut Renderer, handle: &CharacterHandle, draws: u64, pipeline: u64) {
        let (phase, appearance) = PHASES[self.frames.len()];
        self.events
            .pump_app_events(Some(Duration::ZERO), self.window);
        let path = self.dir.join(format!("{phase}.png"));
        assert!(!path.exists());
        assert_eq!(r.dimensions(), EXTENT);
        let positions = [QUAD.as_slice()];
        let frame = handle
            .frame(draws, &positions, &[Affine::IDENTITY])
            .unwrap();
        let outcome = r
            .draw_with_character(None, EYE, Vec3::ZERO, Some(&path), &frame)
            .unwrap();
        assert!(outcome.presented && !outcome.needs_recreate, "{phase}");
        r.finish_character().unwrap();
        resident(r, appearance, draws, pipeline);
        let comparison = inspect(&path, appearance);
        self.frames.push(json!({
            "phase":phase, "comparison":comparison,
            "installations":r.character_installations(), "swapchain_builds":r.swapchain_builds(),
            "stats":r.character_stats(),
            "live":r.character_live_allocation_counts_for_test().unwrap()
        }));
    }
}

fn rejected_replacements(
    r: &mut Renderer,
    a: &CharacterHandle,
    b: &Surface,
    captures: &mut Captures<'_>,
) -> Vec<String> {
    let mut generation = b.input();
    generation.generation[31] ^= 1;
    let mut uv = b.input();
    uv.uv0_native_bytes = &uv.uv0_native_bytes[..31];
    let mut corrupted = b.pixels.clone();
    *corrupted.last_mut().unwrap() = 254;
    let mut alpha = b.input();
    alpha.pixels = &corrupted;
    let cases = [
        (generation, "Character surface generation mismatch"),
        (
            uv,
            "Character surface needs one finite native UV pair per vertex",
        ),
        (alpha, "Expected bounded opaque RGBA8 character pixels"),
    ];
    let mut errors = Vec::new();
    for (i, (bad, expected)) in cases.into_iter().enumerate() {
        let before = r.character_stats();
        let live = r.character_live_allocation_counts_for_test().unwrap();
        let err = r
            .install_textured_character(a.plan().clone(), bad)
            .unwrap_err();
        assert_eq!(err.to_string(), expected);
        errors.push(err.to_string());
        let candidate = r.character_candidate_report_for_test();
        assert!(!candidate.install_succeeded);
        assert_eq!(candidate.allocation_attempts, 0);
        assert_eq!(r.character_stats(), before);
        assert_eq!(r.character_live_allocation_counts_for_test().unwrap(), live);
        assert_eq!(r.character_installations(), 1);
        captures.draw(r, a, i as u64 + 3, 2);
    }
    errors
}

fn validation() -> [usize; 3] {
    [
        Renderer::validation_errors(),
        Renderer::validation_warnings(),
        Renderer::character_cleanup_losses(),
    ]
}

fn validated_renderer(backend: &str) -> (EventLoop<()>, TestWindow, Renderer) {
    renderer_at(backend, EXTENT)
}

fn renderer_at(backend: &str, extent: [u32; 2]) -> (EventLoop<()>, TestWindow, Renderer) {
    renderer_with_scene(backend, extent, None)
}

fn renderer_with_scene(
    backend: &str,
    extent: [u32; 2],
    scene: Option<&native_assets::cache::SceneCache>,
) -> (EventLoop<()>, TestWindow, Renderer) {
    for name in ["VK_LAYER_VALIDATE_SYNC", "VK_VALIDATION_VALIDATE_SYNC"] {
        assert_eq!(std::env::var(name).as_deref(), Ok("1"), "set {name}=1");
    }
    if backend == "rtx" {
        for name in ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES"] {
            assert!(std::env::var_os(name).is_none(), "remove {name} for RTX");
        }
    }
    assert_eq!(validation(), [0; 3]);
    let (events, window) = create_window(extent);
    let r = Renderer::new(window.0.as_ref().unwrap(), true, true, true, scene, false).unwrap();
    let device = r.character_device_for_test();
    let expected = if backend == "rtx" {
        "NVIDIA GeForce RTX"
    } else {
        "SwiftShader"
    };
    assert!(r.device_name().contains(expected), "wrong device: {device}");
    assert!(matches!(
        device["format"].as_str(),
        Some("R8G8B8A8_SRGB" | "B8G8R8A8_SRGB")
    ));
    (events, window, r)
}

fn exercise(dir: &Path, backend: &str) {
    let (mut events, mut window, mut r) = validated_renderer(backend);
    let device = r.character_device_for_test();
    let mut captures = Captures {
        events: &mut events,
        window: &mut window,
        dir,
        frames: Vec::new(),
    };
    let plan = Arc::new(
        CharacterPlan::new(
            GENERATION,
            &[CharacterMeshInput {
                vertex_count: QUAD.len(),
                indices: &INDICES,
                tint: TINT,
            }],
        )
        .unwrap(),
    );
    assert_eq!(r.swapchain_builds(), 1);
    assert_eq!(r.character_installations(), 0);
    let initial_live = r.character_live_allocation_counts_for_test().unwrap();
    assert_eq!(initial_live["character"], 0);
    let a = r
        .install_textured_character(plan.clone(), first().input())
        .unwrap();
    resident(&mut r, Appearance::First, 0, 1);
    captures.draw(&mut r, &a, 1, 1);
    recreate(&mut r, captures.window.0.as_ref().unwrap());
    captures.draw(&mut r, &a, 2, 2);
    let replacement = second();
    let errors = rejected_replacements(&mut r, &a, &replacement, &mut captures);

    // Reuse even the same plan. A stale frame must fail on installation identity.
    let b = r
        .install_textured_character(plan.clone(), replacement.input())
        .unwrap();
    drop(replacement);
    resident(&mut r, Appearance::Second, 0, 1);
    reject_handle(&mut r, &a, STALE);
    captures.draw(&mut r, &b, 1, 1);
    recreate(&mut r, captures.window.0.as_ref().unwrap());
    captures.draw(&mut r, &b, 2, 2);

    let plain = r.install_character(plan).unwrap();
    resident(&mut r, Appearance::Tint, 0, 1);
    reject_handle(&mut r, &b, STALE);
    captures.draw(&mut r, &plain, 1, 1);
    r.remove_character().unwrap();
    assert_eq!(r.character_installations(), 3);
    assert_eq!(r.character_stats(), Default::default());
    reject_handle(&mut r, &plain, "No character installed");
    let final_live = r.character_live_allocation_counts_for_test().unwrap();
    assert_eq!(final_live, initial_live);
    let frames = captures.frames;
    drop(r);
    drop(window);
    drop(events);
    let teardown = validation();
    assert_eq!(teardown, [0; 3]);
    let receipt = json!({
        "task":"GPU-029", "backend":backend, "device":device, "extent":EXTENT,
        "frames":frames, "rejections":errors, "after_remove":final_live,
        "validation_after_drop":{"errors":teardown[0], "warnings":teardown[1], "losses":teardown[2]},
    });
    serde_json::to_writer_pretty(
        File::create_new(dir.join("receipt.json")).unwrap(),
        &receipt,
    )
    .unwrap();
}

fn verify_receipt(dir: &Path, backend: &str) {
    let report: Value = serde_json::from_slice(&read_bounded(&dir.join("receipt.json"))).unwrap();
    assert_eq!(report["task"], "GPU-029");
    assert_eq!(report["backend"], backend);
    assert_eq!(
        report["validation_after_drop"],
        json!({"errors":0,"warnings":0,"losses":0})
    );
    assert_eq!(report["after_remove"]["character"], 0);
    assert_eq!(report["rejections"].as_array().unwrap().len(), 3);
    let frames = report["frames"].as_array().unwrap();
    assert_eq!(frames.len(), PHASES.len());
    for (frame, (phase, appearance)) in frames.iter().zip(PHASES) {
        assert_eq!(frame["phase"], phase);
        let comparison = inspect(&dir.join(format!("{phase}.png")), appearance);
        assert_eq!(frame["comparison"], comparison);
        let first = match appearance {
            Appearance::First => 0,
            Appearance::Second => 5,
            Appearance::Tint => 7,
        };
        // Full decoded frame equality supplements, but never supplies, the oracle.
        assert_eq!(
            comparison["rgba_sha256"],
            frames[first]["comparison"]["rgba_sha256"]
        );
    }
}

#[test]
#[ignore = "GPU029_BACKEND=rtx or swiftshader, set sync validation, run tools/dev.ps1 -Agent 3 -Gpu with --ignored --test-threads=1"]
fn replaces_surface_in_one_renderer() {
    let test = format!(
        "{}::replaces_surface_in_one_renderer",
        module_path!().split_once("::").unwrap().1
    );
    supervise("GPU029", &test, exercise, verify_receipt);
}

fn supervise(task: &str, test: &str, exercise: fn(&Path, &str), verify_receipt: fn(&Path, &str)) {
    let backend = std::env::var(format!("{task}_BACKEND")).expect("select rtx or swiftshader");
    assert!(matches!(backend.as_str(), "rtx" | "swiftshader"));
    let root =
        fs::canonicalize(std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("use tools/dev.ps1"))
            .unwrap();
    let prefix = format!("{}-{backend}-", task.to_ascii_lowercase());
    let child_dir = format!("{task}_CHILD_DIR");
    let args = [
        "--ignored",
        "--exact",
        test,
        "--nocapture",
        "--test-threads=1",
    ];
    // An inherited child variable cannot turn a filtered run into an empty success.
    if let Some(dir) = std::env::var_os(&child_dir) {
        assert!(
            std::env::args_os()
                .skip(1)
                .eq(args.iter().map(std::ffi::OsStr::new))
        );
        let dir = fs::canonicalize(dir).unwrap();
        assert_eq!(dir.parent(), Some(root.as_path()));
        assert!(
            dir.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&prefix)
        );
        exercise(&dir, &backend);
        return;
    }
    let dir = tempfile::Builder::new()
        .prefix(&prefix)
        .tempdir_in(root)
        .unwrap()
        .keep();
    let log = dir.join("worker.log");
    let output = File::create_new(&log).unwrap();
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(args)
        .env(child_dir, &dir)
        .stdin(Stdio::null())
        .stdout(output.try_clone().unwrap())
        .stderr(output)
        .spawn()
        .unwrap();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = read_bounded(&log);
                let text = String::from_utf8_lossy(&bytes);
                assert!(
                    status.success() && text.contains("test result: ok. 1 passed;"),
                    "{status}: {text}"
                );
                assert!(
                    !text.contains("Vulkan WARNING") && !text.contains("Vulkan ERROR"),
                    "{text}"
                );
                break;
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            result => {
                let stopped = child.kill();
                let reaped = child.wait();
                panic!(
                    "{task} worker timeout or wait error {result:?}: {stopped:?}, {reaped:?}, {log:?}"
                );
            }
        }
    }
    verify_receipt(&dir, &backend);
}
