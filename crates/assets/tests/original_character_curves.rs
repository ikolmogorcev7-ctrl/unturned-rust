#![cfg(feature = "import-bundles")]
//! Explicit CONTENT-011 original acceptance. Only metadata is published;
//! original bit arrays stay in immutable callable results outside Git.
use native_assets::bundle::character::curves::{
    CharacterCurvesImport, bindings::CurveBindingStatus, write_original_character_curves,
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

fn bounded(path: &Path, cap: u64) -> Vec<u8> {
    let file = File::open(path).expect("Explicit local baseline/report");
    assert!(file.metadata().unwrap().is_file() && file.metadata().unwrap().len() < cap);
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes).unwrap();
    assert!((bytes.len() as u64) < cap);
    bytes
}
fn canonical(value: &impl serde::Serialize) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(value).unwrap();
    bytes.push(b'\n');
    bytes
}
fn same(actual: &[u8], expected: &[u8], label: &str) {
    assert!(
        actual == expected,
        "{label}: actual {}B/SHA{:x}, expected {}B/SHA{:x}",
        actual.len(),
        Sha256::digest(actual),
        expected.len(),
        Sha256::digest(expected)
    );
}
fn source_acceptance(value: &CharacterCurvesImport, baselines: &[Vec<u8>; 3]) {
    let legacy = value.legacy();
    same(
        &canonical(&legacy.original.character),
        &baselines[0],
        "C008 canonical projection",
    );
    same(
        &canonical(&legacy.original),
        &baselines[1],
        "C009 canonical projection",
    );
    same(
        &canonical(legacy),
        &baselines[2],
        "C010 canonical projection",
    );
    let compatibility = value.compatibility();
    for (fingerprint, baseline) in [
        &compatibility.c008,
        &compatibility.c009,
        &compatibility.c010,
    ]
    .into_iter()
    .zip(baselines)
    {
        assert_eq!(fingerprint.bytes, baseline.len() as u64);
        assert_eq!(
            fingerprint.sha256,
            format!("{:x}", Sha256::digest(baseline))
        );
    }
    assert_eq!(legacy.original.character.nodes.len(), 30);
    assert!(legacy.original.character.sources_verified_unchanged);
    assert_eq!(
        value.graph_fingerprint(),
        "090ad801a1200d34f2a894bca09658f3e12b5f0ff206c581e6d1f0b34a577de0"
    );
    let selection = value.selection();
    assert_eq!(selection.component.path_id, "3480");
    assert_eq!(selection.component.class_id, 111);
    assert_eq!(selection.component.object_bytes, 380);
    assert_eq!(
        selection.component.object_sha256,
        "67cb6a4abb93088d40489a7f588e3385f2f4752dc48e15b76b6fa12f1141fe0e"
    );
    assert_eq!(selection.game_object.path_id, "2292");
    assert_eq!(selection.game_object.class_id, 1);
    assert_eq!(selection.transform.path_id, "2826");
    assert_eq!(selection.transform.class_id, 4);
    assert_eq!(selection.list_count, 28);
    assert_eq!(selection.clips.len(), 2);
    for (selected, (ordinal, path, bytes, sha)) in selection.clips.iter().zip([
        (
            0,
            "1953",
            43240,
            "8e446792fda63dc67f664b509abacd49cf0e95f20710c471b1b496d3fe8af7a8",
        ),
        (
            3,
            "1954",
            37256,
            "98a988d4e69f92fd4d157fd71f4e78db3bd27d8c9b56e7b154c35ed5698b1a74",
        ),
    ]) {
        assert_eq!(selected.ordinal, ordinal);
        assert_eq!(selected.raw.file_id, 0);
        assert_eq!(selected.raw.path_id, path);
        assert_eq!(selected.source.serialized_file, "resources.assets");
        assert_eq!(selected.source.class_id, 74);
        assert_eq!(selected.source.path_id, path);
        assert_eq!(selected.source.object_bytes, bytes);
        assert_eq!(selected.source.object_sha256, sha);
    }
    assert_eq!(value.keys().len(), 2);
    for (clip, (id, name, quat_keys, total_keys)) in value.keys().iter().zip([
        (1953, "Idle_Stand", 382usize, 450u64),
        (1954, "Move_Walk", 314, 382),
    ]) {
        assert_eq!(clip.path_id(), id);
        assert_eq!(clip.name(), name);
        assert_eq!(clip.quaternion().len(), 17);
        assert_eq!(clip.position().len(), 17);
        assert_eq!(clip.scale().len(), 17);
        assert_eq!(
            clip.quaternion()
                .iter()
                .map(|curve| curve.keys().len())
                .sum::<usize>(),
            quat_keys
        );
        assert_eq!(
            clip.position()
                .iter()
                .map(|curve| curve.keys().len())
                .sum::<usize>(),
            34
        );
        assert_eq!(
            clip.scale()
                .iter()
                .map(|curve| curve.keys().len())
                .sum::<usize>(),
            34
        );
        assert_eq!(clip.summary().curves, 51);
        assert_eq!(clip.summary().keys, total_keys);
        assert_eq!(clip.summary().sample_rate_bits, 30.0f32.to_bits());
        assert_eq!(clip.summary().wrap_mode, 2);
        assert!(
            clip.summary().legacy
                && !clip.summary().compressed
                && clip.summary().high_quality_curve
        );
        assert!(clip.summary().muscle_container_present);
        assert_eq!(
            clip.summary().evaluator_status,
            "not_assessed_no_evaluator_or_packet_decoder"
        );
        assert_eq!(clip.summary().fingerprint.len(), 64);
    }
    let expected = [
        4, 9, 12, 23, 26, 28, 13, 24, 27, 29, 14, 7, 10, 19, 8, 11, 20,
    ];
    for (clip, binding_report) in value.keys().iter().zip(value.bindings()) {
        assert_eq!(binding_report.owner_status, CurveBindingStatus::Resolved);
        assert_eq!(binding_report.owner_node, Some(1));
        assert_eq!(binding_report.graph_fingerprint, value.graph_fingerprint());
        assert_eq!(binding_report.bindings.len(), 51);
        for ((path, binding), &node) in clip
            .curve_paths()
            .zip(&binding_report.bindings)
            .zip(expected.iter().cycle())
        {
            assert_eq!(binding.status, CurveBindingStatus::Resolved);
            assert!(!binding.duplicate_same_group);
            assert_eq!(path.group, binding.group);
            assert_eq!(path.ordinal, binding.source_ordinal);
            assert_eq!(binding.target_node, Some(node));
            assert_eq!(
                binding.target.as_ref(),
                Some(&legacy.original.character.nodes[node].transform)
            );
            assert!(path.raw_path.is_ascii() && !path.raw_path.contains('\u{fffd}'));
        }
    }
    let counters = value.counters();
    assert_eq!(counters.selection_preflight.hashed_objects, 2);
    assert_eq!(counters.selection_preflight.hashed_bytes, 80496);
    assert_eq!(counters.numeric_gate.hashed_objects, 2);
    assert_eq!(counters.numeric_gate.hashed_bytes, 80496);
    assert_eq!(counters.numeric_parser_calls, 2);
    assert_eq!(counters.legacy_selected_clip_reads, 2);
    assert_eq!(counters.packet_materialize_calls, 0);
    assert_eq!(counters.packet_decoder_calls, 0);
    assert_eq!(counters.evaluator_calls, 0);
    assert_eq!(counters.retained.clips, 2);
    assert_eq!(counters.retained.curves, 102);
    assert_eq!(counters.retained.keys, 832);
    assert!(
        counters.retained.string_bytes <= 64 * 1024
            && counters.retained.representation_bytes <= 2 * 1024 * 1024
    );
    assert_eq!(counters.binding.curves, 102);
    assert!(counters.binding.work_units <= 65536);
    assert!(
        counters.metadata_scene_read_bytes > 0 && counters.metadata_scene_read_bytes <= 1024 * 1024
    );
    for (mesh, geometry) in legacy.original.mesh_preflights.iter().zip([
        "3faab38385093b294c5ab72f574f27071969106599125c3245fa97d77a7d6c52",
        "ec752fb1d5639844e52ac94272ed5552de562347802f8abffc0601c43d2737dc",
    ]) {
        assert!(mesh.exact_pin_guard_retained);
        assert_eq!(mesh.decoder_calls, 1);
        assert_eq!(mesh.geometry_sha256, geometry);
    }
}

#[test]
#[ignore = "Explicit original source + accepted C008/C009/C010 baselines + isolated lead/content wrapper"]
fn original_trs_keys_bindings_repeat_and_preserve_accepted_projections() {
    assert!(
        matches!(std::env::var("UNTURNED_AGENT_ID").as_deref(), Ok("1" | "2")),
        "Use own lead/content wrapper; do not spoof agent id"
    );
    let root = PathBuf::from(std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Explicit source"));
    let scratch = PathBuf::from(std::env::var_os("TEMP").expect("Use own tools/dev.ps1"));
    let outputs =
        PathBuf::from(std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("Own agent outputs"));
    let prefix =
        std::env::var("UNTURNED_CHARACTER_CURVES_PREFIX").expect("New explicit CONTENT011 prefix");
    assert!(
        !prefix.is_empty()
            && prefix.len() <= 128
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    );
    let baselines = [
        "UNTURNED_C008_BASELINE_REPORT",
        "UNTURNED_C009_BASELINE_REPORT",
        "UNTURNED_C010_BASELINE_REPORT",
    ]
    .map(|variable| {
        bounded(
            &PathBuf::from(std::env::var_os(variable).expect("Explicit accepted baseline")),
            1024 * 1024,
        )
    });
    let one = outputs.join(format!("{prefix}-v1.json"));
    let two = outputs.join(format!("{prefix}-v2.json"));
    assert!(
        !one.exists() && !two.exists(),
        "Use a fresh prefix; accepted reports remain intact"
    );
    let a = write_original_character_curves(&root, &scratch, &one).unwrap();
    let b = write_original_character_curves(&root, &scratch, &two).unwrap();
    source_acceptance(&a, &baselines);
    source_acceptance(&b, &baselines);
    for (left, right) in a.keys().iter().zip(b.keys()) {
        // Avoid assert_eq! on raw data: failures must never dump original keys.
        assert!(
            left == right,
            "Authored key bits/options/modes/order differ for clip{}; digests{} / {}",
            left.path_id(),
            left.summary().fingerprint,
            right.summary().fingerprint
        );
    }
    let one_bytes = bounded(&one, 2 * 1024 * 1024);
    let two_bytes = bounded(&two, 2 * 1024 * 1024);
    same(
        &one_bytes,
        &two_bytes,
        "Fresh metadata reports repeat exactly",
    );
    same(
        &canonical(&a.report()),
        &one_bytes,
        "Published metadata matches callable result",
    );
    same(
        &canonical(&b.report()),
        &two_bytes,
        "Repeated published metadata matches callable result",
    );
    let text = std::str::from_utf8(&one_bytes).unwrap();
    for forbidden in [
        "\"value_bits\"",
        "\"time_bits\"",
        "\"in_slope_bits\"",
        "\"out_slope_bits\"",
        "\"in_weight_bits\"",
        "\"out_weight_bits\"",
        "\"mesh_preflights\"",
    ] {
        assert!(
            !text.contains(forbidden),
            "Metadata report contains raw numeric payload field"
        );
    }
    let metadata: serde_json::Value = serde_json::from_slice(&one_bytes).unwrap();
    assert_eq!(metadata["class74_layout"]["node_count"], 529);
    assert_eq!(
        metadata["class74_layout"]["fingerprint"],
        "749db6e21a4305c0b93b840b6484539f4ef9d3fbf2af4defd0e588781e2ccdf3"
    );
    assert_eq!(
        metadata["class74_layout"]["sources_verified_unchanged"],
        true
    );
    eprintln!(
        "C011 original PASS:102curves/832authored key records,102exact owner-relative joins,raw bits/options/order repeated; C008/C009/C010+geometry unchanged; metadata{}B SHA{:x}",
        one_bytes.len(),
        Sha256::digest(&one_bytes)
    );
}
