//! Synthetic report/serialization checks only. These private test constructors
//! do not admit source objects or replace the production layout/selection gate.
use super::*;
use crate::bundle::character::hierarchy::BoneNode;
use std::io::Write;

fn identity(path: i64, class_id: i32) -> CharacterIdentity {
    CharacterIdentity {
        serialized_file: "fixture.assets".into(),
        path_id: path.to_string(),
        class_id,
        object_bytes: 128,
        object_sha256: format!("{:064x}", path.unsigned_abs()),
    }
}
fn graph() -> Vec<BoneNode> {
    let node = |index: usize, parent, children, name: &str| BoneNode {
        game_object: identity(100 + index as i64, 1),
        transform: identity(200 + index as i64, 4),
        name: name.into(),
        parent,
        child_ordinal: 0,
        children,
        local_position: [index as f32, 2.0, 3.0],
        local_rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
        local_scale: [1.0; 3],
    };
    vec![
        node(0, None, vec![1], "Prefab"),
        node(1, Some(0), vec![2], "AnimationOwner"),
        node(2, Some(1), vec![3], "Hips"),
        node(3, Some(2), vec![], "Leg"),
    ]
}
fn synthetic_import(path: &[u8]) -> CharacterCurvesImport {
    let nodes = graph();
    let generation = root_bone::joins::graph_fingerprint(&nodes).unwrap();
    let component = identity(300, 111);
    let owner_go = nodes[1].game_object.clone();
    let owner_tf = nodes[1].transform.clone();
    let (payload, _) = keys::fixtures::fixture_with_path(path);
    let file = keys::fixtures::file(&payload);
    let typed = read_animation_clip(&file, 0, keys::typed_limits()).unwrap();
    let mut retained = keys::RetainBudget::new(keys::RetainLimits::default()).unwrap();
    let raw = keys::capture_clip(&typed, &mut retained).unwrap();
    drop(typed);
    let mut budget = bindings::BindingBudget::new(bindings::BindingLimits::default()).unwrap();
    let paths = raw.curve_paths().collect::<Vec<_>>();
    let bound = bindings::bind_curves(
        &nodes,
        bindings::BindingOwnerInput {
            component: &component,
            node: 1,
            game_object: &owner_go,
            transform: &owner_tf,
            graph_fingerprint: &generation,
        },
        &paths,
        &mut budget,
    )
    .unwrap();
    drop(paths);
    let source = CharacterIdentity {
        serialized_file: "fixture.assets".into(),
        path_id: "7".into(),
        class_id: 74,
        object_bytes: payload.len() as u64,
        object_sha256: format!("{:x}", Sha256::digest(&payload)),
    };
    let selection = selection::AnimationSelection {
        component,
        game_object: owner_go,
        transform: owner_tf,
        component_owner: selection::RawClipReference {
            file_id: 0,
            path_id: "101".into(),
        },
        enabled_raw: 1,
        default_clip: selection::RawClipReference {
            file_id: 0,
            path_id: "7".into(),
        },
        list_count: 1,
        trailing_bytes: 0,
        clips: vec![selection::SelectedClip {
            ordinal: 0,
            raw: selection::RawClipReference {
                file_id: 0,
                path_id: "7".into(),
            },
            source,
            key: (0, 7),
        }],
    };
    let layout = layout::LayoutReference {
        source: crate::cache::SourceFile {
            path: "synthetic-layout-reference".into(),
            bytes: 1,
            sha256: "f".repeat(64),
        },
        sources_verified_unchanged: true,
        serialized_file: "synthetic-reference".into(),
        witness_path_id: "9".into(),
        unity_version: "2022.3.62f3".into(),
        serialized_version: 22,
        endianness: 0,
        target_platform: 19,
        old_type_hash: "b4377c9ecdec903d985ce3c669308faa".into(),
        node_count: 529,
        fingerprint: "e".repeat(64),
    };
    let character = CharacterAudit {
        schema: 1,
        sdk_revision: "synthetic",
        source_version: "synthetic-fixture",
        selection: "handwritten report fixture",
        resource_path: "synthetic-prefab",
        sources: vec![crate::cache::SourceFile {
            path: "synthetic-class74-object.bin".into(),
            bytes: payload.len() as u64,
            sha256: format!("{:x}", Sha256::digest(&payload)),
        }],
        sources_verified_unchanged: true,
        nodes,
        skins: vec![],
        animations: vec![],
        clips: vec![],
        blockers: vec!["ONLY_LEGACY_LIMITATION_NOT_EMBEDDED".into()],
        space: "raw fixture TRS",
        payload_source_bytes: 0,
        hashed_object_bytes: 0,
    };
    let legacy = root_bone::CharacterBindingsAudit {
        schema: 1,
        original: CharacterMeshPreflightAudit {
            schema: 1,
            layout_provenance: "fixture",
            character,
            mesh_preflights: vec![],
            preflight_source_bytes: 0,
        },
        root_bones: root_bone::RootBoneAudit {
            schema: 1,
            graph_fingerprint: generation.clone(),
            layout: None,
            bindings: vec![],
            companion_hashed_object_bytes: 0,
            companion_payload_bytes: 0,
            limitations: vec!["synthetic legacy limitation".into()],
        },
    };
    let capture = Capture {
        layout,
        selection,
        generation,
        raw: vec![raw],
        clips: vec![ClipCaptureMetadata {
            ordinal: 0,
            object_byte_start: file.objects[0].byte_start,
            object_bytes: payload.len() as u64,
            bindings: bound,
        }],
        counters: CaptureCounters {
            metadata_hashed_object_bytes: 0,
            metadata_scene_read_bytes: 0,
            selection_preflight: layout::GateBudget::default(),
            numeric_gate: layout::GateBudget::default(),
            numeric_parser_calls: 1,
            legacy_selected_clip_reads: 0,
            packet_materialize_calls: 0,
            packet_decoder_calls: 0,
            evaluator_calls: 0,
            retained: retained.usage(),
            binding: budget.usage(),
        },
    };
    finish(legacy, capture).unwrap()
}
fn canonical(value: &impl Serialize) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(value).unwrap();
    bytes.push(b'\n');
    bytes
}
fn assert_no_numeric_payload(value: &serde_json::Value) {
    const FORBIDDEN: &[&str] = &[
        "time_bits",
        "value_bits",
        "in_slope_bits",
        "out_slope_bits",
        "in_weight_bits",
        "out_weight_bits",
        "keyframes",
        "local_position",
        "local_rotation_xyzw",
        "local_scale",
        "bind_poses",
        "mesh_preflights",
        "root_bones",
        "payload_source_bytes",
    ];
    match value {
        serde_json::Value::Object(fields) => {
            for (name, value) in fields {
                assert!(
                    !FORBIDDEN.contains(&name.as_str()),
                    "numeric field{name} leaked"
                );
                assert_no_numeric_payload(value);
            }
        }
        serde_json::Value::Array(values) => {
            for value in values {
                assert_no_numeric_payload(value);
            }
        }
        _ => {}
    }
}

#[test]
fn actual_borrowed_report_has_source_metadata_paths_and_exact_targets_without_numeric_arrays() {
    let result = synthetic_import(b"Hips/Leg");
    let before = result.keys()[0].summary().fingerprint.clone();
    let retained = result.counters().retained;
    let bytes = serde_json::to_vec_pretty(&result.report()).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["schema"], 1);
    assert_eq!(value["clips"][0]["observed_name"], "FixtureClip");
    assert_eq!(value["clips"][0]["summary"]["curves"], 3);
    assert_eq!(value["clips"][0]["summary"]["keys"], 3);
    assert_eq!(value["clips"][0]["paths"].as_array().unwrap().len(), 3);
    for (index, group) in ["quaternion", "position", "scale"].iter().enumerate() {
        assert_eq!(value["clips"][0]["paths"][index]["group"], *group);
        assert_eq!(value["clips"][0]["paths"][index]["ordinal"], 0);
        assert_eq!(
            value["clips"][0]["paths"][index]["decoded_source_path"],
            "Hips/Leg"
        );
        let binding = &value["clips"][0]["binding_context"]["bindings"][index];
        assert_eq!(binding["status"], "resolved");
        assert_eq!(binding["target_node"], 3);
        assert_eq!(binding["target"]["path_id"], "203");
        assert_eq!(binding["target"]["class_id"], 4);
        assert_eq!(
            binding["target"]["object_sha256"],
            result.legacy().original.character.nodes[3]
                .transform
                .object_sha256
        );
    }
    assert_eq!(value["clips"][0]["binding_context"]["owner_node"], 1);
    assert!(value.get("original").is_none());
    assert!(value.get("legacy").is_none());
    assert_no_numeric_payload(&value);
    assert!(
        !String::from_utf8(bytes)
            .unwrap()
            .contains("ONLY_LEGACY_LIMITATION_NOT_EMBEDDED")
    );
    assert_eq!(result.keys()[0].summary().fingerprint, before);
    assert_eq!(result.counters().retained, retained);
    // Raw source records remain accessible and independent of report scope.
    assert_eq!(
        result.keys()[0].quaternion()[0].keys()[0].in_slope_bits()[0],
        0x7f80_0000
    );
}

#[test]
fn all_three_legacy_fingerprints_match_typed_pretty_json_with_exactly_one_newline() {
    let result = synthetic_import(b"Hips/Leg");
    let legacy = result.legacy();
    for (actual, expected) in [
        (
            &result.compatibility().c008,
            canonical(&legacy.original.character),
        ),
        (&result.compatibility().c009, canonical(&legacy.original)),
        (&result.compatibility().c010, canonical(legacy)),
    ] {
        assert_eq!(actual.bytes, expected.len() as u64);
        assert_eq!(actual.sha256, format!("{:x}", Sha256::digest(&expected)));
        assert!(expected.ends_with(b"\n"));
        assert!(!expected.ends_with(b"\n\n"));
        assert_ne!(
            actual.sha256,
            format!("{:x}", Sha256::digest(&expected[..expected.len() - 1]))
        );
        let mut double = expected;
        double.push(b'\n');
        assert_ne!(actual.sha256, format!("{:x}", Sha256::digest(&double)));
    }
    assert_ne!(
        result.compatibility().c008.sha256,
        result.compatibility().c009.sha256
    );
    assert_ne!(
        result.compatibility().c009.sha256,
        result.compatibility().c010.sha256
    );
}

#[test]
fn sinks_refuse_at_exact_caps_before_counter_or_hash_mutation_without_large_allocations() {
    let mut metadata = MetadataSink(2 * 1024 * 1024 - 1);
    assert_eq!(metadata.write(b"x").unwrap(), 1);
    assert_eq!(metadata.0, 2 * 1024 * 1024);
    assert!(metadata.write(b"y").is_err());
    assert_eq!(metadata.0, 2 * 1024 * 1024);
    assert_eq!(metadata.write(b"").unwrap(), 0);
    let mut overflow = MetadataSink(usize::MAX);
    assert!(overflow.write(b"x").is_err());
    assert_eq!(overflow.0, usize::MAX);
    let mut initial = Sha256::new();
    initial.update(b"prefix");
    let mut fingerprint = FingerprintSink {
        bytes: 32 * 1024 * 1024 - 1,
        hash: initial,
    };
    assert_eq!(fingerprint.write(b"x").unwrap(), 1);
    assert_eq!(fingerprint.bytes, 32 * 1024 * 1024);
    assert_eq!(
        format!("{:x}", fingerprint.hash.clone().finalize()),
        format!("{:x}", Sha256::digest(b"prefixx"))
    );
    let before = format!("{:x}", fingerprint.hash.clone().finalize());
    assert!(fingerprint.write(b"must-not-be-hashed").is_err());
    assert_eq!(fingerprint.bytes, 32 * 1024 * 1024);
    assert_eq!(format!("{:x}", fingerprint.hash.clone().finalize()), before);
    let mut overflow = FingerprintSink {
        bytes: u64::MAX,
        hash: Sha256::new(),
    };
    let before = format!("{:x}", overflow.hash.clone().finalize());
    assert!(overflow.write(b"x").is_err());
    assert_eq!(overflow.bytes, u64::MAX);
    assert_eq!(format!("{:x}", overflow.hash.finalize()), before);
}

#[test]
fn report_is_repeatable_and_missing_bindings_keep_paths_without_fabricated_targets() {
    let a = synthetic_import(b"Hips/Leg");
    let b = synthetic_import(b"Hips/Leg");
    assert!(a.keys() == b.keys());
    assert_eq!(canonical(&a.report()), canonical(&b.report()));
    let missing = synthetic_import(b"Hips/Absent");
    let value = serde_json::to_value(missing.report()).unwrap();
    assert_eq!(
        value["clips"][0]["paths"][0]["decoded_source_path"],
        "Hips/Absent"
    );
    for binding in value["clips"][0]["binding_context"]["bindings"]
        .as_array()
        .unwrap()
    {
        assert_eq!(binding["status"], "missing");
        assert!(binding["target_node"].is_null());
        assert!(binding["target"].is_null());
    }
    assert_ne!(
        a.keys()[0].summary().fingerprint,
        missing.keys()[0].summary().fingerprint
    );
}
