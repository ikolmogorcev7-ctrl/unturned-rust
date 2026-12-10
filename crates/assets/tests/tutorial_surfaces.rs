#![cfg(feature = "import-bundles")]
//! Explicit source integration: metadata only; no CLI/audio/cache schema changes.
use native_assets::{source, surface_import};
use std::path::PathBuf;
#[test]
#[ignore = "requires explicit original Tutorial root and own Agent2 runtime"]
fn original_tutorial_surface_inventory_and_legacy_cache_regression() {
    let root = PathBuf::from(
        std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Select original source explicitly"),
    );
    let outputs = PathBuf::from(
        std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("Use tools/dev.ps1 -Agent2"),
    );
    let scratch = PathBuf::from(std::env::var_os("TEMP").unwrap());
    let name = std::env::var("UNTURNED_SURFACE_REPORT_NAME")
        .unwrap_or_else(|_| "content-005-surfaces-v1.json".into());
    assert!(!name.is_empty() && !name.contains(['/', '\\', ':']) && !name.ends_with(['.', ' ']));
    let report = surface_import::write_tutorial_surface_report(
        &root,
        &scratch,
        &outputs.join(name),
        "installed-version-unverified",
    )
    .unwrap();
    assert_eq!(
        report.container.sha256,
        "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf"
    );
    assert_eq!(report.prefab_surfaces.len(), 6);
    assert_eq!(report.instances.len(), 47);
    assert_eq!(report.terrain_points.len(), 65 * 65);
    for prefab in &report.prefab_surfaces {
        native_assets::bundle::surfaces::validate_ranges(
            &prefab.collider_surfaces,
            prefab.box_count,
            prefab.triangle_count,
        )
        .unwrap();
    }
    assert!(report.sources_verified_unchanged);
    assert!(
        surface_import::write_tutorial_surface_report(
            &root,
            &scratch,
            &root.join("surface-report-must-not-be-written.json"),
            "synthetic"
        )
        .is_err()
    );
    if std::env::var_os("UNTURNED_CHECK_LEGACY_IMPORT").is_some() {
        let cache = PathBuf::from(std::env::var_os("UNTURNED_AGENT_CACHE").unwrap());
        let file = cache.join("content-005-tutorial.native-scene.json");
        native_assets::preview::import_tutorial(&root, &scratch, "installed-version-unverified")
            .unwrap()
            .save_new(&file)
            .unwrap();
        assert_eq!(
            source::fingerprint(&file).unwrap().1,
            "a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771"
        );
    }
}
