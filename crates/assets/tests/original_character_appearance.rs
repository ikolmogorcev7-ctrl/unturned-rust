#![cfg(feature = "import-bundles")]
use native_assets::bundle::character::appearance::{
    SourceCharacterAppearance, write_original_character_appearance,
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
fn bounded(p: &Path, cap: u64) -> Vec<u8> {
    let f = File::open(p).unwrap();
    assert!(f.metadata().unwrap().is_file() && f.metadata().unwrap().len() < cap);
    let mut b = Vec::new();
    f.take(cap).read_to_end(&mut b).unwrap();
    assert!((b.len() as u64) < cap);
    b
}
fn canonical(v: &impl serde::Serialize) -> Vec<u8> {
    let mut b = serde_json::to_vec_pretty(v).unwrap();
    b.push(b'\n');
    b
}
fn same(a: &[u8], b: &[u8], label: &str) {
    assert!(
        a == b,
        "{label}: {}B/SHA{:x} vs{}B/SHA{:x}",
        a.len(),
        Sha256::digest(a),
        b.len(),
        Sha256::digest(b)
    );
}
fn check_compat(a: &SourceCharacterAppearance, base: &[Vec<u8>; 5]) {
    let c012 = a.geometry();
    let c011 = c012.legacy();
    let c010 = c011.legacy();
    for (x, y) in [
        canonical(&c010.original.character),
        canonical(&c010.original),
        canonical(c010),
        canonical(&c011.report()),
        canonical(&c012.report()),
    ]
    .iter()
    .zip(base)
    {
        same(x, y, "Typed C008..C012 baseline");
    }
    assert_eq!(a.bindings().len(), 2);
    let c = a.counters();
    assert_eq!(c.renderer_reader_calls, 2);
    assert_eq!(c.owner_reader_calls, 2);
    assert_eq!(c.material_slot_occurrences, 2);
    assert_eq!(c.texture_reader_calls, 0);
    assert_eq!(c.texture_decoder_calls, 0);
    assert_eq!(c.resource_open_calls, 0);
}
fn no_arrays(v: &serde_json::Value) {
    match v {
        serde_json::Value::Object(o) => {
            for (k, v) in o {
                assert!(
                    ![
                        "scale_bits",
                        "offset_bits",
                        "values",
                        "weight_bits",
                        "texels",
                        "pixels",
                        "programs",
                        "bind_poses",
                        "time_bits"
                    ]
                    .contains(&k.as_str()),
                    "Raw payload key:{k}"
                );
                no_arrays(v);
            }
        }
        serde_json::Value::Array(a) => {
            for v in a {
                no_arrays(v);
            }
        }
        _ => {}
    }
}
fn source_hash(root: &Path, p: &str) -> String {
    let f = File::open(root.join(p)).unwrap();
    let mut b = [0; 65536];
    let mut r = f.take(128 * 1024 * 1024 + 1);
    let mut h = Sha256::new();
    let mut total = 0;
    loop {
        let n = r.read(&mut b).unwrap();
        if n == 0 {
            break;
        }
        total += n;
        assert!(total <= 128 * 1024 * 1024);
        h.update(&b[..n]);
    }
    format!("{:x}", h.finalize())
}
#[test]
#[ignore = "Explicit original source+five baselines+fresh Agent1|2 appearance prefix"]
fn original_authored_appearance_repeat() {
    assert!(matches!(
        std::env::var("UNTURNED_AGENT_ID").as_deref(),
        Ok("1" | "2")
    ));
    let root = PathBuf::from(std::env::var_os("UNTURNED_ORIGINAL_ROOT").unwrap());
    let scratch = PathBuf::from(std::env::var_os("TEMP").unwrap());
    let out = PathBuf::from(std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap());
    let prefix = std::env::var("UNTURNED_CHARACTER_APPEARANCE_PREFIX").unwrap();
    assert!(
        !prefix.is_empty()
            && prefix.len() <= 64
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    );
    let baselines = [
        "UNTURNED_C008_BASELINE_REPORT",
        "UNTURNED_C009_BASELINE_REPORT",
        "UNTURNED_C010_BASELINE_REPORT",
        "UNTURNED_C011_BASELINE_REPORT",
        "UNTURNED_C012_BASELINE_REPORT",
    ]
    .map(|n| {
        bounded(
            &PathBuf::from(std::env::var_os(n).expect("Explicit accepted baseline")),
            1024 * 1024,
        )
    });
    let paths = [
        "Unturned_Data/resources.assets",
        "Unturned_Data/globalgamemanagers.assets",
        "Unturned_Data/globalgamemanagers",
        "Bundles/core.masterbundle",
    ];
    let before = paths.map(|p| source_hash(&root, p));
    let one = out.join(format!("{prefix}-v1.json"));
    let two = out.join(format!("{prefix}-v2.json"));
    assert!(!one.exists() && !two.exists());
    let a = write_original_character_appearance(&root, &scratch, &one).unwrap();
    let b = write_original_character_appearance(&root, &scratch, &two).unwrap();
    check_compat(&a, &baselines);
    check_compat(&b, &baselines);
    assert_eq!(a.fingerprint(), b.fingerprint());
    assert_eq!(a.materials().len(), b.materials().len());
    for (x, y) in a.materials().iter().zip(b.materials()) {
        assert!(
            x.evidence() == y.evidence()
                && x.payload() == y.payload()
                && x.shader() == y.shader()
                && x.texture_references() == y.texture_references(),
            "Material identity/raw saved bits/options/order/status differ; raw values withheld"
        );
    }
    for (x, y) in a.bindings().iter().zip(b.bindings()) {
        assert!(
            x.renderer() == y.renderer()
                && x.mesh() == y.mesh()
                && x.graph_fingerprint() == y.graph_fingerprint()
                && x.geometry_payload_fingerprint() == y.geometry_payload_fingerprint()
                && x.reference() == y.reference()
                && x.material_index() == y.material_index()
                && x.slot_ordinal() == y.slot_ordinal()
                && x.submesh_ordinal() == y.submesh_ordinal(),
            "Renderer association changed"
        );
    }
    assert!(
        a.textures() == b.textures() && a.shaders() == b.shaders(),
        "Object identities changed"
    );
    for (x, y) in a
        .geometry()
        .legacy()
        .keys()
        .iter()
        .zip(b.geometry().legacy().keys())
    {
        assert!(x == y, "Old C011 raw keys changed");
    }
    let x = bounded(&one, 2 * 1024 * 1024);
    let y = bounded(&two, 2 * 1024 * 1024);
    same(&x, &y, "Fresh metadata repeat");
    same(&x, &canonical(&a.report()), "Callable/publication metadata");
    let meta: serde_json::Value = serde_json::from_slice(&x).unwrap();
    no_arrays(&meta);
    assert_eq!(meta["runtime_status"], "RuntimeHumanClothesOverridePending");
    assert_eq!(meta["context"], "AuthoredPrefabDefaultBeforeHumanClothes");
    // Frozen AFTER first bounded source discovery; never automatically rewritten.
    // Only metadata is parsed here; numeric legacy baselines stay direct typed bytes.
    let observed: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/agents/agent-2/content013/observed-closure.json"
    )))
    .unwrap();
    assert_eq!(meta["materials"].as_array().unwrap().len(), 1);
    for (field, expected) in [
        ("object", "material"),
        ("properties", "properties"),
        ("shader", "shader"),
        ("textures", "texture_references"),
        ("trailing_bytes", "trailing_bytes"),
    ] {
        assert_eq!(
            meta["materials"][0][field], observed[expected],
            "Frozen observed metadata mismatch:{field}"
        );
    }
    assert_eq!(
        meta["materials"][0]["summary"]["counts"],
        observed["counts"]
    );
    for (binding, old_binding) in meta["bindings"]
        .as_array()
        .unwrap()
        .iter()
        .zip(observed["bindings"].as_array().unwrap())
    {
        for (key, value) in old_binding.as_object().unwrap() {
            assert_eq!(
                &binding[key], value,
                "Frozen original binding metadata:{key}"
            );
        }
        // Only non-batched profile admitted; facts published rather than inferred.
        assert_eq!(binding["batching"]["first_sub_mesh"], 0);
        assert_eq!(binding["batching"]["sub_mesh_count"], 0);
        assert_eq!(binding["batching"]["root"]["file_id"], 0);
        assert_eq!(binding["batching"]["root"]["path_id"], 0);
    }
    for (i, p) in paths.iter().enumerate() {
        assert_eq!(source_hash(&root, p), before[i], "Source file changed");
    }
    eprintln!(
        "C013 original PASS: two fresh imports,{}materials/{}texture-object-identities/{}shader-identities,all raw bits/options/order/status equal,C008..C012 unchanged,sources4unchanged,{}B/SHA{:x}; FP{}",
        a.materials().len(),
        a.textures().len(),
        a.shaders().len(),
        x.len(),
        Sha256::digest(&x),
        a.fingerprint()
    );
}
