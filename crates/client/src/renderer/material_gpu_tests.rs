//! GPU-004 exercises the production material entry point and WGSL. All pixels
//! and source identities below are authored synthetic data, with an independent
//! scalar CPU oracle. The child process keeps Winit's single EventLoop rule.

use super::{Renderer, material_fixtures as fixtures};
use glam::{Mat4, Vec3};
use native_assets::cache::materials::{
    TextureBinding, TextureRef, UvTransform,
    resources::{DecodedTexture, PixelEncoding, UvOrientation},
    scene::{MaterialScene, SceneInput},
    semantics::{PropertyValue, Resolution},
};
use std::{
    fs::{self, File},
    io::BufReader,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn color_reference(pixel: [u8; 4], encoding: PixelEncoding, tint: [f32; 4]) -> [u8; 4] {
    let mut result = [0; 4];
    for channel in 0..3 {
        let value = f64::from(pixel[channel]) / 255.;
        let linear = match encoding {
            PixelEncoding::SrgbColor if value <= 0.04045 => value / 12.92,
            PixelEncoding::SrgbColor => ((value + 0.055) / 1.055).powf(2.4),
            PixelEncoding::LinearRgba8Data => value,
        } * f64::from(tint[channel]);
        let linear = linear.clamp(0., 1.);
        let encoded = if linear <= 0.003_130_8 {
            12.92 * linear
        } else {
            1.055 * linear.powf(1. / 2.4) - 0.055
        };
        result[channel] = (encoded * 255.).round() as u8;
    }
    result[3] = (f64::from(pixel[3]) * f64::from(tint[3]))
        .round()
        .clamp(0., 255.) as u8;
    result
}

#[test]
fn material_pixel_oracle_has_independent_linear_tint_and_alpha_references() {
    assert_eq!(
        color_reference(
            [128, 64, 32, 0],
            PixelEncoding::SrgbColor,
            fixtures::LINEAR_TINT
        ),
        [92, 55, 12, 0]
    );
    assert_eq!(
        color_reference(
            [128, 64, 32, 128],
            PixelEncoding::LinearRgba8Data,
            fixtures::LINEAR_TINT,
        ),
        [137, 120, 50, 64]
    );
}

fn expected_pixel(input: &SceneInput, material: usize, uv: [f32; 2]) -> [u8; 4] {
    let material = &input.materials[material];
    let binding = &material.bindings[0];
    let sampling = input
        .texture_uses
        .iter()
        .find(|usage| usage.material == material.source_material)
        .unwrap();
    let Resolution::Resolved {
        value: sampling, ..
    } = &sampling.interpretation
    else {
        panic!("synthetic sampling is resolved")
    };
    let TextureRef::Resolved { key } = binding.texture() else {
        panic!("synthetic binding is resolved")
    };
    let texture = input
        .textures
        .iter()
        .find(|t| &t.source_texture == key)
        .unwrap();
    let DecodedTexture::Rgba8 {
        width,
        height,
        rgba,
        ..
    } = &texture.decoded
    else {
        panic!("synthetic texture is decoded")
    };
    let scale = binding.uv().scale();
    let offset = binding.uv().offset();
    let u = uv[0] * scale[0] + offset[0];
    let v = uv[1] * scale[1] + offset[1];
    let v = match sampling.uv_orientation {
        UvOrientation::KeepAfterSlotTransform => v,
        UvOrientation::ReflectVAfterSlotTransform => 1. - v,
    };
    let x = (u * *width as f32).floor().clamp(0., (*width - 1) as f32) as usize;
    let y = (v * *height as f32).floor().clamp(0., (*height - 1) as f32) as usize;
    let start = (y * *width as usize + x) * 4;
    let PropertyValue::Color { rgba: tint, .. } = &material.properties[0].value else {
        panic!("synthetic tint is RGBA")
    };
    color_reference(
        rgba[start..start + 4].try_into().unwrap(),
        sampling.encoding,
        *tint,
    )
}

struct PixelCase {
    name: String,
    point: Vec3,
    expected: [u8; 4],
}

fn append_quad(
    input: &mut SceneInput,
    prototype: &native_assets::cache::materials::vertices::PrimitiveInput,
    material: usize,
    center: Vec3,
    uv: [f32; 2],
    reverse: bool,
) {
    let mut primitive = prototype.clone();
    let ordinal = input.primitives.len();
    primitive.primitive_id = format!("synthetic/gpu004/quad/{ordinal}");
    primitive.mesh = fixtures::id(1000 + ordinal as i64);
    primitive.material = input.materials[material].source_material.clone();
    primitive.vertices.positions = [[-0.55, -0.45], [0.55, -0.45], [0.55, 0.45], [-0.55, 0.45]]
        .map(|p| [center.x + p[0], center.y + p[1], center.z])
        .to_vec();
    primitive.vertices.uv_channels[0].values = uv.repeat(4);
    primitive.indices = if reverse {
        vec![0, 2, 1, 0, 3, 2]
    } else {
        vec![0, 1, 2, 0, 2, 3]
    };
    input.primitives.push(primitive);
}

fn calibration_scene() -> (MaterialScene, Vec<PixelCase>, usize) {
    let mut input = fixtures::input();
    let prototype = input.primitives[0].clone();
    input.primitives.clear();
    // Both texture identities are used with both encodings. Each homogeneous
    // array therefore has two layers; mixed formats cannot share one image.
    for (original, material_id, texture_id) in [(0, 11, 40), (1, 21, 30)] {
        let mut material = input.materials[original].clone();
        material.source_material = fixtures::id(material_id);
        material.bindings[0] = TextureBinding::new(
            0,
            "_BaseMap".into(),
            TextureRef::Resolved {
                key: fixtures::id(texture_id),
            },
            UvTransform::new([1.; 2], [0.; 2]).unwrap(),
        )
        .unwrap();
        let mut usage = input.texture_uses[original].clone();
        usage.material = material.source_material.clone();
        input.materials.push(material);
        input.texture_uses.push(usage);
    }
    if let DecodedTexture::Rgba8 { rgba, .. } = &mut input.textures[1].decoded {
        *rgba = [
            [16, 192, 96, 0],
            [192, 96, 16, 64],
            [96, 16, 192, 128],
            [128, 192, 96, 255],
        ]
        .concat();
    }
    for material in &mut input.materials {
        let binding = &material.bindings[0];
        // Reflecting V before this transform gives different rows from
        // reflecting after it. Negative U also detects an omitted scale.
        material.bindings[0] = TextureBinding::new(
            binding.source_slot(),
            binding.property().into(),
            binding.texture().clone(),
            UvTransform::new([-1., 0.5], [1., 0.125]).unwrap(),
        )
        .unwrap();
    }
    let center = |ordinal: usize| {
        Vec3::new(
            (ordinal % 4) as f32 * 1.5 - 2.25,
            2.4 - (ordinal / 4) as f32 * 1.2,
            0.,
        )
    };
    let mut cases = Vec::new();
    for material in 0..4 {
        for (corner, uv) in [[0.25, 0.25], [0.75, 0.25], [0.25, 1.], [0.75, 1.]]
            .into_iter()
            .enumerate()
        {
            let point = center(cases.len());
            append_quad(&mut input, &prototype, material, point, uv, false);
            cases.push(PixelCase {
                name: format!("material{material}/uv{corner}"),
                point,
                expected: expected_pixel(&input, material, uv),
            });
        }
    }
    // Equal-depth later primitive must win (LessOrEqual) in authored draw order.
    let point = center(16);
    // The later material sorts before the earlier one in the registry, so
    // grouping/sorting draws by material would visibly violate the contract.
    append_quad(&mut input, &prototype, 1, point, [0.75, 0.25], false);
    append_quad(&mut input, &prototype, 0, point, [0.25, 0.25], false);
    cases.push(PixelCase {
        name: "equal-depth/authored-order".into(),
        point,
        expected: expected_pixel(&input, 0, [0.25, 0.25]),
    });
    // The near primitive is authored first. Its depth must prevent a later far
    // opaque draw, rather than relying on front-to-back sorting by the renderer.
    let point = center(17);
    append_quad(
        &mut input,
        &prototype,
        1,
        point + Vec3::Z * 0.6,
        [0.25, 0.25],
        false,
    );
    append_quad(&mut input, &prototype, 0, point, [0.75, 1.], false);
    cases.push(PixelCase {
        name: "near-depth/write-and-test".into(),
        point,
        expected: expected_pixel(&input, 1, [0.25, 0.25]),
    });
    let point = center(18);
    append_quad(&mut input, &prototype, 0, point, [0.25, 1.], false);
    append_quad(
        &mut input,
        &prototype,
        1,
        point + Vec3::Z * 0.6,
        [0.25, 0.25],
        true,
    );
    cases.push(PixelCase {
        name: "back-face/cull".into(),
        point,
        expected: expected_pixel(&input, 0, [0.25, 1.]),
    });
    let point = center(19);
    append_quad(&mut input, &prototype, 1, point, [0.25, 0.25], false);
    append_quad(
        &mut input,
        &prototype,
        0,
        point + Vec3::Z * 0.6,
        [0.75, 0.25],
        false,
    );
    let alpha_zero = expected_pixel(&input, 0, [0.75, 0.25]);
    assert_eq!(alpha_zero[3], 0);
    assert_ne!(&alpha_zero[..3], &[0; 3]);
    cases.push(PixelCase {
        name: "opaque-alpha0/no-discard-or-blend".into(),
        point,
        expected: alpha_zero,
    });
    let draws = input.primitives.len();
    (MaterialScene::new(input).unwrap(), cases, draws)
}

#[derive(Default)]
struct MaterialWindow {
    window: Option<winit::window::Window>,
}
impl winit::application::ApplicationHandler for MaterialWindow {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_none() {
            self.window = Some(
                event_loop
                    .create_window(
                        winit::window::Window::default_attributes()
                            .with_title("GPU-004 production material verification")
                            .with_inner_size(winit::dpi::PhysicalSize::new(640, 360)),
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

fn pump(event_loop: &mut winit::event_loop::EventLoop<()>, window: &mut MaterialWindow) {
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    event_loop.pump_app_events(Some(Duration::ZERO), window);
}

fn resize(
    event_loop: &mut winit::event_loop::EventLoop<()>,
    window: &mut MaterialWindow,
    dimensions: [u32; 2],
) {
    let size = winit::dpi::PhysicalSize::new(dimensions[0], dimensions[1]);
    let _ = window.window.as_ref().unwrap().request_inner_size(size);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        pump(event_loop, window);
        if window.window.as_ref().unwrap().inner_size() == size {
            return;
        }
        assert!(Instant::now() < deadline, "material resize did not arrive");
        thread::sleep(Duration::from_millis(2));
    }
}

fn read_pixels(path: &Path) -> ([u32; 2], Vec<u8>) {
    let mut reader = png::Decoder::new(BufReader::new(File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    pixels.truncate(info.buffer_size());
    ([info.width, info.height], pixels)
}

fn check_patch(pixels: &[u8], dimensions: [u32; 2], case: &PixelCase) -> [u8; 4] {
    let eye = Vec3::new(0., 0., 10.);
    let matrix = Mat4::perspective_rh(
        65_f32.to_radians(),
        dimensions[0] as f32 / dimensions[1] as f32,
        0.05,
        300.,
    ) * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
    let clip = matrix * case.point.extend(1.);
    let x = ((clip.x / clip.w * 0.5 + 0.5) * dimensions[0] as f32).floor() as u32;
    let y = ((-clip.y / clip.w * 0.5 + 0.5) * dimensions[1] as f32).floor() as u32;
    assert!(x > 1 && x + 1 < dimensions[0] && y > 1 && y + 1 < dimensions[1]);
    for py in y - 1..=y + 1 {
        for px in x - 1..=x + 1 {
            let offset = ((py * dimensions[0] + px) * 4) as usize;
            for channel in 0..4 {
                let tolerance = if channel == 3 { 1 } else { 2 };
                assert!(
                    (i16::from(pixels[offset + channel]) - i16::from(case.expected[channel])).abs()
                        <= tolerance,
                    "{} pixel({px},{py}) channel{channel}: got{} expected{} +/-{tolerance}",
                    case.name,
                    pixels[offset + channel],
                    case.expected[channel],
                );
            }
        }
    }
    let offset = ((y * dimensions[0] + x) * 4) as usize;
    pixels[offset..offset + 4].try_into().unwrap()
}

fn run_material_child() {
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
    let mut event_loop = builder.build().unwrap();
    let mut window = MaterialWindow::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.window.is_none() {
        pump(&mut event_loop, &mut window);
        assert!(Instant::now() < deadline, "material window did not resume");
        thread::sleep(Duration::from_millis(2));
    }
    let (scene, cases, draws) = calibration_scene();
    let mut renderer = Renderer::from_material_scene(
        window.window.as_ref().unwrap(),
        true,
        true,
        true,
        &scene,
        false,
    )
    .unwrap();
    let target = renderer.target_format_for_test();
    assert!(
        matches!(
            target,
            ash::vk::Format::B8G8R8A8_SRGB | ash::vk::Format::R8G8B8A8_SRGB
        ),
        "material oracle requires SRGB target: {target:?}"
    );
    let baseline = renderer.material_stats();
    assert_eq!(baseline.geometry_uploads, 1);
    assert_eq!(baseline.texture_uploads, 2);
    assert_eq!(baseline.texture_resources, 2);
    assert_eq!(baseline.texture_bytes, 80);
    assert_eq!(baseline.draws as usize, draws);
    assert!(baseline.vertex_bytes > 0 && baseline.index_bytes > 0);
    let resident = renderer.material_residency_for_test();
    assert_eq!(resident.len(), 2);
    assert_ne!(resident[0].0, resident[1].0);
    assert!(
        resident
            .iter()
            .all(|&(generation, uploads)| generation != 0 && uploads == 1)
    );
    let temp = tempfile::Builder::new()
        .prefix("gpu004-material-")
        .tempdir()
        .unwrap();
    let mut records = Vec::new();
    for (phase, dimensions, recreate) in [
        ("initial", [640, 360], false),
        ("repeated", [640, 360], false),
        ("recreated", [640, 360], true),
        ("resized", [360, 640], true),
    ] {
        resize(&mut event_loop, &mut window, dimensions);
        if recreate {
            renderer.recreate(window.window.as_ref().unwrap()).unwrap();
        }
        let path = temp.path().join(format!("{phase}.png"));
        let mut presented = false;
        for _ in 0..8 {
            pump(&mut event_loop, &mut window);
            let outcome = renderer
                .draw_material(Vec3::new(0., 0., 10.), Vec3::ZERO, Some(&path))
                .unwrap();
            if outcome.needs_recreate {
                renderer.recreate(window.window.as_ref().unwrap()).unwrap();
            }
            if outcome.presented {
                presented = true;
                break;
            }
        }
        assert!(presented, "material frame never presented");
        let (captured_dimensions, pixels) = read_pixels(&path);
        assert_eq!(captured_dimensions, dimensions);
        let samples: Vec<_> = cases
            .iter()
            .map(|case| {
                serde_json::json!({
                    "case": case.name, "expected": case.expected,
                    "observed": check_patch(&pixels, dimensions, case),
                })
            })
            .collect();
        let stats = renderer.material_stats();
        assert_eq!(stats.geometry_uploads, baseline.geometry_uploads);
        assert_eq!(stats.texture_uploads, baseline.texture_uploads);
        assert_eq!(stats.texture_resources, baseline.texture_resources);
        assert_eq!(stats.texture_bytes, baseline.texture_bytes);
        assert_eq!(stats.vertex_bytes, baseline.vertex_bytes);
        assert_eq!(stats.index_bytes, baseline.index_bytes);
        assert_eq!(stats.draws, baseline.draws);
        let current_residency = renderer.material_residency_for_test();
        assert_eq!(current_residency, resident);
        assert_eq!(Renderer::validation_errors(), 0);
        records.push(serde_json::json!({
            "phase": phase, "dimensions": dimensions, "target": format!("{target:?}"),
            "rgb_tolerance_lsb": 2, "alpha_tolerance_lsb": 1,
            "geometry_uploads": stats.geometry_uploads, "texture_uploads": stats.texture_uploads,
            "texture_resources": stats.texture_resources, "texture_bytes": stats.texture_bytes,
            "texture_residency": current_residency,
            "vertex_bytes": stats.vertex_bytes, "index_bytes": stats.index_bytes,
            "draws": stats.draws, "validation_errors": 0, "samples": samples,
        }));
    }
    assert!(renderer.swapchain_builds() >= 3);
    drop(renderer);
    assert_eq!(Renderer::validation_errors(), 0);
    println!(
        "GPU004_MATERIAL_JSON={}",
        serde_json::to_string(&records).unwrap()
    );
}

/// A separate process isolates this production pass from the older direct
/// EventLoop test. The outer dev.ps1 -Gpu reservation covers the child lifetime.
#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn material_scene_runs_production_unlit_with_uv_alpha_and_residency() {
    const CHILD: &str = "GPU004_MATERIAL_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        run_material_child();
        return;
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu004-material-child-")
        .tempdir()
        .unwrap();
    let stdout_path = temp.path().join("stdout.log");
    let stderr_path = temp.path().join("stderr.log");
    // libtest names omit the crate name from module_path!(). The renderer module
    // is reused by both the binary and imported_gpu integration test crate.
    let module = module_path!().split_once("::").unwrap().1;
    let test_name =
        format!("{module}::material_scene_runs_production_unlit_with_uv_alpha_and_residency");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &test_name,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).unwrap())
        .stderr(File::create(&stderr_path).unwrap())
        .spawn()
        .expect("start isolated production material test");
    let deadline = Instant::now() + Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "GPU004 material child exceeded 90 seconds\nstdout:\n{}\nstderr:\n{}",
                fs::read_to_string(&stdout_path).unwrap_or_default(),
                fs::read_to_string(&stderr_path).unwrap_or_default()
            );
        }
        thread::sleep(Duration::from_millis(25));
    };
    let stdout = fs::read_to_string(&stdout_path).unwrap();
    let stderr = fs::read_to_string(&stderr_path).unwrap();
    assert!(
        status.success(),
        "GPU004 material child failed ({status})\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("GPU004_MATERIAL_JSON="),
        "material pixel record missing"
    );
    println!("{stdout}");
}
