#![cfg(feature = "import-bundles")]
//! CONTENT-010 fresh opt-in proof. Original payloads stay outside Git; failures
//! print byte counts/digests rather than dumping original numeric evidence.
use native_assets::bundle::character::root_bone::{
    joins::{RootBoneJoinStatus, graph_fingerprint},
    write_original_character_bindings,
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BASELINE: u64 = 1024 * 1024;
const MAX_REPORT: u64 = 8 * 1024 * 1024;

fn read_bounded(path: &Path, exclusive_limit: u64) -> Vec<u8> {
    let file = File::open(path).expect("Explicit local metadata report");
    let metadata = file.metadata().unwrap();
    assert!(metadata.is_file() && metadata.len() < exclusive_limit);
    let mut result = Vec::new();
    // The limit also applies if the file grows after metadata was examined.
    file.take(exclusive_limit).read_to_end(&mut result).unwrap();
    assert!((result.len() as u64) < exclusive_limit);
    result
}

fn same_bytes(actual: &[u8], expected: &[u8], label: &str) {
    assert!(
        actual == expected,
        "{label}: actual {}bytes SHA256{:x}, expected {}bytes SHA256{:x}",
        actual.len(),
        Sha256::digest(actual),
        expected.len(),
        Sha256::digest(expected)
    );
}

fn canonical(value: &impl serde::Serialize) -> Vec<u8> {
    let mut result = serde_json::to_vec_pretty(value).unwrap();
    result.push(b'\n');
    result
}

#[test]
#[ignore = "Requires explicit original source, accepted C008/C009 baselines and isolated Agent2 runtime"]
fn original_root_bone_repeat_preserves_c008_c009_and_exact_meshes() {
    assert!(
        matches!(std::env::var("UNTURNED_AGENT_ID").as_deref(), Ok("1" | "2")),
        "Use isolated lead or content-agent wrapper"
    );
    let root = PathBuf::from(std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Explicit source"));
    let scratch = PathBuf::from(std::env::var_os("TEMP").expect("Use tools/dev.ps1 -Agent2"));
    let outputs =
        PathBuf::from(std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("Isolated outputs"));
    let prefix =
        std::env::var("UNTURNED_CHARACTER_BINDINGS_PREFIX").expect("New explicit C010 prefix");
    assert!(
        !prefix.is_empty()
            && prefix.len() <= 128
            && prefix
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    );
    let c008 = read_bounded(
        &PathBuf::from(
            std::env::var_os("UNTURNED_C008_BASELINE_REPORT")
                .expect("Explicit accepted C008 baseline"),
        ),
        MAX_BASELINE,
    );
    let c009 = read_bounded(
        &PathBuf::from(
            std::env::var_os("UNTURNED_C009_BASELINE_REPORT")
                .expect("Explicit accepted C009 baseline"),
        ),
        MAX_BASELINE,
    );
    let one = outputs.join(format!("{prefix}-v1.json"));
    let two = outputs.join(format!("{prefix}-v2.json"));
    assert!(
        !one.exists() && !two.exists(),
        "Use a fresh prefix; previous reports are preserved"
    );
    let first = write_original_character_bindings(&root, &scratch, &one).unwrap();
    let second = write_original_character_bindings(&root, &scratch, &two).unwrap();
    for report in [&first, &second] {
        assert_eq!(report.schema, 1);
        assert_eq!(report.original.schema, 1);
        assert_eq!(report.root_bones.schema, 1);
        let character = &report.original.character;
        assert!(character.sources_verified_unchanged);
        assert_eq!(character.nodes.len(), 30);
        assert_eq!(character.skins.len(), 2);
        assert_eq!(character.clips.len(), 2);
        // Compare source-typed canonical bytes. Parsing the old f64 JSON back
        // into Value can introduce a rounding difference without float_roundtrip.
        same_bytes(
            &canonical(character),
            &c008,
            "Accepted C008 character projection",
        );
        same_bytes(
            &canonical(&report.original),
            &c009,
            "Accepted C009 raw-preflight projection",
        );
        assert_eq!(report.original.mesh_preflights.len(), 2);
        for (mesh, (path, size, source_hash, vertices, indices, geometry_hash)) in
            report.original.mesh_preflights.iter().zip([
                (
                    "1815",
                    36360,
                    "50498aa46cb0405891c3d509cb990057e27011801d13a449e7a2e2b21b465af4",
                    464,
                    1464,
                    "3faab38385093b294c5ab72f574f27071969106599125c3245fa97d77a7d6c52",
                ),
                (
                    "1818",
                    18404,
                    "95be07548f01a4725bc9fe44f9fd0c415668b9056802bb95f6ec72793ac78872",
                    188,
                    366,
                    "ec752fb1d5639844e52ac94272ed5552de562347802f8abffc0601c43d2737dc",
                ),
            ])
        {
            let source = &mesh.preflight.object;
            assert_eq!(source.serialized_file, "resources.assets");
            assert_eq!(source.class_id, 43);
            assert_eq!(source.path_id, path);
            assert_eq!(source.object_bytes, size);
            assert_eq!(source.object_sha256, source_hash);
            assert!(mesh.exact_pin_guard_retained);
            assert_eq!(mesh.decoder_calls, 1);
            assert_eq!(mesh.decoded_vertices, vertices);
            assert_eq!(mesh.decoded_indices, indices);
            assert_eq!(mesh.geometry_sha256, geometry_hash);
        }
        assert_eq!(
            report.root_bones.graph_fingerprint,
            graph_fingerprint(&character.nodes).unwrap()
        );
        assert_eq!(report.root_bones.bindings.len(), 2);
        assert_eq!(report.root_bones.companion_payload_bytes, 784);
        let layout = report
            .root_bones
            .layout
            .as_ref()
            .expect("Verified full class137 layout bridge");
        assert!(layout.sources_verified_unchanged);
        assert_eq!(layout.source.bytes, 117317144);
        assert_eq!(
            layout.source.sha256,
            "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf"
        );
        assert_eq!(layout.node_count, 78);
        assert_eq!(
            layout.fingerprint,
            "ef0ba43a89c6fdd29eedd01ea76992cbae1f4a1d5688c2d1faf72008128cb401"
        );
        let mut renderer_ids = BTreeSet::new();
        for binding in &report.root_bones.bindings {
            assert_eq!(binding.renderer.serialized_file, "resources.assets");
            assert_eq!(binding.renderer.class_id, 137);
            assert_eq!(binding.renderer.object_bytes, 392);
            assert!(renderer_ids.insert(binding.renderer.path_id.as_str()));
            assert!(
                binding.raw.is_some(),
                "Original renderer tail evidence must be present"
            );
            let raw = binding.raw.as_ref().unwrap();
            assert_eq!(raw.layout_fingerprint, layout.fingerprint);
            assert_eq!(raw.object_sha256, binding.renderer.object_sha256);
            assert_eq!(raw.object_bytes, 392);
            assert_eq!(raw.prefix_bytes, 352);
            assert_eq!(raw.tail_bytes, 40);
            assert_eq!(raw.consumed_bytes, 392);
            assert_eq!(raw.prefix.materials, 1);
            assert_eq!(raw.prefix.bones, 16);
            assert_eq!(raw.prefix.blend_shape_weights, 0);
            assert_eq!(raw.root_bone.file_id, 0);
            assert_eq!(raw.root_bone.path_id, 2805);
            assert_eq!(raw.dirty_aabb_raw, 0);
            assert_eq!(raw.padding, [0; 3]);
            assert!(raw.aabb.finite && raw.aabb.extent_nonnegative);
            assert_eq!(raw.work_units, 129);
            assert_eq!(binding.join.status, RootBoneJoinStatus::Resolved);
            assert_eq!(binding.join.renderer.as_ref(), Some(&binding.renderer));
            assert_eq!(
                binding.join.graph_fingerprint,
                report.root_bones.graph_fingerprint
            );
            let target = binding
                .join
                .target
                .as_ref()
                .expect("Exact source Transform identity");
            assert_eq!(target.class_id, 4);
            assert_eq!(target.path_id, "2805");
            assert_eq!(target.object_bytes, 152);
            assert_eq!(
                target.object_sha256,
                "fec968d5ce2c05bacb04ee1c1f5d2bd838c4722ae418e1acd3d50f3cac745ef7"
            );
            let node = binding
                .join
                .root_bone_node
                .expect("Validated current graph index");
            assert_eq!(
                character.nodes.get(node).map(|node| &node.transform),
                Some(target)
            );
            let renderer_node = binding
                .join
                .renderer_node
                .expect("Validated renderer graph node");
            assert_eq!(
                character
                    .nodes
                    .get(renderer_node)
                    .map(|node| &node.game_object),
                binding.join.renderer_owner.as_ref()
            );
            let skin = character
                .skins
                .iter()
                .find(|skin| skin.renderer == binding.renderer)
                .expect("Original renderer skin binding");
            assert_eq!(binding.join.palette_nodes, skin.bone_palette);
            let root_node = &character.nodes[node];
            assert_eq!(binding.join.target_owner.as_ref().unwrap().path_id, "2241");
            assert_eq!(binding.join.target_parent.as_ref().unwrap().path_id, "2813");
            assert_eq!(binding.join.target_children.len(), 7);
            for hip_path in ["2766", "2775"] {
                let hip = character
                    .nodes
                    .iter()
                    .find(|n| n.transform.path_id == hip_path)
                    .unwrap();
                assert_eq!(
                    hip.parent, root_node.parent,
                    "Authored Hips are siblings, not descendants required by rootBone"
                );
            }
        }
        assert_eq!(renderer_ids, BTreeSet::from(["3506", "3516"]));
    }
    let one_bytes = read_bounded(&one, MAX_REPORT);
    let two_bytes = read_bounded(&two, MAX_REPORT);
    same_bytes(
        &one_bytes,
        &two_bytes,
        "Fresh C010 rootBone reports repeat exactly",
    );
    same_bytes(
        &canonical(&first),
        &one_bytes,
        "Published C010 report matches callable result",
    );
    same_bytes(
        &canonical(&second),
        &two_bytes,
        "Repeated published C010 report matches callable result",
    );
    eprintln!(
        "C010 original PASS:2renderer rootBone source joins; C008/C009 bytes+mesh pins/geometry retained; sources unchanged; report{}bytes SHA256{:x}",
        one_bytes.len(),
        Sha256::digest(&one_bytes)
    );
}
