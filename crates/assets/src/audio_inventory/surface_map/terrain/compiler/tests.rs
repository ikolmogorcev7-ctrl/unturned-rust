use super::*;
use crate::{
    cache::{Instance, RenderVertex, SCHEMA, SceneCache, Terrain},
    terrain_effective::{DEFAULT_MATERIAL_GUID, DefinitionProvenance, ExplicitGuidRef},
};

const A: &str = "0123456789abcdef0123456789abcdef";
const B: &str = "abcdef0123456789abcdef0123456789";
const UNKNOWN: &str = "11111111111111111111111111111111";
const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const PATH_A: &str = "Bundles/Assets/Landscapes/A.asset";
const PATH_B: &str = "Bundles/Assets/Landscapes/B.asset";

fn binding() -> SceneBinding {
    let floor = [
        [0., 0., 0.],
        [0., 0., 4.],
        [4., 0., 4.],
        [0., 0., 0.],
        [4., 0., 4.],
        [4., 0., 0.],
    ];
    let scene = SceneCache {
        schema: SCHEMA,
        map: "Tutorial".into(),
        sdk_revision: "c".repeat(40),
        source_version: "synthetic".into(),
        rights_status: "synthetic".into(),
        sources: vec![],
        terrain: Terrain {
            origin: [0.; 2],
            spacing: 4.,
            dimensions: [2, 2],
            heights: vec![0.; 4],
        },
        spawn: [0., 1., 0.],
        yaw_degrees: 0.,
        vertices: floor
            .into_iter()
            .map(|position| RenderVertex {
                position,
                color: [1.; 3],
                uv: [0.; 2],
                texture: -1,
            })
            .collect(),
        terrain_vertices: 6,
        texture_side: 1,
        textures: vec![],
        instances: Vec::<Instance>::new(),
        box_colliders: vec![],
        triangle_colliders: vec![],
        ladders: vec![],
        diagnostics: vec![],
    };
    SceneBinding::from_cache_bytes(&serde_json::to_vec(&scene).unwrap()).unwrap()
}

fn tile(coord: [i32; 2], guids: &[Option<&str>]) -> TileDefinition {
    TileDefinition {
        coord,
        material_guids: guids.iter().map(|guid| guid.map(str::to_owned)).collect(),
    }
}
fn splat(coord: [i32; 2], weights: [u8; 8]) -> SplatmapTile {
    SplatmapTile {
        coord,
        weights: vec![weights; CELL_COUNT],
    }
}
fn definition(guid: &str, physical: &str) -> ResolvedDefinition {
    ResolvedDefinition {
        guid: guid.into(),
        name: "synthetic".into(),
        kind: "SDG.Unturned.LandscapeMaterialAsset, Assembly-CSharp".into(),
        legacy_id: None,
        prefab_path: None,
        texture_path: None,
        mask_path: None,
        physics_material: Some(physical.into()),
        rubble_destroy: false,
    }
}
fn source(path: &str) -> SourceFile {
    SourceFile {
        path: path.into(),
        sha256: SHA.into(),
        bytes: 17,
    }
}
fn redirect<'a>(guid: &'a str, path: &'a str) -> TerrainMaterialRedirects<'a> {
    TerrainMaterialRedirects {
        guid,
        christmas: ExplicitGuidRef::Absent,
        halloween: ExplicitGuidRef::Absent,
        april_fools: ExplicitGuidRef::Absent,
        provenance: DefinitionProvenance { path, sha256: SHA },
    }
}
fn name(cache: &TerrainSurfaces, tile: usize, cell: usize) -> Option<&str> {
    match &cache.palette()[usize::from(cache.tiles()[tile].cells[cell])] {
        TerrainMaterial::Resolved { name, .. } => Some(name),
        TerrainMaterial::Pending { .. } => None,
    }
}

#[test]
fn dominant_raw_weights_first_ties_all_zero_and_source_axes_are_preserved() {
    let tiles = [tile([0, 0], &[Some(A), Some(B)])];
    let mut splat = splat([0, 0], [0; 8]);
    splat.weights[0] = [200, 200, 0, 0, 0, 0, 0, 0];
    splat.weights[1] = [99, 100, 0, 0, 0, 0, 0, 0];
    splat.weights[256 + 2] = [9, 9, 0, 0, 0, 0, 0, 0];
    splat.weights[2 * 256 + 1] = [1, 2, 0, 0, 0, 0, 0, 0];
    let materials = [definition(A, "TILE_STATIC"), definition(B, "Gravel")];
    let redirects = [redirect(A, PATH_A), redirect(B, PATH_B)];
    let deps = [source(PATH_A), source(PATH_B)];
    let expected_binding = binding();
    let cache = compile(
        expected_binding.clone(),
        &tiles,
        &[splat],
        &materials,
        &redirects,
        &deps,
    )
    .unwrap();
    cache.validate_binding(&expected_binding).unwrap();
    assert_eq!(cache.context(), CacheContext::NormalRuntimeNoHoliday);
    assert_eq!(cache.palette().len(), 2);
    assert_eq!(name(&cache, 0, 0), Some("Tile"));
    assert_eq!(name(&cache, 0, 1), Some("Gravel"));
    assert_eq!(name(&cache, 0, 99), Some("Tile")); // All-zero cell selects slot0.
    assert_eq!(name(&cache, 0, 256 + 2), Some("Tile"));
    assert_eq!(name(&cache, 0, 2 * 256 + 1), Some("Gravel"));
    let sample = cache.sample_native([6., -10.]).unwrap();
    assert_eq!(sample.cell, [1, 2]);
    assert!(
        matches!(sample.material, Some(TerrainMaterial::Resolved { name, .. }) if name == "Gravel")
    );
}

#[test]
fn constructor_default_unused_invalid_slots_and_selected_unknowns_do_not_get_fallbacks() {
    let materials = [
        definition(DEFAULT_MATERIAL_GUID, "Foliage"),
        definition(A, "Tile"),
    ];
    let redirects = [redirect(DEFAULT_MATERIAL_GUID, PATH_B), redirect(A, PATH_A)];
    let deps = [source(PATH_A), source(PATH_B)];
    let cache = compile(
        binding(),
        &[tile([0; 2], &[])],
        &[splat([0; 2], [0; 8])],
        &materials,
        &redirects,
        &deps,
    )
    .unwrap();
    assert_eq!(cache.palette().len(), 1); // No entries for unused constructor-invalid slots.
    assert_eq!(name(&cache, 0, 0), Some("Foliage"));
    let invalid = compile(
        binding(),
        &[tile([0; 2], &[None])],
        &[splat([0; 2], [0; 8])],
        &materials,
        &redirects,
        &deps,
    )
    .unwrap();
    assert!(name(&invalid, 0, 0).is_none()); // Explicit null overrides constructor default.
    let unknown = compile(
        binding(),
        &[tile([0; 2], &[Some(A), Some(UNKNOWN)])],
        &[splat([0; 2], [3, 4, 0, 0, 0, 0, 0, 0])],
        &materials,
        &redirects,
        &deps,
    )
    .unwrap();
    assert_eq!(unknown.palette().len(), 1);
    assert!(matches!(
        &unknown.palette()[0],
        TerrainMaterial::Pending { .. }
    ));
    assert!(name(&unknown, 0, 0).is_none()); // Known runner-up Tile is not selected.
    let no_name = compile(
        binding(),
        &[tile([0; 2], &[Some(A)])],
        &[splat([0; 2], [0; 8])],
        &[definition(A, "NONE")],
        &[redirect(A, PATH_A)],
        &[source(PATH_A)],
    )
    .unwrap();
    assert!(name(&no_name, 0, 0).is_none());
}

#[test]
fn missing_splats_and_missing_or_wrong_definition_provenance_are_pending() {
    let tiles = [tile([0; 2], &[Some(A)])];
    let splats = [splat([0; 2], [0; 8])];
    let materials = [definition(A, "Tile")];
    let redirects = [redirect(A, PATH_A)];
    let deps = [source(PATH_A)];
    let missing = compile(binding(), &tiles, &[], &materials, &redirects, &deps).unwrap();
    assert!(
        matches!(&missing.palette()[0], TerrainMaterial::Pending { reason } if reason.contains("splatmap"))
    );
    assert!(missing.tiles()[0].cells.iter().all(|&id| id == 0));
    for has_redirect in [false, true] {
        let missing = compile(
            binding(),
            &tiles,
            &splats,
            &materials,
            if has_redirect { &redirects } else { &[] },
            &[],
        )
        .unwrap();
        assert!(name(&missing, 0, 0).is_none());
    }
    let mut wrong = source(PATH_A);
    wrong.sha256 = "b".repeat(64);
    let mismatched = compile(binding(), &tiles, &splats, &materials, &redirects, &[wrong]).unwrap();
    assert!(name(&mismatched, 0, 0).is_none());
    let resolved = compile(binding(), &tiles, &splats, &materials, &redirects, &deps).unwrap();
    assert!(
        matches!(&resolved.palette()[0], TerrainMaterial::Resolved { definition, .. }
        if definition.path == PATH_A && definition.sha256 == SHA && definition.bytes == 17)
    );
}

#[test]
fn sorting_and_first_used_palette_are_repeatable_without_unused_entries() {
    let materials = [
        definition(A, "Tile"),
        definition(B, "Gravel"),
        definition(UNKNOWN, "Unused"),
    ];
    let redirects = [redirect(A, PATH_A), redirect(B, PATH_B)];
    let deps = [source(PATH_B), source(PATH_A)];
    let ordered = [tile([-1, 0], &[Some(B)]), tile([1, 2], &[Some(A)])];
    let reversed = [ordered[1].clone(), ordered[0].clone()];
    let splats = [splat([1, 2], [0; 8]), splat([-1, 0], [0; 8])];
    let a = compile(binding(), &ordered, &splats, &materials, &redirects, &deps).unwrap();
    let b = compile(
        binding(),
        &reversed,
        &splats,
        &materials,
        &redirects,
        &[source(PATH_A), source(PATH_B)],
    )
    .unwrap();
    assert_eq!(a.to_json().unwrap(), b.to_json().unwrap());
    assert_eq!(a.tiles()[0].coord, [-1, 0]);
    assert_eq!(a.palette().len(), 2);
    assert_eq!(name(&a, 0, 0), Some("Gravel"));
    assert_eq!(name(&a, 1, 0), Some("Tile"));
    assert_eq!(a.tiles()[0].cells[0], 0);
    assert_eq!(a.tiles()[1].cells[0], 1);
}

#[test]
fn dependency_and_source_input_bounds_are_checked_before_cooking() {
    let materials = [definition(A, "Tile")];
    let redirects = [redirect(A, PATH_A)];
    let tiles = [tile([0; 2], &[Some(A)])];
    let mut duplicate = source(PATH_A);
    duplicate.path = PATH_A.to_ascii_lowercase();
    assert!(
        compile(
            binding(),
            &tiles,
            &[],
            &materials,
            &redirects,
            &[source(PATH_A), duplicate]
        )
        .is_err()
    );
    let mut huge = source(PATH_A);
    huge.bytes = crate::cache::surfaces::terrain::MAX_FILE_BYTES + 1;
    assert!(compile(binding(), &tiles, &[], &materials, &redirects, &[huge]).is_err());
    let too_many = vec![tile([0; 2], &[Some(A)]); MAX_TILES + 1];
    assert!(
        compile(
            binding(),
            &too_many,
            &[],
            &materials,
            &redirects,
            &[source(PATH_A)]
        )
        .is_err()
    );
    let short = SplatmapTile {
        coord: [0; 2],
        weights: vec![[0; 8]; 1],
    };
    assert!(
        compile(
            binding(),
            &tiles,
            &[short],
            &materials,
            &redirects,
            &[source(PATH_A)]
        )
        .is_err()
    );
    let mut bad = source(PATH_A);
    bad.path = "../escape.asset".into();
    assert!(compile(binding(), &tiles, &[], &materials, &redirects, &[bad]).is_err());
}

#[test]
fn palette_reuses_exact_entries_and_rejects_overflow_before_an_index_is_published() {
    let mut palette = Vec::new();
    for index in 0..MAX_PALETTE {
        let material = TerrainMaterial::Resolved {
            name: "Tile".into(),
            material_guid: format!("{:032x}", index + 1),
            definition: source(PATH_A),
        };
        assert_eq!(intern(&mut palette, material.clone()).unwrap(), index as u8);
        assert_eq!(intern(&mut palette, material).unwrap(), index as u8);
    }
    assert!(intern(&mut palette, pending("new unknown material")).is_err());
    assert_eq!(palette.len(), MAX_PALETTE);
}
