//! In-process GPU tests share the production renderer's test build.
use crate::{renderer, scene};
use native_assets::cache::{Instance, RenderVertex, SceneCache, TextureLayer};
#[path = "../tests/support/imported.rs"]
mod fixture;
use fixture::imported_fixture;
use std::{
    fs::{self, File},
    io::BufReader,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// No source assets are required for the CI oracle. The triangle behind the
/// initial camera faces the opposite direction so a 180-degree turn has its
/// own visible object. The side triangles exercise work that can be removed.
fn frustum_fixture() -> SceneCache {
    let mut scene = imported_fixture();
    scene.map = "synthetic-frustum-culling".into();
    for (name, positions) in [
        ("rear", [[4., 5., 30.], [-4., 5., 30.], [0., 11., 30.]]),
        (
            "right",
            [[116., 5., -12.], [124., 5., -12.], [120., 11., -12.]],
        ),
        (
            "left",
            [[-124., 5., -12.], [-116., 5., -12.], [-120., 11., -12.]],
        ),
    ] {
        let start = scene.vertices.len();
        scene
            .vertices
            .extend(positions.map(|position| RenderVertex {
                position,
                color: [1.; 3],
                uv: [0.; 2],
                texture: 1,
            }));
        scene.instances.push(Instance {
            id: format!("synthetic/frustum/{name}"),
            asset_guid: "6".repeat(32),
            asset_name: format!("synthetic-{name}-triangle"),
            vertices: [start, scene.vertices.len()],
        });
    }
    scene
}

struct FrustumWindow {
    window: Option<winit::window::Window>,
    dimensions: [u32; 2],
}

impl winit::application::ApplicationHandler for FrustumWindow {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_none() {
            self.window = Some(
                event_loop
                    .create_window(
                        winit::window::Window::default_attributes()
                            .with_title("GPU-001 renderer verification")
                            .with_inner_size(winit::dpi::PhysicalSize::new(
                                self.dimensions[0],
                                self.dimensions[1],
                            )),
                    )
                    .expect("create culling verification window"),
            );
        }
    }

    fn window_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        _window_id: winit::window::WindowId,
        _event: winit::event::WindowEvent,
    ) {
    }
}

fn pump_frustum_window(
    event_loop: &mut winit::event_loop::EventLoop<()>,
    window: &mut FrustumWindow,
) {
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    event_loop.pump_app_events(Some(Duration::ZERO), window);
}

fn resize_frustum_window(
    event_loop: &mut winit::event_loop::EventLoop<()>,
    window: &mut FrustumWindow,
    dimensions: [u32; 2],
) {
    let size = winit::dpi::PhysicalSize::new(dimensions[0], dimensions[1]);
    let _ = window.window.as_ref().unwrap().request_inner_size(size);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        pump_frustum_window(event_loop, window);
        if window.window.as_ref().unwrap().inner_size() == size {
            return;
        }
        assert!(Instant::now() < deadline, "requested resize did not arrive");
        thread::sleep(Duration::from_millis(2));
    }
}

fn draw_frustum_frame(
    renderer: &mut renderer::Renderer,
    geometry: &scene::SceneGeometry,
    window: &winit::window::Window,
    eye: glam::Vec3,
    target: glam::Vec3,
    capture: Option<&std::path::Path>,
    enabled: bool,
) -> renderer::PipelineCulling {
    for _ in 0..8 {
        let outcome = renderer
            .draw_for_culling_test(geometry, eye, target, capture, enabled)
            .expect("draw culling verification frame");
        // A suboptimal presentation may immediately rebuild the swapchain.
        let culling = renderer.pipeline_culling();
        if outcome.needs_recreate {
            renderer
                .recreate(window)
                .expect("recreate verification swapchain");
        }
        if outcome.presented {
            return culling;
        }
    }
    panic!("culling verification did not present after swapchain retries");
}

fn read_frustum_pixels(path: &std::path::Path) -> ([u32; 2], Vec<u8>) {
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

fn frustum_percentiles(samples: &[f64]) -> serde_json::Value {
    if samples.is_empty() {
        return serde_json::Value::Null;
    }
    assert!(
        samples
            .iter()
            .all(|sample| sample.is_finite() && *sample >= 0.)
    );
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let percentile = |p: usize| sorted[(sorted.len() * p).div_ceil(100).saturating_sub(1)];
    serde_json::json!({
        "samples": sorted.len(),
        "p50_ms": percentile(50),
        "p95_ms": percentile(95),
        "p99_ms": percentile(99),
    })
}

fn profile_frustum_preparation(
    geometry: &scene::SceneGeometry,
    eye: glam::Vec3,
    target: glam::Vec3,
    dimensions: [u32; 2],
) -> Vec<serde_json::Value> {
    use std::hint::black_box;
    const ITERATIONS: usize = 10_000;
    let matrix = glam::Mat4::perspective_rh(
        65_f32.to_radians(),
        dimensions[0] as f32 / dimensions[1] as f32,
        0.05,
        300.,
    ) * glam::Mat4::look_at_rh(eye, target, glam::Vec3::Y);
    let mut measurements = Vec::new();
    for enabled in [false, true] {
        let mut ns_per_iteration = Vec::with_capacity(21);
        for _ in 0..21 {
            let start = Instant::now();
            for _ in 0..ITERATIONS {
                black_box(renderer::culling::for_each_object_draw(
                    black_box(geometry),
                    black_box(matrix),
                    black_box(enabled),
                    |range| {
                        black_box(range);
                    },
                ));
            }
            ns_per_iteration.push(start.elapsed().as_nanos() as f64 / ITERATIONS as f64);
        }
        ns_per_iteration.sort_by(f64::total_cmp);
        let percentile =
            |p: usize| ns_per_iteration[(ns_per_iteration.len() * p).div_ceil(100) - 1];
        measurements.push(serde_json::json!({
            "culling": enabled, "samples": ns_per_iteration.len(),
            "iterations_per_sample": ITERATIONS,
            "p50_ns": percentile(50), "p95_ns": percentile(95), "p99_ns": percentile(99),
        }));
    }
    measurements
}

fn profile_frustum_modes(
    event_loop: &mut winit::event_loop::EventLoop<()>,
    window: &mut FrustumWindow,
    cache: &SceneCache,
) -> serde_json::Value {
    const WARMUP: usize = 30;
    const SAMPLES: usize = 120;
    let geometry = scene::SceneGeometry::from_cache(cache).unwrap();
    let revision = geometry.static_revision();
    let mut renderer = renderer::Renderer::new(
        window.window.as_ref().unwrap(),
        false,
        false,
        true,
        Some(cache),
        true,
    )
    .expect("create renderer for validation-free, capture-free profile");
    assert_eq!(
        renderer.dimensions(),
        [1920, 1080],
        "profile requires actual1080p extent"
    );
    let eye = glam::Vec3::from_array(cache.spawn) + glam::Vec3::Y * 1.65;
    let yaw = cache.yaw_degrees.to_radians();
    let forward = glam::Vec3::new(yaw.sin(), 0., -yaw.cos());
    let mut blocks = Vec::new();
    let mut preparation = Vec::new();
    for (pose, direction) in [("front", forward), ("rear_180", -forward)] {
        preparation.push(serde_json::json!({
            "pose": pose,
            "measurements": profile_frustum_preparation(
                &geometry, eye, eye + direction, renderer.dimensions(),
            ),
        }));
        for repetition in 0..3 {
            // Alternating order reduces a one-direction thermal/order bias.
            for enabled in [false, true, true, false] {
                let mut wall_ms = Vec::with_capacity(SAMPLES);
                let mut gpu_ms = Vec::with_capacity(SAMPLES);
                for frame in 0..=WARMUP + SAMPLES {
                    pump_frustum_window(event_loop, window);
                    let start = Instant::now();
                    draw_frustum_frame(
                        &mut renderer,
                        &geometry,
                        window.window.as_ref().unwrap(),
                        eye,
                        eye + direction,
                        None,
                        enabled,
                    );
                    let wall = start.elapsed().as_secs_f64() * 1_000.;
                    if (WARMUP..WARMUP + SAMPLES).contains(&frame) {
                        wall_ms.push(wall);
                    }
                    // draw collects the PREVIOUS submission's timestamp. The
                    // final drain frame avoids attributing the prior mode's
                    // sample to this block or dropping this block's last one.
                    let gpu = renderer.take_gpu_frame_time_ms();
                    if (WARMUP + 1..=WARMUP + SAMPLES).contains(&frame)
                        && let Some(gpu) = gpu
                    {
                        gpu_ms.push(gpu);
                    }
                }
                blocks.push(serde_json::json!({
                    "pose": pose, "repetition": repetition, "culling": enabled,
                    "draw_wall": frustum_percentiles(&wall_ms),
                    "gpu_render": frustum_percentiles(&gpu_ms),
                    "draws": renderer.culling_stats_for_test(),
                }));
            }
        }
    }
    assert_eq!(geometry.static_revision(), revision);
    assert_eq!(geometry.static_builds, 1);
    assert_eq!(geometry.dynamic_builds, 0);
    assert_eq!(renderer.upload_stats().static_uploads, 1);
    assert_eq!(renderer.upload_stats().dynamic_uploads, 0);
    assert_eq!(renderer.upload_stats().scene_maps, 1);
    assert!(renderer.upload_stats().skipped_maps >= 1);
    serde_json::json!({
        "task": "GPU-001", "scene": cache.map, "gpu": renderer.device_name(),
        "dimensions": renderer.dimensions(),
        "present_mode": format!("{:?}", renderer.present_mode()),
        "validation": false, "capture": false,
        "warmup_frames_per_block": WARMUP, "measured_frames_per_block": SAMPLES,
        "wall_scope": "draw call including fence/acquire/presentation; not isolated CPU work",
        "cpu_preparation_scope": "precomputed view-projection; frustum extraction, range planning and bounds tests with black-box range callback; percentiles of 21 batch means, excludes Vulkan recording/synchronization",
        "gpu_scope": "existing TOP_OF_PIPE..BOTTOM_OF_PIPE render timestamp queries; excludes readback",
        "static_uploads": renderer.upload_stats().static_uploads,
        "scene_maps": renderer.upload_stats().scene_maps,
        "maps_without_guard": renderer.upload_stats().scene_maps + renderer.upload_stats().skipped_maps,
        "dynamic_uploads": renderer.upload_stats().dynamic_uploads,
        "cpu_preparation": preparation,
        "blocks": blocks,
    })
}

/// GPU001_SCENE and GPU001_PROFILE are QA-harness inputs only; no runtime CLI,
/// cache schema, production report or shared client orchestration is changed.
#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn frustum_culling_matches_full_draws_after_rotation_and_resize() {
    let profile = std::env::var_os("GPU001_PROFILE").is_some();
    let actual = std::env::var_os("GPU001_SCENE")
        .map(|path| SceneCache::load(std::path::Path::new(&path)).unwrap());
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
    let mut event_loop = builder.build().expect("create one culling test event loop");
    let mut window = FrustumWindow {
        window: None,
        dimensions: if profile { [1920, 1080] } else { [640, 360] },
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.window.is_none() {
        pump_frustum_window(&mut event_loop, &mut window);
        assert!(
            Instant::now() < deadline,
            "verification window did not resume"
        );
        thread::sleep(Duration::from_millis(2));
    }
    if profile {
        let cache = actual.unwrap_or_else(frustum_fixture);
        let report = profile_frustum_modes(&mut event_loop, &mut window, &cache);
        println!(
            "GPU001_PROFILE_JSON={}",
            serde_json::to_string(&report).unwrap()
        );
        return;
    }

    let temp = tempfile::Builder::new()
        .prefix("gpu001-frustum-")
        .tempdir()
        .unwrap();
    let fixture = frustum_fixture();
    let mut gap = fixture.clone();
    gap.instances.remove(1);
    let mut overlap = fixture.clone();
    overlap.instances[0].vertices[1] = overlap.vertices.len();
    let mut cases = vec![
        ("partitioned", fixture, false, true),
        ("gap", gap, true, true),
        ("overlap", overlap, true, true),
    ];
    if let Some(actual) = actual {
        cases.push(("original_read_only", actual, false, false));
    }
    let initial_errors = renderer::Renderer::validation_errors();
    assert_eq!(
        initial_errors, 0,
        "verification starts without validation errors"
    );
    let mut records = Vec::new();
    for (name, cache, fallback, synthetic) in cases {
        cache.validate().unwrap();
        resize_frustum_window(&mut event_loop, &mut window, [640, 360]);
        let geometry = scene::SceneGeometry::from_cache(&cache).unwrap();
        let revision = geometry.static_revision();
        let mut renderer = renderer::Renderer::new(
            window.window.as_ref().unwrap(),
            true,
            true,
            true,
            Some(&cache),
            true,
        )
        .expect("create validation-enabled culling renderer");
        let eye = glam::Vec3::from_array(cache.spawn) + glam::Vec3::Y * 1.65;
        let yaw = cache.yaw_degrees.to_radians();
        let forward = glam::Vec3::new(yaw.sin(), 0., -yaw.cos());
        let mut saw_culling = false;
        for (pose, direction, dimensions, force_recreate) in [
            ("front", forward, [640, 360], false),
            ("rear_180", -forward, [640, 360], false),
            ("recreated_front", forward, [640, 360], true),
            ("resized_portrait", forward, [360, 640], true),
        ] {
            resize_frustum_window(&mut event_loop, &mut window, dimensions);
            if force_recreate {
                renderer.recreate(window.window.as_ref().unwrap()).unwrap();
            }
            let mut captures = Vec::new();
            let mut stats = Vec::new();
            for enabled in [false, true] {
                pump_frustum_window(&mut event_loop, &mut window);
                let path = temp.path().join(format!("{name}-{pose}-{enabled}.png"));
                draw_frustum_frame(
                    &mut renderer,
                    &geometry,
                    window.window.as_ref().unwrap(),
                    eye,
                    eye + direction,
                    Some(&path),
                    enabled,
                );
                captures.push(read_frustum_pixels(&path));
                stats.push(renderer.culling_stats_for_test());
            }
            assert_eq!(captures[0].0, dimensions, "{name}/{pose} render dimensions");
            assert_eq!(
                captures[0], captures[1],
                "{name}/{pose} changed RGBA pixels"
            );
            assert!(captures[0].1.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            if synthetic {
                let yellow = captures[0]
                    .1
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[0] > 200 && p[1] > 200 && p[2] < 40)
                    .count();
                assert!(yellow > 40, "{name}/{pose} must show an actual model");
            }
            assert_eq!(stats[0].culled_objects, 0);
            assert_eq!(stats[0].culled_vertices, 0);
            assert_eq!(stats[0].submitted_vertices, cache.vertices.len());
            assert_eq!(stats[1].range_fallback, fallback);
            assert_eq!(
                stats[1].submitted_vertices + stats[1].culled_vertices,
                cache.vertices.len(),
            );
            if fallback {
                assert_eq!(stats[1].culled_objects, 0);
                assert_eq!(stats[1].culled_vertices, 0);
            }
            saw_culling |= stats[1].culled_objects > 0;
            records.push(serde_json::json!({
                "case": name, "pose": pose, "dimensions": dimensions,
                "identical_rgba": true, "full": stats[0], "culled": stats[1],
            }));
        }
        assert_eq!(
            saw_culling, !fallback,
            "{name} must exercise its intended path"
        );
        assert_eq!(geometry.static_revision(), revision);
        assert_eq!(geometry.static_builds, 1);
        assert_eq!(geometry.dynamic_builds, 0);
        assert_eq!(renderer.upload_stats().static_uploads, 1);
        assert_eq!(renderer.upload_stats().dynamic_uploads, 0);
        assert_eq!(renderer.upload_stats().scene_maps, 1);
        assert!(renderer.upload_stats().skipped_maps >= 1);
        assert_eq!(
            renderer.upload_stats().bytes as usize,
            cache.vertices.len() * std::mem::size_of::<scene::Vertex>()
        );
        assert!(renderer.swapchain_builds() >= 3);
        if synthetic && !fallback {
            check_ground_culling(
                &mut renderer,
                &geometry,
                window.window.as_ref().unwrap(),
                eye,
                forward,
                temp.path(),
            );
        }
        drop(renderer);
        assert_eq!(renderer::Renderer::validation_errors(), initial_errors);
    }
    println!(
        "GPU001_PIXEL_JSON={}",
        serde_json::to_string(&records).unwrap()
    );
}

// Reuse the synthetic camera after the existing pixel and upload comparisons.
// Mirrored triangles have opposite winding. Both must survive ground rasterization.
fn check_ground_culling(
    renderer: &mut renderer::Renderer,
    geometry: &scene::SceneGeometry,
    window: &winit::window::Window,
    eye: glam::Vec3,
    forward: glam::Vec3,
    directory: &std::path::Path,
) {
    use ash::vk::CullModeFlags as Cull;
    let shape = renderer::Attachment {
        // The ground basis maps (x, y, z) to (x, -z, y).
        vertices: vec![
            [-0.75, 0., 0.],
            [-0.125, 0., 0.],
            [-0.4375, 0., -1.],
            [0.75, 0., 0.],
            [0.125, 0., 0.],
            [0.4375, 0., -1.],
        ],
        indices: (0..6).collect(),
        colors: [[0, 0, 255, 255]; 3]
            .into_iter()
            .chain([[0, 255, 0, 255]; 3])
            .collect(),
        uv: vec![],
    };
    let models = renderer::GroundModels::new(std::iter::once((1, &shape)), &[]).unwrap();
    renderer.install_ground(models, None).unwrap();
    renderer
        .set_ground(
            &[renderer::GroundItem {
                id: 1,
                kind: 1,
                position: (eye + forward * 3. - glam::Vec3::Y * 0.5).to_array(),
                rotation: glam::Quat::IDENTITY,
            }],
            eye.to_array(),
            None,
            0.,
        )
        .unwrap();
    for phase in ["initial", "rebuilt"] {
        if phase == "rebuilt" {
            renderer.recreate(window).unwrap();
        }
        let before = renderer.pipeline_culling();
        assert_eq!(before.scene, Some(Cull::BACK));
        assert_eq!(before.ground, None);
        let path = directory.join(format!("ground-cull-{phase}.png"));
        let after = draw_frustum_frame(
            renderer,
            geometry,
            window,
            eye,
            eye + forward,
            Some(&path),
            true,
        );
        assert_eq!(after.scene, Some(Cull::BACK));
        assert_eq!(after.ground, Some(Cull::NONE));
        let ([width, height], bytes) = read_frustum_pixels(&path);
        // At the midline, both triangle interiors span |x|=0.28125..0.59375
        // at distance 3. Sample midway using the scene's vertical FOV.
        let offset = (0.4375 * height as f64 / (6. * 32.5_f64.to_radians().tan())).round() as u32;
        for (x, expected) in [
            (width / 2 - offset, [0, 0, 255]),
            (width / 2 + offset, [0, 255, 0]),
        ] {
            let i = ((height / 2 * width + x) * 4) as usize;
            assert_eq!(bytes[i..i + 3], expected, "ground {phase} column {x}");
        }
    }
}

/// Authored RGBA8 bytes only. Both arrays have two levels and independent
/// layers; the second layer also makes alpha/layer contamination observable.
fn texture_encoding_fixture(checker: bool) -> SceneCache {
    let mut scene = imported_fixture();
    scene.map = if checker {
        "synthetic-encoding-mip"
    } else {
        "synthetic-encoding-base"
    }
    .into();
    scene.texture_side = 2;
    scene.textures = vec![
        TextureLayer {
            id: "synthetic/encoding/layer0".into(),
            rgba: if checker {
                [
                    [0, 0, 0, 0],
                    [255, 255, 255, 255],
                    [255, 255, 255, 255],
                    [0, 0, 0, 0],
                ]
                .concat()
            } else {
                [128, 128, 128, 128].repeat(4)
            },
        },
        TextureLayer {
            id: "synthetic/encoding/layer1".into(),
            rgba: if checker {
                [0, 255, 0, 64].repeat(4)
            } else {
                [64, 128, 192, 64].repeat(4)
            },
        },
    ];
    for vertex in &mut scene.vertices {
        vertex.color = [1.; 3];
        vertex.uv = [0.5; 2];
    }
    scene.validate().unwrap();
    scene
}

/// Project a known interior point using the actual legacy camera convention:
/// Naga's vertex backend reverses clip Y before the positive-height viewport.
fn texture_probe_pixel(point: glam::Vec3, dimensions: [u32; 2]) -> [u32; 2] {
    let eye = glam::Vec3::new(0., 6.65, 10.);
    let matrix = glam::Mat4::perspective_rh(
        65_f32.to_radians(),
        dimensions[0] as f32 / dimensions[1] as f32,
        0.05,
        300.,
    ) * glam::Mat4::look_at_rh(eye, eye - glam::Vec3::Z, glam::Vec3::Y);
    let clip = matrix * point.extend(1.);
    assert!(clip.w > 0.);
    [
        ((clip.x / clip.w * 0.5 + 0.5) * dimensions[0] as f32).floor() as u32,
        ((-clip.y / clip.w * 0.5 + 0.5) * dimensions[1] as f32).floor() as u32,
    ]
}

fn check_texture_probe_patch(
    pixels: &[u8],
    dimensions: [u32; 2],
    center: [u32; 2],
    expected: [u8; 4],
) -> [u8; 4] {
    assert!(center[0] > 1 && center[0] + 1 < dimensions[0]);
    assert!(center[1] > 1 && center[1] + 1 < dimensions[1]);
    for y in center[1] - 1..=center[1] + 1 {
        for x in center[0] - 1..=center[0] + 1 {
            let offset = ((y * dimensions[0] + x) * 4) as usize;
            for channel in 0..4 {
                let tolerance = if channel == 3 { 1 } else { 2 };
                assert!(
                    (i16::from(pixels[offset + channel]) - i16::from(expected[channel])).abs()
                        <= tolerance,
                    "pixel({x},{y}) channel{channel}: actual{} expected{} +/-{tolerance}",
                    pixels[offset + channel],
                    expected[channel],
                );
            }
        }
    }
    let offset = ((center[1] * dimensions[0] + center[0]) * 4) as usize;
    pixels[offset..offset + 4].try_into().unwrap()
}

fn texture_encoding_gpu_child() {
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
    let mut event_loop = builder
        .build()
        .expect("create isolated encoding test event loop");
    let mut window = FrustumWindow {
        window: None,
        dimensions: [640, 360],
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.window.is_none() {
        pump_frustum_window(&mut event_loop, &mut window);
        assert!(
            Instant::now() < deadline,
            "encoding test window did not resume"
        );
        thread::sleep(Duration::from_millis(2));
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu003-texture-probe-")
        .tempdir()
        .unwrap();
    assert_eq!(renderer::Renderer::validation_errors(), 0);
    let mut records = Vec::new();
    let mut previous_residency = None;
    for checker in [false, true] {
        let cache = texture_encoding_fixture(checker);
        for (encoding_name, encoding, base_expected) in [
            (
                "srgb_color",
                renderer::TextureEncoding::SrgbColor,
                [[128, 128, 128, 128], [64, 128, 192, 64]],
            ),
            (
                "linear_rgba8_data",
                renderer::TextureEncoding::LinearRgba8Data,
                [[188, 188, 188, 128], [137, 188, 225, 64]],
            ),
        ] {
            resize_frustum_window(&mut event_loop, &mut window, [640, 360]);
            let geometry = scene::SceneGeometry::from_cache(&cache).unwrap();
            let revision = geometry.static_revision();
            let lod = if checker { 1. } else { 0. };
            let expected = if checker {
                [[188, 188, 188, 128], [0, 255, 0, 64]]
            } else {
                base_expected
            };
            let mut renderer = renderer::Renderer::new_texture_test(
                window.window.as_ref().unwrap(),
                &cache,
                encoding,
                Some(lod),
            )
            .expect("create explicit texture encoding renderer");
            let target = renderer.target_format_for_test();
            assert!(
                matches!(
                    target,
                    ash::vk::Format::B8G8R8A8_SRGB | ash::vk::Format::R8G8B8A8_SRGB
                ),
                "encoding oracle requires an explicit SRGB render target, got {target:?}",
            );
            let residency = renderer.texture_residency_for_test();
            assert_eq!(renderer.texture_uploads_for_test(), 1);
            if let Some(previous) = previous_residency {
                assert_ne!(
                    residency, previous,
                    "a replacement renderer must own fresh textures"
                );
            }
            previous_residency = Some(residency);
            let texture_stats = renderer.texture_stats();
            assert_eq!(texture_stats.side, 2);
            assert_eq!(texture_stats.layers, 2);
            assert_eq!(texture_stats.mip_levels, 2);
            assert_eq!(texture_stats.upload_bytes, 40);
            let transfers = renderer.upload_stats().textures;
            assert_eq!(
                (transfers.batches, transfers.images, transfers.bytes),
                (1, 1, 40)
            );
            assert!(transfers.max_staging_bytes >= transfers.bytes);
            assert!((1..=2).contains(&transfers.submissions));
            assert_eq!(transfers.max_command_pools as u64, transfers.submissions);
            let eye = glam::Vec3::new(0., 6.65, 10.);
            for (phase, dimensions, recreate) in [
                ("initial", [640, 360], false),
                ("recreated", [640, 360], true),
                ("resized", [360, 640], true),
            ] {
                resize_frustum_window(&mut event_loop, &mut window, dimensions);
                if recreate {
                    renderer.recreate(window.window.as_ref().unwrap()).unwrap();
                }
                let path = temp
                    .path()
                    .join(format!("{checker}-{encoding_name}-{phase}.png"));
                let skipped_before = renderer.upload_stats().skipped_maps;
                pump_frustum_window(&mut event_loop, &mut window);
                draw_frustum_frame(
                    &mut renderer,
                    &geometry,
                    window.window.as_ref().unwrap(),
                    eye,
                    eye - glam::Vec3::Z,
                    Some(&path),
                    true,
                );
                let (captured_dimensions, pixels) = read_frustum_pixels(&path);
                assert_eq!(captured_dimensions, dimensions);
                let mut samples = Vec::new();
                // Floor is layer0; this interior point is below the model ray.
                // Triangle centroid is layer1 and lies above the floor horizon.
                for (point, expected) in [
                    (glam::Vec3::new(0., 5., 0.), expected[0]),
                    (glam::Vec3::new(0., 7., -12.), expected[1]),
                ] {
                    samples.push(check_texture_probe_patch(
                        &pixels,
                        dimensions,
                        texture_probe_pixel(point, dimensions),
                        expected,
                    ));
                }
                assert_eq!(renderer.texture_residency_for_test(), residency);
                assert_eq!(renderer.texture_uploads_for_test(), 1);
                let after = renderer.texture_stats();
                assert_eq!(after.side, texture_stats.side);
                assert_eq!(after.layers, texture_stats.layers);
                assert_eq!(after.mip_levels, texture_stats.mip_levels);
                assert_eq!(after.upload_bytes, texture_stats.upload_bytes);
                assert_eq!(renderer.upload_stats().textures.batches, transfers.batches);
                assert_eq!(renderer.upload_stats().static_uploads, 1);
                assert_eq!(renderer.upload_stats().dynamic_uploads, 0);
                assert_eq!(renderer.upload_stats().scene_maps, 1);
                // The first presented frame uploads the scene. Each subsequent
                // phase reuses it, including after any swapchain retries.
                if recreate {
                    assert!(
                        renderer.upload_stats().skipped_maps > skipped_before,
                        "{phase}"
                    );
                } else {
                    assert_eq!(skipped_before, 0);
                }
                assert_eq!(geometry.static_revision(), revision);
                assert_eq!((geometry.static_builds, geometry.dynamic_builds), (1, 0));
                assert_eq!(renderer::Renderer::validation_errors(), 0);
                records.push(serde_json::json!({
                    "source": if checker { "checker" } else { "constant" },
                    "encoding": encoding_name, "lod": lod, "phase": phase,
                    "dimensions": dimensions, "target": format!("{target:?}"),
                    "rgb_tolerance_lsb": 2, "alpha_tolerance_lsb": 1,
                    "expected_layers": expected, "observed_layers": samples,
                    "texture_generation": residency, "texture_uploads": renderer.texture_uploads_for_test(),
                    "logical_texture_upload_bytes": after.upload_bytes,
                    "static_uploads": 1, "dynamic_uploads": 0, "validation_errors": 0,
                }));
            }
            assert!(renderer.swapchain_builds() >= 3);
            drop(renderer);
            assert_eq!(renderer::Renderer::validation_errors(), 0);
        }
    }
    println!(
        "GPU003_TEXTURE_JSON={}",
        serde_json::to_string(&records).unwrap()
    );
}

/// Winit permits only one EventLoop per process. Isolate this probe from the
/// existing direct frustum test, including when CI runs all ignored tests.
/// The parent's dev.ps1 -Gpu reservation covers the child's entire lifetime.
#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn explicit_texture_encodings_sample_mips_alpha_and_recreate_without_reuploads() {
    const CHILD: &str = "GPU003_TEXTURE_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        texture_encoding_gpu_child();
        return;
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu003-texture-child-")
        .tempdir()
        .unwrap();
    let stdout_path = temp.path().join("stdout.log");
    let stderr_path = temp.path().join("stderr.log");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "imported_gpu::explicit_texture_encodings_sample_mips_alpha_and_recreate_without_reuploads",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).unwrap())
        .stderr(File::create(&stderr_path).unwrap())
        .spawn()
        .expect("start isolated texture encoding GPU child");
    let deadline = Instant::now() + Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "GPU003 texture child exceeded90seconds\nstdout:\n{}\nstderr:\n{}",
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
        "GPU003 texture child failed ({status})\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("GPU003_TEXTURE_JSON="),
        "probe must produce its measured pixel record"
    );
    println!("{stdout}");
}
