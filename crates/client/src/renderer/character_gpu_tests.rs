//! GPU-014: ordinary Renderer + CPU SkinOutput + retained indexed diagnostics.
//! All geometry/tints are authored. Expected pixels use independent simple f64
//! projection and standard linear-to-sRGB, never a captured image or shader.
use super::{
    Renderer,
    character::{
        CharacterFrame, CharacterHandle, CharacterMeshInput, CharacterPlan, CharacterSnapshot,
    },
};
use crate::scene::SceneGeometry;
use glam::Vec3;
use native_assets::source::sha256;
use native_engine::rig::{
    Affine, Influences, Pose, PreparedSkin, Skeleton, SkinBinding, SkinOutput, SkinPalette,
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::BufReader,
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const BASE: &str = "b3adff19b86dd91468d451a2975d70b17693cc68a3af60e67eda6192923fb6df";
const SIZES: [[u32; 2]; 2] = [[160, 120], [224, 144]];
const TINTS: [[f32; 4]; 2] = [[0.25, 0.0625, 0.125, 1.], [0.0625, 0.5, 0.125, 1.]];
const CLEAR: [f32; 4] = [0.36, 0.60, 0.79, 1.];
const LEGACY_TINT: [f32; 4] = [0.125, 0.25, 0.75, 1.];
const LEGACY_TRIANGLE: [[f32; 3]; 3] = [[-4.5, -1.5, -1.], [1.5, -1.5, -1.], [-1.5, 1.5, -1.]];
const TRANSLATIONS: [[[f32; 3]; 2]; 2] = [
    [[-0.25, 0., 0.], [0.625, 0., 0.]],
    [[0.125, 0., 0.], [-0.625, 0., 0.]],
];
const MAX_CAPTURE_ATTEMPTS: usize = 3;
const MAX_RAW_BYTES: usize = 4 * 1024 * 1024;
const SNAPSHOT_BYTES: usize = (3 + 65) * 12 + 6 * 4 + 4 * 128;
const MAX_SNAPSHOTS: usize = 24;
const PLANNED_CAPTURE_BYTES: usize = (8 * 160 * 120 * 4 + 3 * 224 * 144 * 4) * MAX_CAPTURE_ATTEMPTS;
const PLANNED_RAW_BYTES: usize = PLANNED_CAPTURE_BYTES + MAX_SNAPSHOTS * SNAPSHOT_BYTES;
const _: () = assert!(PLANNED_RAW_BYTES < MAX_RAW_BYTES);
const MAX_PNG_BYTES_PER_IMAGE: usize = 4096;
const MAX_PNG_IMAGES: usize = 11;
const MAX_PNG_TRANSPORT_BYTES: usize = MAX_PNG_IMAGES * MAX_PNG_BYTES_PER_IMAGE;
const PLANNED_EVIDENCE_BYTES: usize = PLANNED_RAW_BYTES + MAX_PNG_TRANSPORT_BYTES;
const _: () = assert!(PLANNED_EVIDENCE_BYTES < MAX_RAW_BYTES);

struct NativeMesh {
    source: Vec<[f32; 3]>,
    indices: Vec<u32>,
    outputs: [SkinOutput; 2],
}
struct Fixture {
    meshes: [NativeMesh; 2],
    models: [Affine; 2],
    plan: Arc<CharacterPlan>,
}
fn fixture() -> Fixture {
    let mut meshes = Vec::new();
    for (mesh, (count, indices)) in [(3usize, [2u32, 0, 1]), (65, [64, 3, 1])]
        .into_iter()
        .enumerate()
    {
        let mut source = vec![[0.0625, -0.0625, 0.]; count];
        for (&index, point) in
            indices
                .iter()
                .zip([[-1.4, -1.1, 0.], [1.4, -1.1, 0.], [0., 1.3, 0.]])
        {
            source[index as usize] = point;
        }
        let skeleton = Skeleton::new(&[None, Some(0)]).unwrap();
        let binding = SkinBinding::new(skeleton.clone(), 0, &[1], &[Affine::IDENTITY]).unwrap();
        let prepared = PreparedSkin::new(
            binding.clone(),
            &source,
            &vec![
                Influences {
                    indices: [0, 65535, 65535, 65535],
                    weights: [1., 0., -0., 0.]
                };
                count
            ],
        )
        .unwrap();
        let mut outputs = Vec::new();
        for translation in TRANSLATIONS[mesh] {
            let mut pose = Pose::new(skeleton.clone()).unwrap();
            pose.evaluate(
                &[
                    Affine::IDENTITY,
                    Affine::from_trs(translation, [0., 0., 0., 1.], [1.; 3]).unwrap(),
                ],
                Affine::IDENTITY,
            )
            .unwrap();
            let mut palette = SkinPalette::new(binding.clone()).unwrap();
            palette
                .update_with_renderer(&pose, Affine::IDENTITY)
                .unwrap();
            let mut output = SkinOutput::new(&prepared).unwrap();
            prepared.deform_serial(&palette, &mut output).unwrap();
            // This CPU actual is passed to the renderer. The expected projection
            // below instead uses authored source + declared translation in f64.
            for (p, s) in output.positions().unwrap().iter().zip(&source) {
                for c in 0..3 {
                    assert!(
                        (f64::from(p[c]) - (f64::from(s[c]) + f64::from(translation[c]))).abs()
                            < 2e-7
                    );
                }
            }
            outputs.push(output);
        }
        meshes.push(NativeMesh {
            source,
            indices: indices.to_vec(),
            outputs: outputs.try_into().unwrap(),
        });
    }
    let meshes: [NativeMesh; 2] = meshes.try_into().ok().unwrap();
    let models = [
        Affine::from_rows([
            -0.75, 0.125, 0., -0.25, 0., 0.875, 0., 0.125, 0., 0., 1., 0.5, 0., 0., 0., 1.,
        ])
        .unwrap(),
        Affine::from_rows([
            1., -0.125, 0., 0.75, 0., 0.875, 0., -0.125, 0., 0., 1., -0.5, 0., 0., 0., 1.,
        ])
        .unwrap(),
    ];
    let inputs = std::array::from_fn::<_, 2, _>(|i| CharacterMeshInput {
        vertex_count: meshes[i].source.len(),
        indices: &meshes[i].indices,
        tint: TINTS[i],
    });
    let plan = Arc::new(CharacterPlan::new([0x14; 32], &inputs).unwrap());
    Fixture {
        meshes,
        models,
        plan,
    }
}
fn position_slices(f: &Fixture, pose: usize) -> [&[[f32; 3]]; 2] {
    std::array::from_fn(|i| f.meshes[i].outputs[pose].positions().unwrap())
}
fn encoded(linear: f64) -> u8 {
    let srgb = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1. / 2.4) - 0.055
    };
    (srgb * 255.).round() as u8
}
fn color(tint: [f32; 4]) -> [u8; 4] {
    [
        encoded(f64::from(tint[0])),
        encoded(f64::from(tint[1])),
        encoded(f64::from(tint[2])),
        255,
    ]
}
fn world(f: &Fixture, mesh: usize, pose: usize, index: usize) -> [f64; 3] {
    let p = std::array::from_fn::<_, 3, _>(|c| {
        f64::from(f.meshes[mesh].source[index][c]) + f64::from(TRANSLATIONS[mesh][pose][c])
    });
    let m = f.models[mesh].to_cols();
    std::array::from_fn(|r| {
        ((f64::from(m[r]) * p[0] + f64::from(m[4 + r]) * p[1]) + f64::from(m[8 + r]) * p[2])
            + f64::from(m[12 + r])
    })
}
fn project(p: [f64; 3], dimensions: [u32; 2]) -> [f64; 3] {
    let w = 6. - p[2];
    assert!(w > 0.05 && w < 300.);
    let focal = 1. / (65.0f64.to_radians() / 2.).tan();
    [
        f64::from(dimensions[0]) / 2. + focal * f64::from(dimensions[1]) / 2. * p[0] / w,
        f64::from(dimensions[1]) / 2. - focal * f64::from(dimensions[1]) / 2. * p[1] / w,
        300. / (300. - 0.05) - (300. * 0.05 / (300. - 0.05)) / w,
    ]
}
fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn delta(a: [f64; 3], b: [f64; 3]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn bary(triangle: [[f64; 3]; 3], pixel: [u32; 2]) -> [f64; 3] {
    let p = [f64::from(pixel[0]) + 0.5, f64::from(pixel[1]) + 0.5, 0.];
    let d = cross(
        delta(triangle[1], triangle[0]),
        delta(triangle[2], triangle[0]),
    );
    assert!(d.abs() > 100.);
    let b = cross(delta(p, triangle[0]), delta(triangle[2], triangle[0])) / d;
    let c = cross(delta(triangle[1], triangle[0]), delta(p, triangle[0])) / d;
    [1. - b - c, b, c]
}
fn edge_distance(p: [u32; 2], a: [f64; 3], b: [f64; 3]) -> f64 {
    let v = delta(b, a);
    let q = [f64::from(p[0]) + 0.5 - a[0], f64::from(p[1]) + 0.5 - a[1]];
    let t = ((v[0] * q[0] + v[1] * q[1]) / (v[0] * v[0] + v[1] * v[1])).clamp(0., 1.);
    ((q[0] - t * v[0]).powi(2) + (q[1] - t * v[1]).powi(2)).sqrt()
}
#[derive(Clone, Debug)]
struct Control {
    name: &'static str,
    pixel: [u32; 2],
    mask: u8,
    expected: [u8; 4],
    margin: f64,
}
fn triangles(f: &Fixture, pose: usize, dimensions: [u32; 2]) -> [[[f64; 3]; 3]; 2] {
    std::array::from_fn(|mesh| {
        std::array::from_fn(|c| {
            project(
                world(f, mesh, pose, f.meshes[mesh].indices[c] as usize),
                dimensions,
            )
        })
    })
}
fn classify<const N: usize>(tris: [[[f64; 3]; 3]; N], pixel: [u32; 2]) -> (u8, Option<usize>, f64) {
    let mut mask = 0;
    let mut nearest = None;
    let mut depth = 1.;
    let mut margin = f64::INFINITY;
    for (mesh, tri) in tris.into_iter().enumerate() {
        for edge in 0..3 {
            margin = margin.min(edge_distance(pixel, tri[edge], tri[(edge + 1) % 3]));
        }
        let l = bary(tri, pixel);
        if l.into_iter().all(|v| v > 0.) {
            mask |= 1 << mesh;
            let z = l[0] * tri[0][2] + l[1] * tri[1][2] + l[2] * tri[2][2];
            if z <= depth {
                depth = z;
                nearest = Some(mesh);
            }
        }
    }
    (mask, nearest, margin)
}
fn controls(f: &Fixture, pose: usize, dimensions: [u32; 2]) -> Vec<Control> {
    let tris = triangles(f, pose, dimensions);
    let other = triangles(f, 1 - pose, dimensions);
    // Near mesh is submitted FIRST; the later far mesh must fail LEQUAL depth.
    assert!(tris[0][0][2] + 1e-4 < tris[1][0][2]);
    let mut selected: [Option<Control>; 5] = std::array::from_fn(|_| None);
    for y in 3..dimensions[1] - 3 {
        for x in 3..dimensions[0] - 3 {
            let pixel = [x, y];
            let (mask, visible, margin) = classify(tris, pixel);
            if margin < 4. {
                continue;
            }
            let slot = match mask {
                0 => 0,
                1 => 1,
                2 => 2,
                3 => 3,
                _ => unreachable!(),
            };
            let expected = visible.map_or_else(|| color(CLEAR), |m| color(TINTS[m]));
            if selected[slot].is_none() {
                selected[slot] = Some(Control {
                    name: [
                        "clear",
                        "front-only/reflected-model",
                        "far-only/high-index64",
                        "depth-overlap/front-first",
                    ][slot],
                    pixel,
                    mask,
                    expected,
                    margin,
                });
            }
            let (om, ov, od) = classify(other, pixel);
            if selected[4].is_none() && od >= 4. && (om != mask || ov != visible) {
                selected[4] = Some(Control {
                    name: "pose-change/reject-stale",
                    pixel,
                    mask,
                    expected,
                    margin: margin.min(od),
                });
            }
        }
    }
    selected
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            c.unwrap_or_else(|| {
                panic!("fixture has no safe control{i},pose{pose},extent{dimensions:?}")
            })
        })
        .collect()
}

fn legacy_geometry(include_overlay: bool) -> SceneGeometry {
    use native_assets::cache::{RenderVertex, SCHEMA, SceneCache, Terrain};
    let terrain = Terrain {
        origin: [-1., -1.],
        spacing: 1.,
        dimensions: [2, 2],
        heights: vec![-100.; 4],
    };
    let corner = |x, z| terrain.vertex(x, z).unwrap();
    let mut vertices: Vec<_> = [
        corner(0, 0),
        corner(0, 1),
        corner(1, 1),
        corner(0, 0),
        corner(1, 1),
        corner(1, 0),
    ]
    .into_iter()
    .map(|position| RenderVertex {
        position,
        color: [0.; 3],
        uv: [0.; 2],
        texture: -1,
    })
    .collect();
    if include_overlay {
        vertices.extend(LEGACY_TRIANGLE.into_iter().map(|position| RenderVertex {
            position,
            color: LEGACY_TINT[..3].try_into().unwrap(),
            uv: [0.; 2],
            texture: -1,
        }));
    }
    SceneGeometry::from_cache(&SceneCache {
        schema: SCHEMA,
        map: "authored-gpu014-overlay".into(),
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
fn overlay_controls(f: &Fixture, pose: usize, dimensions: [u32; 2]) -> Vec<Control> {
    let character = triangles(f, pose, dimensions);
    let legacy = LEGACY_TRIANGLE.map(|p| project(p.map(f64::from), dimensions));
    let tris = [character[0], character[1], legacy];
    // Both character meshes are closer than the earlier legacy triangle.
    assert!(character[1][0][2] + 1e-4 < legacy[0][2]);
    let mut chosen: [Option<Control>; 4] = std::array::from_fn(|_| None);
    for y in 3..dimensions[1] - 3 {
        for x in 3..dimensions[0] - 3 {
            let pixel = [x, y];
            let (mask, visible, margin) = classify(tris, pixel);
            if margin < 4. {
                continue;
            }
            for (slot, wanted) in [
                mask == 0,
                mask == 4,
                mask & 4 != 0 && mask & 3 != 0,
                mask & 3 == 3,
            ]
            .into_iter()
            .enumerate()
            {
                if wanted && chosen[slot].is_none() {
                    let expected = match visible {
                        None => color(CLEAR),
                        Some(2) => color(LEGACY_TINT),
                        Some(m) => color(TINTS[m]),
                    };
                    chosen[slot] = Some(Control {
                        name: [
                            "overlay/clear",
                            "overlay/legacy-only",
                            "overlay/character-in-front-of-legacy",
                            "overlay/two-character-depth",
                        ][slot],
                        pixel,
                        mask,
                        expected,
                        margin,
                    });
                }
            }
        }
    }
    chosen
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            c.unwrap_or_else(|| panic!("no safe overlay control{i} pose{pose} size{dimensions:?}"))
        })
        .collect()
}

#[test]
fn character_reference_is_small_independent_and_discriminating() {
    assert_eq!(color(TINTS[0]), [137, 71, 99, 255]);
    assert_eq!(color(TINTS[1]), [71, 188, 99, 255]);
    assert_eq!(color(CLEAR), [162, 203, 230, 255]);
    assert_eq!(color(LEGACY_TINT), [99, 137, 225, 255]);
    assert_eq!(SNAPSHOT_BYTES, 1352);
    let f = fixture();
    assert_eq!(f.plan.meshes()[1].indices(), [64, 3, 1]);
    let mut report = Vec::new();
    for size in SIZES {
        for pose in 0..2 {
            let cases = controls(&f, pose, size);
            assert_eq!(cases[3].mask, 3);
            assert_eq!(cases[3].expected, color(TINTS[0]));
            let overlay = overlay_controls(&f, pose, size);
            assert_eq!(overlay[1].expected, color(LEGACY_TINT));
            assert_ne!(overlay[2].expected, color(LEGACY_TINT));
            assert_eq!(overlay[3].mask & 3, 3);
            report.push(json!({"dimensions":size,"pose":pose,"triangles_f64":triangles(&f,pose,size),"controls":cases.iter().map(|c|json!({"name":c.name,"pixel":c.pixel,"mask":c.mask,"expected":c.expected,"edge_margin":c.margin})).collect::<Vec<_>>()}));
        }
    }
    println!(
        "GPU014_REFERENCE_JSON={}",
        json!({"task":"GPU-014","base":BASE,"RGB_tolerance_u8":2,"alpha":255,"clear":color(CLEAR),"raw_budget":PLANNED_RAW_BYTES,"cases":report})
    );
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
                            .with_title("GPU-014 native indexed character verification")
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
fn resize(
    events: &mut winit::event_loop::EventLoop<()>,
    window: &mut TestWindow,
    dimensions: [u32; 2],
) {
    let size = winit::dpi::PhysicalSize::new(dimensions[0], dimensions[1]);
    let _ = window.window.as_ref().unwrap().request_inner_size(size);
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        pump(events, window);
        if window.window.as_ref().unwrap().inner_size() == size {
            return;
        }
        assert!(Instant::now() < until, "character resize timed out");
        thread::sleep(Duration::from_millis(2));
    }
}
#[derive(Default)]
struct Evidence {
    capture_calls: usize,
    snapshots: usize,
    charged_bytes: usize,
}
impl Evidence {
    fn capture(&mut self, size: [u32; 2]) {
        self.capture_calls += 1;
        self.charge(size[0] as usize * size[1] as usize * 4);
    }
    fn snapshot(&mut self, renderer: &mut Renderer) -> CharacterSnapshot {
        self.snapshots += 1;
        assert!(self.snapshots <= MAX_SNAPSHOTS);
        self.charge(SNAPSHOT_BYTES);
        let s = renderer.character_snapshot_for_test().unwrap();
        assert_eq!(
            s.meshes
                .iter()
                .map(|m| m.position.guarded_bytes.len() + m.index.guarded_bytes.len())
                .sum::<usize>(),
            SNAPSHOT_BYTES
        );
        s
    }
    fn charge(&mut self, bytes: usize) {
        self.charged_bytes = self.charged_bytes.checked_add(bytes).unwrap();
        assert!(
            self.charged_bytes <= PLANNED_RAW_BYTES,
            "capture/raw evidence exceeds predeclared bound"
        );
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
fn check_image(path: &Path, f: &Fixture, pose: usize, size: [u32; 2], ordinary: bool) -> Value {
    check_controls(path, controls(f, pose, size), pose, size, ordinary)
}
fn check_controls(
    path: &Path,
    cases: Vec<Control>,
    pose: usize,
    size: [u32; 2],
    ordinary: bool,
) -> Value {
    let (dimensions, pixels) = read_pixels(path);
    assert_eq!(dimensions, size);
    let mut observed = Vec::new();
    for c in cases {
        let expected = if ordinary { color(CLEAR) } else { c.expected };
        let is_clear = ordinary || c.mask == 0;
        for y in c.pixel[1] - 1..=c.pixel[1] + 1 {
            for x in c.pixel[0] - 1..=c.pixel[0] + 1 {
                let offset = ((y * size[0] + x) * 4) as usize;
                for channel in 0..4 {
                    let tolerance = if channel == 3 || is_clear { 0 } else { 2 };
                    assert!(
                        (i16::from(pixels[offset + channel]) - i16::from(expected[channel])).abs()
                            <= tolerance,
                        "{} pose{pose} ({x},{y}) channel{channel}:{} !={} +/-{tolerance}",
                        c.name,
                        pixels[offset + channel],
                        expected[channel]
                    );
                }
            }
        }
        let offset = ((c.pixel[1] * size[0] + c.pixel[0]) * 4) as usize;
        observed.push(json!({"name":c.name,"pixel":c.pixel,"expected":expected,"observed":&pixels[offset..offset+4],"edge_margin":c.margin}));
    }
    let png_bytes = fs::read(path).unwrap();
    assert!(
        png_bytes.len() <= MAX_PNG_BYTES_PER_IMAGE,
        "GPU014 encoded PNG exceeds bounded evidence transport"
    );
    // Transport actual bytes only. Pixel expectations and checks above are
    // unchanged and never use this encoded payload to produce expected values.
    let png_hex: String = png_bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    json!({"path":path,"dimensions":size,"raw_bytes":pixels.len(),"raw_RGBA_sha256":sha256(&pixels),"png_sha256":sha256(&png_bytes),"png_bytes":png_bytes.len(),"png_hex":png_hex,"controls":observed,"ordinary_no_character":ordinary})
}
fn capture(
    renderer: &mut Renderer,
    frame: Option<&CharacterFrame<'_>>,
    events: &mut winit::event_loop::EventLoop<()>,
    window: &mut TestWindow,
    path: &Path,
    evidence: &mut Evidence,
) -> usize {
    let ordinary_geometry = frame.is_none().then(|| legacy_geometry(false));
    for attempt in 1..=MAX_CAPTURE_ATTEMPTS {
        pump(events, window);
        evidence.capture(renderer.dimensions());
        let result = if let Some(frame) = frame {
            renderer.draw_with_character(None, Vec3::new(0., 0., 6.), Vec3::ZERO, Some(path), frame)
        } else {
            renderer.draw(
                ordinary_geometry.as_ref().unwrap(),
                crate::projection::CameraPose::observer(Vec3::new(0., 0., 6.), Vec3::ZERO),
                Some(path),
            )
        }
        .unwrap();
        if result.needs_recreate {
            renderer.recreate(window.window.as_ref().unwrap()).unwrap();
        }
        if result.presented {
            renderer.finish_character().unwrap();
            return attempt;
        }
    }
    panic!("character capture never presented within bounded attempts")
}
fn capture_overlay(
    renderer: &mut Renderer,
    frame: &CharacterFrame<'_>,
    geometry: &SceneGeometry,
    events: &mut winit::event_loop::EventLoop<()>,
    window: &mut TestWindow,
    path: &Path,
    evidence: &mut Evidence,
) -> usize {
    for attempt in 1..=MAX_CAPTURE_ATTEMPTS {
        pump(events, window);
        evidence.capture(renderer.dimensions());
        let result = renderer
            .draw_with_character(
                Some(geometry),
                Vec3::new(0., 0., 6.),
                Vec3::ZERO,
                Some(path),
                frame,
            )
            .unwrap();
        if result.needs_recreate {
            renderer.recreate(window.window.as_ref().unwrap()).unwrap();
        }
        if result.presented {
            renderer.finish_character().unwrap();
            return attempt;
        }
    }
    panic!("overlay capture never presented within bounded attempts")
}
fn buffer_identities(s: &CharacterSnapshot) -> Vec<(&str, &str, &str, &str)> {
    s.meshes
        .iter()
        .map(|m| {
            (
                m.position.buffer_handle.as_str(),
                m.position.memory_handle.as_str(),
                m.index.buffer_handle.as_str(),
                m.index.memory_handle.as_str(),
            )
        })
        .collect()
}
fn snapshot_record(s: &CharacterSnapshot) -> Value {
    let mut value = serde_json::to_value(s).unwrap();
    for (mesh, m) in s.meshes.iter().enumerate() {
        for (role, buffer) in [("position", &m.position), ("index", &m.index)] {
            let object = value["meshes"][mesh][role].as_object_mut().unwrap();
            assert!(object.remove("guarded_bytes").is_some());
            object.insert(
                "guarded_sha256".into(),
                json!(sha256(&buffer.guarded_bytes)),
            );
        }
    }
    value
}
fn check_snapshot(s: &CharacterSnapshot, f: &Fixture, pose: Option<usize>) {
    assert!(s.pipeline_ready);
    assert_eq!(s.meshes.len(), 2);
    assert_eq!(s.stats.buffer_count, 4);
    assert_eq!(s.stats.index_uploads, 2);
    assert_eq!(s.stats.index_upload_bytes, 24);
    assert_eq!(s.stats.position_payload_bytes, 816);
    assert_eq!(s.stats.logical_bytes, SNAPSHOT_BYTES as u64);
    assert_eq!(s.stats.submitted_frames, s.stats.completed_frames);
    assert_eq!(s.stats.submitted_draws, s.stats.completed_draws);
    assert_eq!(s.stats.submitted_draws, s.stats.submitted_frames * 2);
    assert_eq!(
        s.stats.position_buffer_uploads,
        2 * s.stats.position_frame_uploads
    );
    assert_eq!(
        s.stats.position_upload_bytes,
        816 * s.stats.position_frame_uploads
    );
    assert_eq!(s.stats.position_frame_uploads, s.stats.submitted_frames);
    assert!(s.stats.allocation_bytes <= 32 * 1024 * 1024);
    assert_eq!(
        s.capabilities.requested_api_version,
        ash::vk::API_VERSION_1_0
    );
    assert!(s.capabilities.max_push_constants_size >= 80);
    for (mesh, actual) in s.meshes.iter().enumerate() {
        for b in [&actual.position, &actual.index] {
            assert_eq!(b.payload_offset, 64);
            assert_eq!(b.logical_bytes, 128 + b.payload_bytes);
            assert!(b.allocation_bytes <= 8 * 1024 * 1024);
            assert!(
                b.guarded_bytes[..64]
                    .iter()
                    .chain(&b.guarded_bytes[64 + b.payload_bytes..])
                    .all(|&v| v == 0xa5)
            );
        }
        let expected: Vec<u8> = f.meshes[mesh]
            .indices
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        assert_eq!(
            &actual.index.guarded_bytes[64..64 + expected.len()],
            expected
        );
        if let Some(pose) = pose {
            let expected: Vec<u8> = f.meshes[mesh].outputs[pose]
                .positions()
                .unwrap()
                .iter()
                .flatten()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            assert_eq!(
                &actual.position.guarded_bytes[64..64 + expected.len()],
                expected
            );
        }
    }
}
fn rejected_frames(
    renderer: &mut Renderer,
    handle: &CharacterHandle,
    f: &Fixture,
    evidence: &mut Evidence,
) -> Value {
    let before = evidence.snapshot(renderer);
    let installations = renderer.character_installations();
    let positions = position_slices(f, 0);
    let mut invalid = positions[1].to_vec();
    invalid[64][0] = f32::NAN;
    let bad = [positions[0], invalid.as_slice()];
    assert!(handle.frame(99, &bad, &f.models).is_err());
    let mut bad_models = f.models;
    let mut matrix = bad_models[1].to_cols();
    matrix[12] = 1_000_001.;
    bad_models[1] = Affine::from_cols(matrix).unwrap();
    assert!(handle.frame(100, &positions, &bad_models).is_err());
    let frame = handle.frame(101, &positions, &f.models).unwrap();
    assert!(
        renderer
            .draw_with_character(None, Vec3::ZERO, Vec3::ZERO, None, &frame)
            .is_err()
    );
    let after = evidence.snapshot(renderer);
    assert_eq!(
        before, after,
        "invalid LAST mesh/model or camera wrote earlier data or changed counters"
    );
    assert_eq!(installations, renderer.character_installations());
    json!({"invalid_last_position":true,"invalid_last_model":true,"invalid_camera":true,"all_bytes_handles_counters_unchanged":true,"snapshot":snapshot_record(&after)})
}
fn child() {
    assert_eq!(std::env::var("VK_LAYER_VALIDATE_SYNC").as_deref(), Ok("1"));
    let f = fixture();
    for size in SIZES {
        for pose in 0..2 {
            controls(&f, pose, size);
            overlay_controls(&f, pose, size);
        }
    } // All expected controls before Vulkan.
    let overlay_geometry = legacy_geometry(true);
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
    let until = Instant::now() + Duration::from_secs(5);
    while window.window.is_none() {
        pump(&mut events, &mut window);
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(2));
    }
    // The existing material Renderer rejects this profile before candidate work.
    let material = super::material_fixtures::scene();
    let mut material_renderer = Renderer::from_material_scene(
        window.window.as_ref().unwrap(),
        true,
        true,
        true,
        &material,
        false,
    )
    .unwrap();
    let material_before = material_renderer.material_stats();
    assert!(material_renderer.install_character(f.plan.clone()).is_err());
    assert_eq!(material_renderer.character_installations(), 0);
    assert_eq!(
        material_renderer.material_stats().geometry_uploads,
        material_before.geometry_uploads
    );
    drop(material_renderer);
    let mut renderer = Renderer::new(
        window.window.as_ref().unwrap(),
        true,
        true,
        true,
        None,
        false,
    )
    .unwrap();
    assert!(matches!(
        renderer.target_format_for_test(),
        ash::vk::Format::R8G8B8A8_SRGB | ash::vk::Format::B8G8R8A8_SRGB
    ));
    let temp = tempfile::Builder::new()
        .prefix("gpu014-character-")
        .tempdir()
        .unwrap();
    let capture_dir = temp.keep();
    let mut evidence = Evidence::default();
    let mut records = Vec::new();
    let path = capture_dir.join("ordinary-before.png");
    capture(
        &mut renderer,
        None,
        &mut events,
        &mut window,
        &path,
        &mut evidence,
    );
    records.push(json!({"phase":"ordinary-before","image":check_image(&path,&f,0,SIZES[0],true)}));
    let handle = renderer.install_character(f.plan.clone()).unwrap();
    assert_eq!(renderer.character_installations(), 1);
    let installed = evidence.snapshot(&mut renderer);
    check_snapshot(&installed, &f, None);
    let mut repeats: [Option<(Vec<Vec<u8>>, String)>; 2] = [None, None];
    for (phase, pose) in [0usize, 1, 0, 1].into_iter().enumerate() {
        let positions = position_slices(&f, pose);
        let frame = handle.frame(phase as u64, &positions, &f.models).unwrap();
        let path = capture_dir.join(format!("pose-{phase}.png"));
        let attempts = capture(
            &mut renderer,
            Some(&frame),
            &mut events,
            &mut window,
            &path,
            &mut evidence,
        );
        let snap = evidence.snapshot(&mut renderer);
        check_snapshot(&snap, &f, Some(pose));
        assert_eq!(buffer_identities(&snap), buffer_identities(&installed));
        assert_eq!(
            snap.stats.pipeline_generation,
            installed.stats.pipeline_generation
        );
        let image = check_image(&path, &f, pose, SIZES[0], false);
        let position_bytes = snap
            .meshes
            .iter()
            .map(|m| m.position.guarded_bytes.clone())
            .collect::<Vec<_>>();
        let image_hash = image["raw_RGBA_sha256"].as_str().unwrap().to_owned();
        if let Some((bytes, hash)) = &repeats[pose] {
            assert_eq!(position_bytes, *bytes);
            assert_eq!(image_hash, *hash);
        } else {
            repeats[pose] = Some((position_bytes, image_hash));
        }
        records.push(json!({"phase":format!("pose-{phase}"),"pose":pose,"attempts":attempts,"image":image,"resources":snapshot_record(&snap)}));
    }
    let rejection = rejected_frames(&mut renderer, &handle, &f, &mut evidence);
    let positions = position_slices(&f, 0);
    let frame = handle.frame(104, &positions, &f.models).unwrap();
    let path = capture_dir.join("recovered-A.png");
    capture(
        &mut renderer,
        Some(&frame),
        &mut events,
        &mut window,
        &path,
        &mut evidence,
    );
    let recovered = evidence.snapshot(&mut renderer);
    check_snapshot(&recovered, &f, Some(0));
    assert_eq!(buffer_identities(&recovered), buffer_identities(&installed));
    records.push(json!({"phase":"valid-recovery","image":check_image(&path,&f,0,SIZES[0],false),"resources":snapshot_record(&recovered)}));
    let before = evidence.snapshot(&mut renderer);
    renderer.fail_next_character_install_for_test(4);
    assert!(renderer.install_character(f.plan.clone()).is_err());
    let failed = *renderer.character_candidate_report_for_test();
    assert_eq!(failed.allocation_attempts, 4);
    assert_eq!(failed.candidate_allocations_created, 3);
    assert_eq!(failed.old_character_allocations, 4);
    assert_eq!(failed.peak_old_plus_candidate_allocations, 7);
    assert_eq!(failed.peak_old_plus_candidate_buffer_objects, 8);
    assert_eq!(failed.candidate_buffer_logical_bytes, 1352);
    assert_eq!(failed.peak_old_plus_candidate_buffer_logical_bytes, 2704);
    assert_eq!(failed.candidate_allocation_backed_logical_bytes, 1212);
    assert_eq!(
        failed.peak_old_plus_candidate_allocation_backed_logical_bytes,
        2564
    );
    assert_eq!(failed.prospective_old_plus_candidate_allocations, 8);
    assert!(!failed.install_succeeded);
    assert_eq!(renderer.character_installations(), 1);
    assert_eq!(evidence.snapshot(&mut renderer), before);
    let positions = position_slices(&f, 1);
    let frame = handle.frame(105, &positions, &f.models).unwrap();
    let path = capture_dir.join("retained-B.png");
    capture(
        &mut renderer,
        Some(&frame),
        &mut events,
        &mut window,
        &path,
        &mut evidence,
    );
    let retained = evidence.snapshot(&mut renderer);
    check_snapshot(&retained, &f, Some(1));
    assert_eq!(buffer_identities(&retained), buffer_identities(&installed));
    records.push(json!({"phase":"failed-last-allocation-retains-old","candidate":failed,"image":check_image(&path,&f,1,SIZES[0],false),"resources":snapshot_record(&retained)}));
    let new_handle = renderer.install_character(f.plan.clone()).unwrap();
    assert_eq!(renderer.character_installations(), 2);
    assert!(!new_handle.matches_installation(&handle));
    let replacement = *renderer.character_candidate_report_for_test();
    assert!(replacement.install_succeeded);
    assert_eq!(replacement.peak_old_plus_candidate_allocations, 8);
    assert_eq!(replacement.peak_old_plus_candidate_buffer_objects, 8);
    assert_eq!(
        replacement.peak_old_plus_candidate_buffer_logical_bytes,
        2704
    );
    let new_before = evidence.snapshot(&mut renderer);
    check_snapshot(&new_before, &f, None);
    let positions = position_slices(&f, 0);
    let stale = handle.frame(106, &positions, &f.models).unwrap();
    assert!(
        renderer
            .draw_with_character(None, Vec3::new(0., 0., 6.), Vec3::ZERO, None, &stale)
            .is_err()
    );
    assert_eq!(evidence.snapshot(&mut renderer), new_before);
    let frame = new_handle.frame(107, &positions, &f.models).unwrap();
    let path = capture_dir.join("replacement-A.png");
    capture(
        &mut renderer,
        Some(&frame),
        &mut events,
        &mut window,
        &path,
        &mut evidence,
    );
    let replacement_a = evidence.snapshot(&mut renderer);
    check_snapshot(&replacement_a, &f, Some(0));
    records.push(json!({"phase":"reinstall-rejects-old-handle","candidate":replacement,"image":check_image(&path,&f,0,SIZES[0],false),"resources":snapshot_record(&replacement_a)}));
    resize(&mut events, &mut window, SIZES[1]);
    renderer.recreate(window.window.as_ref().unwrap()).unwrap();
    let positions = position_slices(&f, 1);
    let frame = new_handle.frame(108, &positions, &f.models).unwrap();
    let path = capture_dir.join("resized-B.png");
    capture(
        &mut renderer,
        Some(&frame),
        &mut events,
        &mut window,
        &path,
        &mut evidence,
    );
    let resized = evidence.snapshot(&mut renderer);
    check_snapshot(&resized, &f, Some(1));
    assert_eq!(
        buffer_identities(&resized),
        buffer_identities(&replacement_a)
    );
    assert_eq!(
        resized.stats.index_uploads,
        replacement_a.stats.index_uploads
    );
    assert!(resized.stats.pipeline_generation > replacement_a.stats.pipeline_generation);
    records.push(json!({"phase":"resize-retains-geometry","image":check_image(&path,&f,1,SIZES[1],false),"resources":snapshot_record(&resized)}));
    let path = capture_dir.join("legacy-overlay-B.png");
    let overlay_attempts = capture_overlay(
        &mut renderer,
        &frame,
        &overlay_geometry,
        &mut events,
        &mut window,
        &path,
        &mut evidence,
    );
    let overlaid = evidence.snapshot(&mut renderer);
    check_snapshot(&overlaid, &f, Some(1));
    assert_eq!(buffer_identities(&overlaid), buffer_identities(&resized));
    assert_eq!(overlaid.stats.index_uploads, resized.stats.index_uploads);
    records.push(json!({"phase":"legacy-and-character-same-pass","attempts":overlay_attempts,
        "legacy_vertex_bytes":std::mem::size_of_val(overlay_geometry.static_vertices()),
        "image":check_controls(&path,overlay_controls(&f,1,SIZES[1]),1,SIZES[1],false),"resources":snapshot_record(&overlaid)}));
    let path = capture_dir.join("ordinary-installed.png");
    capture(
        &mut renderer,
        None,
        &mut events,
        &mut window,
        &path,
        &mut evidence,
    );
    let ordinary = evidence.snapshot(&mut renderer);
    assert_eq!(
        ordinary, overlaid,
        "ordinary draw must neither update nor render installed character"
    );
    records.push(
        json!({"phase":"ordinary-while-installed","image":check_image(&path,&f,1,SIZES[1],true)}),
    );
    let device = renderer.character_device_for_test();
    let noncoherent = resized
        .meshes
        .iter()
        .any(|m| !m.position.coherent || !m.index.coherent);
    renderer.remove_character().unwrap();
    assert_eq!(renderer.character_stats().buffer_count, 0);
    assert!(renderer.character_snapshot_for_test().is_err());
    assert_eq!(renderer.character_installations(), 2);
    assert!(
        renderer
            .draw_with_character(None, Vec3::new(0., 0., 6.), Vec3::ZERO, None, &frame)
            .is_err()
    );
    renderer.finish_character().unwrap();
    drop(renderer);
    assert_eq!(Renderer::validation_errors(), 0);
    assert_eq!(Renderer::validation_warnings(), 0);
    assert_eq!(Renderer::character_cleanup_losses_for_test(), 0);
    assert_eq!(records.len(), MAX_PNG_IMAGES);
    let png_transport_bytes = records
        .iter()
        .try_fold(0usize, |sum, frame| {
            sum.checked_add(usize::try_from(frame["image"]["png_bytes"].as_u64().unwrap()).unwrap())
        })
        .unwrap();
    assert!(png_transport_bytes <= MAX_PNG_TRANSPORT_BYTES);
    let total_evidence_bytes = evidence
        .charged_bytes
        .checked_add(png_transport_bytes)
        .unwrap();
    assert!(total_evidence_bytes <= PLANNED_EVIDENCE_BYTES);
    let report = json!({"task":"GPU-014","base":BASE,"head":std::env::var("GPU014_HEAD_SHA").ok(),"device":device,"validation_after_drop":{"errors":Renderer::validation_errors(),"warnings":Renderer::validation_warnings(),"cleanup_device_losses":Renderer::character_cleanup_losses_for_test()},"syncvalidation_requested":true,"CPU_PreparedSkin_SkinOutput":true,"GPU_skinning":false,"RGB_tolerance_u8":2,"alpha":255,"clear":color(CLEAR),"planned_raw_bytes":PLANNED_RAW_BYTES,"charged_raw_bytes":evidence.charged_bytes,"png_transport_bytes":png_transport_bytes,"total_evidence_bytes":total_evidence_bytes,"planned_evidence_bound":PLANNED_EVIDENCE_BYTES,"png_image_limit_bytes":MAX_PNG_BYTES_PER_IMAGE,"png_transport_limit_bytes":MAX_PNG_TRANSPORT_BYTES,"capture_calls":evidence.capture_calls,"snapshots":evidence.snapshots,"noncoherent_path_executed":noncoherent,"material_mix_rejected":true,"invalid_frame_retention":rejection,"character_installations":2,"removed_and_finished":true,"frames":records,"sources":{"WGSL_sha256":sha256(include_str!("character.wgsl").replace("\r\n","\n").as_bytes()),"vertex_spv_sha256":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/character_vs_main.spv"))),"fragment_spv_sha256":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/character_fs_main.spv")))},"scope":"synthetic native diagnostic positions/tint only; no original appearance/frame/normal/tangent/performance proof"});
    if let Some(path) = std::env::var_os("GPU014_RECEIPT_PATH") {
        fs::write(path, serde_json::to_vec(&report).unwrap()).unwrap();
    }
    println!("GPU014_CHARACTER_JSON={report}");
}

#[test]
#[ignore = "requires existing Renderer/Vulkan display, Khronos+syncvalidation; tools/dev.ps1 -Agent3 -Gpu"]
fn character_cpu_positions_reuse_existing_renderer_transactionally() {
    const CHILD: &str = "GPU014_CHARACTER_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        child();
        return;
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu014-character-child-")
        .tempdir()
        .unwrap();
    let stdout_path = temp.path().join("stdout.log");
    let stderr_path = temp.path().join("stderr.log");
    let module = module_path!().split_once("::").unwrap().1;
    let name = format!("{module}::character_cpu_positions_reuse_existing_renderer_transactionally");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &name,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .env("VK_LAYER_VALIDATE_SYNC", "1")
        .env("VK_VALIDATION_VALIDATE_SYNC", "1")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).unwrap())
        .stderr(File::create(&stderr_path).unwrap())
        .spawn()
        .expect("start isolated existing Renderer character test");
    let until = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "GPU014 child timed out\nstdout:{}\nstderr:{}",
                fs::read_to_string(&stdout_path).unwrap_or_default(),
                fs::read_to_string(&stderr_path).unwrap_or_default()
            );
        }
        thread::sleep(Duration::from_millis(25));
    };
    let stdout = fs::read_to_string(stdout_path).unwrap();
    let stderr = fs::read_to_string(stderr_path).unwrap();
    assert!(
        status.success(),
        "GPU014 child failed{status}\nstdout:{stdout}\nstderr:{stderr}"
    );
    assert!(stdout.contains("GPU014_CHARACTER_JSON="));
    assert!(
        !stderr.contains("Vulkan ERROR") && !stderr.contains("Vulkan WARNING"),
        "GPU014 validation through teardown:{stderr}"
    );
    println!("{stdout}");
}
