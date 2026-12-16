use super::*;
use crate::{
    character_capture::look_pose::LookInput,
    character_cpu::{
        self, CaptureMesh, ClipFile,
        bridge::{MeshOutput, fixtures::fixture, select_for_ground},
    },
};
use native_engine::PlayerStance;
use serde_json::{Value, json};
use std::path::PathBuf;

const IDLE: [f32; 7] = [1., 0., 0., 0., 0., 0., 0.];

fn state(stance: PlayerStance, degrees: f32) -> LookState {
    let mut look = LookState::default();
    look.force(LookInput {
        stance,
        pitch_radians: degrees.to_radians(),
        lean: 0.,
        left_handed: false,
    })
    .unwrap();
    look
}

fn player(mesh: &CaptureMesh) -> &Player {
    let MeshOutput::Ground(player) = &mesh.output else {
        panic!("missing ground pose")
    };
    player
}

fn world(mesh: &CaptureMesh, node: usize) -> Mat4 {
    let pose = player(mesh).candidate.instance.frame().unwrap();
    Mat4::from_cols_array(&pose.pose().world(node).unwrap().to_cols())
}

fn rig(parent_scale: [f32; 3], spine_x: f32) -> CaptureMesh {
    let mut input = fixture();
    for index in 4..6 {
        let mut joint = input.nodes[0].clone();
        joint.transform.path_id += index;
        joint.owner.path_id += index;
        input.nodes.push(joint);
    }
    // Static shoulders 0,1 and skull 2 share spine 3. Node 4 is its moving parent.
    for (i, joint) in input.nodes.iter_mut().enumerate() {
        joint.parent = [Some(3), Some(3), Some(3), Some(4), Some(5), None][i];
        joint.rotation_bits = [0, 0, 0, 1_f32.to_bits()];
        joint.scale_bits = [1_f32.to_bits(); 3];
        joint.translation_bits = [0; 3];
    }
    input.nodes[0].translation_bits = [(-1_f32).to_bits(), 0, 0];
    input.nodes[1].translation_bits = [1_f32.to_bits(), 0, 0];
    input.nodes[2].translation_bits = [0, 1_f32.to_bits(), 0];
    input.nodes[4].scale_bits = parent_scale.map(f32::to_bits);
    let cache = PositionOnlyCharacterCache::try_new(input).unwrap();
    let clip = |playback: &str, tracks: Value| {
        serde_json::to_vec(&json!({
            "schema":1,"generation":character_cpu::hex(cache.generation()),
            "duration_ticks":8,"playback":playback,"tracks":tracks
        }))
        .unwrap()
    };
    let ground = clip(
        "loop",
        json!([
            {"node":0,"channel":"tx","keys":[[0,0,0,0],[8,0,0,0]]},
            {"node":1,"channel":"tx","keys":[[0,0,0,0],[8,0,0,0]]},
            {"node":2,"channel":"tx","keys":[[0,0,0,0],[8,0,0,0]]},
            {"node":3,"channel":"rx","keys":[[0,spine_x,0,0],[8,spine_x,0,0]]},
            {"node":4,"channel":"ry","keys":[[0,0,0,0],[4,20,0,0],[8,0,0,0]]}
        ]),
    );
    let salute = clip(
        "once",
        json!([
            {"node":1,"channel":"ty","keys":[[0,1,0,0],[8,1,0,0]]}
        ]),
    );
    let cycles = vec![ground; 7];
    let mut mesh = select_for_ground(&cache, 5, 0, &cycles).unwrap();
    let MeshOutput::Ground(p) = &mut mesh.output else {
        unreachable!()
    };
    let mask: &[bool] = &[false, true, false, false, false, false];
    p.bind_gestures(&cache, [&salute, &salute], [mask, mask])
        .unwrap();
    mesh
}

#[test]
fn fresh_ancestor_rotation_both_shoulders_and_reset_are_deterministic() {
    let mut mesh = rig([1., 1. - f32::EPSILON, 1.], 0.);
    let look = state(PlayerStance::Crouch, 30.);
    assert!(mesh.set_look(look).is_err());
    mesh.install_look([0, 1, 2]).unwrap();
    mesh.set_look(look).unwrap();
    for roots in [[0, 0, 2], [0, 1, 3], [0, 1, 255]] {
        assert!(mesh.install_look(roots).is_err());
    }
    mesh.sample_ground(4, 1., IDLE).unwrap();
    let plain = player(&mesh).definition.locals.clone();
    let expected = Quat::from_rotation_y(50_f32.to_radians()) * Vec3::NEG_Z * 0.1;
    let applied = player(&mesh).last.look.unwrap();
    assert!(Vec3::from_array(applied.skull_shift_world).abs_diff_eq(expected, 1e-6));
    let base = mesh.positions().unwrap().to_vec();
    mesh.sample_gesture(4, 1., IDLE, (1, 1, 1.)).unwrap();
    let revised = mesh.revision().unwrap();
    let raised = player(&mesh).definition.locals.clone();
    assert!(player(&mesh).last.look.unwrap().following);
    assert_ne!(plain[0], raised[0]);
    assert_ne!(plain[1], raised[1]);
    assert_eq!(plain[2..], raised[2..]);
    mesh.sample_gesture(4, 1., IDLE, (1, 1, 1.)).unwrap();
    assert_eq!(mesh.revision().unwrap(), revised);
    mesh.sample_ground(4, 1., IDLE).unwrap();
    assert_eq!(player(&mesh).definition.locals, plain);
    assert_eq!(mesh.positions().unwrap(), base);
    mesh.set_look(LookState::default()).unwrap();
    mesh.sample_ground(4, 1., IDLE).unwrap();
    assert_eq!(player(&mesh).definition.locals[3], Affine::IDENTITY);
}

#[test]
fn unsupported_follow_keeps_the_ordinary_look_and_right_hand_gesture() {
    for (scale, x) in [([-2., 1., -3.], 0.), ([1.; 3], 90.)] {
        let mut mesh = rig(scale, x);
        mesh.install_look([0, 1, 2]).unwrap();
        mesh.set_look(state(PlayerStance::Stand, 0.)).unwrap();
        mesh.sample_ground(4, 1., IDLE).unwrap();
        let base = world(&mesh, 2).w_axis.truncate();
        mesh.set_look(state(PlayerStance::Prone, 0.)).unwrap();
        mesh.sample_gesture(4, 1., IDLE, (1, 1, 1.)).unwrap();
        let applied = player(&mesh).last.look.unwrap();
        assert!(applied.ordinary_fallback && !applied.following);
        let shift = world(&mesh, 2).w_axis.truncate() - base;
        assert!(shift.abs_diff_eq(Vec3::from_array(applied.skull_shift_world), 1e-6));
        assert!((shift.length() - 0.2).abs() < 1e-6);
        assert_eq!(player(&mesh).definition.locals[1].to_cols()[13], 1.);
    }
}

fn pinned(name: &str, limit: usize) -> (PathBuf, Value) {
    let path = PathBuf::from(std::env::var_os(format!("UNTURNED_{name}")).unwrap());
    let prefix = name.strip_suffix("_PREVIEW").unwrap_or(name);
    let digest = character_cpu::parse_generation(
        &std::env::var(format!("UNTURNED_{prefix}_SHA256")).unwrap(),
    )
    .unwrap();
    let bytes = character_cpu::read_input(&path, "look probe", limit, Some(digest)).unwrap();
    (path, serde_json::from_slice(&bytes).unwrap())
}

fn point(value: &Value) -> Vec3 {
    Vec3::from_array(serde_json::from_value(value.clone()).unwrap())
}

#[test]
#[ignore = "requires pinned gesture preview and local CONTENT-036 reference"]
fn compare_with_native_look_reference() {
    let (path, desc) = pinned("GROUND_PREVIEW", 4096);
    let (_, reference) = pinned("LOOK_REFERENCE", 1024 * 1024);
    let dir = path.parent().unwrap();
    assert_eq!(desc["generation"], reference["generation"]);
    let key = |v: &Value| character_cpu::parse_generation(v.as_str().unwrap()).unwrap();
    let cache =
        character_cpu::load(&dir.join("positions.bin"), Some(key(&desc["generation"]))).unwrap();
    let roots: [u8; 3] = serde_json::from_value(desc["gesture_roots"].clone()).unwrap();
    let names = [
        "idle",
        "walk",
        "run",
        "crouch_idle",
        "crouch_move",
        "prone_idle",
        "prone_move",
    ];
    let clips = names.map(|name| ClipFile {
        path: dir.join(format!("{name}.json")),
        sha256: Some(key(&desc[format!("{name}_sha256")])),
    });
    let mut count = 0;
    let mut worst = 0_f32;
    for ordinal in 0..2 {
        let mut mesh = character_cpu::prepare_ground(&cache, 0, ordinal, &clips).unwrap();
        mesh.install_look(roots).unwrap();
        let spine = cache.data().nodes[usize::from(roots[2])].parent.unwrap() as usize;
        for row in reference["rows"].as_array().unwrap() {
            let slot = names.iter().position(|name| row["clip"] == *name).unwrap();
            let stance = match slot {
                0..=2 => PlayerStance::Stand,
                3 | 4 => PlayerStance::Crouch,
                _ => PlayerStance::Prone,
            };
            let tick = row["tick"].as_u64().unwrap();
            let mut weights = [0.; 7];
            weights[slot] = 1.;
            for pose in row["poses"].as_array().unwrap() {
                let pitch = pose["pitch_up_deg"].as_f64().unwrap() as f32;
                mesh.set_look(state(stance, pitch)).unwrap();
                mesh.sample_ground(tick, 1., weights).unwrap();
                let mut check = |p: Vec3, q: Vec3| {
                    let error = p.distance(q);
                    assert!(
                        error < 2e-5,
                        "mesh {ordinal} slot {slot} tick {tick} pitch {pitch}: {p:?} vs {q:?}"
                    );
                    worst = worst.max(error);
                };
                for (name, node) in [("Spine", spine), ("Skull", usize::from(roots[2]))] {
                    let actual = world(&mesh, node);
                    let expected = &pose["native"][name];
                    check(actual.w_axis.truncate(), point(&expected["world_t"]));
                    for col in 0..3 {
                        let column = std::array::from_fn(|r: usize| {
                            expected["world_linear"][r][col].as_f64().unwrap() as f32
                        });
                        check(actual.col(col).truncate(), Vec3::from_array(column));
                    }
                }
                let mut low = Vec3::splat(f32::INFINITY);
                let mut high = Vec3::splat(f32::NEG_INFINITY);
                for &p in mesh.positions().unwrap() {
                    low = low.min(Vec3::from_array(p));
                    high = high.max(Vec3::from_array(p));
                }
                let bounds = &pose["meshes"][ordinal]["native_bounds"];
                check(low, point(&bounds["min"]));
                check(high, point(&bounds["max"]));
                count += 1;
            }
        }
    }
    assert_eq!(count, 84);
    println!("look_reference poses={count} max_column_or_bounds_error={worst}");
}
