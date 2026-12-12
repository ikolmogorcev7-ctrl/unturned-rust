//! GPU015 authored integration smoke: existing MaterialScene and CPU SkinOutput
//! share Renderer camera/depth. Expected colors/coverage never come from capture.
use super::{
    Renderer,
    character::{
        CharacterFrame, CharacterHandle, CharacterMeshInput, CharacterPlan, CharacterSnapshot,
    },
};
use glam::Vec3;
use native_assets::{
    cache::materials::{
        SourceObjectId, SourceOrigin, TextureBinding, TextureRef, UvTransform,
        resources::*,
        scene::{MaterialScene, Provenance, SceneInput},
        semantics::*,
        vertices::*,
    },
    source::sha256,
};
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

const BASE: &str = "cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a";
const SIZE: [u32; 2] = [96, 72];
const RESIZE: [u32; 2] = [128, 96];
const BODY: [[f32; 4]; 2] = [[0.0625, 0.125, 0.5, 1.], [0.5, 0.0625, 0.125, 1.]];
const TEX: [[u8; 4]; 3] = [[32, 64, 192, 255], [192, 64, 32, 255], [64, 192, 32, 255]];
const BONE_X: [[f32; 2]; 2] = [[-0.25, 0.625], [0.125, 0.625]];
const CLEAR: [f32; 4] = [0.36, 0.60, 0.79, 1.];
const PIXELS: [[[u32; 2]; 6]; 2] = [
    [[2, 2], [10, 33], [27, 26], [48, 28], [62, 26], [58, 27]],
    [[2, 2], [10, 33], [34, 26], [45, 25], [67, 26], [58, 27]],
];
const LABELS: [&str; 6] = [
    "clear",
    "side-resource",
    "material-front-over-body",
    "body-front-over-material",
    "second-body",
    "pose-change",
];
const SNAPSHOT_BYTES: usize = 9 * 12 + 12 * 4 + 4 * 128;
const SNAPSHOT_LIMIT: usize = 40;
const CAPTURE_LIMIT: usize = 8;
const PNG_LIMIT: usize = 4096;
const EVIDENCE_BOUND: usize =
    CAPTURE_LIMIT * 128 * 96 * 4 + SNAPSHOT_LIMIT * SNAPSHOT_BYTES + CAPTURE_LIMIT * PNG_LIMIT;
const _: () = assert!(EVIDENCE_BOUND < 4 * 1024 * 1024);

fn id(n: i64) -> SourceObjectId {
    SourceObjectId::new(
        SourceOrigin::EditorProject {
            guid: "15".repeat(16),
        },
        "15".repeat(32),
        "synthetic/gpu015/material-character".into(),
        n,
    )
    .unwrap()
}
fn evidence() -> Evidence {
    Evidence {
        source: id(100),
        locator: "GPU015 authored diagnostic input; no original appearance".into(),
    }
}
fn resolved<T>(value: T) -> Resolution<T> {
    Resolution::Resolved {
        value,
        evidence: evidence(),
    }
}
fn opaque_state() -> EffectiveRenderState {
    let inert = StencilFace {
        compare: CompareOp::Always,
        pass: StencilOp::Keep,
        fail: StencilOp::Keep,
        depth_fail: StencilOp::Keep,
    };
    EffectiveRenderState {
        cull: resolved(CullMode::Back),
        front_face: resolved(FrontFace::CounterClockwise),
        depth_compare: resolved(CompareOp::LessOrEqual),
        depth_write: resolved(true),
        depth_clip: resolved(true),
        blend_targets: vec![BlendTarget {
            target: 0,
            enabled: resolved(false),
            source_rgb: resolved(BlendFactor::One),
            destination_rgb: resolved(BlendFactor::Zero),
            operation_rgb: resolved(BlendOp::Add),
            source_alpha: resolved(BlendFactor::One),
            destination_alpha: resolved(BlendFactor::Zero),
            operation_alpha: resolved(BlendOp::Add),
            color_mask: resolved(15),
        }],
        blend_constants: resolved([0.; 4]),
        alpha_to_coverage: resolved(false),
        alpha_clip: resolved(AlphaClip::Disabled {}),
        depth_bias: resolved(DepthBias {
            constant: 0.,
            slope: 0.,
            clamp: 0.,
        }),
        stencil: resolved(StencilState {
            enabled: false,
            front: inert,
            back: inert,
            reference: 0,
            read_mask: 0,
            write_mask: 0,
        }),
    }
}
fn world_quad(which: usize) -> [[f32; 3]; 4] {
    let (x, y, z) = match which {
        0 => ([-3.25, 3.25], [-2., 2.], -1.5),
        1 => ([-2., -0.5], [-1., 1.], 1.5),
        _ => ([-4.4, -3.1], [-0.65, 0.65], 0.),
    };
    [
        [x[0], y[0], z],
        [x[1], y[0], z],
        [x[1], y[1], z],
        [x[0], y[1], z],
    ]
}
fn scene(lit: bool) -> MaterialScene {
    let mut materials = Vec::new();
    let mut textures = Vec::new();
    let mut uses = Vec::new();
    let mut primitives = Vec::new();
    for (i, (width, height)) in [(2u32, 1u32), (1, 2), (3, 1)].into_iter().enumerate() {
        let material = id(200 + i as i64);
        let texture = id(300 + i as i64);
        materials.push(MaterialInput {
            source_material: material.clone(),
            shader: ShaderRef::Resolved { key: id(100) },
            template: TemplateSelection::Confirmed {
                shader: id(100),
                template_id: if lit {
                    "native.synthetic.opaque-lambert"
                } else {
                    "native.synthetic.opaque-unlit-base-color"
                }
                .into(),
                version: if lit { "1" } else { "2" }.into(),
                workflow: if lit {
                    Workflow::SyntheticLambert
                } else {
                    Workflow::SyntheticOpaqueUnlit
                },
                evidence: Box::new(evidence()),
            },
            properties: vec![MaterialProperty {
                source_slot: 0,
                property: "_BaseColor".into(),
                value: PropertyValue::Color {
                    rgba: [1.; 4],
                    encoding: ValueEncoding::Linear,
                },
            }],
            bindings: vec![
                TextureBinding::new(
                    0,
                    "_BaseMap".into(),
                    TextureRef::Resolved {
                        key: texture.clone(),
                    },
                    UvTransform::new([1.; 2], [0.; 2]).unwrap(),
                )
                .unwrap(),
            ],
            keywords: vec![],
            tags: vec![],
            render_queue: 2000,
            disabled_passes: vec![],
            passes: vec![PassInput {
                subshader: 0,
                pass: 0,
                variant: "base".into(),
                lod: None,
                name: "base".into(),
                light_mode: None,
                keywords: vec![],
                raw_states: vec![],
                effective: opaque_state(),
            }],
        });
        textures.push(TextureInput {
            source_texture: texture,
            metadata: TextureMetadata {
                width: Some(i64::from(width)),
                height: Some(i64::from(height)),
                mip_count: None,
                raw_format: None,
                raw_color_space: None,
                sampler: RawSampler {
                    filter_mode: None,
                    wrap_u: None,
                    wrap_v: None,
                    wrap_w: None,
                    anisotropy: None,
                    mip_bias: None,
                },
            },
            decoded: DecodedTexture::Rgba8 {
                width,
                height,
                rgba: TEX[i].repeat((width * height) as usize),
                evidence: evidence(),
            },
        });
        uses.push(TextureUse {
            material: material.clone(),
            source_slot: 0,
            interpretation: resolved(SamplingDescription {
                semantic: "base_color".into(),
                encoding: PixelEncoding::LinearRgba8Data,
                sampler: Sampler {
                    min: Filter::Nearest,
                    mag: Filter::Nearest,
                    mip: MipFilter::None,
                    wrap_u: Wrap::ClampToEdge,
                    wrap_v: Wrap::ClampToEdge,
                    anisotropy: 1,
                    mip_bias: 0.,
                },
                uv_channel: 0,
                uv_orientation: UvOrientation::KeepAfterSlotTransform,
                swizzle: [Channel::R, Channel::G, Channel::B, Channel::A],
            }),
        });
        primitives.push(PrimitiveInput {
            primitive_id: format!("gpu015/world/{i}"),
            mesh: id(1000 + i as i64),
            material,
            source_slot: 0,
            vertices: VertexInput {
                positions: world_quad(i).to_vec(),
                normals: lit.then(|| vec![[0., 0., 1.]; 4]),
                tangents: None,
                colors: None,
                uv_channels: vec![UvChannel {
                    channel: 0,
                    dimension: 2,
                    values: [0.5, 0.5].repeat(4),
                }],
                space: VertexSpace::NativeWorld {
                    source_to_native: [
                        [1., 0., 0., 0.],
                        [0., 1., 0., 0.],
                        [0., 0., 1., 0.],
                        [0., 0., 0., 1.],
                    ],
                    direction_normalization: if lit {
                        DirectionNormalization::UnitLength
                    } else {
                        DirectionNormalization::Preserved
                    },
                    winding_reversed: false,
                    tangent_sign_adjusted: false,
                },
            },
            indices: vec![0, 1, 2, 0, 2, 3],
        });
    }
    MaterialScene::new(SceneInput {
        provenance: Provenance {
            sdk_revision: "15".repeat(20),
            source_version: "GPU015 authored fixture".into(),
            rights_status: "synthetic; no original payload".into(),
        },
        shaders: vec![id(100)],
        textures,
        materials,
        texture_uses: uses,
        primitives,
        lighting: if lit {
            LightingInput::LinearAmbientDirectional {
                ambient_linear_rgb: [0.5; 3],
                directionals: vec![],
                evidence: evidence(),
            }
        } else {
            LightingInput::SyntheticUnlit {
                evidence: evidence(),
            }
        },
    })
    .unwrap()
}
struct Native {
    outputs: [[SkinOutput; 2]; 2],
    models: [Affine; 2],
    plan: Arc<CharacterPlan>,
}
fn source(mesh: usize) -> Vec<[f32; 3]> {
    let q = [
        [-1.6, -1.4, 0.],
        [1.6, -1.4, 0.],
        [1.6, 1.4, 0.],
        [-1.6, 1.4, 0.],
    ];
    if mesh == 0 {
        q.to_vec()
    } else {
        vec![[0.; 3], q[1], q[2], q[3], q[0]]
    }
}
fn indices(mesh: usize) -> [u32; 6] {
    if mesh == 0 {
        [2, 0, 1, 2, 3, 0]
    } else {
        [4, 1, 2, 4, 2, 3]
    }
}
fn native() -> Native {
    let skeleton = Skeleton::new(&[None, Some(0)]).unwrap();
    let binding = SkinBinding::new(skeleton.clone(), 0, &[1], &[Affine::IDENTITY]).unwrap();
    let mut outputs = Vec::new();
    for (mesh, bone_x) in BONE_X.iter().enumerate() {
        let s = source(mesh);
        let prepared = PreparedSkin::new(
            binding.clone(),
            &s,
            &vec![
                Influences {
                    indices: [0, 65535, 65535, 65535],
                    weights: [1., 0., -0., 0.]
                };
                s.len()
            ],
        )
        .unwrap();
        let mut poses = Vec::new();
        for &x in bone_x {
            let mut pose = Pose::new(skeleton.clone()).unwrap();
            pose.evaluate(
                &[
                    Affine::IDENTITY,
                    Affine::from_trs([x, 0., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap(),
                ],
                Affine::IDENTITY,
            )
            .unwrap();
            let mut p = SkinPalette::new(binding.clone()).unwrap();
            p.update_with_renderer(&pose, Affine::IDENTITY).unwrap();
            let mut o = SkinOutput::new(&prepared).unwrap();
            prepared.deform_serial(&p, &mut o).unwrap();
            for (a, b) in o.positions().unwrap().iter().zip(&s) {
                assert!((f64::from(a[0]) - f64::from(b[0]) - f64::from(x)).abs() < 2e-7);
            }
            poses.push(o);
        }
        outputs.push(poses.try_into().unwrap());
    }
    let models = [
        Affine::from_rows([
            1., 0.125, 0., -0.75, 0., 1., 0., 0., 0., 0., 1., 0.5, 0., 0., 0., 1.,
        ])
        .unwrap(),
        Affine::from_rows([
            0.875, 0., 0., 1., 0.125, 0.875, 0., 0.125, 0., 0., 1., -0.5, 0., 0., 0., 1.,
        ])
        .unwrap(),
    ];
    let a = indices(0);
    let b = indices(1);
    let plan = Arc::new(
        CharacterPlan::new(
            [0x15; 32],
            &[
                CharacterMeshInput {
                    vertex_count: 4,
                    indices: &a,
                    tint: BODY[0],
                },
                CharacterMeshInput {
                    vertex_count: 5,
                    indices: &b,
                    tint: BODY[1],
                },
            ],
        )
        .unwrap(),
    );
    Native {
        outputs: outputs.try_into().unwrap(),
        models,
        plan,
    }
}
fn positions(n: &Native, pose: usize) -> [&[[f32; 3]]; 2] {
    std::array::from_fn(|m| n.outputs[m][pose].positions().unwrap())
}
fn encode(v: f64) -> u8 {
    let e = if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1. / 2.4) - 0.055
    };
    (e * 255.).round() as u8
}
fn rgba(kind: Option<usize>, lit: bool) -> [u8; 4] {
    let linear: [f64; 3] = match kind {
        None => std::array::from_fn(|c| f64::from(CLEAR[c])),
        Some(k) if k < 3 => {
            std::array::from_fn(|c| f64::from(TEX[k][c]) / 255. * if lit { 0.5 } else { 1. })
        }
        Some(k) => std::array::from_fn(|c| f64::from(BODY[k - 3][c])),
    };
    [encode(linear[0]), encode(linear[1]), encode(linear[2]), 255]
}
fn project(p: [f64; 3], size: [u32; 2]) -> [f64; 3] {
    let w = 6. - p[2];
    assert!(w > 0.05 && w < 300.);
    let f = 1. / (65_f64.to_radians() / 2.).tan();
    [
        f64::from(size[0]) / 2. + f * f64::from(size[1]) / 2. * p[0] / w,
        f64::from(size[1]) / 2. - f * f64::from(size[1]) / 2. * p[1] / w,
        300. / 299.95 - (300. * 0.05 / 299.95) / w,
    ]
}
fn polygons(n: &Native, pose: usize, size: [u32; 2]) -> [[[f64; 3]; 4]; 5] {
    std::array::from_fn(|k| {
        if k < 3 {
            world_quad(k).map(|p| project(p.map(f64::from), size))
        } else {
            let mesh = k - 3;
            let s = source(mesh);
            let order = if mesh == 0 {
                [0, 1, 2, 3]
            } else {
                [4, 1, 2, 3]
            };
            let m = n.models[mesh].to_cols();
            order.map(|i| {
                let p = [
                    f64::from(s[i][0]) + f64::from(BONE_X[mesh][pose]),
                    f64::from(s[i][1]),
                    f64::from(s[i][2]),
                ];
                project(
                    std::array::from_fn(|r| {
                        ((f64::from(m[r]) * p[0] + f64::from(m[4 + r]) * p[1])
                            + f64::from(m[8 + r]) * p[2])
                            + f64::from(m[12 + r])
                    }),
                    size,
                )
            })
        }
    })
}
fn prediction(polys: [[[f64; 3]; 4]; 5], pixel: [u32; 2], body: bool) -> (Option<usize>, f64, u8) {
    let p = [f64::from(pixel[0]) + 0.5, f64::from(pixel[1]) + 0.5];
    let mut best = None;
    let mut depth = 1.;
    let mut margin = f64::INFINITY;
    let mut mask = 0;
    for (k, q) in polys.into_iter().enumerate() {
        let mut signs = [0.; 4];
        for i in 0..4 {
            let a = q[i];
            let b = q[(i + 1) % 4];
            let v = [b[0] - a[0], b[1] - a[1]];
            let d = [p[0] - a[0], p[1] - a[1]];
            signs[i] = v[0] * d[1] - v[1] * d[0];
            let t = ((v[0] * d[0] + v[1] * d[1]) / (v[0] * v[0] + v[1] * v[1])).clamp(0., 1.);
            margin = margin.min(((d[0] - t * v[0]).powi(2) + (d[1] - t * v[1]).powi(2)).sqrt());
        }
        if signs.iter().all(|v| *v > 0.) || signs.iter().all(|v| *v < 0.) {
            mask |= 1 << k;
            if (k < 3 || body) && q[0][2] <= depth {
                depth = q[0][2];
                best = Some(k);
            }
        }
    }
    (best, margin, mask)
}
fn reference(n: &Native, lit: bool, pose: usize, body: bool) -> Value {
    let polys = polygons(n, pose, SIZE);
    let other = polygons(n, 1 - pose, SIZE);
    let rows=PIXELS[pose].iter().enumerate().map(|(i,&pixel)|{let(k,margin,mask)=prediction(polys,pixel,body);assert!(margin>=3.);if body{match i{0=>assert_eq!(k,None),1=>assert_eq!(k,Some(2)),2=>{assert_eq!(k,Some(1));assert!(mask&24!=0)},3=>{assert_eq!(k,Some(3));assert!(mask&1!=0)},4=>assert_eq!(k,Some(4)),5=>{let(other,other_margin,_)=prediction(other,pixel,true);assert!(other_margin>=3.);assert_ne!(k,other);},_=>unreachable!()}}json!({"name":LABELS[i],"pixel":pixel,"visible":k,"expected":rgba(k,lit),"margin":margin})}).collect::<Vec<_>>();
    json!(rows)
}
#[test]
fn material_character_reference_is_fixed_before_gpu() {
    let n = native();
    assert_eq!(SNAPSHOT_BYTES, 668);
    assert_eq!(rgba(None, false), [162, 203, 230, 255]);
    assert_eq!(rgba(Some(3), false), [71, 99, 188, 255]);
    assert_eq!(rgba(Some(4), false), [188, 71, 99, 255]);
    for (lit, expected) in [
        (
            false,
            [
                [99, 137, 225, 255],
                [225, 137, 99, 255],
                [137, 225, 99, 255],
            ],
        ),
        (
            true,
            [[71, 99, 165, 255], [165, 99, 71, 255], [99, 165, 71, 255]],
        ),
    ] {
        for (i, e) in expected.into_iter().enumerate() {
            assert_eq!(rgba(Some(i), lit), e);
        }
        let _ = scene(lit);
        for pose in 0..2 {
            let rows = reference(&n, lit, pose, true);
            println!(
                "GPU015_REFERENCE_JSON={}",
                json!({"lit":lit,"pose":pose,"controls":rows,"material_only":reference(&n,lit,pose,false),"RGB_tolerance":2,"alpha":255,"clear":rgba(None,false),"capture_limit":CAPTURE_LIMIT,"evidence_bound":EVIDENCE_BOUND})
            );
        }
    }
}

#[derive(Default)]
struct Window {
    window: Option<winit::window::Window>,
}
impl winit::application::ApplicationHandler for Window {
    fn resumed(&mut self, a: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_none() {
            self.window = Some(
                a.create_window(
                    winit::window::Window::default_attributes()
                        .with_title("GPU015 material character profile")
                        .with_inner_size(winit::dpi::PhysicalSize::new(SIZE[0], SIZE[1])),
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
fn pump(e: &mut winit::event_loop::EventLoop<()>, w: &mut Window) {
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    e.pump_app_events(Some(Duration::ZERO), w);
}
fn resize(e: &mut winit::event_loop::EventLoop<()>, w: &mut Window, s: [u32; 2]) {
    let wanted = winit::dpi::PhysicalSize::new(s[0], s[1]);
    let _ = w.window.as_ref().unwrap().request_inner_size(wanted);
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        pump(e, w);
        if w.window.as_ref().unwrap().inner_size() == wanted {
            return;
        }
        assert!(Instant::now() < end, "GPU015 resize timeout");
        thread::sleep(Duration::from_millis(2));
    }
}
#[derive(Clone, Copy)]
enum Mode<'a> {
    Legacy(&'a CharacterFrame<'a>),
    Combined(&'a CharacterFrame<'a>),
    MaterialOnly,
}
fn draw(r: &mut Renderer, mode: Mode<'_>, capture: Option<&Path>) -> super::DrawOutcome {
    let eye = Vec3::new(0., 0., 6.);
    match mode {
        Mode::Legacy(f) => r.draw_with_character(None, eye, Vec3::ZERO, capture, f),
        Mode::Combined(f) => r.draw_material_with_character(eye, Vec3::ZERO, capture, f),
        Mode::MaterialOnly => r.draw_material(eye, Vec3::ZERO, capture),
    }
    .unwrap()
}
fn settle(
    r: &mut Renderer,
    mode: Mode<'_>,
    e: &mut winit::event_loop::EventLoop<()>,
    w: &mut Window,
) {
    for _ in 0..4 {
        pump(e, w);
        let o = draw(r, mode, None);
        if o.needs_recreate {
            r.recreate(w.window.as_ref().unwrap()).unwrap();
        }
        if o.presented {
            r.finish_character().unwrap();
            return;
        }
    }
    panic!("GPU015 noncapture settle failed");
}
#[derive(Default)]
struct CaptureBudget {
    captures: usize,
    snapshots: usize,
    raw: usize,
    png: usize,
}
impl CaptureBudget {
    fn total(&self) -> usize {
        self.raw.checked_add(self.png).unwrap()
    }
    fn snapshot(&mut self, r: &mut Renderer) -> CharacterSnapshot {
        assert!(self.snapshots < SNAPSHOT_LIMIT);
        self.snapshots += 1;
        self.raw = self.raw.checked_add(SNAPSHOT_BYTES).unwrap();
        assert!(self.total() <= EVIDENCE_BOUND);
        let s = r.character_snapshot_for_test().unwrap();
        assert_eq!(
            s.meshes
                .iter()
                .map(|m| m.position.guarded_bytes.len() + m.index.guarded_bytes.len())
                .sum::<usize>(),
            SNAPSHOT_BYTES
        );
        s
    }
}
fn snapshot_record(s: &CharacterSnapshot) -> Value {
    let mut v = serde_json::to_value(s).unwrap();
    for (i, m) in s.meshes.iter().enumerate() {
        for (role, b) in [("position", &m.position), ("index", &m.index)] {
            let object = v["meshes"][i][role].as_object_mut().unwrap();
            assert!(object.remove("guarded_bytes").is_some());
            object.insert("guarded_sha256".into(), json!(sha256(&b.guarded_bytes)));
        }
    }
    v
}
fn identities(s: &CharacterSnapshot) -> Vec<(&str, &str, &str, &str)> {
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
fn check_snapshot(s: &CharacterSnapshot, n: &Native, pose: usize) {
    assert_eq!(s.stats.index_uploads, 2);
    assert_eq!(s.stats.buffer_count, 4);
    assert_eq!(s.stats.position_payload_bytes, 108);
    assert_eq!(s.stats.index_payload_bytes, 48);
    assert_eq!(s.stats.logical_bytes, SNAPSHOT_BYTES as u64);
    assert_eq!(s.stats.completed_frames, s.stats.submitted_frames);
    assert_eq!(s.stats.position_frame_uploads, s.stats.submitted_frames);
    assert_eq!(
        s.stats.position_buffer_uploads,
        2 * s.stats.position_frame_uploads
    );
    for (i, m) in s.meshes.iter().enumerate() {
        for b in [&m.position, &m.index] {
            assert_eq!(b.payload_offset, 64);
            assert!(
                b.guarded_bytes[..64]
                    .iter()
                    .chain(&b.guarded_bytes[64 + b.payload_bytes..])
                    .all(|v| *v == 0xa5)
            );
        }
        let p: Vec<u8> = n.outputs[i][pose]
            .positions()
            .unwrap()
            .iter()
            .flatten()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        let ix: Vec<u8> = indices(i).into_iter().flat_map(u32::to_le_bytes).collect();
        assert_eq!(&m.position.guarded_bytes[64..64 + p.len()], p);
        assert_eq!(&m.index.guarded_bytes[64..64 + ix.len()], ix);
    }
}
fn world_state(r: &Renderer) -> Value {
    json!({"stats":r.material_stats(),"textures":r.material_residency_for_test(),"light":r.material_light_stats(),"light_residency":r.light_residency_for_test()})
}
fn allocation(r: &Renderer, lit: bool, character: u64) -> Value {
    let c = r.character_live_allocation_counts_for_test().unwrap();
    assert_eq!(c["material"], if lit { 5 } else { 4 });
    assert_eq!(c["character"], character);
    assert_eq!(
        c["total"].as_u64().unwrap(),
        c["renderer"].as_u64().unwrap() + c["material"].as_u64().unwrap() + character
    );
    assert!(c["total"].as_u64().unwrap() <= c["max"].as_u64().unwrap());
    c
}
fn image(
    path: &Path,
    n: &Native,
    lit: bool,
    pose: usize,
    body: bool,
    budget: &mut CaptureBudget,
) -> Value {
    let len = usize::try_from(fs::metadata(path).unwrap().len()).unwrap();
    assert!(len <= PNG_LIMIT);
    budget.png = budget.png.checked_add(len).unwrap();
    assert!(budget.total() <= EVIDENCE_BOUND);
    let png = fs::read(path).unwrap();
    let mut reader = png::Decoder::new(BufReader::new(File::open(path).unwrap()))
        .read_info()
        .unwrap();
    assert_eq!([reader.info().width, reader.info().height], SIZE);
    assert!(reader.output_buffer_size().unwrap() <= 128 * 96 * 4);
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    pixels.truncate(info.buffer_size());
    let mut observed = Vec::new();
    for row in reference(n, lit, pose, body).as_array().unwrap() {
        let pixel: [u32; 2] = serde_json::from_value(row["pixel"].clone()).unwrap();
        let expected: [u8; 4] = serde_json::from_value(row["expected"].clone()).unwrap();
        let clear = row["visible"].is_null();
        for y in pixel[1] - 1..=pixel[1] + 1 {
            for x in pixel[0] - 1..=pixel[0] + 1 {
                let at = ((y * SIZE[0] + x) * 4) as usize;
                for c in 0..4 {
                    let tolerance = if c == 3 || clear { 0 } else { 2 };
                    assert!(
                        (i16::from(pixels[at + c]) - i16::from(expected[c])).abs() <= tolerance,
                        "GPU015 {} {pixel:?} channel{c} got{} expected{}",
                        row["name"],
                        pixels[at + c],
                        expected[c]
                    );
                }
            }
        }
        let at = ((pixel[1] * SIZE[0] + pixel[0]) * 4) as usize;
        observed.push(json!({"reference":row,"actual":&pixels[at..at+4]}));
    }
    let hex: String = png.iter().map(|b| format!("{b:02x}")).collect();
    json!({"path":path,"dimensions":SIZE,"raw_bytes":pixels.len(),"raw_RGBA_sha256":sha256(&pixels),"png_bytes":png.len(),"png_sha256":sha256(&png),"png_hex":hex,"controls":observed})
}
fn capture(
    r: &mut Renderer,
    mode: Mode<'_>,
    e: &mut winit::event_loop::EventLoop<()>,
    w: &mut Window,
    path: &Path,
    b: &mut CaptureBudget,
) {
    settle(r, mode, e, w);
    assert!(b.captures < CAPTURE_LIMIT, "no capture retry slot remains");
    assert_eq!(r.dimensions(), SIZE);
    b.captures += 1;
    b.raw = b
        .raw
        .checked_add(SIZE[0] as usize * SIZE[1] as usize * 4)
        .unwrap();
    assert!(b.total() <= EVIDENCE_BOUND);
    let o = draw(r, mode, Some(path));
    assert!(
        o.presented,
        "capture request failed; bounded plan permits no capture retry"
    );
    r.finish_character().unwrap();
    if o.needs_recreate {
        r.recreate(w.window.as_ref().unwrap()).unwrap();
    }
}
fn reverse(
    n: &Native,
    e: &mut winit::event_loop::EventLoop<()>,
    w: &mut Window,
    b: &mut CaptureBudget,
) -> CharacterHandle {
    let mut r = Renderer::new(w.window.as_ref().unwrap(), true, false, true, None, false).unwrap();
    assert!(r.install_material_character(n.plan.clone()).is_err());
    assert_eq!(r.character_installations(), 0);
    let h = r.install_character(n.plan.clone()).unwrap();
    let p = positions(n, 0);
    let f = h.frame(1, &p, &n.models).unwrap();
    settle(&mut r, Mode::Legacy(&f), e, w);
    let before = b.snapshot(&mut r);
    let report = *r.character_candidate_report_for_test();
    assert!(
        r.draw_material_with_character(Vec3::new(0., 0., 6.), Vec3::ZERO, None, &f)
            .is_err()
    );
    assert!(r.install_material_character(n.plan.clone()).is_err());
    assert_eq!(r.character_installations(), 1);
    assert_eq!(*r.character_candidate_report_for_test(), report);
    assert_eq!(b.snapshot(&mut r), before);
    r.remove_character().unwrap();
    r.finish_character().unwrap();
    drop(r);
    h
}
fn profile(
    lit: bool,
    n: &Native,
    foreign: &CharacterHandle,
    e: &mut winit::event_loop::EventLoop<()>,
    w: &mut Window,
    dir: &Path,
    b: &mut CaptureBudget,
) -> (CharacterHandle, Value) {
    let scene = scene(lit);
    let mut r =
        Renderer::from_material_scene(w.window.as_ref().unwrap(), true, true, true, &scene, false)
            .unwrap();
    assert!(matches!(
        r.target_format_for_test(),
        ash::vk::Format::R8G8B8A8_SRGB | ash::vk::Format::B8G8R8A8_SRGB
    ));
    let world = world_state(&r);
    assert_eq!(r.material_stats().texture_resources, 3);
    assert_eq!(r.material_stats().texture_bytes, 40);
    assert_eq!(r.material_light_stats().uploads, u64::from(lit));
    allocation(&r, lit, 0);
    assert!(r.install_character(n.plan.clone()).is_err());
    assert_eq!(r.character_installations(), 0);
    let h = r.install_material_character(n.plan.clone()).unwrap();
    let pa = positions(n, 0);
    let pb = positions(n, 1);
    let fa = h.frame(7, &pa, &n.models).unwrap();
    let fb = h.frame(7, &pb, &n.models).unwrap();
    let mut images = Vec::new();
    for (pose, frame) in [(0, &fa), (1, &fb)] {
        let path = dir.join(format!("{lit}-combined-{pose}.png"));
        capture(&mut r, Mode::Combined(frame), e, w, &path, b);
        let s = b.snapshot(&mut r);
        check_snapshot(&s, n, pose);
        assert_eq!(world_state(&r), world);
        images.push(image(&path, n, lit, pose, true, b));
    }
    let before = b.snapshot(&mut r);
    let mut invalid = pb[1].to_vec();
    invalid[4][0] = f32::NAN;
    assert!(h.frame(8, &[pa[0], invalid.as_slice()], &n.models).is_err());
    assert!(
        r.draw_material_with_character(Vec3::ZERO, Vec3::ZERO, None, &fb)
            .is_err()
    );
    assert!(
        r.draw_with_character(None, Vec3::new(0., 0., 6.), Vec3::ZERO, None, &fb)
            .is_err()
    );
    let ff = foreign.frame(9, &pb, &n.models).unwrap();
    assert!(
        r.draw_material_with_character(Vec3::new(0., 0., 6.), Vec3::ZERO, None, &ff)
            .is_err()
    );
    assert_eq!(b.snapshot(&mut r), before);
    r.fail_next_character_install_for_test(4);
    let previous = *r.character_candidate_report_for_test();
    assert!(r.install_character(n.plan.clone()).is_err());
    assert_eq!(*r.character_candidate_report_for_test(), previous);
    assert_eq!(r.character_installations(), 1);
    assert_eq!(b.snapshot(&mut r), before);
    let counts = allocation(&r, lit, 4);
    assert!(r.install_material_character(n.plan.clone()).is_err());
    let fault = *r.character_candidate_report_for_test();
    assert_eq!(fault.allocation_attempts, 4);
    assert_eq!(fault.candidate_allocations_created, 3);
    assert_eq!(fault.peak_old_plus_candidate_allocations, 7);
    assert_eq!(fault.peak_old_plus_candidate_buffer_objects, 8);
    assert_eq!(
        u64::from(fault.other_live_allocations),
        counts["renderer"].as_u64().unwrap() + counts["material"].as_u64().unwrap()
    );
    assert_eq!(
        u64::from(fault.prospective_total_device_allocations),
        counts["total"].as_u64().unwrap() + 4
    );
    assert_eq!(r.character_installations(), 1);
    assert_eq!(b.snapshot(&mut r), before);
    let new = r.install_material_character(n.plan.clone()).unwrap();
    assert_eq!(r.character_installations(), 2);
    assert!(!new.matches_installation(&h));
    let na = new.frame(7, &pa, &n.models).unwrap();
    let nb = new.frame(7, &pb, &n.models).unwrap();
    settle(&mut r, Mode::Combined(&nb), e, w);
    let current = b.snapshot(&mut r);
    assert!(
        r.draw_material_with_character(Vec3::new(0., 0., 6.), Vec3::ZERO, None, &fb)
            .is_err()
    );
    assert_eq!(b.snapshot(&mut r), current);
    let path = dir.join(format!("{lit}-material-only.png"));
    capture(&mut r, Mode::MaterialOnly, e, w, &path, b);
    assert_eq!(b.snapshot(&mut r), current);
    images.push(image(&path, n, lit, 1, false, b));
    resize(e, w, RESIZE);
    r.recreate(w.window.as_ref().unwrap()).unwrap();
    settle(&mut r, Mode::Combined(&na), e, w);
    let resized = b.snapshot(&mut r);
    check_snapshot(&resized, n, 0);
    assert_eq!(identities(&resized), identities(&current));
    assert!(resized.stats.pipeline_generation > current.stats.pipeline_generation);
    assert_eq!(world_state(&r), world);
    resize(e, w, SIZE);
    r.recreate(w.window.as_ref().unwrap()).unwrap();
    let path = dir.join(format!("{lit}-A-repeat.png"));
    capture(&mut r, Mode::Combined(&na), e, w, &path, b);
    let repeated = b.snapshot(&mut r);
    check_snapshot(&repeated, n, 0);
    assert_eq!(identities(&repeated), identities(&current));
    let again = image(&path, n, lit, 0, true, b);
    assert_eq!(again["raw_RGBA_sha256"], images[0]["raw_RGBA_sha256"]);
    assert_eq!(again["png_sha256"], images[0]["png_sha256"]);
    images.push(again);
    assert_eq!(world_state(&r), world);
    let live = allocation(&r, lit, 4);
    let device = r.character_device_for_test();
    let noncoherent = repeated
        .meshes
        .iter()
        .any(|m| !m.position.coherent || !m.index.coherent);
    r.remove_character().unwrap();
    assert!(
        r.draw_material_with_character(Vec3::new(0., 0., 6.), Vec3::ZERO, None, &na)
            .is_err()
    );
    settle(&mut r, Mode::MaterialOnly, e, w);
    assert_eq!(world_state(&r), world);
    let removed = allocation(&r, lit, 0);
    r.finish_character().unwrap();
    drop(r);
    assert_eq!(Renderer::validation_errors(), 0);
    assert_eq!(Renderer::validation_warnings(), 0);
    assert_eq!(Renderer::character_cleanup_losses_for_test(), 0);
    (
        new,
        json!({"template":if lit{"Lambert"}else{"unlit-v2"},"device":device,"world":world,"live_allocations":live,"after_remove":removed,"fault":fault,"wrong_profile_fault_preserved":true,"old_stale_foreign_removed_handles_rejected":true,"frame_constructor_rejection":"last-position NaN before Renderer; separately invalid camera/profile/handle rejected by Renderer","resize_non_capture_dimensions":RESIZE,"resized":snapshot_record(&resized),"repeated":snapshot_record(&repeated),"full_A_repeat":true,"noncoherent_path_executed":noncoherent,"images":images}),
    )
}
fn shader_hashes() -> Value {
    json!({
        "character":sha256(include_str!("character.wgsl").replace("\r\n","\n").as_bytes()),
        "material":sha256(include_str!("material.wgsl").replace("\r\n","\n").as_bytes()),
        "Lambert":sha256(include_str!("lambert.wgsl").replace("\r\n","\n").as_bytes()),
        "character_vs_spv":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/character_vs_main.spv"))),
        "character_fs_spv":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/character_fs_main.spv"))),
        "material_vs_spv":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/material_vs_main.spv"))),
        "material_fs_spv":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/material_fs_main.spv"))),
        "Lambert_vs_spv":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/lambert_vs_main.spv"))),
        "Lambert_fs_spv":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/lambert_fs_main.spv")))
    })
}
fn child() {
    let n = native();
    for lit in [false, true] {
        let _ = scene(lit);
        for p in 0..2 {
            reference(&n, lit, p, true);
            reference(&n, lit, p, false);
        }
    }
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
    let mut e = builder.build().unwrap();
    let mut w = Window::default();
    let end = Instant::now() + Duration::from_secs(5);
    while w.window.is_none() {
        pump(&mut e, &mut w);
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(2));
    }
    let dir = tempfile::Builder::new()
        .prefix("gpu015-material-character-")
        .tempdir()
        .unwrap()
        .keep();
    let mut budget = CaptureBudget::default();
    let mut foreign = reverse(&n, &mut e, &mut w, &mut budget);
    let mut profiles = Vec::new();
    for lit in [false, true] {
        let (h, report) = profile(lit, &n, &foreign, &mut e, &mut w, &dir, &mut budget);
        foreign = h;
        profiles.push(report);
    }
    assert_eq!(budget.captures, 8);
    assert!(budget.total() <= EVIDENCE_BOUND);
    let report = json!({"task":"GPU-015","base":BASE,"head":std::env::var("GPU015_HEAD_SHA").ok(),"capture_limit":8,"capture_requests":budget.captures,"snapshot_count":budget.snapshots,"snapshot_bytes_each":SNAPSHOT_BYTES,"charged_raw_bytes":budget.raw,"png_transport_bytes":budget.png,"total_evidence_bytes":budget.total(),"planned_evidence_bound":EVIDENCE_BOUND,"profiles":profiles,"validation_after_drop":{"errors":Renderer::validation_errors(),"warnings":Renderer::validation_warnings(),"cleanup_losses":Renderer::character_cleanup_losses_for_test()},"syncvalidation_requested":true,"source_or_GPU_skinning_or_original_parity":false,"shader_hashes":shader_hashes()});
    if let Some(path) = std::env::var_os("GPU015_RECEIPT_PATH") {
        fs::write(path, serde_json::to_vec(&report).unwrap()).unwrap();
    }
    println!("GPU015_MATERIAL_CHARACTER_JSON={report}");
}
#[test]
#[ignore = "requires existing Renderer display/Vulkan Khronos+syncvalidation; tools/dev.ps1 -Agent3 -Gpu"]
fn material_character_profile_reuses_renderer() {
    const CHILD: &str = "GPU015_MATERIAL_CHARACTER_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        child();
        return;
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu015-child-")
        .tempdir()
        .unwrap();
    let out = temp.path().join("stdout.log");
    let err = temp.path().join("stderr.log");
    let module = module_path!().split_once("::").unwrap().1;
    let name = format!("{module}::material_character_profile_reuses_renderer");
    let mut p = Command::new(std::env::current_exe().unwrap())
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
        .stdout(File::create(&out).unwrap())
        .stderr(File::create(&err).unwrap())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(s) = p.try_wait().unwrap() {
            break s;
        }
        if Instant::now() >= end {
            let _ = p.kill();
            let _ = p.wait();
            panic!("GPU015 timeout");
        }
        thread::sleep(Duration::from_millis(25));
    };
    let stdout = fs::read_to_string(out).unwrap();
    let stderr = fs::read_to_string(err).unwrap();
    assert!(
        status.success(),
        "GPU015 child {status}\nstdout:{stdout}\nstderr:{stderr}"
    );
    assert!(stdout.contains("GPU015_MATERIAL_CHARACTER_JSON="));
    assert!(
        !stderr.contains("Vulkan ERROR") && !stderr.contains("Vulkan WARNING"),
        "GPU015 validation:{stderr}"
    );
    println!("{stdout}");
}
