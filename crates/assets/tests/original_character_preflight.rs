#![cfg(feature = "import-bundles")]
//! CONTENT-009 explicit original proof; no source numeric payload is committed.
use native_assets::bundle::character::write_original_character_preflight;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
#[test]
#[ignore = "Requires explicit original source, accepted C008 baseline, isolated Agent2 runtime"]
fn original_raw_mesh_preflight_repeat_preserves_c008_and_geometry() {
    let root = PathBuf::from(std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Explicit source"));
    let scratch = PathBuf::from(std::env::var_os("TEMP").expect("Use tools/dev.ps1 -Agent2"));
    let outputs = PathBuf::from(std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap());
    let prefix = std::env::var("UNTURNED_CHARACTER_PREFLIGHT_PREFIX")
        .unwrap_or_else(|_| "content-009-raw".into());
    assert!(
        !prefix.is_empty() && !prefix.contains(['/', '\\', ':']) && !prefix.ends_with(['.', ' '])
    );
    let baseline = PathBuf::from(
        std::env::var_os("UNTURNED_C008_BASELINE_REPORT").expect("Explicit accepted C008 report"),
    );
    assert!(std::fs::metadata(&baseline).unwrap().len() < 1024 * 1024);
    let baseline = std::fs::read(baseline).unwrap();
    let one = outputs.join(format!("{prefix}-v1.json"));
    let two = outputs.join(format!("{prefix}-v2.json"));
    let a = write_original_character_preflight(&root, &scratch, &one).unwrap();
    let b = write_original_character_preflight(&root, &scratch, &two).unwrap();
    assert!(a.character.sources_verified_unchanged && b.character.sources_verified_unchanged);
    // Compare canonical output bytes directly: parsing decimal f64 JSON back
    // into Value can introduce a one-ULP difference without float_roundtrip.
    let mut compatibility = serde_json::to_vec_pretty(&a.character).unwrap();
    compatibility.push(b'\n');
    assert!(
        compatibility == baseline,
        "C008 compatibility bytes changed: actual {:x}, expected {:x}",
        Sha256::digest(&compatibility),
        Sha256::digest(&baseline)
    );
    assert_eq!(a.mesh_preflights.len(), 2);
    for (p, (vertices, indices, hash)) in a.mesh_preflights.iter().zip([
        (
            464,
            1464,
            "3faab38385093b294c5ab72f574f27071969106599125c3245fa97d77a7d6c52",
        ),
        (
            188,
            366,
            "ec752fb1d5639844e52ac94272ed5552de562347802f8abffc0601c43d2737dc",
        ),
    ]) {
        assert!(p.exact_pin_guard_retained);
        assert_eq!(p.decoder_calls, 1);
        assert_eq!(p.geometry_sha256, hash, "Accepted C008 geometry changed");
        assert_eq!(p.decoded_vertices, vertices);
        assert_eq!(p.decoded_indices, indices);
        let raw = &p.preflight.raw;
        assert_eq!(raw.vertex_count as usize, vertices);
        assert_eq!(raw.bind_pose_count, 16);
        assert_eq!(raw.object_bytes, p.preflight.object.object_bytes);
        assert_eq!(raw.consumed_bytes, raw.object_bytes);
        assert_eq!(raw.mesh_compression, 0);
        assert!(
            raw.packed
                .iter()
                .all(|v| v.item_count == 0 && v.data_bytes == 0)
        );
        assert_eq!(raw.stream_size, 0);
        assert!(raw.stream_path.is_empty());
        assert!(!raw.skin.legacy_skin_serialized);
        assert!(raw.skin.weights_present && raw.skin.indices_present);
        let expected_components = if vertices == 464 { 2 } else { 4 };
        assert_eq!(raw.skin.weight_dimension_raw, Some(expected_components));
        assert_eq!(raw.skin.index_dimension_raw, Some(expected_components));
        assert_eq!(raw.skin.weight_components, Some(expected_components));
        assert_eq!(raw.skin.index_components, Some(expected_components));
        assert_eq!(
            raw.readability_raw,
            if vertices == 464 {
                [1, 0, 0]
            } else {
                [1, 1, 1]
            }
        );
        assert_eq!(
            raw.skin.weight_value_count,
            vertices as u64 * u64::from(raw.skin.weight_components.unwrap())
        );
        assert_eq!(
            raw.skin.index_value_count,
            vertices as u64 * u64::from(raw.skin.index_components.unwrap())
        );
    }
    assert_eq!(std::fs::read(one).unwrap(), std::fs::read(two).unwrap());
    eprintln!(
        "C009 original PASS: raw flags/counts +2decoder gates; C008 report/geometry unchanged; {}bytes raw preflight",
        a.preflight_source_bytes
    );
}
