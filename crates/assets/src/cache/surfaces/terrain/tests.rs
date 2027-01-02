use super::*;

fn binding() -> SceneBinding {
    SceneBinding {
        scene_sha256: "a".repeat(64),
        scene_schema: crate::cache::SCHEMA,
        map: "fixture".into(),
        sdk_revision: "b".repeat(40),
        box_count: 0,
        triangle_count: 0,
    }
}
fn source(path: &str) -> SourceFile {
    SourceFile {
        path: path.into(),
        sha256: "c".repeat(64),
        bytes: 42,
    }
}
fn resolved() -> TerrainMaterial {
    TerrainMaterial::Resolved {
        name: "Foliage".into(),
        material_guid: "d".repeat(32),
        definition: source("Materials/Grass.asset"),
    }
}
fn pending(reason: &str) -> TerrainMaterial {
    TerrainMaterial::Pending {
        reason: reason.into(),
    }
}
fn new(
    palette: Vec<TerrainMaterial>,
    tiles: Vec<TerrainTile>,
    deps: Vec<SourceFile>,
) -> Result<TerrainSurfaces> {
    TerrainSurfaces::new(
        binding(),
        TerrainContext::NormalRuntimeNoHoliday,
        palette,
        tiles,
        deps,
    )
}
fn tile(coord: [i32; 2]) -> TerrainTile {
    TerrainTile {
        coord,
        cells: vec![0; CELL_COUNT],
    }
}
fn empty() -> TerrainSurfaces {
    new(vec![], vec![], vec![]).unwrap()
}
fn fixture() -> TerrainSurfaces {
    let mut tile = tile([0, 0]);
    tile.cells[20 * RESOLUTION + 10] = 1;
    new(
        vec![resolved(), pending("selected layer unresolved")],
        vec![tile],
        vec![
            source("Maps/Tutorial/splat.bin"),
            source("Materials/Grass.asset"),
        ],
    )
    .unwrap()
}

fn scene_bytes() -> Vec<u8> {
    use crate::cache::{RenderVertex, SceneCache, Terrain};
    let points = [
        [0., 0., 0.],
        [0., 0., 4.],
        [4., 0., 4.],
        [0., 0., 0.],
        [4., 0., 4.],
        [4., 0., 0.],
    ];
    serde_json::to_vec(&SceneCache {
        schema: crate::cache::SCHEMA,
        map: "fixture".into(),
        sdk_revision: "b".repeat(40),
        source_version: "fixture".into(),
        rights_status: "synthetic".into(),
        sources: vec![],
        terrain: Terrain {
            origin: [0.; 2],
            spacing: 4.,
            dimensions: [2; 2],
            heights: vec![0.; 4],
        },
        spawn: [1., 0., 1.],
        yaw_degrees: 0.,
        vertices: points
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
        instances: vec![],
        box_colliders: vec![],
        triangle_colliders: vec![],
        ladders: vec![],
        diagnostics: vec![],
    })
    .unwrap()
}

#[test]
fn roundtrip_preserves_binding_context_palette_indices_and_pending_selection() {
    let cache = fixture();
    let bytes = cache.to_json().unwrap();
    let decoded = TerrainSurfaces::from_json(&bytes).unwrap();
    assert_eq!(decoded.to_json().unwrap(), bytes);
    assert_eq!(decoded.binding(), cache.binding());
    assert_eq!(decoded.context(), TerrainContext::NormalRuntimeNoHoliday);
    assert_eq!(decoded.palette(), cache.palette());
    assert_eq!(decoded.tiles(), cache.tiles());
    assert!(
        decoded
            .dependencies()
            .iter()
            .zip(cache.dependencies())
            .all(|(a, b)| same_source(a, b))
    );
    decoded.validate_binding(&binding()).unwrap();
    let mut changed = binding();
    changed.scene_sha256 = "f".repeat(64);
    assert!(decoded.validate_binding(&changed).is_err());
}

#[test]
fn exact_scene_bytes_are_bound_even_when_only_json_whitespace_changes() {
    let mut bytes = scene_bytes();
    let first = SceneBinding::from_cache_bytes(&bytes).unwrap();
    let cache = TerrainSurfaces::new(
        first.clone(),
        TerrainContext::NormalRuntimeNoHoliday,
        vec![],
        vec![],
        vec![],
    )
    .unwrap();
    cache.validate_binding(&first).unwrap();
    bytes.push(b'\n');
    let same_scene_new_bytes = SceneBinding::from_cache_bytes(&bytes).unwrap();
    assert_eq!(first.map(), same_scene_new_bytes.map());
    assert!(cache.validate_binding(&same_scene_new_bytes).is_err());
}

#[test]
fn native_z_is_reflected_once_and_cells_are_z_major_without_fallback() {
    let cache = fixture();
    let sample = cache.sample_native([40., -80.]).unwrap();
    assert_eq!((sample.tile, sample.cell), ([0, 0], [10, 20]));
    assert_eq!(sample.material, Some(&pending("selected layer unresolved")));
    let transposed = cache.sample_native([80., -40.]).unwrap();
    assert_eq!(transposed.material, Some(&resolved()));
    let missing = cache.sample_native([40., 80.]).unwrap();
    assert_eq!((missing.tile, missing.cell), ([0, -1], [10, 236]));
    assert!(missing.material.is_none());
    assert!(cache.sample_native([1024., 0.]).unwrap().material.is_none());
}

#[test]
fn coordinates_match_public_c5_f32_sampler_at_boundaries_and_negative_underflow() {
    // This compares coordinate arithmetic only. The compiler separately compares
    // material selection with TerrainEffective, including omitted-slot defaults.
    let reference = crate::terrain_surfaces::TerrainSurfaces::new(&[], &[], &[]).unwrap();
    let cache = empty();
    let before_4 = f32::from_bits(4_f32.to_bits() - 1);
    let before_1024 = f32::from_bits(1024_f32.to_bits() - 1);
    let after_1024 = f32::from_bits(1024_f32.to_bits() + 1);
    for world in [
        [0., -0.],
        [before_4, 4.],
        [4., before_4],
        [before_1024, 1024.],
        [1024., after_1024],
        [-before_1024, -1024.],
        [-1024., -after_1024],
        [-f32::EPSILON, f32::EPSILON],
        [-f32::from_bits(1), f32::from_bits(1)],
        [i32::MIN as f32 * TILE_SIZE, 0.],
        [
            f32::from_bits((i32::MAX as f32 * TILE_SIZE).to_bits() - 1),
            0.,
        ],
    ] {
        let expected = reference.sample(world).unwrap();
        let actual = cache.sample_native([world[0], -world[1]]).unwrap();
        assert_eq!(
            (actual.tile, actual.cell),
            (expected.tile_coord, expected.cell_xz),
            "{world:?}"
        );
    }
    let small_negative = cache.sample_native([-f32::EPSILON, 0.]).unwrap();
    assert_eq!((small_negative.tile[0], small_negative.cell[0]), (-1, 255));
    let underflow = cache.sample_native([-f32::from_bits(1), 0.]).unwrap();
    assert_eq!((underflow.tile[0], underflow.cell[0]), (0, 0));
}

#[test]
fn all_source_cells_keep_the_same_public_c5_coordinate_lookup() {
    let reference = crate::terrain_surfaces::TerrainSurfaces::new(&[], &[], &[]).unwrap();
    let cache = empty();
    for coord in [[-1, -1], [-1, 0], [0, -1], [0, 0]] {
        for z in 0..RESOLUTION {
            for x in 0..RESOLUTION {
                let world = [
                    coord[0] as f32 * TILE_SIZE + x as f32 * 4. + 2.,
                    coord[1] as f32 * TILE_SIZE + z as f32 * 4. + 2.,
                ];
                let expected = reference.sample(world).unwrap();
                let actual = cache.sample_native([world[0], -world[1]]).unwrap();
                assert_eq!(
                    (actual.tile, actual.cell),
                    (expected.tile_coord, expected.cell_xz)
                );
                assert_eq!((actual.tile, actual.cell), (coord, [x, z]));
            }
        }
    }
}

#[test]
fn nonfinite_and_i32_overflow_are_errors_even_when_no_tile_is_present() {
    let cache = empty();
    for value in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        i32::MAX as f32 * TILE_SIZE,
        i32::MIN as f32 * TILE_SIZE - 262_144.,
        f32::MAX,
    ] {
        assert!(cache.sample_native([value, 0.]).is_err());
        assert!(cache.sample_native([0., -value]).is_err());
    }
    // Both axes must be validated before an absent tile can yield None.
    assert!(cache.sample_native([1024., f32::NAN]).is_err());
}

#[test]
fn tile_shape_indices_coordinate_uniqueness_and_palette_coverage_fail_closed() {
    for len in [0, CELL_COUNT - 1, CELL_COUNT + 1] {
        assert!(
            new(
                vec![pending("x")],
                vec![TerrainTile {
                    coord: [0; 2],
                    cells: vec![0; len]
                }],
                vec![]
            )
            .is_err()
        );
    }
    let mut bad = tile([0; 2]);
    bad.cells[CELL_COUNT - 1] = 255;
    assert!(new(vec![pending("x")], vec![bad], vec![]).is_err());
    assert!(new(vec![], vec![tile([0; 2])], vec![]).is_err());
    assert!(
        new(vec![pending("x")], vec![], vec![])
            .unwrap_err()
            .contains("unused")
    );
    assert!(
        new(vec![pending("x")], vec![tile([0; 2]), tile([0; 2])], vec![])
            .unwrap_err()
            .contains("duplicate")
    );
    let cache = new(
        vec![pending("x")],
        vec![tile([1, 0]), tile([-1, 0])],
        vec![],
    )
    .unwrap();
    assert_eq!(
        cache.tiles().iter().map(|t| t.coord).collect::<Vec<_>>(),
        [[-1, 0], [1, 0]]
    );
}

#[test]
fn palette_cap_and_exact_duplicates_do_not_normalize_distinct_entries() {
    let mut data = tile([0; 2]);
    for (index, cell) in data.cells.iter_mut().enumerate() {
        *cell = (index % MAX_PALETTE) as u8;
    }
    let palette = (0..MAX_PALETTE)
        .map(|i| pending(&format!("unknown {i}")))
        .collect();
    let cache = new(palette, vec![data], vec![]).unwrap();
    assert_eq!(
        cache.sample_native([508., 0.]).unwrap().material,
        Some(&pending("unknown 127"))
    );
    assert!(new(vec![pending("x"); MAX_PALETTE + 1], vec![], vec![]).is_err());
    assert!(
        new(
            vec![resolved(), resolved()],
            vec![],
            vec![source("Materials/Grass.asset")]
        )
        .unwrap_err()
        .contains("duplicate")
    );
    assert!(
        new(vec![pending("x"), pending("x")], vec![], vec![])
            .unwrap_err()
            .contains("duplicate")
    );
    let mut tile = tile([0; 2]);
    tile.cells[1] = 1;
    let distinct = new(
        vec![pending("Selected"), pending("selected")],
        vec![tile],
        vec![],
    )
    .unwrap();
    assert_ne!(distinct.palette()[0], distinct.palette()[1]);
}

#[test]
fn definitions_must_match_manifest_path_hash_and_byte_count_exactly() {
    let original = source("Materials/Grass.asset");
    for change in 0..4 {
        let mut dependency = original.clone();
        match change {
            0 => dependency.path = "Materials/Other.asset".into(),
            1 => dependency.path = "materials/grass.asset".into(),
            2 => dependency.sha256 = "e".repeat(64),
            _ => dependency.bytes += 1,
        }
        assert!(new(vec![resolved()], vec![tile([0; 2])], vec![dependency]).is_err());
    }
    assert!(new(vec![resolved()], vec![tile([0; 2])], vec![]).is_err());
    // Different valid paths may legitimately contain identical bytes.
    assert!(
        new(
            vec![resolved()],
            vec![tile([0; 2])],
            vec![original, source("Other/identical.asset")]
        )
        .is_ok()
    );
}

#[test]
fn dependency_paths_hashes_counts_and_declared_byte_work_are_bounded() {
    for path in [
        "",
        "/absolute",
        "a//b",
        "a/../b",
        "./a",
        "a/./b",
        "a\\b",
        "D:/a",
        "a\n",
        "a. ",
        "a./b",
        "a /b",
        "a?b",
    ] {
        assert!(validate_dependencies(&[source(path)]).is_err(), "{path:?}");
    }
    assert!(validate_dependencies(&[source(&"x".repeat(MAX_TEXT + 1))]).is_err());
    assert!(validate_dependencies(&[source("a"), source("A")]).is_err());
    assert!(validate_dependencies(&vec![source("a"); MAX_DEPENDENCIES + 1]).is_err());
    let mut invalid = source("a");
    invalid.sha256 = "A".repeat(64);
    assert!(validate_dependencies(&[invalid]).is_err());
    let mut huge = source("a");
    huge.bytes = MAX_FILE_BYTES + 1;
    assert!(validate_dependencies(&[huge]).is_err());
    let mut a = source("a");
    a.bytes = MAX_FILE_BYTES;
    let mut b = source("b");
    b.bytes = MAX_FILE_BYTES;
    validate_dependencies(&[a.clone(), b.clone()]).unwrap();
    assert!(validate_dependencies(&[a, b, source("c")]).is_err());
}

#[test]
fn invalid_material_text_guid_and_definition_do_not_become_resolved_defaults() {
    for change in 0..6 {
        let mut material = resolved();
        let TerrainMaterial::Resolved {
            name,
            material_guid,
            definition,
        } = &mut material
        else {
            unreachable!()
        };
        match change {
            0 => *name = String::new(),
            1 => *name = "x\0y".into(),
            2 => *material_guid = "A".repeat(32),
            3 => *material_guid = "d".repeat(31),
            4 => *material_guid = "0".repeat(32),
            _ => definition.bytes = MAX_FILE_BYTES + 1,
        }
        assert!(
            new(
                vec![material],
                vec![tile([0; 2])],
                vec![source("Materials/Grass.asset")]
            )
            .is_err()
        );
    }
    assert!(new(vec![pending("")], vec![tile([0; 2])], vec![]).is_err());
    assert!(
        new(
            vec![pending(&"x".repeat(MAX_TEXT + 1))],
            vec![tile([0; 2])],
            vec![]
        )
        .is_err()
    );
}

#[test]
fn wire_rejects_unknown_context_schema_fields_and_oversized_input() {
    let base: serde_json::Value = serde_json::from_slice(&empty().to_json().unwrap()).unwrap();
    for change in 0..6 {
        let mut value = base.clone();
        match change {
            0 => value["format"] = "native-collision-surfaces".into(),
            1 => value["schema"] = 2.into(),
            2 => value["context"] = "holiday_inferred_from_clock".into(),
            3 => value["extra"] = true.into(),
            4 => value["binding"]["extra"] = true.into(),
            _ => {
                value["palette"] =
                    serde_json::json!([{"state":"pending", "reason":"x", "extra":true}])
            }
        }
        assert!(TerrainSurfaces::from_json(&serde_json::to_vec(&value).unwrap()).is_err());
    }
    assert!(TerrainSurfaces::from_json(&vec![b' '; MAX_JSON_BYTES + 1]).is_err());
    let mut writer = BudgetWriter {
        written: MAX_JSON_BYTES,
    };
    assert!(io::Write::write(&mut writer, b"x").is_err());
}

#[test]
fn every_wire_collection_stops_before_an_excess_invalid_typed_element() {
    let base: serde_json::Value = serde_json::from_slice(&empty().to_json().unwrap()).unwrap();
    for (field, count, element) in [
        (
            "palette",
            MAX_PALETTE,
            serde_json::json!({"state":"pending", "reason":"x"}),
        ),
        (
            "tiles",
            MAX_TILES,
            serde_json::json!({"coord":[0,0], "cells":[]}),
        ),
        (
            "dependencies",
            MAX_DEPENDENCIES,
            serde_json::to_value(source("a")).unwrap(),
        ),
    ] {
        let mut value = base.clone();
        let mut elements = vec![element; count];
        elements.push(serde_json::Value::Null);
        value[field] = elements.into();
        let error = TerrainSurfaces::from_json(&serde_json::to_vec(&value).unwrap()).unwrap_err();
        assert!(
            error.contains("terrain collection budget exceeded"),
            "{field}: {error}"
        );
    }
    let mut value = base;
    let mut cells = vec![serde_json::json!(0); CELL_COUNT];
    cells.push(serde_json::Value::Null);
    value["tiles"] = serde_json::json!([{"coord":[0,0], "cells":cells}]);
    let error = TerrainSurfaces::from_json(&serde_json::to_vec(&value).unwrap()).unwrap_err();
    assert!(
        error.contains("terrain collection budget exceeded"),
        "{error}"
    );
}

#[test]
fn construction_discards_excess_owned_capacity() {
    let mut material = resolved();
    if let TerrainMaterial::Resolved {
        name, definition, ..
    } = &mut material
    {
        name.reserve(1024 * 1024);
        definition.path.reserve(1024 * 1024);
    }
    let mut dependency = source("Materials/Grass.asset");
    dependency.path.reserve(1024 * 1024);
    let mut tile = tile([0; 2]);
    tile.cells.reserve(CELL_COUNT * 4);
    let cache = new(vec![material], vec![tile], vec![dependency]).unwrap();
    let TerrainMaterial::Resolved {
        name, definition, ..
    } = &cache.palette()[0]
    else {
        unreachable!()
    };
    assert!(name.capacity() < 1024);
    assert!(definition.path.capacity() < 1024);
    assert!(cache.dependencies()[0].path.capacity() < 1024);
    assert!(cache.tiles()[0].cells.capacity() < CELL_COUNT * 2);
}
