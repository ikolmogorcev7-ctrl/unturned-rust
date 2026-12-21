//! GPU-031. The analytic colours were fixed in GPU-030 before Vulkan integration.
use super::{
    CharacterHandle, CharacterMeshInput, CharacterPlan, CharacterSurfaceInput, EXTENT, GENERATION,
    Renderer, TINT, read_bounded, read_capture, recreate, supervise, validated_renderer,
    validation, verify_guarded,
};
use crate::character_capture::surface_light::SurfaceLight;
use glam::{DVec2, Mat4, Quat, Vec3};
use native_assets::source::sha256;
use native_engine::rig::Affine;
use serde_json::{Value, json};
use std::{fs::File, path::Path, sync::Arc, time::Duration};
use winit::platform::pump_events::EventLoopExtPumpEvents;

type Triangle = [[f32; 3]; 3];
const FLAT: Triangle = [[-1., -0.75, 0.], [1., -0.75, 0.], [0., 0.75, 0.]];
const SLOPE: Triangle = [[-1., -0.75, 0.75], [1., -0.75, -0.75], FLAT[2]];
const BENT: Triangle = [SLOPE[0], SLOPE[1], [0., 0.75, 2.5]];
const INDICES: [u32; 3] = [0, 1, 2];
const UV: [[u8; 4]; 6] = [0.5_f32.to_ne_bytes(); 6];
const TEXEL: [u8; 4] = [200, 112, 8, 255];

fn mesh() -> CharacterMeshInput<'static> {
    CharacterMeshInput {
        vertex_count: 3,
        indices: &INDICES,
        tint: TINT,
    }
}

fn texture() -> CharacterSurfaceInput<'static> {
    CharacterSurfaceInput {
        table_bytes: 0,
        generation: GENERATION,
        uv0_native_bytes: UV.as_flattened(),
        width: 1,
        height: 1,
        pixels: &TEXEL,
    }
}

#[test]
fn lighting_is_explicit_and_needs_one_mesh() {
    let before = CharacterPlan::retained_copy_attempts();
    for inputs in [&[][..], &[mesh(), mesh()][..]] {
        assert_eq!(
            CharacterPlan::new_lit_surface(GENERATION, inputs)
                .unwrap_err()
                .to_string(),
            "lit character surface requires exactly one mesh"
        );
    }
    assert_eq!(CharacterPlan::retained_copy_attempts(), before);
    let mut invalid = mesh();
    invalid.tint[3] = 0.25;
    assert!(CharacterPlan::new_lit_surface(GENERATION, &[invalid]).is_err());
    let plain =
        CharacterHandle::installed(Arc::new(CharacterPlan::new(GENERATION, &[mesh()]).unwrap()));
    let frame = plain.frame(1, &[&FLAT], &[Affine::IDENTITY]).unwrap();
    frame.validate_for(&plain, &Mat4::IDENTITY).unwrap();
    assert_eq!(
        frame
            .with_surface_light([0., 0., -1., 0.5])
            .unwrap_err()
            .to_string(),
        "character plan does not accept surface light"
    );
}

#[test]
fn frame_requires_finite_unit_light_and_bounded_ambient() {
    let handle = CharacterHandle::installed(Arc::new(
        CharacterPlan::new_lit_surface(GENERATION, &[mesh()]).unwrap(),
    ));
    let frame = || handle.frame(1, &[&FLAT], &[Affine::IDENTITY]).unwrap();
    assert!(frame().validate_for(&handle, &Mat4::IDENTITY).is_err());
    for direction in [[0.; 3], [0., 0., 0.999], [1., 0.01, 0.], [f32::MAX; 3]] {
        let [x, y, z] = direction;
        assert!(frame().with_surface_light([x, y, z, 0.5]).is_err());
    }
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for lane in 0..4 {
            let mut params = [0., 0., 1., 0.5];
            params[lane] = value;
            assert!(frame().with_surface_light(params).is_err());
        }
    }
    for ambient in [-f32::EPSILON, 1. + f32::EPSILON] {
        assert!(frame().with_surface_light([0., 1., 0., ambient]).is_err());
    }
    for ambient in [0., 0.25, 1.] {
        let light = SurfaceLight::new([-2., 3., -4.], ambient).unwrap();
        for yaw in [-f32::MAX, -0.25, 0., 1.25, f32::MAX] {
            frame()
                .with_surface_light(light.for_yaw(yaw).unwrap())
                .unwrap()
                .validate_for(&handle, &Mat4::IDENTITY)
                .unwrap();
        }
    }
    assert!(frame().validate_for(&handle, &Mat4::IDENTITY).is_err());
}

#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    points: Triangle,
    yaw: f32,
    eye_z: f32,
    toward: [f32; 3],
    ambient: f32,
    rgb: [u8; 3],
}

// World normals in order of deformation are +Z, (3,0,4)/5 and (9,-20,12)/25.
// GPU-030.md gives the independent linear gains and rounded sRGB bytes.
fn cases() -> [Case; 11] {
    let front = Case {
        name: "front",
        points: FLAT,
        yaw: 0.,
        eye_z: 5.,
        toward: [3., 0., 4.],
        ambient: 0.25,
        rgb: [186, 104, 7],
    };
    let angle = 0.75_f32.atan();
    let slope = Case {
        name: "slope",
        points: SLOPE,
        rgb: [200, 112, 8],
        ..front
    };
    let bent = Case {
        name: "bent",
        points: BENT,
        rgb: [170, 95, 6],
        ..front
    };
    let shade = Case {
        name: "shade",
        toward: [0., 0., -1.],
        rgb: [106, 57, 2],
        ..front
    };
    [
        front,
        Case {
            name: "yaw-positive",
            yaw: angle,
            rgb: [141, 77, 4],
            ..front
        },
        Case {
            name: "yaw-negative",
            yaw: -angle,
            rgb: [200, 112, 8],
            ..front
        },
        slope,
        bent,
        Case {
            name: "below",
            toward: [0., -1., 0.],
            points: BENT,
            ..front
        },
        Case {
            name: "reverse-eye",
            eye_z: -5.,
            toward: [0., 0., 1.],
            ..shade
        },
        Case {
            name: "dark",
            ambient: 0.,
            rgb: [0; 3],
            ..shade
        },
        shade,
        Case {
            name: "ambient-only",
            ambient: 1.,
            rgb: [200, 112, 8],
            ..shade
        },
        Case {
            name: "grazing",
            toward: [1., 0., 0.],
            ..shade
        },
    ]
}

fn unlit() -> Case {
    Case {
        name: "unlit",
        rgb: [200, 112, 8],
        ..cases()[0]
    }
}

const CENTER: [usize; 2] = [120, 80];
const BACKGROUND: [usize; 2] = [20, 80];

#[test]
fn smaller_window_patches_still_clear_every_edge() {
    // GPU-029's 240x160 test window. Project in f64 independently of the MVP.
    let scale = 80. / 32.5_f64.to_radians().tan();
    for case in cases() {
        let (s, c) = f64::from(case.yaw).sin_cos();
        let eye = f64::from(case.eye_z.signum());
        let [a, b, c] = case.points.map(|p| {
            let [x, y, z] = p.map(f64::from);
            let d = 5. - eye * (s * x + c * z);
            DVec2::new(120., 80.) + DVec2::new(eye * (c * x - s * z), -y) * (scale / d)
        });
        let area = (b - a).perp_dot(c - a);
        for [cx, cy] in [CENTER, BACKGROUND] {
            for y in cy - 1..=cy + 1 {
                for x in cx - 1..=cx + 1 {
                    let p = DVec2::new(x as f64 + 0.5, y as f64 + 0.5);
                    let margin = [(a, b), (b, c), (c, a)]
                        .into_iter()
                        .map(|(u, v)| (v - u).perp_dot(p - u) / area)
                        .fold(f64::INFINITY, f64::min);
                    if cx == CENTER[0] {
                        assert!(margin > 0.1, "{} {p} {margin}", case.name);
                    } else {
                        assert!(margin < -0.1, "{} {p} {margin}", case.name);
                    }
                }
            }
        }
    }
}

fn inspect(dir: &Path, case: Case) -> Value {
    let (png, rgba) = read_capture(&dir.join(format!("{}.png", case.name)));
    let mut error = 0;
    for ([cx, cy], expected) in [(CENTER, case.rgb), (BACKGROUND, [162, 203, 230])] {
        for y in cy - 1..=cy + 1 {
            for x in cx - 1..=cx + 1 {
                let start = 4 * (y * EXTENT[0] as usize + x);
                let pixel = &rgba[start..start + 4];
                assert_eq!(pixel[3], 255);
                for (&actual, target) in pixel.iter().zip(expected) {
                    error = error.max(actual.abs_diff(target));
                }
                assert!(
                    error <= 1,
                    "{} ({x},{y}) {pixel:?} vs {expected:?}",
                    case.name
                );
            }
        }
    }
    let center = 4 * (CENTER[1] * EXTENT[0] as usize + CENTER[0]);
    json!({"png_sha256":sha256(&png), "rgba_sha256":sha256(&rgba),
           "center":&rgba[center..center+4], "expected":case.rgb, "max_rgb_error":error})
}

fn resident(r: &mut Renderer, points: Triangle, draws: u64, generation: u64, lit: bool) {
    let snap = r.character_snapshot_for_test().unwrap();
    let s = snap.stats;
    assert!(snap.pipeline_ready);
    assert_eq!(s.pipeline_generation, generation);
    assert_eq!((s.mesh_count, s.buffer_count), (1, 3));
    let normals = if lit { 12 } else { 0 };
    assert_eq!(s.normal_capacity_per_slot, normals);
    assert_eq!(s.normal_upload_bytes, 0);
    assert_eq!((s.guard_bytes, s.logical_bytes), (384, 456 + normals));
    assert!(s.allocation_bytes >= s.logical_bytes && s.texture_allocation_bytes > 0);
    assert_eq!(
        r.character_live_allocation_counts_for_test().unwrap()["character"],
        4
    );
    assert_eq!((s.index_uploads, s.index_upload_bytes), (1, 12));
    assert_eq!((s.uv_uploads, s.uv_upload_bytes), (1, 24));
    assert_eq!((s.texture_uploads, s.texture_upload_bytes), (1, 4));
    assert_eq!(
        (s.position_frame_uploads, s.position_buffer_uploads),
        (draws, draws)
    );
    assert_eq!(s.position_upload_bytes, 36 * draws);
    assert_eq!((s.submitted_frames, s.completed_frames), (draws, draws));
    assert_eq!((s.submitted_draws, s.completed_draws), (draws, draws));
    assert_eq!(snap.meshes.len(), 1);
    let mesh = &snap.meshes[0];
    verify_guarded(
        &mesh.index.guarded_bytes,
        INDICES.map(u32::to_ne_bytes).as_flattened(),
    );
    verify_guarded(&snap.uv0.unwrap().guarded_bytes, UV.as_flattened());
    let bytes = points.map(|p| p.map(f32::to_ne_bytes));
    let mut payload = bytes.as_flattened().as_flattened().to_vec();
    payload.resize(payload.len() + normals as usize, 0);
    verify_guarded(&mesh.position.guarded_bytes, &payload);
}

fn reject_missing_inputs(r: &mut Renderer, handle: &CharacterHandle, dir: &Path) {
    let before = r.character_snapshot_for_test().unwrap();
    let live = r.character_live_allocation_counts_for_test().unwrap();
    let error = r.install_character(handle.plan().clone()).unwrap_err();
    assert_eq!(error.to_string(), "Lit character plan requires a texture");
    let report = r.character_candidate_report_for_test();
    assert!(!report.install_succeeded);
    assert_eq!(report.allocation_attempts, 0);

    // Differing positions would expose a write even without a submitted draw.
    let path = dir.join("rejected.png");
    let frame = handle.frame(2, &[&BENT], &[Affine::IDENTITY]).unwrap();
    let rejected = r.draw_with_character(None, Vec3::Z * 5., Vec3::ZERO, Some(&path), &frame);
    assert_eq!(
        rejected.err().expect("missing light accepted").to_string(),
        "lit character frame requires surface light"
    );
    assert!(!path.exists());
    assert_eq!(r.character_installations(), 1);
    assert_eq!(r.character_stats(), before.stats);
    assert_eq!(r.character_live_allocation_counts_for_test().unwrap(), live);
    assert_eq!(r.character_snapshot_for_test().unwrap(), before);
}

fn phases() -> impl Iterator<Item = Case> {
    let repeat = Case {
        name: "recreated",
        ..cases()[0]
    };
    cases().into_iter().chain([repeat, unlit()])
}

// The item and body both use local indices 0..3. Only the body should
// react when its normals are flipped. The held triangle stays plane-lit.
fn check_rigid_light(r: &mut Renderer, dir: &Path) {
    let mut plan = CharacterPlan::new_lit_surface(
        GENERATION,
        &[CharacterMeshInput {
            vertex_count: 6,
            indices: &[0, 1, 2, 0, 1, 2],
            tint: TINT,
        }],
    )
    .unwrap();
    plan.set_normal_count(3).unwrap();
    plan.set_held_ranges(&[[3, 3]]).unwrap();
    let uv = [0.5_f32.to_ne_bytes(); 12];
    let input = CharacterSurfaceInput {
        uv0_native_bytes: uv.as_flattened(),
        ..texture()
    };
    let handle = r.install_textured_character(Arc::new(plan), input).unwrap();
    let mut points = [[0.; 3]; 6];
    for (tri, center) in points.as_chunks_mut::<3>().0.iter_mut().zip([-0.7, 0.7]) {
        tri.copy_from_slice(&FLAT.map(|[x, y, z]| [center + 0.5 * x, y, z]));
    }
    let streams = [points.as_slice()];
    let mut captures = Vec::new();
    for (i, z) in [127, -127].into_iter().enumerate() {
        let normals = [[0, 0, z, 0]; 3];
        let frame = handle
            .frame(i as u64 + 1, &streams, &[Affine::IDENTITY])
            .unwrap()
            .with_surface_light([0., 0., 1., 0.25])
            .unwrap()
            .with_normals(&normals)
            .unwrap()
            .with_held(Some(0))
            .unwrap();
        let path = dir.join(format!("held-light-{i}.png"));
        let outcome = r
            .draw_with_character(None, Vec3::Z * 3., Vec3::ZERO, Some(&path), &frame)
            .unwrap();
        assert!(outcome.presented && !outcome.needs_recreate);
        r.finish_character().unwrap();
        captures.push(read_capture(&path).1);
    }
    // Count changed rows separately on the body (left) and held item (right).
    let half = EXTENT[0] as usize * 2;
    let mut changed = [0; 2];
    let mut item_visible = false;
    for (a, b) in captures[0]
        .chunks_exact(half * 2)
        .zip(captures[1].chunks_exact(half * 2))
    {
        for (i, (x, y)) in a.chunks_exact(half).zip(b.chunks_exact(half)).enumerate() {
            changed[i] += usize::from(x != y);
        }
        item_visible |= a[half..]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] > 150 && pixel[1] < 140 && pixel[2] < 30);
    }
    assert!(item_visible && changed[0] > 4);
    assert_eq!(changed[1], 0, "body normals leaked into the held draw");
    r.remove_character().unwrap();
}

fn exercise(dir: &Path, backend: &str) {
    let (mut events, mut window, mut r) = validated_renderer(backend);
    let device = r.character_device_for_test();
    let initial = r.character_live_allocation_counts_for_test().unwrap();
    assert_eq!(initial["character"], 0);
    let lit = Arc::new(CharacterPlan::new_lit_surface(GENERATION, &[mesh()]).unwrap());
    let mut handle = r.install_textured_character(lit, texture()).unwrap();
    let mut frames = Vec::new();
    let mut draws = 0;
    let mut pipeline = 1;
    for case in phases() {
        events.pump_app_events(Some(Duration::ZERO), &mut window);
        let unlit = case.name == "unlit";
        if unlit {
            let plain = Arc::new(CharacterPlan::new(GENERATION, &[mesh()]).unwrap());
            handle = r.install_textured_character(plain, texture()).unwrap();
            draws = 0;
            pipeline = 1;
        } else if case.name == "recreated" {
            recreate(&mut r, window.0.as_ref().unwrap());
            pipeline = 2;
        }
        let positions = [case.points.as_slice()];
        let rotation = Quat::from_rotation_y(-case.yaw).to_array();
        let models = [Affine::from_trs([0.; 3], rotation, [1.; 3]).unwrap()];
        draws += 1;
        let mut frame = handle.frame(draws, &positions, &models).unwrap();
        if !unlit {
            let light = SurfaceLight::new(case.toward, case.ambient).unwrap();
            frame = frame
                .with_surface_light(light.for_yaw(case.yaw).unwrap())
                .unwrap();
        }
        let path = dir.join(format!("{}.png", case.name));
        assert!(!path.exists());
        let outcome = r
            .draw_with_character(None, Vec3::Z * case.eye_z, Vec3::ZERO, Some(&path), &frame)
            .unwrap();
        assert!(
            outcome.presented && !outcome.needs_recreate,
            "{}",
            case.name
        );
        r.finish_character().unwrap();
        assert_eq!(r.character_installations(), if unlit { 2 } else { 1 });
        resident(&mut r, case.points, draws, pipeline, !unlit);
        frames.push(json!({"phase":case.name, "comparison":inspect(dir,case),
            "stats":r.character_stats(), "installations":r.character_installations(), "swapchain_builds":r.swapchain_builds()}));
        if draws == 1 && !unlit {
            reject_missing_inputs(&mut r, &handle, dir);
        }
    }
    r.remove_character().unwrap();
    assert_eq!(r.character_stats(), Default::default());
    assert_eq!(
        r.character_live_allocation_counts_for_test().unwrap(),
        initial
    );
    check_rigid_light(&mut r, dir);
    drop(r);
    drop(window);
    drop(events);
    let teardown = validation();
    assert_eq!(teardown, [0; 3]);
    serde_json::to_writer_pretty(
        File::create_new(dir.join("receipt.json")).unwrap(),
        &json!({"task":"GPU-031", "backend":backend, "device":device, "extent":EXTENT,
               "frames":frames, "validation_after_drop":{"errors":teardown[0], "warnings":teardown[1], "losses":teardown[2]}}),
    ).unwrap();
}

fn verify_receipt(dir: &Path, backend: &str) {
    let report: Value = serde_json::from_slice(&read_bounded(&dir.join("receipt.json"))).unwrap();
    assert_eq!(report["task"], "GPU-031");
    assert_eq!(report["backend"], backend);
    assert_eq!(
        report["validation_after_drop"],
        json!({"errors":0,"warnings":0,"losses":0})
    );
    let frames = report["frames"].as_array().unwrap();
    assert_eq!(frames.len(), cases().len() + 2);
    for (frame, case) in frames.iter().zip(phases()) {
        assert_eq!(frame["phase"], case.name);
        assert_eq!(frame["comparison"], inspect(dir, case));
    }
    assert_eq!(
        frames[0]["comparison"]["rgba_sha256"],
        frames[cases().len()]["comparison"]["rgba_sha256"]
    );
    assert!(!dir.join("rejected.png").exists());
}

#[test]
#[ignore = "GPU031_BACKEND=rtx or swiftshader, sync validation, tools/dev.ps1 -Agent 3 -Gpu"]
fn lights_deformed_surface() {
    let test = format!(
        "{}::lights_deformed_surface",
        module_path!().split_once("::").unwrap().1
    );
    supervise("GPU031", &test, exercise, verify_receipt);
}

#[test]
fn required_normal_prefix_is_checked_before_upload() {
    let mut plan = CharacterPlan::new_lit_surface(GENERATION, &[mesh()]).unwrap();
    assert!(plan.set_normal_count(4).is_err());
    plan.set_normal_count(3).unwrap();
    let h = CharacterHandle::installed(Arc::new(plan));
    let frame = || {
        h.frame(1, &[&FLAT], &[Affine::IDENTITY])
            .unwrap()
            .with_surface_light([0., 0., 1., 0.5])
            .unwrap()
    };
    assert!(frame().validate_for(&h, &Mat4::IDENTITY).is_err());
    assert!(frame().with_normals(&[[0; 4]; 2]).is_err());
    frame()
        .with_normals(&[[0, 0, 127, 0]; 3])
        .unwrap()
        .validate_for(&h, &Mat4::IDENTITY)
        .unwrap();
}
