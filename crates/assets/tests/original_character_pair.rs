#![cfg(feature = "import-bundles")]
//! Fresh paired source admission only. Original numeric arrays stay in memory.
use native_assets::{
    bundle::character::{CharacterIdentity, geometry::CharacterGeometryImport},
    rig_source::{ObjectIdentity, SourceRig, from_audit::read_original_with_geometry},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

const MAX_SOURCE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_BASELINE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_RECEIPT_BYTES: usize = 64 * 1024;
const SOURCE_FILES: [&str; 4] = [
    "Unturned_Data/resources.assets",
    "Unturned_Data/globalgamemanagers.assets",
    "Unturned_Data/globalgamemanagers",
    "Bundles/core.masterbundle",
];

fn plain_existing(path: &Path) -> PathBuf {
    assert!(path.is_absolute(), "Use explicit absolute local paths");
    assert!(
        !path.components().any(|c| matches!(c, Component::ParentDir)),
        "Parent traversal is refused"
    );
    for ancestor in path.ancestors() {
        let metadata = fs::symlink_metadata(ancestor).expect("Existing plain path");
        assert!(!metadata.file_type().is_symlink(), "Symlink refused");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            assert_eq!(
                metadata.file_attributes() & 0x400,
                0,
                "Reparse point refused"
            );
        }
    }
    let path = fs::canonicalize(path).unwrap();
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    assert!(
        text.replace('/', "\\")
            .to_ascii_lowercase()
            .starts_with("d:\\"),
        "Original acceptance inputs and outputs must remain on D"
    );
    path
}

fn directory(path: &Path) -> PathBuf {
    let path = plain_existing(path);
    assert!(path.is_dir(), "Expected existing directory");
    path
}

fn baseline(name: &str) -> Vec<u8> {
    let path = plain_existing(&PathBuf::from(
        std::env::var_os(name).expect("Explicit accepted C010/C012 baseline"),
    ));
    let file = File::open(path).unwrap();
    let metadata = file.metadata().unwrap();
    assert!(metadata.is_file() && metadata.len() < MAX_BASELINE_BYTES);
    let mut bytes = Vec::new();
    file.take(MAX_BASELINE_BYTES)
        .read_to_end(&mut bytes)
        .unwrap();
    assert!((bytes.len() as u64) < MAX_BASELINE_BYTES);
    bytes
}

fn canonical(value: &impl serde::Serialize) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(value).unwrap();
    bytes.push(b'\n');
    bytes
}

fn same_bytes(actual: &[u8], expected: &[u8], label: &str) {
    assert!(
        actual == expected,
        "{label}: actual {}B/SHA{:x}, expected {}B/SHA{:x}; original values withheld",
        actual.len(),
        Sha256::digest(actual),
        expected.len(),
        Sha256::digest(expected)
    );
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|value| format!("{value:02x}")).collect()
}

fn same_identity(source: &ObjectIdentity, audit: &CharacterIdentity) -> bool {
    source.serialized_file == audit.serialized_file
        && source.path_id.to_string() == audit.path_id
        && source.class_id == audit.class_id
        && source.object_bytes == audit.object_bytes
        && hex(&source.object_sha256) == audit.object_sha256
}

fn rig_bits(rig: &SourceRig) -> Vec<u32> {
    rig.nodes()
        .iter()
        .flat_map(|node| {
            node.translation
                .iter()
                .chain(&node.rotation_xyzw)
                .chain(&node.scale)
        })
        .chain(
            rig.bindings()
                .iter()
                .flat_map(|binding| binding.bind_rows.iter().flatten()),
        )
        .map(|value| value.to_bits())
        .collect()
}

fn source_hash(root: &Path, relative: &str) -> (u64, String) {
    let path = plain_existing(&root.join(relative));
    assert!(
        path.starts_with(root),
        "Source escaped selected installation"
    );
    let file = File::open(path).unwrap();
    let before = file.metadata().unwrap();
    assert!(before.is_file() && before.len() <= MAX_SOURCE_BYTES);
    let mut reader = file.take(MAX_SOURCE_BYTES + 1);
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    let mut total = 0_u64;
    loop {
        let count = reader.read(&mut buffer).unwrap();
        if count == 0 {
            break;
        }
        total += count as u64;
        assert!(total <= MAX_SOURCE_BYTES, "Source grew beyond hash budget");
        hash.update(&buffer[..count]);
    }
    let after = reader.get_ref().metadata().unwrap();
    assert_eq!(total, before.len(), "Source size changed during hashing");
    assert_eq!(
        after.len(),
        before.len(),
        "Source size changed during hashing"
    );
    assert_eq!(
        after.modified().ok(),
        before.modified().ok(),
        "Source changed during hashing"
    );
    (total, format!("{:x}", hash.finalize()))
}

fn accepted(rig: &SourceRig, geometry: &CharacterGeometryImport, c010: &[u8], c012: &[u8]) {
    let legacy = geometry.legacy().legacy();
    let character = &legacy.original.character;
    same_bytes(
        &canonical(legacy),
        c010,
        "Accepted typed C010 canonical pretty+LF",
    );
    same_bytes(
        &canonical(&geometry.report()),
        c012,
        "Accepted typed C012 canonical pretty+LF",
    );
    assert!(character.sources_verified_unchanged);
    assert!(
        legacy
            .root_bones
            .layout
            .as_ref()
            .unwrap()
            .sources_verified_unchanged
    );
    assert_eq!(rig.nodes().len(), 30);
    assert_eq!(rig.nodes().len(), character.nodes.len());
    assert_eq!(rig.bindings().len(), 2);
    assert_eq!(geometry.meshes().len(), 2);
    assert_eq!(
        hex(rig.graph_generation()),
        geometry.legacy().graph_fingerprint()
    );
    for (node, audit) in rig.nodes().iter().zip(&character.nodes) {
        assert!(
            same_identity(&node.transform, &audit.transform)
                && same_identity(&node.owner, &audit.game_object)
                && node.parent == audit.parent,
            "Full source node identity/parent join changed"
        );
        assert!(
            node.translation.map(f32::to_bits) == audit.local_position.map(f32::to_bits)
                && node.rotation_xyzw.map(f32::to_bits)
                    == audit.local_rotation_xyzw.map(f32::to_bits)
                && node.scale.map(f32::to_bits) == audit.local_scale.map(f32::to_bits),
            "Source TRS bits changed; original values withheld"
        );
    }
    for binding in rig.bindings() {
        let matches: Vec<_> = geometry
            .meshes()
            .iter()
            .filter(|mesh| {
                same_identity(&binding.renderer, mesh.renderer())
                    && same_identity(&binding.mesh, mesh.mesh())
            })
            .collect();
        assert_eq!(matches.len(), 1, "Unique full renderer/Mesh identity join");
        let mesh = matches[0];
        assert!(
            binding.palette_nodes == mesh.bone_palette(),
            "Ordered source palette join changed"
        );
        assert_eq!(binding.bind_rows.len(), 16);
        assert_eq!(binding.bind_rows.len(), binding.palette_nodes.len());
        assert_eq!(
            mesh.preflight().raw.bind_pose_count,
            binding.bind_rows.len() as u64
        );
        assert_eq!(
            mesh.graph_fingerprint(),
            geometry.legacy().graph_fingerprint()
        );
        let skins: Vec<_> = character
            .skins
            .iter()
            .filter(|skin| {
                same_identity(&binding.renderer, &skin.renderer)
                    && same_identity(&binding.mesh, &skin.mesh)
            })
            .collect();
        assert_eq!(skins.len(), 1, "Unique full legacy skin identity join");
        let skin = skins[0];
        assert_eq!(binding.renderer_node, skin.node);
        assert!(
            binding.palette_nodes == skin.bone_palette,
            "Ordered legacy palette join changed"
        );
        let roots: Vec<_> = legacy
            .root_bones
            .bindings
            .iter()
            .filter(|root| same_identity(&binding.renderer, &root.renderer))
            .collect();
        assert_eq!(roots.len(), 1, "Unique full rootBone renderer join");
        assert_eq!(Some(binding.root_bone_node), roots[0].join.root_bone_node);
        let binds = &skin.evidence.as_ref().unwrap().bind_poses;
        assert_eq!(binds.len(), binding.bind_rows.len());
        for (row, authored) in binding.bind_rows.iter().zip(binds) {
            assert_eq!(authored.source_width_mask, 1);
            assert!(
                row.iter()
                    .zip(authored.values)
                    .all(|(&value, original)| f64::from(value).to_bits() == original.to_bits()),
                "Exact authored bind bits changed; original values withheld"
            );
        }
    }
    assert_eq!(geometry.counters().retained_vertices, 652);
    assert_eq!(geometry.counters().retained_indices, 1830);
    assert_eq!(geometry.counters().retained_influence_pairs, 1680);
    assert_eq!(
        geometry
            .meshes()
            .iter()
            .map(|m| m.attributes().positions().len())
            .sum::<usize>(),
        652
    );
    assert_eq!(
        geometry
            .meshes()
            .iter()
            .flat_map(|m| m.sub_meshes())
            .map(|s| s.indices().len())
            .sum::<usize>(),
        1830
    );
    assert_eq!(
        geometry
            .meshes()
            .iter()
            .map(|m| m.influences().weight_bits().len())
            .sum::<usize>(),
        1680
    );
    assert_eq!(
        geometry
            .meshes()
            .iter()
            .map(|m| m.influences().indices().len())
            .sum::<usize>(),
        1680
    );
}

fn repeat(first: &CharacterGeometryImport, second: &CharacterGeometryImport) {
    assert_eq!(first.payload_generation(), second.payload_generation());
    assert_eq!(first.meshes().len(), second.meshes().len());
    for (left, right) in first.meshes().iter().zip(second.meshes()) {
        assert!(
            left.renderer() == right.renderer()
                && left.mesh() == right.mesh()
                && left.bone_palette() == right.bone_palette(),
            "Full mesh identities/palette order differ"
        );
        assert!(
            left.attributes() == right.attributes(),
            "Attribute bits/presence/order differ; values withheld"
        );
        assert!(
            left.influences().dimension() == right.influences().dimension()
                && left.influences().vertex_count() == right.influences().vertex_count()
                && left.influences().weight_bits() == right.influences().weight_bits()
                && left.influences().indices() == right.influences().indices(),
            "Authored influence bits/order differ; values withheld"
        );
        assert_eq!(left.sub_meshes().len(), right.sub_meshes().len());
        for (left, right) in left.sub_meshes().iter().zip(right.sub_meshes()) {
            assert!(
                left.ordinal() == right.ordinal()
                    && canonical(left.source()) == canonical(right.source())
                    && left.indices() == right.indices(),
                "Submesh facts/index order differ; values withheld"
            );
        }
        assert_eq!(left.payload_fingerprint(), right.payload_fingerprint());
    }
}

#[test]
#[ignore = "Explicit original root, accepted C010/C012 baselines and fresh Agent1 pair prefix"]
fn original_pair_repeat_preserves_source_rig_geometry_and_accepted_bytes() {
    assert_eq!(
        std::env::var("UNTURNED_AGENT_ID").as_deref(),
        Ok("1"),
        "Use own tools/dev.ps1 -Agent1"
    );
    let root = directory(&PathBuf::from(
        std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Explicit read-only original root"),
    ));
    let scratch = directory(&PathBuf::from(
        std::env::var_os("TEMP").expect("Agent1 scratch"),
    ));
    let outputs = directory(&PathBuf::from(
        std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("Agent1 outputs"),
    ));
    assert_eq!(
        scratch,
        directory(Path::new(r"D:\UnturnedRust\agents\agent-1\temp"))
    );
    assert_eq!(
        outputs,
        directory(Path::new(r"D:\UnturnedRust\agents\agent-1\outputs"))
    );
    assert!(
        !scratch.starts_with(&root) && !outputs.starts_with(&root),
        "Scratch/output must be outside original installation"
    );
    let prefix =
        std::env::var("UNTURNED_CHARACTER_PAIR_PREFIX").expect("Fresh explicit pair prefix");
    assert!(
        !prefix.is_empty()
            && prefix.len() <= 64
            && prefix
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    );
    let output = outputs.join(format!("{prefix}.json"));
    assert!(
        fs::symlink_metadata(&output).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
        "Use a new pair prefix; existing reports are preserved"
    );
    let c010 = baseline("UNTURNED_C010_BASELINE_REPORT");
    let c012 = baseline("UNTURNED_C012_BASELINE_REPORT");
    let before = SOURCE_FILES.map(|relative| source_hash(&root, relative));
    let first = read_original_with_geometry(&root, &scratch).unwrap();
    accepted(first.rig(), first.geometry(), &c010, &c012);
    let first_bits = rig_bits(first.rig());
    let rig_generation = *first.rig().content_generation();
    let graph_generation = *first.rig().graph_generation();
    let geometry_generation = first.geometry().payload_generation().to_owned();
    let second = read_original_with_geometry(&root, &scratch).unwrap();
    accepted(second.rig(), second.geometry(), &c010, &c012);
    assert!(
        first_bits == rig_bits(first.rig()),
        "First rig changed across fresh read; values withheld"
    );
    assert!(
        first_bits == rig_bits(second.rig()),
        "Fresh source TRS/bind bits differ; values withheld"
    );
    assert_eq!(first.rig().content_generation(), &rig_generation);
    assert_eq!(second.rig().content_generation(), &rig_generation);
    assert_eq!(first.rig().graph_generation(), &graph_generation);
    assert_eq!(second.rig().graph_generation(), &graph_generation);
    assert_eq!(first.geometry().payload_generation(), geometry_generation);
    repeat(first.geometry(), second.geometry());
    for (relative, expected) in SOURCE_FILES.iter().zip(&before) {
        assert_eq!(
            &source_hash(&root, relative),
            expected,
            "Read-only source changed: {relative}"
        );
    }
    let sources: Vec<_> = SOURCE_FILES.iter().zip(&before).map(|(path, (bytes, sha256))|
        serde_json::json!({"path":path,"bytes":bytes,"sha256":sha256})).collect();
    let receipt = serde_json::json!({
        "task":"CHAR-RIG001B2B1",
        "fresh_paired_reads":2,
        "source_rig_content_generation":hex(&rig_generation),
        "source_graph_generation":hex(&graph_generation),
        "source_geometry_payload_generation":geometry_generation,
        "accepted_c010":{"bytes":c010.len(),"sha256":format!("{:x}", Sha256::digest(&c010))},
        "accepted_c012":{"bytes":c012.len(),"sha256":format!("{:x}", Sha256::digest(&c012))},
        "nodes":30,"bindings":2,"meshes":2,"authored_binds":32,
        "vertices":652,"indices":1830,"authored_influence_pairs":1680,
        "canonical_pretty_lf_baselines_equal":true,"full_identity_palette_joins_equal":true,
        "source_trs_bind_bits_immutable_and_repeat_equal":true,
        "geometry_attribute_index_influence_bits_repeat_equal":true,
        "sources":sources,"all_four_source_hashes_unchanged":true,
        "pose_status":"SerializedDefaultsBeforeRuntime",
        "runtime_frame":"NotCaptured",
        "native_geometry_or_instance_constructed":false,
        "runtime_publication":false,"original_numeric_payloads_exported":false
    });
    let bytes = canonical(&receipt);
    assert!(
        bytes.len() <= MAX_RECEIPT_BYTES,
        "Metadata receipt exceeds64KiB"
    );
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&output)
        .unwrap();
    file.write_all(&bytes).unwrap();
    file.sync_all().unwrap();
    eprintln!(
        "B2B1 original PASS: two fresh paired reads,30nodes/2meshes/652vertices/1830indices/1680authored pairs; C010/C012 canonical bytes and4source hashes unchanged; metadata{}B SHA{:x}",
        bytes.len(),
        Sha256::digest(&bytes)
    );
}
