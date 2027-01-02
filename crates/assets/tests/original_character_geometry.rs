#![cfg(feature = "import-bundles")]
//! Explicit source-only acceptance. Original arrays never leave owned memory.
use native_assets::bundle::character::geometry::{
    CharacterGeometryImport, write_original_character_geometry,
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

fn bytes(path: &Path, cap: u64) -> Vec<u8> {
    let f = File::open(path).expect("Explicit local baseline/report");
    assert!(f.metadata().unwrap().is_file() && f.metadata().unwrap().len() < cap);
    let mut b = Vec::new();
    f.take(cap).read_to_end(&mut b).unwrap();
    assert!((b.len() as u64) < cap);
    b
}
fn canonical(value: &impl serde::Serialize) -> Vec<u8> {
    let mut b = serde_json::to_vec_pretty(value).unwrap();
    b.push(b'\n');
    b
}
fn same(a: &[u8], b: &[u8], label: &str) {
    assert!(
        a == b,
        "{label}:{}B/SHA{:x} vs{}B/SHA{:x}",
        a.len(),
        Sha256::digest(a),
        b.len(),
        Sha256::digest(b)
    );
}
fn metadata_only(value: &serde_json::Value) {
    match value {
        serde_json::Value::Object(object) => {
            for (key, child) in object {
                assert!(
                    ![
                        "values",
                        "weight_bits",
                        "bone_indices",
                        "time_bits",
                        "bind_poses"
                    ]
                    .contains(&key.as_str()),
                    "Raw array field leaked to metadata:{key}"
                );
                metadata_only(child);
            }
        }
        serde_json::Value::Array(array) => {
            for child in array {
                metadata_only(child);
            }
        }
        _ => {}
    }
}
fn source_hash(root: &Path, path: &str) -> String {
    let f = File::open(root.join(path)).unwrap();
    assert!(f.metadata().unwrap().len() <= 128 * 1024 * 1024);
    let mut h = Sha256::new();
    let mut reader = f.take(128 * 1024 * 1024 + 1);
    let mut b = [0; 65536];
    let mut total = 0;
    loop {
        let n = reader.read(&mut b).unwrap();
        if n == 0 {
            break;
        }
        total += n;
        assert!(total <= 128 * 1024 * 1024);
        h.update(&b[..n]);
    }
    format!("{:x}", h.finalize())
}
fn accepted(v: &CharacterGeometryImport, base: &[Vec<u8>; 4]) {
    let old = v.legacy().legacy();
    for (a, b) in [
        canonical(&old.original.character),
        canonical(&old.original),
        canonical(old),
        canonical(&v.legacy().report()),
    ]
    .iter()
    .zip(base)
    {
        same(a, b, "Accepted typed C008/C009/C010/C011 projection");
    }
    assert_eq!(v.meshes().len(), 2);
    assert_eq!(
        v.legacy().graph_fingerprint(),
        "090ad801a1200d34f2a894bca09658f3e12b5f0ff206c581e6d1f0b34a577de0"
    );
    for (
        path,
        renderer,
        vertices,
        indices,
        dimension,
        scalar_count,
        object_bytes,
        sha,
        old_digest,
    ) in [
        (
            "1815",
            "3516",
            464,
            1464,
            2,
            928,
            36360,
            "50498aa46cb0405891c3d509cb990057e27011801d13a449e7a2e2b21b465af4",
            "3faab38385093b294c5ab72f574f27071969106599125c3245fa97d77a7d6c52",
        ),
        (
            "1818",
            "3506",
            188,
            366,
            4,
            752,
            18404,
            "95be07548f01a4725bc9fe44f9fd0c415668b9056802bb95f6ec72793ac78872",
            "ec752fb1d5639844e52ac94272ed5552de562347802f8abffc0601c43d2737dc",
        ),
    ] {
        let matches: Vec<_> = v
            .meshes()
            .iter()
            .filter(|m| m.mesh().path_id == path)
            .collect();
        assert_eq!(matches.len(), 1);
        let m = matches[0];
        assert_eq!(m.mesh().serialized_file, "resources.assets");
        assert_eq!(m.mesh().class_id, 43);
        assert_eq!(m.mesh().object_bytes, object_bytes);
        assert_eq!(m.mesh().object_sha256, sha);
        assert_eq!(m.renderer().path_id, renderer);
        assert_eq!(m.renderer().class_id, 137);
        assert_eq!(m.graph_fingerprint(), v.legacy().graph_fingerprint());
        assert_eq!(m.bone_palette().len(), 16);
        assert_eq!(m.legacy_geometry_sha256(), old_digest);
        assert_eq!(m.attributes().positions().len(), vertices);
        assert_eq!(m.attributes().normals().unwrap().len(), vertices);
        for a in [
            m.attributes().tangents().unwrap(),
            m.attributes().colors().unwrap(),
        ] {
            assert_eq!(a.dimension(), 4);
            assert_eq!(a.values().len(), vertices * 4);
        }
        assert_eq!(m.attributes().uv(0).unwrap().dimension(), 2);
        assert_eq!(m.attributes().uv(0).unwrap().values().len(), vertices * 2);
        assert!((1..8).all(|i| m.attributes().uv(i).is_none()));
        assert_eq!(m.sub_meshes().len(), 1);
        let s = &m.sub_meshes()[0];
        assert_eq!(s.ordinal(), 0);
        assert_eq!(
            (
                s.source().topology,
                s.source().base_vertex,
                s.source().first_byte,
                s.source().first_vertex
            ),
            (0, 0, 0, 0)
        );
        assert_eq!(s.indices().len(), indices);
        assert_eq!(m.influences().dimension(), dimension);
        assert_eq!(m.influences().vertex_count(), vertices);
        assert_eq!(m.influences().weight_bits().len(), scalar_count);
        assert_eq!(m.influences().indices().len(), scalar_count);
        assert_eq!(
            m.influences().metadata().status,
            "authored_components_verified_source_only"
        );
        assert_eq!(
            m.preflight().raw.skin.weight_value_count,
            scalar_count as u64
        );
        assert_eq!(
            m.preflight().raw.skin.index_value_count,
            scalar_count as u64
        );
        assert_eq!(
            m.preflight().raw.channels[12].dimension_raw,
            dimension as u8
        );
        assert_eq!(
            m.preflight().raw.channels[13].dimension_raw,
            dimension as u8
        );
        assert_eq!(m.preflight().raw.index_format, 0);
        assert_eq!(m.preflight().raw.mesh_compression, 0);
        assert!(m.preflight().raw.packed.iter().all(|p| p.item_count == 0));
        assert_eq!(m.preflight().raw.stream_size, 0);
    }
    let c = v.counters();
    assert_eq!(c.geometry_decoder_calls, 2);
    assert_eq!(c.legacy_mesh_decoder_calls, 2);
    assert_eq!(c.raw_capture_bytes, 54764);
    assert_eq!(c.retained_vertices, 652);
    assert_eq!(c.retained_indices, 1830);
    assert_eq!(c.retained_influence_pairs, 1680);
    assert_eq!(c.authored_influence_copy_bytes, 13440);
}
#[test]
#[ignore = "Explicit read-only original source + four accepted baselines + fresh Agent1/2 prefix"]
fn original_geometry_repeat_preserves_bits_and_all_accepted_projections() {
    assert!(
        matches!(std::env::var("UNTURNED_AGENT_ID").as_deref(), Ok("1" | "2")),
        "Use own tools/dev.ps1 -Agent1|2"
    );
    let root = PathBuf::from(std::env::var_os("UNTURNED_ORIGINAL_ROOT").unwrap());
    let scratch = PathBuf::from(std::env::var_os("TEMP").unwrap());
    let outputs = PathBuf::from(std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap());
    let prefix = std::env::var("UNTURNED_CHARACTER_GEOMETRY_PREFIX").unwrap();
    assert!(
        !prefix.is_empty()
            && prefix.len() <= 64
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    );
    let baseline = [
        "UNTURNED_C008_BASELINE_REPORT",
        "UNTURNED_C009_BASELINE_REPORT",
        "UNTURNED_C010_BASELINE_REPORT",
        "UNTURNED_C011_BASELINE_REPORT",
    ]
    .map(|n| {
        bytes(
            &PathBuf::from(std::env::var_os(n).expect("Explicit accepted baseline")),
            1024 * 1024,
        )
    });
    let files = [
        "Unturned_Data/resources.assets",
        "Unturned_Data/globalgamemanagers.assets",
        "Unturned_Data/globalgamemanagers",
        "Bundles/core.masterbundle",
    ];
    let before = files.map(|p| source_hash(&root, p));
    let one = outputs.join(format!("{prefix}-v1.json"));
    let two = outputs.join(format!("{prefix}-v2.json"));
    assert!(
        !one.exists() && !two.exists(),
        "Use new prefix; no baseline overwrite"
    );
    let a = write_original_character_geometry(&root, &scratch, &one).unwrap();
    let b = write_original_character_geometry(&root, &scratch, &two).unwrap();
    accepted(&a, &baseline);
    accepted(&b, &baseline);
    assert_eq!(a.payload_generation(), b.payload_generation());
    for (x, y) in a.meshes().iter().zip(b.meshes()) {
        assert!(
            x.mesh() == y.mesh()
                && x.renderer() == y.renderer()
                && x.bone_palette() == y.bone_palette(),
            "Source identity/palette order differs"
        );
        assert!(
            x.attributes() == y.attributes(),
            "Attribute bits/presence/order differ for mesh{}",
            x.mesh().path_id
        );
        assert!(
            x.influences().weight_bits() == y.influences().weight_bits()
                && x.influences().indices() == y.influences().indices()
                && x.influences().dimension() == y.influences().dimension(),
            "Authored influence bits/order differ mesh{}",
            x.mesh().path_id
        );
        assert!(
            x.sub_meshes().len() == y.sub_meshes().len()
                && x.sub_meshes()
                    .iter()
                    .zip(y.sub_meshes())
                    .all(|(s, t)| s.ordinal() == t.ordinal()
                        && canonical(s.source()) == canonical(t.source())
                        && s.indices() == t.indices()),
            "Source submesh facts/index order differ"
        );
        assert_eq!(x.payload_fingerprint(), y.payload_fingerprint());
    }
    for (x, y) in a.legacy().keys().iter().zip(b.legacy().keys()) {
        assert!(x == y, "C011 raw keys changed; raw values withheld");
    }
    let one = bytes(&one, 2 * 1024 * 1024);
    let two = bytes(&two, 2 * 1024 * 1024);
    same(&one, &two, "New source metadata repeat");
    same(
        &one,
        &canonical(&a.report()),
        "Callable/publication metadata",
    );
    let report: serde_json::Value = serde_json::from_slice(&one).unwrap();
    metadata_only(&report);
    for (i, p) in files.iter().enumerate() {
        assert_eq!(
            source_hash(&root, p),
            before[i],
            "Read-only source changed:{p}"
        );
    }
    assert!(report["sources_verified_unchanged"].as_bool().unwrap());
    eprintln!(
        "C012 original PASS: two fresh source imports,652vertices/1830indices/1680authored pairs,full attribute/index/weight bits/order equal; C008..C011 unchanged; metadata{}B SHA{:x}; generation{}",
        one.len(),
        Sha256::digest(&one),
        a.payload_generation()
    );
    for m in a.meshes() {
        eprintln!(
            "Mesh{} full payloadFP{} retained{}B",
            m.mesh().path_id,
            m.payload_fingerprint(),
            m.numeric_bytes()
        );
    }
}
