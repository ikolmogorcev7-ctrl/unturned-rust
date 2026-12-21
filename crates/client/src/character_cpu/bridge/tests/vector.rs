use super::{clip::bits, rotation::reference, *};
use serde_json::{Value, json};

fn input(cache: &PositionOnlyCharacterCache) -> Value {
    let fixed = |kind: &str, value: [f32; 3]| {
        json!({"node":0, "kind":kind,
            "keys":[[0,value,[0,0,0],[0,0,0]], [8,value,[0,0,0],[0,0,0]]]})
    };
    json!({
        "schema":3, "generation":crate::character_cpu::hex(cache.generation()),
        "duration_ticks":8, "playback":"loop", "tracks":[],
        "vectors":[fixed("translation", [3.,-2.,4.]), fixed("scale", [2.,0.5,3.])]
    })
}

fn load(cache: &PositionOnlyCharacterCache, clip: &Value) -> Result<CaptureMesh> {
    select_for_clip(cache, 3, 0, &serde_json::to_vec(clip).unwrap(), None)
}

fn quarter_turn() -> Value {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let key = |t: u8| json!([t, [0, 0, s, s], [0, 0, 0, 0], [0, 0, 0, 0]]);
    json!({"node":0, "sign_mode":"preserve", "keys":[key(0),key(8)]})
}

#[test]
fn signed_rest_scale_local_turn_and_parent_space_offset_reach_the_vertices() {
    let mut data = world_fixture();
    let child = &mut data.nodes[0];
    child.parent = Some(1);
    child.scale_bits = [-2_f32, 4., 0.5].map(f32::to_bits);
    child.rotation_bits = [1_f32.to_bits(), 0, 0, 0];
    child.translation_bits = [1_f32, 2., -3.].map(f32::to_bits);
    let cache = checked(data);
    let mut clip = input(&cache);
    clip["tracks"] = json!([{"node":1,"channel":"rz","keys":[[0,90,0,0],[8,90,0,0]]}]);
    clip["rotations"] = json!([quarter_turn()]);
    let mesh = load(&cache, &clip).unwrap();
    // Vertex 1 goes through S(-4,2,1.5), Rz(90), Rx(180), T(4,0,7),
    // then the parent's Rz(90). Vertex 0 is 75% child and 25% parent.
    close(mesh.positions().unwrap()[1], [4., 3., 7.]);
    close(mesh.positions().unwrap()[0], [-3.5, 0.25, 7.875]);
    let report = mesh.pose_sample().unwrap();
    for (channel, value) in [
        ("translation", json!([3.0, -2.0, 4.0])),
        ("scale", json!([2.0, 0.5, 3.0])),
    ] {
        assert!(report["tracks"].as_array().unwrap().iter().any(|t| {
            t["node"] == 0 && t["channel"] == channel && t["value"] == value && t["keys"] == 2
        }));
    }
}

#[test]
fn zero_between_positive_keys_preserves_both_skins_and_report_until_retry() {
    let cache = checked(world_fixture());
    let mut clip = input(&cache);
    clip["playback"] = json!("once");
    // T.x = t and S.x = (1 - t/4)^2. Only the exact midpoint is singular.
    clip["vectors"][0]["keys"] = json!([
        [0, [0, 0, 0], [0, 0, 0], [1, 0, 0]],
        [8, [8, 0, 0], [1, 0, 0], [0, 0, 0]]
    ]);
    clip["vectors"][1]["keys"] = json!([
        [0, [1, 1, 1], [0, 0, 0], [-0.5, 0, 0]],
        [8, [1, 1, 1], [0.5, 0, 0], [0, 0, 0]]
    ]);
    let mut mesh = load(&cache, &clip).unwrap();
    mesh.sample_pose(3, 0.5).unwrap();
    close(mesh.positions().unwrap()[1], [2.359375, 0.5, 0.]);
    let snapshot = |m: &CaptureMesh| (bits(m), m.revision().unwrap(), m.pose_sample().unwrap());
    let before = snapshot(&mesh);
    for _ in 0..2 {
        assert!(mesh.sample_pose(4, 1.).is_err());
        assert_eq!(snapshot(&mesh), before);
    }
    mesh.sample_pose(6, 1.).unwrap();
    close(mesh.positions().unwrap()[1], [5.75, 0.5, 0.]);
    assert_eq!(mesh.pose_sample().unwrap()["time_ticks"], 6.);
}

#[test]
fn fade_to_and_from_scalar_translation_uses_unit_scale_for_missing_track() {
    let cache = checked(world_fixture());
    let mut clip = input(&cache);
    let xyz = serde_json::to_vec(&clip).unwrap();
    clip["schema"] = json!(1);
    clip.as_object_mut().unwrap().remove("vectors");
    clip["tracks"] = json!([{"node":0,"channel":"tx","keys":[[0,-4,0,0],[8,-4,0,0]]}]);
    let scalar = serde_json::to_vec(&clip).unwrap();
    let a = [-5., 0.5, 0.];
    let b = [1., -1.75, 4.];
    for (idle, walk, start, end) in [(&scalar, &xyz, a, b), (&xyz, &scalar, b, a)] {
        let mut mesh = select_for_clip(&cache, 3, 0, idle, Some(walk)).unwrap();
        close(mesh.positions().unwrap()[1], start);
        for _ in 0..8 {
            mesh.record_motion(true);
        }
        mesh.sample_pose(8, 0.5).unwrap();
        close(mesh.positions().unwrap()[1], [-2., -0.625, 2.]);
        for _ in 8..15 {
            mesh.record_motion(true);
        }
        mesh.sample_pose(15, 1.).unwrap();
        close(mesh.positions().unwrap()[1], end);
    }
}

#[test]
fn exact_joint_groups_share_a_node_but_reject_stale_parents_and_aliases() {
    let cache = checked(world_fixture());
    let mut clip = input(&cache);
    clip["rotations"] = json!([quarter_turn()]);
    let indexed = load(&cache, &clip).unwrap();
    let target = json!({"joint":reference(&cache,0), "parent":reference(&cache,3)});
    for list in ["vectors", "rotations"] {
        for track in clip[list].as_array_mut().unwrap() {
            track["node"] = target.clone();
        }
    }
    let named = load(&cache, &clip).unwrap();
    assert_eq!(bits(&named), bits(&indexed));
    for i in 0..2 {
        let mut bad = clip.clone();
        bad["vectors"][i]["node"]["parent"] = reference(&cache, 1);
        assert!(load(&cache, &bad).is_err());
        let mut bad = clip.clone();
        bad["vectors"][i]["node"]["joint"]["owner"]["path_id"] = json!(999);
        assert!(load(&cache, &bad).is_err());
        let mut bad = clip.clone();
        let mut alias = clip["vectors"][i].clone();
        alias["node"] = json!(0);
        bad["vectors"].as_array_mut().unwrap().push(alias);
        assert!(load(&cache, &bad).is_err());
    }
}

#[test]
fn vectors_require_schema_three_named_records_and_unambiguous_channels() {
    let cache = checked(world_fixture());
    let mut clip = input(&cache);
    clip["tracks"] = json!([{"node":1,"channel":"tx","keys":[[0,0,0,0],[8,0,0,0]]}]);
    assert!(load(&cache, &clip).is_ok());
    for schema in [1, 2] {
        let mut old = clip.clone();
        old["schema"] = json!(schema);
        if schema == 2 {
            old["rotations"] = json!([quarter_turn()]);
        }
        assert!(load(&cache, &old).is_err());
        old.as_object_mut().unwrap().remove("vectors");
        assert!(load(&cache, &old).is_ok());
    }
    for field in ["vectors", "tracks"] {
        let mut bad = clip.clone();
        bad.as_object_mut().unwrap().remove(field);
        assert!(load(&cache, &bad).is_err());
    }
    for list in [
        Value::Null,
        json!([]),
        json!([[0, "scale", clip["vectors"][1]["keys"]]]),
    ] {
        let mut bad = clip.clone();
        bad["vectors"] = list;
        assert!(load(&cache, &bad).is_err());
    }
    for (field, invalid) in [
        ("kind", json!("unknown")),
        ("kind", json!({"scale":null})),
        ("node", json!(3)),
    ] {
        let mut bad = clip.clone();
        bad["vectors"][1][field] = invalid;
        assert!(load(&cache, &bad).is_err());
    }
    clip["tracks"][0]["node"] = json!(0);
    for channel in ["tx", "ty", "tz"] {
        clip["tracks"][0]["channel"] = json!(channel);
        assert!(load(&cache, &clip).is_err());
    }
}
