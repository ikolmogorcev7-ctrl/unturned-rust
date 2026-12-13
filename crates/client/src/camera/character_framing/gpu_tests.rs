//! GPU-018 opt-in ordinary Renderer capture, independent authored world points.
//!
//! Criteria fixed before GPU execution: 160x120 RGBA8 sRGB image; two disjoint
//! 3x3 tint patches with RGB error <=2 u8; four 3x3 corner/background patches
//! with RGB error <=1 u8; alpha255 everywhere checked. Every patch is predicted
//! before drawing from literal world vertices with a simple f64 +Z projection,
//! and every sampled pixel is >=4 pixels from every triangle edge. No captured
//! image, framing implementation, shader or old private test helper supplies
//! expected world positions or colors. At most three capture attempts.
use super::frame_character;
use crate::renderer::{CharacterMeshInput, CharacterPlan, Renderer};
use glam::Vec3;
use native_assets::source::sha256;
use native_engine::rig::Affine;
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::{self, Cursor, Write},
    path::{Component, Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

mod deformation;
mod joint_clip;
mod lod_pose;
mod occlusion;
mod placement;
mod pose_blend;
mod rotation_skin;
mod shoulder;
mod uv;

const EXTENT: [u32; 2] = [160, 120];
const MAX_ATTEMPTS: usize = 3;
const MAX_PNG_BYTES: u64 = 256 * 1024;
const MAX_RECEIPT_BYTES: usize = 64 * 1024;
const TINTS: [[f32; 4]; 2] = [[0.75, 0.125, 0.25, 1.], [0.125, 0.5, 0.75, 1.]];
const CLEAR: [f32; 4] = [0.36, 0.60, 0.79, 1.];
const POSITIONS: [[[f32; 3]; 3]; 2] = [
    [[-1., -1., 0.], [1., -1., 0.], [-0.5, 1.25, 0.]],
    [[-0.75, -0.75, 0.], [0.75, -0.75, 0.], [0.75, 0.75, 0.]],
];
// Independently authored exact world coordinates, not model-transform output.
// These detect either an ignored model or a model applied twice by framing.
const WORLD: [[[f64; 3]; 3]; 2] = [
    [[97.75, 19., 10.], [99.25, 19., 10.], [98.125, 21.25, 10.]],
    [
        [100.75, 19.0625, 9.5],
        [102.25, 19.0625, 9.5],
        [102.25, 20.9375, 9.5],
    ],
];

fn models() -> [Affine; 2] {
    [
        Affine::from_trs([98.5, 20., 10.], [0., 0., 0., 1.], [0.75, 1., 1.]).unwrap(),
        Affine::from_trs([101.5, 20., 9.5], [0., 0., 0., 1.], [1., 1.25, 1.]).unwrap(),
    ]
}

fn check_authored_world(models: &[Affine; 2]) {
    for (mesh, model) in models.iter().enumerate() {
        let m = model.to_cols();
        for (vertex, p) in POSITIONS[mesh].iter().enumerate() {
            let actual: [f64; 3] = std::array::from_fn(|r| {
                ((f64::from(m[r]) * f64::from(p[0]) + f64::from(m[4 + r]) * f64::from(p[1]))
                    + f64::from(m[8 + r]) * f64::from(p[2]))
                    + f64::from(m[12 + r])
            });
            assert_eq!(actual, WORLD[mesh][vertex]);
        }
    }
}

fn srgb_byte(linear: f32) -> u8 {
    let linear = f64::from(linear);
    let encoded = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1. / 2.4) - 0.055
    };
    (encoded * 255.).round() as u8
}
fn color(linear: [f32; 4]) -> [u8; 4] {
    [
        srgb_byte(linear[0]),
        srgb_byte(linear[1]),
        srgb_byte(linear[2]),
        255,
    ]
}

fn project(p: [f64; 3], eye: Vec3, target: Vec3, size: [u32; 2]) -> [f64; 3] {
    assert_eq!(eye.x.to_bits(), target.x.to_bits());
    assert_eq!(eye.y.to_bits(), target.y.to_bits());
    assert!(eye.z > target.z);
    let w = f64::from(eye.z) - p[2];
    assert!(w > 0.05 && w < 300.);
    let focal = 1. / (65_f64.to_radians() / 2.).tan();
    [
        f64::from(size[0]) / 2. + focal * f64::from(size[1]) / 2. * (p[0] - f64::from(eye.x)) / w,
        f64::from(size[1]) / 2. - focal * f64::from(size[1]) / 2. * (p[1] - f64::from(eye.y)) / w,
        300. / (300. - 0.05) - (300. * 0.05 / (300. - 0.05)) / w,
    ]
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn inside(triangle: [[f64; 3]; 3], pixel: [u32; 2]) -> bool {
    let point = [f64::from(pixel[0]) + 0.5, f64::from(pixel[1]) + 0.5, 0.];
    let a = difference(triangle[1], triangle[0]);
    let b = difference(triangle[2], triangle[0]);
    let q = difference(point, triangle[0]);
    let area = cross(a, b);
    assert!(area.abs() > 100., "authored projected triangle too small");
    let l1 = cross(q, b) / area;
    let l2 = cross(a, q) / area;
    l1 > 0. && l2 > 0. && l1 + l2 < 1.
}
fn edge_distance(point: [u32; 2], a: [f64; 3], b: [f64; 3]) -> f64 {
    let v = difference(b, a);
    let q = [
        f64::from(point[0]) + 0.5 - a[0],
        f64::from(point[1]) + 0.5 - a[1],
    ];
    let t = ((v[0] * q[0] + v[1] * q[1]) / (v[0] * v[0] + v[1] * v[1])).clamp(0., 1.);
    ((q[0] - t * v[0]).powi(2) + (q[1] - t * v[1]).powi(2)).sqrt()
}

struct Patch {
    name: &'static str,
    center: [u32; 2],
    mesh: Option<usize>,
    expected: [u8; 4],
    minimum_edge_distance: f64,
}
fn controls(eye: Vec3, target: Vec3, size: [u32; 2]) -> ([[[f64; 3]; 3]; 2], Vec<Patch>) {
    let triangles = WORLD.map(|mesh| mesh.map(|p| project(p, eye, target, size)));
    let mut maximum_screen_fraction = 0_f64;
    for p in triangles.iter().flatten() {
        let nx = 2. * p[0] / f64::from(size[0]) - 1.;
        let ny = 1. - 2. * p[1] / f64::from(size[1]);
        // The independent f64 projection reserves 0.001 for f32 matrix/FOV
        // association; the framing CPU acceptance tests enforce its exact0.90.
        assert!(nx.abs() <= 0.901 && ny.abs() <= 0.901);
        assert!(p[2] > 0. && p[2] < 1.);
        maximum_screen_fraction = maximum_screen_fraction.max(nx.abs()).max(ny.abs());
    }
    assert!(
        maximum_screen_fraction >= 0.4,
        "diagnostic camera unnecessarily distant"
    );
    let mut patches = Vec::new();
    for mesh in 0..2 {
        let triangle = triangles[mesh];
        let center = std::array::from_fn(|axis| {
            ((triangle[0][axis] + triangle[1][axis] + triangle[2][axis]) / 3.).floor() as u32
        });
        patches.push(Patch {
            name: if mesh == 0 {
                "left-asymmetric-red"
            } else {
                "right-blue"
            },
            center,
            mesh: Some(mesh),
            expected: color(TINTS[mesh]),
            minimum_edge_distance: f64::INFINITY,
        });
    }
    for center in [
        [2, 2],
        [size[0] - 3, 2],
        [2, size[1] - 3],
        [size[0] - 3, size[1] - 3],
    ] {
        patches.push(Patch {
            name: "edge-background",
            center,
            mesh: None,
            expected: color(CLEAR),
            minimum_edge_distance: f64::INFINITY,
        });
    }
    for patch in &mut patches {
        assert!(patch.center[0] >= 1 && patch.center[0] + 1 < size[0]);
        assert!(patch.center[1] >= 1 && patch.center[1] + 1 < size[1]);
        for y in patch.center[1] - 1..=patch.center[1] + 1 {
            for x in patch.center[0] - 1..=patch.center[0] + 1 {
                for (mesh, triangle) in triangles.iter().enumerate() {
                    assert_eq!(inside(*triangle, [x, y]), patch.mesh == Some(mesh));
                    for edge in 0..3 {
                        patch.minimum_edge_distance = patch.minimum_edge_distance.min(
                            edge_distance([x, y], triangle[edge], triangle[(edge + 1) % 3]),
                        );
                    }
                }
            }
        }
        assert!(
            patch.minimum_edge_distance >= 4.,
            "unsafe predicted patch {}",
            patch.name
        );
    }
    (triangles, patches)
}

#[derive(Default)]
struct TestWindow {
    window: Option<winit::window::Window>,
}
impl winit::application::ApplicationHandler for TestWindow {
    fn resumed(&mut self, active: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_none() {
            self.window = Some(
                active
                    .create_window(
                        winit::window::Window::default_attributes()
                            .with_title("GPU-018 framing: two authored meshes")
                            .with_inner_size(winit::dpi::PhysicalSize::new(EXTENT[0], EXTENT[1])),
                    )
                    .unwrap(),
            );
        }
    }
    fn window_event(
        &mut self,
        _: &winit::event_loop::ActiveEventLoop,
        _: winit::window::WindowId,
        _: winit::event::WindowEvent,
    ) {
    }
}
fn pump(events: &mut winit::event_loop::EventLoop<()>, window: &mut TestWindow) {
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    events.pump_app_events(Some(Duration::ZERO), window);
}

fn capture_directory(root: &Path, requested: Option<&Path>) -> io::Result<PathBuf> {
    let canonical_root = root.canonicalize()?;
    let requested = requested.unwrap_or(root);
    let outside = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "GPU018_OUTPUT_DIR must stay within the active output root",
        )
    };
    let suffix = requested
        .strip_prefix(root)
        .or_else(|_| requested.strip_prefix(&canonical_root))
        .map_err(|_| outside())?;
    if !root.is_absolute()
        || !suffix
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(outside());
    }

    // Validate each existing directory (including junctions) before creating
    // its next child. New nested run directories are supported on the first run.
    let mut base = canonical_root.clone();
    for name in suffix.iter() {
        let next = base.join(name);
        if !next.starts_with(&canonical_root) {
            return Err(outside());
        }
        match fs::create_dir(&next) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        base = next.canonicalize()?;
        if !base.starts_with(&canonical_root) {
            return Err(outside());
        }
    }
    Ok(tempfile::Builder::new()
        .prefix("gpu018-")
        .tempdir_in(base)?
        .keep())
}

fn output_directory() -> PathBuf {
    let root = std::env::var_os("UNTURNED_AGENT_OUTPUTS").map(PathBuf::from);
    #[cfg(windows)]
    let root = root.expect("run the GPU018 capture through tools/dev.ps1 -Gpu");
    #[cfg(not(windows))]
    let root = root.unwrap_or_else(std::env::temp_dir);
    let requested = std::env::var_os("GPU018_OUTPUT_DIR").map(PathBuf::from);
    capture_directory(&root, requested.as_deref()).expect("resolve GPU018 capture directory")
}

#[test]
fn capture_directories_belong_to_the_active_wrapper_root() {
    let sandbox = tempfile::tempdir().unwrap();
    let first = sandbox.path().join("outputs");
    let second = sandbox.path().join("outputs-other");
    for root in [&first, &second] {
        fs::create_dir(root).unwrap();
        let default = capture_directory(root, None).unwrap();
        assert_eq!(default.parent().unwrap(), root.canonicalize().unwrap());
        let nested = root.join("run").join("hardware");
        let a = capture_directory(root, Some(&nested)).unwrap();
        let b = capture_directory(root, Some(&nested)).unwrap();
        assert_eq!(a.parent().unwrap(), nested.canonicalize().unwrap());
        assert_ne!(a, b);
    }
    for path in [
        second.join("refused"),
        first.join("unused/../refused"),
        PathBuf::from("relative"),
    ] {
        assert_eq!(
            capture_directory(&first, Some(&path)).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
    assert!(!second.join("refused").exists());
    assert!(!first.join("unused").exists());
    #[cfg(unix)]
    {
        let link = first.join("linked");
        std::os::unix::fs::symlink(&second, &link).unwrap();
        assert_eq!(
            capture_directory(&first, Some(&link.join("refused")))
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!second.join("refused").exists());
    }
}

fn verify_png(path: &Path, extent: [u32; 2], patches: &[Patch]) -> Value {
    let encoded_bytes = fs::metadata(path).unwrap().len();
    assert!(encoded_bytes > 0 && encoded_bytes <= MAX_PNG_BYTES);
    let encoded = fs::read(path).unwrap();
    assert_eq!(encoded.len() as u64, encoded_bytes);
    let mut reader = png::Decoder::new(Cursor::new(encoded.as_slice()))
        .read_info()
        .unwrap();
    assert_eq!([reader.info().width, reader.info().height], extent);
    let output_size = reader.output_buffer_size().unwrap();
    assert_eq!(output_size, extent[0] as usize * extent[1] as usize * 4);
    let mut pixels = vec![0; output_size];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    assert_eq!(info.buffer_size(), output_size);
    let mut reports = Vec::new();
    let mut max_rgb_error = 0_u8;
    let mut checked_pixels = 0;
    for patch in patches {
        let rgb_gate = if patch.mesh.is_some() { 2 } else { 1 };
        let mut patch_error = 0_u8;
        for y in patch.center[1] - 1..=patch.center[1] + 1 {
            for x in patch.center[0] - 1..=patch.center[0] + 1 {
                let offset = ((y * extent[0] + x) * 4) as usize;
                for channel in 0..3 {
                    let error = pixels[offset + channel].abs_diff(patch.expected[channel]);
                    assert!(
                        error <= rgb_gate,
                        "{} pixel({x},{y}) channel{channel}: actual{} expected{} gate{rgb_gate}",
                        patch.name,
                        pixels[offset + channel],
                        patch.expected[channel]
                    );
                    patch_error = patch_error.max(error);
                }
                assert_eq!(pixels[offset + 3], 255, "{} alpha at({x},{y})", patch.name);
                checked_pixels += 1;
            }
        }
        max_rgb_error = max_rgb_error.max(patch_error);
        let offset = ((patch.center[1] * extent[0] + patch.center[0]) * 4) as usize;
        reports.push(json!({"name":patch.name,"mesh":patch.mesh,"center":patch.center,"expected_RGBA":patch.expected,
            "actual_center_RGBA":&pixels[offset..offset+4],"RGB_tolerance_u8":rgb_gate,"max_RGB_error_u8":patch_error,
            "checked_pixels":9,"minimum_predicted_edge_distance_px":patch.minimum_edge_distance}));
    }
    assert_eq!(checked_pixels, 54);
    json!({"PNG":path,"PNG_sha256":sha256(&encoded),"encoded_bytes":encoded_bytes,"dimensions":extent,"decoded_RGBA_bytes":output_size,
        "checked_pixels":checked_pixels,"tint_checked_pixels":18,"background_checked_pixels":36,"checked_RGBA_components":checked_pixels*4,
        "max_RGB_error_u8":max_rgb_error,"alpha_exact":255,"patches":reports})
}

#[test]
fn authored_gpu_patch_projection_is_safe_before_capture() {
    check_authored_world(&models());
    let eye = Vec3::new(100., 20.125, 13.);
    let target = Vec3::new(100., 20.125, 9.75);
    let (_, patches) = controls(eye, target, EXTENT);
    assert_eq!(patches.len(), 6);
    assert_ne!(patches[0].expected, patches[1].expected);
    assert_eq!(
        project([100., 20.125, 10.], eye, target, EXTENT)[..2],
        [80., 60.]
    );
}

#[test]
#[ignore = "requires Vulkan display + Khronos/sync validation; exact native-client binary test through tools/dev.ps1 -Agent 3 -Gpu"]
fn captures_two_meshes() {
    // The existing Renderer requires the Khronos layer when validation=true.
    // Sync validation is configured externally, before loader initialization.
    for name in ["VK_LAYER_VALIDATE_SYNC", "VK_VALIDATION_VALIDATE_SYNC"] {
        assert_eq!(
            std::env::var(name).as_deref(),
            Ok("1"),
            "set {name}=1 before this isolated exact test"
        );
    }
    assert_eq!(Renderer::validation_errors(), 0);
    assert_eq!(Renderer::validation_warnings(), 0);
    assert_eq!(Renderer::character_cleanup_losses_for_test(), 0);
    let directory = output_directory();
    let models = models();
    check_authored_world(&models);
    let positions: [&[[f32; 3]]; 2] = [&POSITIONS[0], &POSITIONS[1]];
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
        assert!(Instant::now() < deadline, "GPU018 window creation timeout");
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
    assert_eq!(renderer.dimensions(), EXTENT);
    let device = renderer.character_device_for_test();
    assert!(
        matches!(
            device["format"].as_str(),
            Some("R8G8B8A8_SRGB" | "B8G8R8A8_SRGB")
        ),
        "accepted character pipeline requires an SRGB target: {device}"
    );
    let plan = Arc::new(
        CharacterPlan::new(
            [0x18; 32],
            &[
                CharacterMeshInput {
                    vertex_count: 3,
                    indices: &[2, 0, 1],
                    tint: TINTS[0],
                },
                CharacterMeshInput {
                    vertex_count: 3,
                    indices: &[1, 2, 0],
                    tint: TINTS[1],
                },
            ],
        )
        .unwrap(),
    );
    let handle = renderer.install_character(plan).unwrap();
    let frame = handle.frame(18, &positions, &models).unwrap();
    let mut attempts = Vec::new();
    let mut capture = None;
    for attempt in 1..=MAX_ATTEMPTS {
        pump(&mut events, &mut window);
        let extent = renderer.dimensions();
        assert_eq!(extent, EXTENT);
        let physical = window.window.as_ref().unwrap().inner_size();
        assert_eq!(extent, [physical.width, physical.height]);
        let (eye, target) = frame_character(extent, &positions, &models).unwrap();
        let (triangles, patches) = controls(eye, target, extent);
        println!(
            "GPU018_PREDICTED_JSON={}",
            json!({"attempt":attempt,"dimensions":extent,"eye":eye.to_array(),"target":target.to_array(),
            "explicit_world":WORLD,"projected_f64":triangles,"tint_RGB_tolerance_u8":2,"background_RGB_tolerance_u8":1,"alpha":255,
            "patch_centers":patches.iter().map(|p|p.center).collect::<Vec<_>>(),"criteria_fixed_before_draw":true})
        );
        let path = directory.join(format!("two-meshes-attempt-{attempt}.png"));
        assert!(!path.exists());
        let outcome = renderer
            .draw_with_character(None, eye, target, Some(&path), &frame)
            .unwrap();
        attempts.push(json!({"attempt":attempt,"presented":outcome.presented,"needs_recreate":outcome.needs_recreate,"dimensions":extent}));
        if outcome.presented {
            renderer.finish_character().unwrap();
            capture = Some(
                json!({"eye":eye.to_array(),"target":target.to_array(),"projected_f64":triangles,"image":verify_png(&path,extent,&patches)}),
            );
            break;
        }
        assert!(
            outcome.needs_recreate,
            "GPU018 failed present without recreate request"
        );
        renderer.recreate(window.window.as_ref().unwrap()).unwrap();
    }
    let capture = capture.expect("GPU018 never presented within three attempts");
    let stats = renderer.character_stats();
    assert_eq!(stats.submitted_frames, stats.completed_frames);
    assert_eq!(stats.submitted_draws, stats.submitted_frames * 2);
    assert_eq!(stats.submitted_draws, stats.completed_draws);
    drop(renderer);
    let validation_errors = Renderer::validation_errors();
    let validation_warnings = Renderer::validation_warnings();
    let cleanup_losses = Renderer::character_cleanup_losses_for_test();
    assert_eq!(
        cleanup_losses, 0,
        "GPU018 device loss during character cleanup"
    );
    assert_eq!(
        validation_errors, 0,
        "GPU018 validation through context destruction"
    );
    assert_eq!(
        validation_warnings, 0,
        "GPU018 warnings through context destruction"
    );
    let report = json!({"task":"GPU-018","backend":"existing Renderer Vulkan graphics/present/readback",
        "device":device,"run_label":std::env::var("GPU018_BACKEND").ok(),"output_directory":directory,
        "capture":capture,"attempts":attempts,"maximum_attempts":MAX_ATTEMPTS,"character_stats":stats,
        "validation_after_drop":{"errors":validation_errors,"warnings":validation_warnings,"character_cleanup_losses":cleanup_losses},
        "required_validation_layer":"VK_LAYER_KHRONOS_validation","sync_validation_external_settings":{"VK_LAYER_VALIDATE_SYNC":"1","VK_VALIDATION_VALIDATE_SYNC":"1"},
        "proof_boundary":"synthetic two-mesh native diagnostic framing only; no original frame/pose/material/camera/FPS parity"});
    let bytes = serde_json::to_vec_pretty(&report).unwrap();
    assert!(bytes.len() <= MAX_RECEIPT_BYTES);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join("receipt.json"))
        .unwrap();
    file.write_all(&bytes).unwrap();
    println!("GPU018_CAPTURE_JSON={report}");
}
