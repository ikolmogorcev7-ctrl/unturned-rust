#![cfg(feature = "import-bundles")]
//! Explicit source integration; all products remain in isolated Agent2 runtime.
use native_assets::{
    bundle::witness::{RigidbodyPresence, WitnessStatus, validate_witness_links},
    surface_witness,
};
use std::path::PathBuf;
#[test]
#[ignore = "requires explicit original Tutorial and isolated Agent2 runtime"]
fn original_tutorial_runtime_witness_and_unchanged_legacy_geometry() {
    let root = PathBuf::from(
        std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Choose original source explicitly"),
    );
    let outputs = PathBuf::from(
        std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("Use tools/dev.ps1 -Agent2"),
    );
    let scratch = PathBuf::from(std::env::var_os("TEMP").unwrap());
    let name = std::env::var("UNTURNED_WITNESS_REPORT_NAME")
        .unwrap_or_else(|_| "content-007-witness-v1.json".into());
    assert!(!name.is_empty() && !name.contains(['/', '\\', ':']) && !name.ends_with(['.', ' ']));
    let report = surface_witness::write_tutorial_witness_report(
        &root,
        &scratch,
        &outputs.join(name),
        "installed-version-unverified",
    )
    .unwrap();
    assert_eq!(report.schema, 1);
    assert!(report.sources_verified_unchanged);
    assert_eq!(report.prefabs.len(), 6);
    assert_eq!(report.selected_placement_count, 47);
    assert_eq!(
        report.container.sha256,
        "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf"
    );
    assert!(
        report.blockers.is_empty(),
        "Unexpected source witness blockers: {:?}",
        report.blockers
    );
    assert_eq!(
        report
            .prefabs
            .iter()
            .map(|p| p.witness.colliders.len())
            .sum::<usize>(),
        7
    );
    for prefab in &report.prefabs {
        validate_witness_links(
            &prefab.collider_surfaces,
            &prefab.collider_queries,
            &prefab.witness,
        )
        .unwrap();
        assert!(
            prefab
                .witness
                .colliders
                .iter()
                .all(|c| c.status == WitnessStatus::Resolved)
        );
        for binding in &prefab.witness.colliders {
            assert!(!binding.owner_to_root.is_empty());
            for index in &binding.owner_to_root {
                let node = &prefab.witness.nodes[*index];
                assert_eq!(node.components.status, WitnessStatus::Resolved);
                assert!(node.game_object.object_sha256.is_some());
                assert!(node.name.value.is_some());
                if node.components.rigidbody_presence == RigidbodyPresence::ConfirmedAbsent {
                    assert!(
                        node.components
                            .entries
                            .iter()
                            .all(|e| e.component.status == WitnessStatus::Resolved
                                && e.owner_matches_node == Some(true))
                    );
                    assert!(node.components.rigidbody_ordinals.is_empty());
                }
            }
        }
    }
    if std::env::var_os("UNTURNED_WITNESS_CHECK_C006").is_some() {
        let c6 = outputs.join("content-007-c006-regression.json");
        native_assets::surface_import::write_tutorial_surface_report_with_context(
            &root,
            &scratch,
            &c6,
            "installed-version-unverified",
            native_assets::terrain_effective::TerrainContext::normal_runtime_no_holiday(),
        )
        .unwrap();
        assert_eq!(
            native_assets::source::fingerprint(&c6).unwrap().1,
            "b87e7d04ad97f4355edcd74b2c0830353b6156ced3daee364ce7560e42ad8153"
        );
    }
    if std::env::var_os("UNTURNED_CHECK_LEGACY_IMPORT").is_some() {
        let cache = PathBuf::from(std::env::var_os("UNTURNED_AGENT_CACHE").unwrap());
        let file = cache.join("content-007-tutorial.native-scene.json");
        native_assets::preview::import_tutorial(&root, &scratch, "installed-version-unverified")
            .unwrap()
            .save_new(&file)
            .unwrap();
        assert_eq!(
            native_assets::source::fingerprint(&file).unwrap().1,
            "a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771"
        );
    }
}
