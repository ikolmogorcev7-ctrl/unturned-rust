//! GPU-007 production Lambert calibration with an independent scalar oracle.
//! No original payload, test shader, light-update API, or vertex-lighting shortcut.
use super::{Renderer, material_fixtures as fixtures};
use native_assets::cache::materials::{
    TextureBinding, TextureRef, UvTransform,
    resources::{
        DecodedTexture, DirectionalLight, Filter, LightingInput, MipFilter, PixelEncoding, Sampler,
        UvOrientation, Wrap,
    },
    scene::MaterialScene,
    semantics::{PropertyValue, Resolution, TemplateSelection, Workflow},
    vertices::{DirectionNormalization, PrimitiveInput, VertexSpace},
};
use std::{
    fs::{self, File},
    io::BufReader,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const TINT: [f32; 4] = [0.5, 0.75, 0.25, 0.5];
const TEXELS: [[u8; 4]; 2] = [[128, 64, 192, 128], [32, 160, 80, 0]];
const HALF: [f32; 2] = [0.55, 0.45];
const SIZES: [[u32; 2]; 2] = [[641, 361], [361, 641]];
const NORMAL_EPSILON_SQUARED: f64 = 1e-12;

#[derive(Clone)]
struct LightCase {
    direction: [f64; 3],
    rgb: [f64; 3],
}
struct SceneCase {
    name: &'static str,
    ambient: [f64; 3],
    lights: Vec<LightCase>,
    patches: Vec<Patch>,
}
struct Patch {
    name: String,
    center: [f32; 2],
    normals: [[f32; 3]; 4],
    material: usize,
    distinguish_vertex_lighting: bool,
    center_is_ambient_only: bool,
}

fn unit(normal: [f64; 3]) -> Option<[f64; 3]> {
    let length2 = normal.iter().map(|n| n * n).sum::<f64>();
    (length2 > NORMAL_EPSILON_SQUARED).then(|| normal.map(|n| n / length2.sqrt()))
}
fn irradiance(normal: [f64; 3], ambient: [f64; 3], lights: &[LightCase]) -> [f64; 3] {
    let mut result = ambient;
    if let Some(normal) = unit(normal) {
        for light in lights {
            let direction = unit(light.direction).unwrap();
            let dot = normal
                .iter()
                .zip(direction)
                .map(|(n, l)| n * l)
                .sum::<f64>()
                .max(0.);
            for (output, color) in result.iter_mut().zip(light.rgb) {
                *output += color * dot;
            }
        }
    }
    result
}
fn decode(value: u8, encoding: PixelEncoding) -> f64 {
    let value = f64::from(value) / 255.;
    match encoding {
        PixelEncoding::SrgbColor if value <= 0.04045 => value / 12.92,
        PixelEncoding::SrgbColor => ((value + 0.055) / 1.055).powf(2.4),
        PixelEncoding::LinearRgba8Data => value,
    }
}
fn encode(value: f64) -> u8 {
    let value = value.clamp(0., 1.);
    let value = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1. / 2.4) - 0.055
    };
    (value * 255.).round() as u8
}
fn pixel(texel: [u8; 4], encoding: PixelEncoding, tint: [f32; 4], light: [f64; 3]) -> [u8; 4] {
    let mut result = [0; 4];
    for channel in 0..3 {
        result[channel] =
            encode(decode(texel[channel], encoding) * f64::from(tint[channel]) * light[channel]);
    }
    result[3] = (f64::from(texel[3]) * f64::from(tint[3])).round() as u8;
    result
}
fn encoding(material: usize) -> PixelEncoding {
    if material.is_multiple_of(2) {
        PixelEncoding::SrgbColor
    } else {
        PixelEncoding::LinearRgba8Data
    }
}
fn texel(material: usize) -> [u8; 4] {
    TEXELS[material / 2]
}

#[test]
fn lambert_scalar_oracle_has_independent_axes_zero_eight_light_hdr_and_alpha_goldens() {
    let front = LightCase {
        direction: [0., 0., 1.],
        rgb: [1.; 3],
    };
    let toward = irradiance([0., 0., 1.], [0.; 3], std::slice::from_ref(&front));
    assert_eq!(toward, [1.; 3]);
    for normal in [
        [1., 0., 0.],
        [-1., 0., 0.],
        [0., 1., 0.],
        [0., -1., 0.],
        [0., 0., -1.],
        [0.; 3],
        [0., 0., 5e-7],
    ] {
        assert_eq!(
            irradiance(normal, [0.125; 3], std::slice::from_ref(&front)),
            [0.125; 3]
        );
    }
    let gray = [128, 128, 128, 128];
    assert_eq!(
        pixel(gray, PixelEncoding::SrgbColor, [0.5; 4], toward),
        [92, 92, 92, 64]
    );
    assert_eq!(
        pixel(gray, PixelEncoding::LinearRgba8Data, [0.5; 4], toward),
        [137, 137, 137, 64]
    );
    let eight = (0..8)
        .map(|_| LightCase {
            direction: [0., 0., 1.],
            rgb: [0.125; 3],
        })
        .collect::<Vec<_>>();
    assert_eq!(irradiance([0., 0., 1.], [0.; 3], &eight), [1.; 3]);
    assert_eq!(
        pixel(
            [255, 255, 255, 0],
            PixelEncoding::SrgbColor,
            [1.; 4],
            [16.; 3]
        ),
        [255, 255, 255, 0]
    );
    assert_eq!(
        pixel(gray, PixelEncoding::LinearRgba8Data, [0.5; 4], [0.; 3]),
        [0, 0, 0, 64]
    );
    let oblique = LightCase {
        direction: [0.6, 0., 0.8],
        rgb: [1.; 3],
    };
    let fragment = irradiance([0.5, 0., 0.5], [0.; 3], std::slice::from_ref(&oblique));
    let vertex = 0.5
        * (irradiance([1., 0., 0.], [0.; 3], std::slice::from_ref(&oblique))[0]
            + irradiance([0., 0., 1.], [0.; 3], std::slice::from_ref(&oblique))[0]);
    assert!((fragment[0] - 0.989_949_493_661_166_5).abs() < 1e-12);
    assert!((vertex - 0.7).abs() < 1e-12);
    assert!(fragment[0] - vertex > 0.28);
}

fn constant_patch(name: &str, ordinal: usize, material: usize, normal: [f32; 3]) -> Patch {
    Patch {
        name: name.into(),
        center: [
            (ordinal % 4) as f32 * 1.5 - 2.25,
            2.4 - (ordinal / 4) as f32 * 1.2,
        ],
        normals: [normal; 4],
        material,
        distinguish_vertex_lighting: false,
        center_is_ambient_only: false,
    }
}
fn scenes() -> Vec<SceneCase> {
    let oblique = LightCase {
        direction: [0.6, 0., 0.8],
        rgb: [0.7, 0.4, 0.9],
    };
    let mut axes = Vec::new();
    for material in 0..2 {
        for (name, normal) in [
            ("+X", [1., 0., 0.]),
            ("-X", [-1., 0., 0.]),
            ("+Y", [0., 1., 0.]),
            ("-Y", [0., -1., 0.]),
            ("+Z", [0., 0., 1.]),
            ("-Z", [0., 0., -1.]),
            ("tiltedXY", [0.6, 0.8, 0.]),
            ("tiltedXYZ", [0.577_350_26; 3]),
        ] {
            axes.push(constant_patch(
                &format!("{name}/{:?}", encoding(material)),
                axes.len(),
                material,
                normal,
            ));
        }
    }
    for material in 2..4 {
        axes.push(constant_patch(
            &format!("alpha0/{:?}", encoding(material)),
            axes.len(),
            material,
            [0., 0., 1.],
        ));
    }
    let interpolated = vec![
        Patch {
            name: "fragment-normalized/+X-to-+Z".into(),
            center: [-1.7, 1.5],
            normals: [[1., 0., 0.], [0., 0., 1.], [0., 0., 1.], [1., 0., 0.]],
            material: 1,
            distinguish_vertex_lighting: true,
            center_is_ambient_only: false,
        },
        Patch {
            name: "interpolated-exact-zero".into(),
            center: [0., 0.],
            normals: [[1., 0., 0.], [-1., 0., 0.], [-1., 0., 0.], [1., 0., 0.]],
            material: 0,
            distinguish_vertex_lighting: true,
            center_is_ambient_only: true,
        },
        Patch {
            name: "interpolated-near-zero".into(),
            center: [0., -1.5],
            normals: [[1., 0., 0.], [-1., 0., 1e-6], [-1., 0., 1e-6], [1., 0., 0.]],
            material: 1,
            distinguish_vertex_lighting: true,
            center_is_ambient_only: true,
        },
    ];
    let four = || {
        (0..4)
            .map(|m| {
                constant_patch(
                    &format!("material{m}"),
                    m,
                    m,
                    if m % 2 == 0 {
                        [0., 0., 1.]
                    } else {
                        [0., 0., -1.]
                    },
                )
            })
            .collect()
    };
    let mut eight_patches = Vec::new();
    for material in 0..2 {
        for normal in [[0., 0., 1.], [1., 0., 0.], [0., 0., -1.], [0.6, 0., 0.8]] {
            eight_patches.push(constant_patch(
                &format!("eight/{material}/{}", eight_patches.len()),
                eight_patches.len(),
                material,
                normal,
            ));
        }
    }
    let mut eight = (0..7)
        .map(|i| LightCase {
            direction: if i % 2 == 0 {
                [0., 0., 1.]
            } else {
                [1., 0., 0.]
            },
            rgb: [0.03, 0.02, 0.01],
        })
        .collect::<Vec<_>>();
    eight.push(LightCase {
        direction: [0., 0., 1.],
        rgb: [0.4, 0.15, 0.25],
    });
    vec![
        SceneCase {
            name: "axes-oblique",
            ambient: [0.07, 0.11, 0.03],
            lights: vec![oblique.clone()],
            patches: axes,
        },
        SceneCase {
            name: "per-fragment-interpolation",
            ambient: [0.07, 0.11, 0.03],
            lights: vec![oblique],
            patches: interpolated,
        },
        SceneCase {
            name: "ambient-only",
            ambient: [0.2, 0.1, 0.4],
            lights: vec![],
            patches: four(),
        },
        SceneCase {
            name: "zero-lighting",
            ambient: [0.; 3],
            lights: vec![],
            patches: four(),
        },
        SceneCase {
            name: "eight-directionals",
            ambient: [0.01, 0.02, 0.03],
            lights: eight,
            patches: eight_patches,
        },
        SceneCase {
            name: "cap16-and-LDR-saturation",
            ambient: [16., 0., 0.],
            lights: vec![LightCase {
                direction: [0., 0., 1.],
                rgb: [0., 16., 16.],
            }],
            patches: four(),
        },
    ]
}

fn positions(patch: &Patch) -> [[f32; 3]; 4] {
    [
        [-HALF[0], -HALF[1]],
        [HALF[0], -HALF[1]],
        [HALF[0], HALF[1]],
        [-HALF[0], HALF[1]],
    ]
    .map(|p| [patch.center[0] + p[0], patch.center[1] + p[1], 0.])
}
fn make_scene(case: &SceneCase) -> MaterialScene {
    let mut input = fixtures::input();
    let material = input.materials[0].clone();
    let texture = input.textures[0].clone();
    let usage = input.texture_uses[0].clone();
    let primitive = input.primitives[0].clone();
    input.provenance.source_version = "GPU-007 authored Lambert calibration".into();
    input.materials.clear();
    input.textures.clear();
    input.texture_uses.clear();
    input.primitives.clear();
    for (index, rgba) in TEXELS.iter().enumerate() {
        let mut texture = texture.clone();
        texture.source_texture = fixtures::id(30 + index as i64 * 10);
        texture.metadata.width = Some(3);
        texture.metadata.height = Some(1);
        texture.decoded = DecodedTexture::Rgba8 {
            width: 3,
            height: 1,
            rgba: rgba.repeat(3),
            evidence: fixtures::evidence(),
        };
        input.textures.push(texture);
    }
    for index in 0..4 {
        let key = fixtures::id(200 + index as i64);
        let texture = fixtures::id(30 + (index / 2) as i64 * 10);
        let mut material = material.clone();
        material.source_material = key.clone();
        material.template = TemplateSelection::Confirmed {
            shader: fixtures::id(100),
            template_id: "native.synthetic.opaque-lambert".into(),
            version: "1".into(),
            workflow: Workflow::SyntheticLambert,
            evidence: Box::new(fixtures::evidence()),
        };
        material.properties[0].value = PropertyValue::Color {
            rgba: TINT,
            encoding: native_assets::cache::materials::semantics::ValueEncoding::Linear,
        };
        material.bindings[0] = TextureBinding::new(
            0,
            "_BaseMap".into(),
            TextureRef::Resolved { key: texture },
            UvTransform::new([1.; 2], [0.; 2]).unwrap(),
        )
        .unwrap();
        let mut usage = usage.clone();
        usage.material = key;
        let Resolution::Resolved { value, .. } = &mut usage.interpretation else {
            unreachable!()
        };
        value.encoding = encoding(index);
        value.uv_orientation = UvOrientation::KeepAfterSlotTransform;
        // A non-v1 sampler and a rectangular texture prove that Lambert v1
        // inherits the v2 sampling domain, rather than unlit v1 restrictions.
        value.sampler = Sampler {
            min: Filter::Linear,
            mag: Filter::Nearest,
            mip: MipFilter::Linear,
            wrap_u: Wrap::Repeat,
            wrap_v: Wrap::MirroredRepeat,
            anisotropy: 1,
            mip_bias: -0.125,
        };
        input.materials.push(material);
        input.texture_uses.push(usage);
    }
    for (index, patch) in case.patches.iter().enumerate() {
        let mut primitive: PrimitiveInput = primitive.clone();
        primitive.primitive_id = format!("synthetic/gpu007/{}/{index}", case.name);
        primitive.mesh = fixtures::id(1000 + index as i64);
        primitive.material = fixtures::id(200 + patch.material as i64);
        primitive.vertices.positions = positions(patch).to_vec();
        primitive.vertices.normals = Some(patch.normals.to_vec());
        primitive.vertices.uv_channels[0].values = [0.5, 0.5].repeat(4);
        primitive.vertices.space = VertexSpace::NativeWorld {
            // Metadata only: applying this matrix again visibly moves the scene.
            source_to_native: [
                [2., 0., 0., 91.],
                [0., 3., 0., -37.],
                [0., 0., 4., 13.],
                [0., 0., 0., 1.],
            ],
            direction_normalization: DirectionNormalization::UnitLength,
            winding_reversed: false,
            tangent_sign_adjusted: false,
        };
        input.primitives.push(primitive);
    }
    input.lighting = LightingInput::LinearAmbientDirectional {
        ambient_linear_rgb: case.ambient.map(|v| v as f32),
        directionals: case
            .lights
            .iter()
            .map(|light| DirectionalLight {
                direction: light.direction.map(|v| v as f32),
                linear_rgb: light.rgb.map(|v| v as f32),
            })
            .collect(),
        evidence: fixtures::evidence(),
    };
    MaterialScene::new(input).unwrap()
}

fn world_pixel(pixel: [u32; 2], size: [u32; 2]) -> [f64; 2] {
    let step = 20. * (65_f64.to_radians() * 0.5).tan() / f64::from(size[1]);
    [
        (f64::from(pixel[0]) + 0.5 - f64::from(size[0]) * 0.5) * step,
        (f64::from(size[1]) * 0.5 - f64::from(pixel[1]) - 0.5) * step,
    ]
}
fn center_pixel(patch: &Patch, size: [u32; 2]) -> [u32; 2] {
    let step = 20. * (65_f64.to_radians() * 0.5).tan() / f64::from(size[1]);
    [
        (f64::from(size[0]) * 0.5 + f64::from(patch.center[0]) / step).floor() as u32,
        (f64::from(size[1]) * 0.5 - f64::from(patch.center[1]) / step).floor() as u32,
    ]
}
fn barycentric(patch: &Patch, point: [f64; 2]) -> ([usize; 3], [f64; 3]) {
    let positions = positions(patch).map(|p| [f64::from(p[0]), f64::from(p[1])]);
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    for triangle in [[0, 1, 2], [0, 2, 3]] {
        let [a, b, c] = triangle.map(|index| positions[index]);
        let area = cross(sub(b, a), sub(c, a));
        let weights = [
            cross(sub(b, point), sub(c, point)) / area,
            cross(sub(c, point), sub(a, point)) / area,
            cross(sub(a, point), sub(b, point)) / area,
        ];
        if weights.iter().all(|w| *w >= -1e-9) {
            return (triangle, weights);
        }
    }
    panic!("pixel must be interior to {}: {point:?}", patch.name)
}
fn normal_and_vertex_light(
    patch: &Patch,
    point: [f64; 2],
    case: &SceneCase,
) -> ([f64; 3], [f64; 3]) {
    let (indices, weights) = barycentric(patch, point);
    let mut normal = [0.; 3];
    let mut vertex_light = [0.; 3];
    for (index, weight) in indices.into_iter().zip(weights) {
        let n = patch.normals[index].map(f64::from);
        let vertex = irradiance(n, case.ambient, &case.lights);
        for channel in 0..3 {
            normal[channel] += weight * n[channel];
            vertex_light[channel] += weight * vertex[channel];
        }
    }
    (normal, vertex_light)
}
fn check_patch(patch: &Patch, case: &SceneCase, size: [u32; 2], image: &[u8]) -> serde_json::Value {
    let center = center_pixel(patch, size);
    assert!(center[0] > 1 && center[0] + 1 < size[0] && center[1] > 1 && center[1] + 1 < size[1]);
    let mut maximum = [0i16; 4];
    let mut center_observed = [0u8; 4];
    let mut center_expected = [0u8; 4];
    let mut center_normal = [0.; 3];
    let mut center_vertex_alternative = [0u8; 4];
    for y in center[1] - 1..=center[1] + 1 {
        for x in center[0] - 1..=center[0] + 1 {
            let (normal, vertex_light) =
                normal_and_vertex_light(patch, world_pixel([x, y], size), case);
            let expected = pixel(
                texel(patch.material),
                encoding(patch.material),
                TINT,
                irradiance(normal, case.ambient, &case.lights),
            );
            let offset = ((y * size[0] + x) * 4) as usize;
            for channel in 0..4 {
                let error =
                    (i16::from(image[offset + channel]) - i16::from(expected[channel])).abs();
                maximum[channel] = maximum[channel].max(error);
                let tolerance = if channel == 3 { 1 } else { 2 };
                assert!(
                    error <= tolerance,
                    "{}/{} pixel({x},{y}) channel{channel}: got{} expected{} +/-{tolerance}; rawN{normal:?}",
                    case.name,
                    patch.name,
                    image[offset + channel],
                    expected[channel]
                );
            }
            if [x, y] == center {
                center_observed.copy_from_slice(&image[offset..offset + 4]);
                center_expected = expected;
                center_normal = normal;
                center_vertex_alternative = pixel(
                    texel(patch.material),
                    encoding(patch.material),
                    TINT,
                    vertex_light,
                );
            }
        }
    }
    if patch.center_is_ambient_only {
        assert!(
            center_normal.iter().map(|n| n * n).sum::<f64>() <= NORMAL_EPSILON_SQUARED,
            "odd viewport must align cancellation at center: {center_normal:?}"
        );
        assert_eq!(
            center_expected,
            pixel(
                texel(patch.material),
                encoding(patch.material),
                TINT,
                case.ambient
            )
        );
    }
    if patch.distinguish_vertex_lighting {
        assert!(
            center_expected[..3]
                .iter()
                .zip(&center_vertex_alternative[..3])
                .any(|(a, b)| (i16::from(*a) - i16::from(*b)).abs() >= 5),
            "{} must distinguish per-fragment from vertex-lighting: {center_expected:?}/{center_vertex_alternative:?}",
            patch.name
        );
    }
    serde_json::json!({"case": patch.name, "encoding": encoding(patch.material), "source_rgba": texel(patch.material),
        "expected": center_expected, "observed": center_observed, "max_patch_error": maximum,
        "center_interpolated_normal": center_normal, "vertex_lighting_alternative": center_vertex_alternative,
        "distinguishes_vertex_lighting": patch.distinguish_vertex_lighting, "ambient_only_normal": patch.center_is_ambient_only})
}

#[derive(Default)]
struct TestWindow {
    window: Option<winit::window::Window>,
}
impl winit::application::ApplicationHandler for TestWindow {
    fn resumed(&mut self, events: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_none() {
            self.window = Some(
                events
                    .create_window(
                        winit::window::Window::default_attributes()
                            .with_title("GPU-007 production Lambert verification")
                            .with_inner_size(winit::dpi::PhysicalSize::new(
                                SIZES[0][0],
                                SIZES[0][1],
                            )),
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
fn resize(events: &mut winit::event_loop::EventLoop<()>, window: &mut TestWindow, size: [u32; 2]) {
    let size = winit::dpi::PhysicalSize::new(size[0], size[1]);
    let _ = window.window.as_ref().unwrap().request_inner_size(size);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        pump(events, window);
        if window.window.as_ref().unwrap().inner_size() == size {
            return;
        }
        assert!(Instant::now() < deadline, "Lambert resize did not arrive");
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
fn run_child() {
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
        assert!(Instant::now() < deadline, "Lambert window did not resume");
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(Renderer::validation_errors(), 0);
    let temp = tempfile::Builder::new()
        .prefix("gpu007-lambert-")
        .tempdir()
        .unwrap();
    let mut records = Vec::new();
    let mut previous_light_generation = 0;
    for case in scenes() {
        resize(&mut events, &mut window, SIZES[0]);
        let scene = make_scene(&case);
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
        assert!(matches!(
            target,
            ash::vk::Format::R8G8B8A8_SRGB | ash::vk::Format::B8G8R8A8_SRGB
        ));
        let baseline = renderer.material_stats();
        assert_eq!(baseline.geometry_uploads, 1);
        assert_eq!(baseline.texture_uploads, 2);
        assert_eq!(baseline.texture_resources, 2);
        assert_eq!(baseline.texture_bytes, 64);
        assert_eq!(baseline.vertex_bytes, case.patches.len() as u64 * 4 * 32);
        assert_eq!(baseline.index_bytes, case.patches.len() as u64 * 6 * 4);
        assert_eq!(baseline.draws as usize, case.patches.len());
        let sampler_stats = renderer.material_sampler_stats().to_vec();
        assert_eq!(sampler_stats.len(), 2);
        assert!(
            sampler_stats
                .iter()
                .all(|s| s.width == 3 && s.height == 1 && s.layers == 2 && s.mip_levels == 2)
        );
        let resident = renderer.material_residency_for_test();
        assert_eq!(resident.len(), 2);
        assert_ne!(resident[0].0, resident[1].0);
        assert!(
            resident
                .iter()
                .all(|&(generation, uploads)| generation != 0 && uploads == 1)
        );
        let light_generation = renderer.light_residency_for_test();
        let light_stats = renderer.material_light_stats();
        assert_ne!(light_generation, 0);
        assert_ne!(light_generation, previous_light_generation);
        previous_light_generation = light_generation;
        assert_eq!(light_stats.bytes, 288);
        assert_eq!(light_stats.uploads, 1);
        for (phase, size, recreate) in [
            ("initial", SIZES[0], false),
            ("repeated", SIZES[0], false),
            ("recreated", SIZES[0], true),
            ("resized", SIZES[1], true),
        ] {
            resize(&mut events, &mut window, size);
            if recreate {
                renderer.recreate(window.window.as_ref().unwrap()).unwrap();
            }
            let path = temp.path().join(format!("{}-{phase}.png", case.name));
            let mut presented = false;
            for _ in 0..8 {
                pump(&mut events, &mut window);
                let outcome = renderer
                    .draw_material(glam::Vec3::new(0., 0., 10.), glam::Vec3::ZERO, Some(&path))
                    .unwrap();
                if outcome.needs_recreate {
                    renderer.recreate(window.window.as_ref().unwrap()).unwrap();
                }
                if outcome.presented {
                    presented = true;
                    break;
                }
            }
            assert!(presented, "Lambert frame never presented");
            let (dimensions, pixels) = read_pixels(&path);
            assert_eq!(dimensions, size);
            let samples = case
                .patches
                .iter()
                .map(|patch| check_patch(patch, &case, size, &pixels))
                .collect::<Vec<_>>();
            assert_eq!(renderer.material_stats(), baseline);
            assert_eq!(renderer.material_sampler_stats(), sampler_stats);
            assert_eq!(renderer.material_residency_for_test(), resident);
            assert_eq!(renderer.light_residency_for_test(), light_generation);
            assert_eq!(renderer.material_light_stats().bytes, 288);
            assert_eq!(renderer.material_light_stats().uploads, 1);
            assert_eq!(Renderer::validation_errors(), 0);
            records.push(serde_json::json!({"scene": case.name, "phase": phase, "dimensions": size,
                "target": format!("{target:?}"), "rgb_tolerance_lsb": 2, "alpha_tolerance_lsb": 1,
                "ambient_linear_rgb": case.ambient, "lights": case.lights.iter().map(|l| serde_json::json!({"direction": l.direction, "linear_rgb": l.rgb})).collect::<Vec<_>>(),
                "stats": baseline, "samplers": sampler_stats, "texture_residency": resident,
                "light_generation": light_generation, "light_bytes": light_stats.bytes, "light_uploads": light_stats.uploads,
                "source_matrix_reapplied": false, "validation_errors": 0, "samples": samples}));
        }
        assert!(renderer.swapchain_builds() >= 3);
        drop(renderer);
        assert_eq!(Renderer::validation_errors(), 0);
    }
    println!(
        "GPU007_LAMBERT_JSON={}",
        serde_json::to_string(&records).unwrap()
    );
}

/// Isolate Winit's single EventLoop from the older direct frustum test. The
/// parent's tools/dev.ps1 -Gpu reservation covers the child's entire lifetime.
#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn material_lambert_normals_lights_alpha_and_immutable_uniforms() {
    const CHILD: &str = "GPU007_LAMBERT_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        run_child();
        return;
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu007-lambert-child-")
        .tempdir()
        .unwrap();
    let stdout_path = temp.path().join("stdout.log");
    let stderr_path = temp.path().join("stderr.log");
    let module = module_path!().split_once("::").unwrap().1;
    let name = format!("{module}::material_lambert_normals_lights_alpha_and_immutable_uniforms");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &name,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).unwrap())
        .stderr(File::create(&stderr_path).unwrap())
        .spawn()
        .expect("start isolated production Lambert GPU test");
    let deadline = Instant::now() + Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "GPU007 Lambert child exceeded 90 seconds\nstdout:\n{}\nstderr:\n{}",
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
        "GPU007 Lambert child failed ({status})\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("GPU007_LAMBERT_JSON="),
        "Lambert measured pixel record missing"
    );
    println!("{stdout}");
}
