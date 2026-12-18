//! GPU-006 authored rectangular fixtures and an independent scalar sampling
//! oracle. The GPU uses the production material WGSL and implicit derivatives.
//! No test shader, explicit-LOD override or original payload is involved.
use super::{Renderer, material_fixtures as fixtures};
use glam::{Mat4, Vec3};
use native_assets::cache::materials::{
    TextureBinding, TextureRef, UvTransform,
    resources::{DecodedTexture, Filter, MipFilter, PixelEncoding, Sampler, UvOrientation},
    resources::{TextureInput, Wrap},
    scene::MaterialScene,
    semantics::{Resolution, TemplateSelection},
};
use std::{
    fs::{self, File},
    io::BufReader,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Image {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 4]>,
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
    let encoded = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1. / 2.4) - 0.055
    };
    (encoded * 255.).round() as u8
}

/// A separate geometrical area integral: each target footprint intersects every
/// source texel rectangle. Intermediate levels are quantized like RGBA8 storage.
fn reference_mips(base: &Image, encoding: PixelEncoding) -> Vec<Image> {
    let mut levels = vec![base.clone()];
    while levels.last().unwrap().width > 1 || levels.last().unwrap().height > 1 {
        let source = levels.last().unwrap();
        let width = (source.width / 2).max(1);
        let height = (source.height / 2).max(1);
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let left = x as f64 * source.width as f64 / width as f64;
                let right = (x + 1) as f64 * source.width as f64 / width as f64;
                let top = y as f64 * source.height as f64 / height as f64;
                let bottom = (y + 1) as f64 * source.height as f64 / height as f64;
                let area = (right - left) * (bottom - top);
                let mut sum = [0.; 4];
                for sy in 0..source.height {
                    for sx in 0..source.width {
                        let overlap_x = (right.min((sx + 1) as f64) - left.max(sx as f64)).max(0.);
                        let overlap_y = (bottom.min((sy + 1) as f64) - top.max(sy as f64)).max(0.);
                        let weight = overlap_x * overlap_y / area;
                        let texel = source.pixels[sy * source.width + sx];
                        for channel in 0..3 {
                            sum[channel] += decode(texel[channel], encoding) * weight;
                        }
                        sum[3] += f64::from(texel[3]) / 255. * weight;
                    }
                }
                pixels.push(std::array::from_fn(|channel| {
                    if channel < 3 && encoding == PixelEncoding::SrgbColor {
                        encode(sum[channel])
                    } else {
                        (sum[channel] * 255.).round().clamp(0., 255.) as u8
                    }
                }));
            }
        }
        levels.push(Image {
            width,
            height,
            pixels,
        });
    }
    levels
}

fn address(index: i64, size: usize, wrap: Wrap) -> usize {
    let size = size as i64;
    (match wrap {
        Wrap::ClampToEdge => index.clamp(0, size - 1),
        Wrap::Repeat => index.rem_euclid(size),
        Wrap::MirroredRepeat => {
            let mirrored = index.rem_euclid(size * 2);
            if mirrored < size {
                mirrored
            } else {
                size * 2 - 1 - mirrored
            }
        }
    }) as usize
}

fn texel(image: &Image, x: i64, y: i64, sampler: &Sampler, encoding: PixelEncoding) -> [f64; 4] {
    let pixel = image.pixels[address(y, image.height, sampler.wrap_v) * image.width
        + address(x, image.width, sampler.wrap_u)];
    std::array::from_fn(|channel| {
        if channel == 3 {
            f64::from(pixel[channel]) / 255.
        } else {
            decode(pixel[channel], encoding)
        }
    })
}

fn sample_level(
    image: &Image,
    uv: [f64; 2],
    sampler: &Sampler,
    encoding: PixelEncoding,
    filter: Filter,
) -> [f64; 4] {
    let x = uv[0] * image.width as f64;
    let y = uv[1] * image.height as f64;
    if filter == Filter::Nearest {
        return texel(image, x.floor() as i64, y.floor() as i64, sampler, encoding);
    }
    let x = x - 0.5;
    let y = y - 0.5;
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let a = texel(image, ix, iy, sampler, encoding);
    let b = texel(image, ix + 1, iy, sampler, encoding);
    let c = texel(image, ix, iy + 1, sampler, encoding);
    let d = texel(image, ix + 1, iy + 1, sampler, encoding);
    std::array::from_fn(|channel| {
        (a[channel] * (1. - fx) + b[channel] * fx) * (1. - fy)
            + (c[channel] * (1. - fx) + d[channel] * fx) * fy
    })
}

fn sample(
    levels: &[Image],
    uv: [f64; 2],
    lambda: f64,
    sampler: &Sampler,
    encoding: PixelEncoding,
) -> [u8; 4] {
    let biased = lambda + f64::from(sampler.mip_bias);
    let filter = if biased <= 0. {
        sampler.mag
    } else {
        sampler.min
    };
    let lod = if sampler.mip == MipFilter::None {
        0.
    } else {
        biased.clamp(0., (levels.len() - 1) as f64)
    };
    let value = match sampler.mip {
        MipFilter::None | MipFilter::Nearest => {
            sample_level(&levels[lod.round() as usize], uv, sampler, encoding, filter)
        }
        MipFilter::Linear => {
            let lower = lod.floor() as usize;
            let upper = (lower + 1).min(levels.len() - 1);
            let fraction = lod - lod.floor();
            let a = sample_level(&levels[lower], uv, sampler, encoding, filter);
            let b = sample_level(&levels[upper], uv, sampler, encoding, filter);
            std::array::from_fn(|channel| a[channel] * (1. - fraction) + b[channel] * fraction)
        }
    };
    std::array::from_fn(|channel| {
        let tinted = value[channel] * f64::from(fixtures::LINEAR_TINT[channel]);
        if channel == 3 {
            (tinted * 255.).round().clamp(0., 255.) as u8
        } else {
            encode(tinted)
        }
    })
}

#[test]
fn rectangular_sampling_oracle_has_independent_wrap_gamma_bilinear_and_mip_goldens() {
    assert_eq!(
        (
            address(-1, 4, Wrap::Repeat),
            address(-1, 4, Wrap::ClampToEdge),
            address(-1, 4, Wrap::MirroredRepeat)
        ),
        (3, 0, 0)
    );
    assert_eq!(
        (
            address(4, 4, Wrap::Repeat),
            address(4, 4, Wrap::ClampToEdge),
            address(4, 4, Wrap::MirroredRepeat)
        ),
        (0, 3, 3)
    );
    let image = Image {
        width: 2,
        height: 1,
        pixels: vec![[0, 0, 0, 0], [255, 255, 255, 255]],
    };
    let mut sampler = sampler(Filter::Linear, MipFilter::None, Wrap::ClampToEdge, 0.);
    let linear = sample_level(
        &image,
        [0.5, 0.5],
        &sampler,
        PixelEncoding::SrgbColor,
        Filter::Linear,
    );
    assert_eq!(linear, [0.5; 4]);
    assert_eq!(
        sample(
            std::slice::from_ref(&image),
            [0.5, 0.5],
            -10.,
            &sampler,
            PixelEncoding::SrgbColor
        ),
        [137, 165, 99, 64]
    );
    let srgb = reference_mips(&image, PixelEncoding::SrgbColor);
    let raw = reference_mips(&image, PixelEncoding::LinearRgba8Data);
    assert_eq!(srgb[1].pixels, [[188, 188, 188, 128]]);
    assert_eq!(raw[1].pixels, [[128, 128, 128, 128]]);
    sampler.mip = MipFilter::Nearest;
    assert_eq!(
        sample(&srgb, [0.25, 0.5], 1., &sampler, PixelEncoding::SrgbColor),
        [137, 165, 99, 64]
    );
    let odd = Image {
        width: 1,
        height: 7,
        pixels: vec![[0; 4], [0; 4], [0; 4], [0; 4], [0; 4], [0; 4], [255; 4]],
    };
    let levels = reference_mips(&odd, PixelEncoding::LinearRgba8Data);
    assert_eq!(
        levels
            .iter()
            .map(|m| (m.width, m.height))
            .collect::<Vec<_>>(),
        [(1, 7), (1, 3), (1, 1)]
    );
    assert_eq!(levels[1].pixels, [[0; 4], [0; 4], [109; 4]]);
    assert_eq!(levels[2].pixels, [[36; 4]]);
}

fn sampler(filter: Filter, mip: MipFilter, wrap: Wrap, bias: f32) -> Sampler {
    Sampler {
        min: filter,
        mag: filter,
        mip,
        wrap_u: wrap,
        wrap_v: wrap,
        anisotropy: 1,
        mip_bias: bias,
    }
}

struct Case {
    name: String,
    source: usize,
    encoding: PixelEncoding,
    sampler: Sampler,
    center: Vec3,
    uv_center: [f64; 2],
    /// UV derivative per one native world unit, before slot transform.
    gradient: [[f64; 2]; 2],
    levels: Vec<Image>,
}

fn authored_images() -> Vec<Image> {
    vec![
        Image {
            width: 4,
            height: 2,
            pixels: vec![
                [16, 48, 96, 0],
                [64, 128, 192, 64],
                [160, 32, 80, 128],
                [224, 192, 32, 255],
                [208, 16, 128, 240],
                [112, 176, 224, 160],
                [48, 224, 16, 96],
                [128, 80, 160, 32],
            ],
        },
        Image {
            width: 3,
            height: 5,
            pixels: (0..5)
                .flat_map(|y| {
                    (0..3).map(move |x| {
                        [
                            24 + x * 48 + y * 16,
                            32 + x * 16 + y * 32,
                            16 + x * 32 + y * 24,
                            x * 48 + y * 24,
                        ]
                    })
                })
                .collect(),
        },
        Image {
            width: 1,
            height: 7,
            pixels: (0..7)
                .map(|y| [24 + y * 24, 192 - y * 16, 16 + y * 32, y * 40])
                .collect(),
        },
    ]
}

fn cases() -> Vec<Case> {
    let images = authored_images();
    let mut cases = Vec::new();
    let mut add = |name: String, source: usize, encoding, sampler, uv_center, gradient| {
        let ordinal = cases.len();
        cases.push(Case {
            name,
            source,
            encoding,
            sampler,
            uv_center,
            gradient,
            center: Vec3::new((ordinal % 6) as f32 - 2.5, 2.7 - (ordinal / 6) as f32, 0.),
            levels: reference_mips(&images[source], encoding),
        });
    };
    for encoding in [PixelEncoding::SrgbColor, PixelEncoding::LinearRgba8Data] {
        for wrap in [Wrap::Repeat, Wrap::ClampToEdge, Wrap::MirroredRepeat] {
            for filter in [Filter::Nearest, Filter::Linear] {
                add(
                    format!("wrap/{encoding:?}/{wrap:?}/{filter:?}"),
                    0,
                    encoding,
                    sampler(filter, MipFilter::None, wrap, 0.),
                    [-0.31, 1.625],
                    [[0.; 2]; 2],
                );
            }
        }
        // Constant UV has zero derivatives: magnification must use mag, not min.
        for (min, mag) in [
            (Filter::Nearest, Filter::Linear),
            (Filter::Linear, Filter::Nearest),
        ] {
            let mut selected = sampler(min, MipFilter::None, Wrap::Repeat, 0.);
            selected.mag = mag;
            add(
                format!("mag/{encoding:?}/{min:?}/{mag:?}"),
                0,
                encoding,
                selected,
                [0.19, 0.4],
                [[0.; 2]; 2],
            );
        }
        // For z0 and eye.z10, screen/world scale depends only on framebuffer
        // height. This slope gives rho≈2.35 initially and rho≈1.32 after resize.
        // Thus none/nearest/linear mip and signed bias have distinct references.
        for (mip, bias) in [
            (MipFilter::None, 0.),
            (MipFilter::Nearest, -0.5),
            (MipFilter::Nearest, 0.5),
            (MipFilter::Linear, 0.25),
        ] {
            add(
                format!("mip/{encoding:?}/{mip:?}/bias{bias}"),
                0,
                encoding,
                sampler(Filter::Linear, mip, Wrap::Repeat, bias),
                [0.19, 0.4],
                [[16.6, 0.], [0., 0.]],
            );
        }
        // A separate min/mag combination must use min under genuine minification.
        let mut selected = sampler(Filter::Nearest, MipFilter::Nearest, Wrap::Repeat, 0.);
        selected.mag = Filter::Linear;
        add(
            format!("min/{encoding:?}"),
            0,
            encoding,
            selected,
            [0.19, 0.4],
            [[16.6, 0.], [0., 0.]],
        );
        // No-mip sampling still distinguishes minification from magnification.
        // Vulkan's maxLOD0.25/NEAREST emulates level0-only sampling while
        // retaining minFilter; maxLOD0 would incorrectly force magFilter.
        for (min, mag) in [
            (Filter::Nearest, Filter::Linear),
            (Filter::Linear, Filter::Nearest),
        ] {
            let mut selected = sampler(min, MipFilter::None, Wrap::Repeat, 0.);
            selected.mag = mag;
            add(
                format!("min-no-mips/{encoding:?}/{min:?}/{mag:?}"),
                0,
                encoding,
                selected,
                [0.19, 0.4],
                [[16.6, 0.], [0., 0.]],
            );
        }
    }
    let mut mixed = sampler(Filter::Linear, MipFilter::None, Wrap::Repeat, 0.);
    mixed.wrap_v = Wrap::MirroredRepeat;
    add(
        "npot3x5/mixed-wrap/bilinear".into(),
        1,
        PixelEncoding::SrgbColor,
        mixed,
        [1.12, -0.13],
        [[0.; 2]; 2],
    );
    add(
        "npot3x5/mip-linear".into(),
        1,
        PixelEncoding::LinearRgba8Data,
        sampler(Filter::Linear, MipFilter::Linear, Wrap::ClampToEdge, 0.25),
        [0.44, 0.62],
        [[18., 0.], [0., 0.]],
    );
    add(
        "one-by-seven/bilinear-alpha".into(),
        2,
        PixelEncoding::SrgbColor,
        sampler(Filter::Linear, MipFilter::None, Wrap::MirroredRepeat, 0.),
        [2.4, -0.13],
        [[0.; 2]; 2],
    );
    add(
        "one-by-seven/mip-nearest".into(),
        2,
        PixelEncoding::LinearRgba8Data,
        sampler(Filter::Nearest, MipFilter::Nearest, Wrap::ClampToEdge, 0.),
        [0.5, 0.44],
        [[0., 0.], [0., 9.5]],
    );
    cases
}

fn material_scene(cases: &[Case]) -> MaterialScene {
    let mut raw = fixtures::input();
    let material = raw.materials[0].clone();
    let texture = raw.textures[0].clone();
    let usage = raw.texture_uses[0].clone();
    let primitive = raw.primitives[0].clone();
    raw.materials.clear();
    raw.textures.clear();
    raw.texture_uses.clear();
    raw.primitives.clear();
    for (ordinal, image) in authored_images().into_iter().enumerate() {
        let mut texture: TextureInput = texture.clone();
        texture.source_texture = fixtures::id(30000 + ordinal as i64);
        texture.metadata.width = Some(image.width as i64);
        texture.metadata.height = Some(image.height as i64);
        texture.decoded = DecodedTexture::Rgba8 {
            width: image.width as u32,
            height: image.height as u32,
            rgba: image.pixels.concat(),
            evidence: fixtures::evidence(),
        };
        raw.textures.push(texture);
    }
    for (ordinal, case) in cases.iter().enumerate() {
        let id = fixtures::id(10000 + ordinal as i64);
        let mut material = material.clone();
        material.source_material = id.clone();
        if let TemplateSelection::Confirmed { version, .. } = &mut material.template {
            *version = "2".into();
        }
        material.bindings[0] = TextureBinding::new(
            0,
            "_BaseMap".into(),
            TextureRef::Resolved {
                key: fixtures::id(30000 + case.source as i64),
            },
            UvTransform::new([1.; 2], [0.; 2]).unwrap(),
        )
        .unwrap();
        raw.materials.push(material);
        let mut usage = usage.clone();
        usage.material = id.clone();
        if let Resolution::Resolved { value, .. } = &mut usage.interpretation {
            value.encoding = case.encoding;
            value.sampler = case.sampler.clone();
            value.uv_orientation = UvOrientation::KeepAfterSlotTransform;
        }
        raw.texture_uses.push(usage);
        let mut primitive = primitive.clone();
        primitive.primitive_id = format!("synthetic/gpu006/quad/{ordinal}");
        primitive.mesh = fixtures::id(50000 + ordinal as i64);
        primitive.material = id;
        let corners = [[-0.42, -0.4], [0.42, -0.4], [0.42, 0.4], [-0.42, 0.4]];
        primitive.vertices.positions = corners
            .map(|offset| [case.center.x + offset[0], case.center.y + offset[1], 0.])
            .to_vec();
        primitive.vertices.uv_channels[0].values = corners
            .iter()
            .flat_map(|offset| {
                [
                    case.uv_center[0]
                        + f64::from(offset[0]) * case.gradient[0][0]
                        + f64::from(offset[1]) * case.gradient[1][0],
                    case.uv_center[1]
                        + f64::from(offset[0]) * case.gradient[0][1]
                        + f64::from(offset[1]) * case.gradient[1][1],
                ]
                .map(|v| v as f32)
            })
            .collect();
        raw.primitives.push(primitive);
    }
    MaterialScene::new(raw).unwrap()
}

fn scale(dimensions: [u32; 2]) -> f64 {
    f64::from(dimensions[1]) / (2. * (65_f64.to_radians() * 0.5).tan() * 10.)
}

fn lambda(case: &Case, dimensions: [u32; 2]) -> f64 {
    let width = case.levels[0].width as f64;
    let height = case.levels[0].height as f64;
    let norm = |gradient: [f64; 2]| {
        ((gradient[0] * width).powi(2) + (gradient[1] * height).powi(2)).sqrt() / scale(dimensions)
    };
    let rho = norm(case.gradient[0]).max(norm(case.gradient[1]));
    if rho == 0. {
        f64::NEG_INFINITY
    } else {
        rho.log2()
    }
}

fn reference_at(case: &Case, pixel: [u32; 2], dimensions: [u32; 2]) -> [u8; 4] {
    let px = f64::from(pixel[0]) + 0.5;
    let py = f64::from(pixel[1]) + 0.5;
    let world_x = (px - f64::from(dimensions[0]) * 0.5) / scale(dimensions);
    let world_y = -(py - f64::from(dimensions[1]) * 0.5) / scale(dimensions);
    let dx = world_x - f64::from(case.center.x);
    let dy = world_y - f64::from(case.center.y);
    let uv = std::array::from_fn(|axis| {
        case.uv_center[axis] + dx * case.gradient[0][axis] + dy * case.gradient[1][axis]
    });
    sample(
        &case.levels,
        uv,
        lambda(case, dimensions),
        &case.sampler,
        case.encoding,
    )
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
                            .with_title("GPU-006 rectangular sampling verification")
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
fn pump(events: &mut winit::event_loop::EventLoop<()>, window: &mut TestWindow) {
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    events.pump_app_events(Some(Duration::ZERO), window);
}
fn resize(
    events: &mut winit::event_loop::EventLoop<()>,
    window: &mut TestWindow,
    dimensions: [u32; 2],
) {
    let size = winit::dpi::PhysicalSize::new(dimensions[0], dimensions[1]);
    let _ = window.window.as_ref().unwrap().request_inner_size(size);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        pump(events, window);
        if window.window.as_ref().unwrap().inner_size() == size {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "rectangular test resize did not arrive"
        );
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

fn check_case(case: &Case, dimensions: [u32; 2], pixels: &[u8]) -> serde_json::Value {
    let matrix = Mat4::perspective_rh(
        65_f32.to_radians(),
        dimensions[0] as f32 / dimensions[1] as f32,
        0.05,
        300.,
    ) * Mat4::look_at_rh(Vec3::new(0., 0., 10.), Vec3::ZERO, Vec3::Y);
    let clip = matrix * case.center.extend(1.);
    let x = ((clip.x / clip.w * 0.5 + 0.5) * dimensions[0] as f32).floor() as u32;
    let y = ((-clip.y / clip.w * 0.5 + 0.5) * dimensions[1] as f32).floor() as u32;
    assert!(x > 1 && x + 1 < dimensions[0] && y > 1 && y + 1 < dimensions[1]);
    let mut center = [0; 4];
    let mut max_error = [0i16; 4];
    for py in y - 1..=y + 1 {
        for px in x - 1..=x + 1 {
            let expected = reference_at(case, [px, py], dimensions);
            let offset = ((py * dimensions[0] + px) * 4) as usize;
            for channel in 0..4 {
                let error =
                    (i16::from(pixels[offset + channel]) - i16::from(expected[channel])).abs();
                max_error[channel] = max_error[channel].max(error);
                let tolerance = if channel == 3 { 1 } else { 2 };
                assert!(
                    error <= tolerance,
                    "{} pixel({px},{py}) channel{channel}: got{} expected{} +/-{tolerance}; lambda{}",
                    case.name,
                    pixels[offset + channel],
                    expected[channel],
                    lambda(case, dimensions)
                );
            }
            if px == x && py == y {
                center.copy_from_slice(&pixels[offset..offset + 4]);
            }
        }
    }
    let value = lambda(case, dimensions);
    serde_json::json!({"case": case.name, "source_dimensions": [case.levels[0].width, case.levels[0].height],
        "encoding": case.encoding, "sampler": case.sampler, "lambda": if value.is_finite() { Some(value) } else { None },
        "expected": reference_at(case, [x, y], dimensions), "observed": center, "max_patch_error": max_error})
}

fn af_invariants(
    events: &mut winit::event_loop::EventLoop<()>,
    window: &mut TestWindow,
    caps: (f32, f32),
) -> serde_json::Value {
    let mut cases = cases();
    cases.truncate(1);
    cases[0].name = "anisotropy/invariants-only".into();
    cases[0].sampler = sampler(Filter::Linear, MipFilter::Linear, Wrap::Repeat, 0.);
    cases[0].sampler.anisotropy = 2;
    let mut scene = material_scene(&cases);
    // Constant decoded bytes deliberately remove implementation-dependent AF
    // footprint effects. This checks only capability, color and ownership.
    let bytes = scene.to_canonical_json().unwrap();
    let mut wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    for texture in wire["scene"]["textures"].as_array_mut().unwrap() {
        let rgba = texture["decoded"]["rgba"].as_array_mut().unwrap();
        for pixel in rgba.as_chunks_mut::<4>().0 {
            for (value, constant) in pixel.iter_mut().zip([128, 64, 32, 128]) {
                *value = serde_json::json!(constant);
            }
        }
    }
    scene = MaterialScene::from_json(&serde_json::to_vec(&wire).unwrap()).unwrap();
    if caps.0 < 2. {
        let error = match Renderer::from_material_scene(
            window.window.as_ref().unwrap(),
            true,
            true,
            true,
            &scene,
            false,
        ) {
            Ok(_) => panic!("unsupported AF request received a hidden fallback"),
            Err(error) => error.to_string(),
        };
        assert!(error.to_lowercase().contains("anisotrop"), "{error}");
        return serde_json::json!({"requested": 2, "device_limit": caps.0, "supported": false, "diagnostic": error});
    }
    resize(events, window, [640, 360]);
    let mut renderer = Renderer::from_material_scene(
        window.window.as_ref().unwrap(),
        true,
        true,
        true,
        &scene,
        false,
    )
    .unwrap();
    let descriptor = renderer.material_sampler_stats();
    assert_eq!(descriptor.len(), 1);
    assert_eq!(descriptor[0].requested_anisotropy, 2);
    assert_eq!(descriptor[0].effective_anisotropy, 2.);
    assert_eq!(descriptor[0].device_anisotropy_limit, caps.0);
    let descriptor = descriptor.to_vec();
    let residency = renderer.material_residency_for_test();
    let temp = tempfile::Builder::new()
        .prefix("gpu006-af-")
        .tempdir()
        .unwrap();
    let path = temp.path().join("af.png");
    for recreate in [false, true] {
        if recreate {
            renderer.recreate(window.window.as_ref().unwrap()).unwrap();
        }
        let mut presented = false;
        for _ in 0..8 {
            pump(events, window);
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
        assert!(presented);
        let (dimensions, pixels) = read_pixels(&path);
        let constant = Image {
            width: 4,
            height: 2,
            pixels: vec![[128, 64, 32, 128]; 8],
        };
        cases[0].levels = reference_mips(&constant, cases[0].encoding);
        check_case(&cases[0], dimensions, &pixels);
        assert_eq!(renderer.material_residency_for_test(), residency);
        assert!(residency.iter().all(|pair| pair.1 == 1));
        assert_eq!(renderer.material_stats().geometry_uploads, 1);
        assert_eq!(Renderer::validation_errors(), 0);
    }
    drop(renderer);
    assert_eq!(Renderer::validation_errors(), 0);
    serde_json::json!({"requested": 2, "device_limit": caps.0, "supported": true, "descriptors": descriptor,
        "texture_residency": residency, "oracle": "constant image invariants only; no exact AF footprint claim"})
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
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
    let cases = cases();
    let scene = material_scene(&cases);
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
    let descriptors = renderer.material_sampler_stats().to_vec();
    let mut expected_resources: Vec<&Case> = Vec::new();
    for case in &cases {
        if !expected_resources.iter().any(|other| {
            other.source == case.source
                && other.encoding == case.encoding
                && other.sampler == case.sampler
        }) {
            expected_resources.push(case);
        }
    }
    let expected_bytes: usize = expected_resources
        .iter()
        .map(|case| {
            case.levels
                .iter()
                .map(|image| image.width * image.height * 4)
                .sum::<usize>()
        })
        .sum();
    assert_eq!(descriptors.len(), expected_resources.len());
    assert_eq!(
        baseline.texture_resources as usize,
        expected_resources.len()
    );
    assert_eq!(baseline.texture_uploads as usize, expected_resources.len());
    assert_eq!(baseline.texture_bytes as usize, expected_bytes);
    assert_eq!(baseline.geometry_uploads, 1);
    assert_eq!(baseline.draws as usize, cases.len());
    for case in &expected_resources {
        let description = descriptors
            .iter()
            .find(|desc| {
                desc.width as usize == case.levels[0].width
                    && desc.height as usize == case.levels[0].height
                    && desc.encoding == case.encoding
                    && desc.sampler == case.sampler
            })
            .unwrap();
        assert_eq!(description.layers, 1);
        assert_eq!(description.mip_levels as usize, case.levels.len());
        assert_eq!(description.requested_anisotropy, 1);
        assert_eq!(description.effective_anisotropy, 1.);
        assert_eq!(
            description.effective_max_lod,
            if case.sampler.mip == MipFilter::None {
                if case.sampler.min != case.sampler.mag {
                    0.25
                } else {
                    0.
                }
            } else {
                (case.levels.len() - 1) as f32
            }
        );
        assert_eq!(
            description.upload_bytes as usize,
            case.levels
                .iter()
                .map(|image| image.width * image.height * 4)
                .sum::<usize>()
        );
    }
    let caps = (
        descriptors[0].device_anisotropy_limit,
        descriptors[0].device_lod_bias_limit,
    );
    assert!(caps.1 >= 0.5);
    let residency = renderer.material_residency_for_test();
    assert_eq!(residency.len(), expected_resources.len());
    assert!(residency.iter().all(|pair| pair.0 != 0 && pair.1 == 1));
    let unique: std::collections::BTreeSet<_> = residency.iter().map(|pair| pair.0).collect();
    assert_eq!(unique.len(), residency.len());
    let temp = tempfile::Builder::new()
        .prefix("gpu006-material-")
        .tempdir()
        .unwrap();
    let mut records = Vec::new();
    for (phase, dimensions, recreate) in [
        ("initial", [640, 360], false),
        ("repeated", [640, 360], false),
        ("recreated", [640, 360], true),
        ("resized", [360, 640], true),
    ] {
        resize(&mut events, &mut window, dimensions);
        if recreate {
            renderer.recreate(window.window.as_ref().unwrap()).unwrap();
        }
        let path = temp.path().join(format!("{phase}.png"));
        let mut presented = false;
        for _ in 0..8 {
            pump(&mut events, &mut window);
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
        assert!(presented);
        let (actual_dimensions, pixels) = read_pixels(&path);
        assert_eq!(actual_dimensions, dimensions);
        let samples: Vec<_> = cases
            .iter()
            .map(|case| check_case(case, dimensions, &pixels))
            .collect();
        assert_eq!(renderer.material_stats(), baseline);
        assert_eq!(renderer.material_sampler_stats(), descriptors);
        assert_eq!(renderer.material_residency_for_test(), residency);
        assert_eq!(Renderer::validation_errors(), 0);
        records.push(serde_json::json!({"phase": phase, "dimensions": dimensions, "target": format!("{target:?}"),
            "stats": baseline, "samplers": descriptors, "texture_residency": residency,
            "rgb_tolerance_lsb": 2, "alpha_tolerance_lsb": 1, "validation_errors": 0, "samples": samples}));
    }
    drop(renderer);
    assert_eq!(Renderer::validation_errors(), 0);
    let af = af_invariants(&mut events, &mut window, caps);
    println!(
        "GPU006_MATERIAL_JSON={}",
        serde_json::to_string(&serde_json::json!({"phases": records, "anisotropy": af})).unwrap()
    );
}

#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn material_v2_rectangular_sampling_wrap_mips_and_residency() {
    const CHILD: &str = "GPU006_MATERIAL_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        run_child();
        return;
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu006-child-")
        .tempdir()
        .unwrap();
    let stdout_path = temp.path().join("stdout.log");
    let stderr_path = temp.path().join("stderr.log");
    let module = module_path!().split_once("::").unwrap().1;
    let name = format!("{module}::material_v2_rectangular_sampling_wrap_mips_and_residency");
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
        .expect("start rectangular material child");
    let deadline = Instant::now() + Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "GPU006 child timeout\nstdout:\n{}\nstderr:\n{}",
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
        "GPU006 child failed({status})\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(stdout.contains("GPU006_MATERIAL_JSON="));
    println!("{stdout}");
}
