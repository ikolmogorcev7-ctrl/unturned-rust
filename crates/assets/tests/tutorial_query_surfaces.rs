#![cfg(feature = "import-bundles")]
//! Source metadata only. Explicit caller context; no runtime/audio/cache changes.
use native_assets::{
    bundle::surfaces::{
        query::{FactStatus, HierarchyStatus, ReferenceStatus},
        tags::TagNameStatus,
        validate_ranges,
    },
    source, surface_import,
    terrain_effective::{EditorMode, EffectiveTerrainStatus, Holiday, TerrainContext},
};
use std::path::PathBuf;

#[test]
#[ignore = "requires original Tutorial and isolated Agent2 runtime"]
fn original_tutorial_query_facts_effective_terrain_and_frozen_cache() {
    let root = PathBuf::from(
        std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Select original source explicitly"),
    );
    let outputs = PathBuf::from(
        std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("Use tools/dev.ps1 -Agent2"),
    );
    let scratch = PathBuf::from(std::env::var_os("TEMP").unwrap());
    let name = std::env::var("UNTURNED_QUERY_SURFACE_REPORT_NAME")
        .unwrap_or_else(|_| "content-006-surfaces-v1.json".into());
    assert!(!name.is_empty() && !name.contains(['/', '\\', ':']) && !name.ends_with(['.', ' ']));
    let report = surface_import::write_tutorial_surface_report_with_context(
        &root,
        &scratch,
        &outputs.join(name),
        "installed-version-unverified",
        TerrainContext::normal_runtime_no_holiday(),
    )
    .unwrap();
    assert_eq!(report.schema, 2);
    assert!(report.sources_verified_unchanged);
    assert_eq!(
        report.container.sha256,
        "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf"
    );
    assert_eq!(report.prefab_surfaces.len(), 6);
    assert_eq!(report.instances.len(), 47);
    assert_eq!(report.terrain_points.len(), 4225);
    assert_eq!(report.terrain_materials.len(), 8);
    assert!(
        report.blockers.is_empty(),
        "Unexpected source blockers: {:?}",
        report.blockers
    );
    assert_eq!(
        report
            .prefab_surfaces
            .iter()
            .map(|p| p.collider_surfaces.len())
            .sum::<usize>(),
        7
    );
    assert_eq!(
        report.tag_catalog.custom_tags.get(12).map(String::as_str),
        Some("Ground")
    );
    for prefab in &report.prefab_surfaces {
        validate_ranges(
            &prefab.collider_surfaces,
            prefab.box_count,
            prefab.triangle_count,
        )
        .unwrap();
        native_assets::bundle::surfaces::query::validate_query_links(
            &prefab.collider_surfaces,
            &prefab.collider_queries,
        )
        .unwrap();
        for (collider, facts) in prefab
            .collider_surfaces
            .iter()
            .zip(&prefab.collider_queries)
        {
            let q = &facts.query;
            let expected = match (prefab.asset_name.as_str(), collider.collider.class_id) {
                ("Poster_0" | "Table_Wood_0" | "Ladder_Wood_0", _) => (16, 20007, "Medium", true),
                ("Tutorial_0", 64) | ("Tank_Fuel_0", 64) => (15, 20006, "Large", true),
                ("Camera_0", 65) => (17, 20008, "Small", false),
                ("Tank_Fuel_0", 65) => (21, 20013, "Clip", true),
                _ => panic!("Unexpected source collider in selected Tutorial slice"),
            };
            assert_eq!(q.owner.status, ReferenceStatus::Resolved);
            assert_eq!(q.owner.target.as_ref().unwrap().class_id, 1);
            assert_eq!(q.owner_matches_traversed_game_object, Some(true));
            assert_eq!(q.layer.status, FactStatus::Present);
            assert_eq!(q.tag_id.status, FactStatus::Present);
            assert_eq!(q.is_trigger.status, FactStatus::Present);
            assert_eq!(q.enabled.status, FactStatus::Present);
            assert_eq!(q.layer.value, Some(expected.0));
            assert_eq!(q.tag_id.value, Some(expected.1));
            assert_eq!(q.tag_name.name.as_deref(), Some(expected.2));
            assert_eq!(q.block_collision_layer_member, Some(expected.3));
            assert_eq!(q.is_trigger.value, Some(false));
            assert_eq!(q.enabled.value, Some(true));
            assert!(matches!(
                q.tag_name.status,
                TagNameStatus::BuiltIn | TagNameStatus::InstalledCustom
            ));
            assert_eq!(q.hierarchy.status, HierarchyStatus::CompleteToPrefabRoot);
            assert_eq!(q.hierarchy.authored_active_in_prefab, Some(true));
            assert!(!q.hierarchy.owner_to_root.is_empty());
            assert!(
                q.hierarchy
                    .owner_to_root
                    .iter()
                    .all(|n| n.active_self.status == FactStatus::Present)
            );
        }
    }
    let effective = report.effective_terrain.as_ref().unwrap();
    assert!(!effective.context.should_use_holiday_redirects);
    assert_eq!(effective.context.holiday, Holiday::None);
    assert_eq!(effective.context.editor, EditorMode::Disabled);
    assert_eq!(effective.layers.len(), 32);
    for layer in &effective.layers {
        assert!(matches!(
            layer.status,
            EffectiveTerrainStatus::Resolved | EffectiveTerrainStatus::ResolvedNoPhysicalName
        ));
        assert_eq!(layer.initial_guid, layer.effective_guid);
        assert!(layer.material_provenance.is_some());
        assert!(layer.redirect_chain.iter().all(Option::is_none));
    }
    for point in &report.terrain_points {
        let slot = effective
            .layers
            .iter()
            .find(|l| {
                l.tile_coord == point.selection.tile_coord
                    && Some(l.layer) == point.selection.selected_layer
            })
            .unwrap();
        assert_eq!(slot.effective_guid, point.selection.material_guid);
        assert_eq!(
            slot.effective_physical_name,
            point.selection.source_physical_name
        );
    }
    if std::env::var_os("UNTURNED_CHECK_LEGACY_IMPORT").is_some() {
        let cache = PathBuf::from(std::env::var_os("UNTURNED_AGENT_CACHE").unwrap());
        let legacy_name = std::env::var("UNTURNED_QUERY_SURFACE_LEGACY_NAME")
            .unwrap_or_else(|_| "content-006-tutorial.native-scene.json".into());
        assert!(
            !legacy_name.is_empty()
                && !legacy_name.contains(['/', '\\', ':'])
                && !legacy_name.ends_with(['.', ' '])
        );
        let file = cache.join(legacy_name);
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
