use super::*;
use serde_json::{Value, json};

const I: [f32; 4] = [0., 0., 0., 1.];
const HALF: [f32; 4] = [0., 0., 1., 0.];
const S: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn rotation(mode: &str, values: &[[f32; 4]]) -> Value {
    let keys: Vec<_> = values
        .iter()
        .enumerate()
        .map(|(i, value)| {
            json!([
                8 * i / (values.len() - 1),
                value,
                [0, 0, 0, 0],
                [0, 0, 0, 0]
            ])
        })
        .collect();
    json!({"node":0, "sign_mode":mode, "keys":keys})
}

fn clip(cache: &PositionOnlyCharacterCache, rotation: Value) -> Value {
    json!({
        "schema":2, "generation":crate::character_cpu::hex(cache.generation()),
        "duration_ticks":8, "playback":"loop", "tracks":[], "rotations":[rotation]
    })
}

#[test]
fn full_turn_uses_signed_scale_then_local_delta_then_rest_orientation() {
    let mut data = world_fixture();
    data.nodes[0].rotation_bits = [1_f32.to_bits(), 0, 0, 0]; // Rx(180)
    data.nodes[0].scale_bits = [-2_f32, 3., 1.].map(f32::to_bits);
    let cache = checked(data);
    let keys = [
        I,
        [0., 0., -S, -S],
        HALF,
        [0., 0., S, -S],
        [0., 0., 0., -1.],
    ];
    let mut input = clip(&cache, rotation("shortest_arc", &keys));
    input["tracks"] = json!([{"node":0,"channel":"tz","keys":[[0,2,0,0],[8,2,0,0]]}]);
    let bytes = serde_json::to_vec(&input).unwrap();
    let mut mesh = select_for_clip(&cache, 3, 0, &bytes, None).unwrap();
    // Vertex 1 belongs entirely to joint 0. Scale maps it to (2,1.5,0).
    for (tick, expected) in [
        (0, [2., -1.5, 2.]),
        (2, [-1.5, -2., 2.]),
        (4, [-2., 1.5, 2.]),
        (6, [1.5, 2., 2.]),
        (8, [2., -1.5, 2.]),
    ] {
        mesh.sample_pose(tick, 1.).unwrap();
        close(mesh.positions().unwrap()[1], expected);
    }
    assert_eq!(mesh.pose_sample().unwrap()["time_ticks"], 0.);
}

#[test]
fn preserve_zero_midpoint_leaves_both_skins_and_clock_intact_then_recovers() {
    let cache = checked(world_fixture());
    let mut input = clip(&cache, rotation("preserve", &[I, [0., 0., 0., -1.]]));
    input["playback"] = json!("once");
    input["tracks"] = json!([{"node":0,"channel":"ty","keys":[[0,0,1,1],[8,8,1,1]]}]);
    let bytes = serde_json::to_vec(&input).unwrap();
    let mut mesh = select_for_clip(&cache, 3, 0, &bytes, None).unwrap();
    let snapshot = |mesh: &CaptureMesh| {
        let MeshOutput::Clip(player) = &mesh.output else {
            panic!("expected clip");
        };
        let skins: Vec<_> = player
            .candidate
            .outputs
            .iter()
            .map(|output| output.positions().unwrap().to_vec())
            .collect();
        assert_eq!(skins.len(), 2);
        (skins, mesh.revision().unwrap(), mesh.pose_sample().unwrap())
    };
    mesh.sample_pose(2, 1.).unwrap();
    close(mesh.positions().unwrap()[1], [-1., 2.5, 0.]);
    let before = snapshot(&mesh);
    // Opposite signs and zero derivatives give an undefined orientation at t=4.
    assert!(mesh.sample_pose(4, 1.).is_err());
    assert_eq!(snapshot(&mesh), before);
    mesh.sample_pose(6, 1.).unwrap();
    close(mesh.positions().unwrap()[1], [-1., 6.5, 0.]);
    assert_eq!(mesh.pose_sample().unwrap()["time_ticks"], 6.);
}

#[test]
fn idle_and_walk_can_mix_scalar_and_xyzw_on_the_same_joint_in_either_order() {
    let cache = checked(world_fixture());
    let xyzw = serde_json::to_vec(&clip(&cache, rotation("shortest_arc", &[HALF, HALF]))).unwrap();
    let scalar = serde_json::to_vec(&json!({
        "schema":1,"generation":crate::character_cpu::hex(cache.generation()),
        "duration_ticks":8,"playback":"loop",
        "tracks":[{"node":0,"channel":"rz","keys":[[0,-90,0,0],[8,-90,0,0]]}]
    }))
    .unwrap();
    let a = [0.5, 1., 0.];
    let b = [1., -0.5, 0.];
    let s = std::f64::consts::FRAC_1_SQRT_2;
    for (idle, walk, start, end) in [(&scalar, &xyzw, a, b), (&xyzw, &scalar, b, a)] {
        let mut mesh = select_for_clip(&cache, 3, 0, idle, Some(walk)).unwrap();
        close(mesh.positions().unwrap()[1], start);
        for _ in 0..8 {
            mesh.record_motion(true);
        }
        mesh.sample_pose(8, 0.5).unwrap();
        // Halfway along the short arc from -90 to +180 is -135 degrees.
        close(mesh.positions().unwrap()[1], [1.5 * s, 0.5 * s, 0.]);
        for _ in 8..15 {
            mesh.record_motion(true);
        }
        mesh.sample_pose(15, 1.).unwrap();
        close(mesh.positions().unwrap()[1], end);
    }
}

#[test]
fn reject_duplicate_rotations_euler_conflicts_and_reserved_root_before_playback() {
    let cache = checked(world_fixture());
    let q = rotation("shortest_arc", &[I, I]);
    let input = clip(&cache, q.clone());
    let accepts = |input: &Value| {
        let bytes = serde_json::to_vec(input).unwrap();
        select_for_clip(&cache, 3, 0, &bytes, None).is_ok()
    };
    assert!(accepts(&input));
    for channel in ["rx", "ry", "rz"] {
        let mut bad = input.clone();
        bad["tracks"] = json!([{"node":0,"channel":channel,"keys":[[0,0,0,0],[8,0,0,0]]}]);
        assert!(!accepts(&bad), "{channel}");
    }
    let mut duplicate = input.clone();
    duplicate["rotations"] = json!([q, q]);
    assert!(!accepts(&duplicate));
    let mut root = input;
    root["rotations"][0]["node"] = json!(3);
    assert!(!accepts(&root));
}

#[test]
fn schema_requires_named_rotation_inputs_and_rejects_old_schema_extensions() {
    let cache = checked(world_fixture());
    let q = rotation("shortest_arc", &[I, I]);
    let input = clip(&cache, q.clone());
    let bad = |obj: &Value| {
        let bytes = serde_json::to_vec(obj).unwrap();
        assert!(select_for_clip(&cache, 3, 0, &bytes, None).is_err());
    };
    for list in [
        json!([]),
        Value::Null,
        json!([[0, "shortest_arc", q["keys"]]]),
    ] {
        let mut obj = input.clone();
        obj["rotations"] = list;
        bad(&obj);
    }
    for mode in [json!("unknown"), json!({"preserve":null}), Value::Null] {
        let mut obj = input.clone();
        obj["rotations"][0]["sign_mode"] = mode;
        bad(&obj);
    }
    let mut legacy = input;
    legacy["schema"] = json!(1);
    legacy["tracks"] = json!([{"node":0,"channel":"tx","keys":[[0,0,0,0],[8,0,0,0]]}]);
    bad(&legacy);
    legacy["rotations"] = Value::Null;
    bad(&legacy);
}

pub(super) fn reference(cache: &PositionOnlyCharacterCache, index: usize) -> Value {
    let object = |id: &ObjectIdentity| {
        json!({
            "serialized_file":id.serialized_file, "path_id":id.path_id, "class_id":id.class_id,
            "object_bytes":id.object_bytes, "object_sha256":crate::character_cpu::hex(&id.object_sha256)
        })
    };
    let node = &cache.data().nodes[index];
    json!({"transform":object(&node.transform),"owner":object(&node.owner)})
}

#[test]
fn pinned_parent_and_joint_match_indices_and_ignore_palette_order() {
    for reversed in [false, true] {
        let mut data = world_fixture();
        if reversed {
            for skin in &mut data.skins {
                skin.palette_nodes.reverse();
                skin.bind_rows_bits.reverse();
                for slot in &mut skin.palette_slots {
                    *slot = 1 - *slot;
                }
            }
        }
        let cache = checked(data);
        let mut input = clip(&cache, rotation("shortest_arc", &[I, HALF, I]));
        let make = |obj: &Value| {
            select_for_clip(&cache, 3, 0, &serde_json::to_vec(obj).unwrap(), None).unwrap()
        };
        let other = rotation("preserve", &[I, [0., S, 0., S], I]);
        input["rotations"].as_array_mut().unwrap().insert(0, other);
        input["rotations"][0]["node"] = json!(1);
        let mut indexed = make(&input);
        input["rotations"][1]["node"] =
            json!({"joint":reference(&cache,0),"parent":reference(&cache,3)});
        let mut named = make(&input);
        for tick in [1, 4, 6, 8] {
            indexed.sample_pose(tick, 1.).unwrap();
            named.sample_pose(tick, 1.).unwrap();
            assert_eq!(indexed.positions().unwrap(), named.positions().unwrap());
            assert_eq!(indexed.pose_sample().unwrap(), named.pose_sample().unwrap());
        }
    }
}

#[test]
fn inconsistent_or_colliding_identity_never_falls_back_to_an_index() {
    let cache = checked(world_fixture());
    let mut input = clip(&cache, rotation("preserve", &[I, I]));
    let target = json!({"joint":reference(&cache,0),"parent":reference(&cache,3)});
    input["rotations"][0]["node"] = target;
    let reject = |obj: &Value| {
        assert!(select_for_clip(&cache, 3, 0, &serde_json::to_vec(obj).unwrap(), None).is_err())
    };
    for side in ["joint", "parent"] {
        for object in ["owner", "transform"] {
            for (field, wrong) in [
                ("serialized_file", json!("other.assets")),
                ("path_id", json!(999)),
                ("class_id", json!(123)),
                ("object_bytes", json!(0)),
                ("object_sha256", json!("0".repeat(64))),
                ("object_sha256", json!("wrong")),
            ] {
                let mut bad = input.clone();
                bad["rotations"][0]["node"][side][object][field] = wrong;
                reject(&bad);
            }
        }
    }
    let mut duplicate = input.clone();
    duplicate["rotations"]
        .as_array_mut()
        .unwrap()
        .push(rotation("shortest_arc", &[I, I]));
    reject(&duplicate);
    input["rotations"][0]["node"]["parent"] = reference(&cache, 1);
    reject(&input);
}
