//! Cross-crate geometry contract; no window, GPU or original content is needed.
//! The engine is the independent source of triangle vertices for these fixtures.

use native_assets::cache::{RenderVertex, SCHEMA, SceneCache, Terrain};
use native_engine::terrain::HeightField;

fn terrain(origin: [f32; 2], spacing: f32, dimensions: [usize; 2]) -> Terrain {
    let heights = (0..dimensions[1])
        .flat_map(|z| {
            (0..dimensions[0]).map(move |x| {
                // Exact eighths, asymmetric in X/Z and deliberately nonplanar.
                ((x * 17 + z * 31 + (x * z) % 13) % 101) as f32 * 0.125 - 6.25
            })
        })
        .collect();
    Terrain {
        origin,
        spacing,
        dimensions,
        heights,
    }
}

fn engine(terrain: &Terrain) -> HeightField {
    HeightField::new(
        terrain.origin,
        terrain.spacing,
        terrain.dimensions,
        terrain.heights.clone(),
    )
    .unwrap()
}

fn vertex(position: [f32; 3]) -> RenderVertex {
    RenderVertex {
        position,
        color: [1.0; 3],
        uv: [0.0; 2],
        texture: -1,
    }
}

fn engine_prefix(field: &HeightField) -> Vec<RenderVertex> {
    let [columns, rows] = field.dimensions();
    let mut vertices = Vec::new();
    for z in 0..rows - 1 {
        for x in 0..columns - 1 {
            for triangle in field.cell_triangles(x, z).unwrap() {
                vertices.extend(triangle.map(vertex));
            }
        }
    }
    vertices
}

fn scene(terrain: Terrain) -> SceneCache {
    let field = engine(&terrain);
    let vertices = engine_prefix(&field);
    SceneCache {
        schema: SCHEMA,
        map: "terrain-grid-fixture".into(),
        sdk_revision: "b".repeat(40),
        source_version: "synthetic".into(),
        rights_status: "synthetic".into(),
        sources: vec![],
        terrain,
        spawn: field.vertex(0, 0).unwrap(),
        yaw_degrees: 0.0,
        terrain_vertices: vertices.len(),
        vertices,
        texture_side: 1,
        textures: vec![],
        instances: vec![],
        box_colliders: vec![],
        triangle_colliders: vec![],
        ladders: vec![],
        diagnostics: vec![],
    }
}

fn legacy_vertex(terrain: &Terrain, x: usize, z: usize) -> [f32; 3] {
    [
        terrain.origin[0] + x as f32 * terrain.spacing,
        terrain.heights[z * terrain.dimensions[0] + x],
        terrain.origin[1] + z as f32 * terrain.spacing,
    ]
}

fn cache_triangles(terrain: &Terrain, x: usize, z: usize) -> [[[f32; 3]; 3]; 2] {
    let p00 = terrain.vertex(x, z).unwrap();
    let p01 = terrain.vertex(x, z + 1).unwrap();
    let p11 = terrain.vertex(x + 1, z + 1).unwrap();
    let p10 = terrain.vertex(x + 1, z).unwrap();
    [[p00, p01, p11], [p00, p11, p10]]
}

#[test]
fn canonical_cache_vertices_and_every_triangle_match_independent_engine_bits() {
    for (origin, spacing, dimensions) in [
        ([2999.7, -2999.7], 1.3, [205, 3]),
        ([-2999.7, 2999.7], 1.3, [3, 205]),
        ([-2999.7, -2999.7], 1.3, [205, 3]),
        ([2999.7, 2999.7], 0.25, [9, 7]),
        ([-2999.7, 2999.7], 0.3, [9, 7]),
        ([0.125, -0.375], 0.3, [9, 7]),
    ] {
        let scene = scene(terrain(origin, spacing, dimensions));
        let field = engine(&scene.terrain);
        // Prefix is authored using engine triangles, not the cache helper.
        scene.validate().unwrap();
        for z in 0..dimensions[1] {
            for x in 0..dimensions[0] {
                assert_eq!(
                    scene.terrain.vertex(x, z).unwrap().map(f32::to_bits),
                    field.vertex(x, z).unwrap().map(f32::to_bits),
                    "origin={origin:?}, spacing={spacing}, grid={x},{z}",
                );
            }
        }
        let mut prefix = 0;
        for z in 0..dimensions[1] - 1 {
            for x in 0..dimensions[0] - 1 {
                let expected = field.cell_triangles(x, z).unwrap();
                for (cache, engine) in cache_triangles(&scene.terrain, x, z)
                    .into_iter()
                    .zip(expected)
                {
                    for (cache_point, engine_point) in cache.into_iter().zip(engine) {
                        assert_eq!(
                            cache_point.map(f32::to_bits),
                            engine_point.map(f32::to_bits)
                        );
                        assert_eq!(
                            scene.vertices[prefix].position.map(f32::to_bits),
                            engine_point.map(f32::to_bits),
                        );
                        prefix += 1;
                    }
                }
            }
        }
        assert_eq!(prefix, scene.terrain_vertices);
    }
}

#[test]
fn old_f32_prefix_is_rejected_and_regenerating_it_restores_the_contract() {
    let mut scene = scene(terrain([2999.7, -2999.7], 1.3, [205, 3]));
    let old = legacy_vertex(&scene.terrain, 197, 0)[0];
    let canonical = scene.terrain.vertex(197, 0).unwrap()[0];
    assert_eq!(f64::from(old), 3255.7998046875);
    assert_eq!(f64::from(canonical), 3255.800048828125);
    assert_ne!(old.to_bits(), canonical.to_bits());

    let [columns, rows] = scene.terrain.dimensions;
    let mut legacy = Vec::new();
    for z in 0..rows - 1 {
        for x in 0..columns - 1 {
            for [gx, gz] in [
                [x, z],
                [x, z + 1],
                [x + 1, z + 1],
                [x, z],
                [x + 1, z + 1],
                [x + 1, z],
            ] {
                legacy.push(vertex(legacy_vertex(&scene.terrain, gx, gz)));
            }
        }
    }
    scene.vertices = legacy;
    let error = scene.validate().unwrap_err().to_string();
    assert!(error.to_lowercase().contains("terrain"));
    // Reimport/regeneration is explicit; validate never silently changes bytes.
    scene.vertices = engine_prefix(&engine(&scene.terrain));
    scene.validate().unwrap();
}

#[test]
fn tutorial_integer_origin_and_four_metre_grid_keep_the_previous_wire_bits() {
    let scene = scene(terrain([-96.0, -160.0], 4.0, [65, 65]));
    scene.validate().unwrap();
    assert_eq!(scene.terrain_vertices, 24_576);
    for z in 0..65 {
        for x in 0..65 {
            assert_eq!(
                scene.terrain.vertex(x, z).unwrap().map(f32::to_bits),
                legacy_vertex(&scene.terrain, x, z).map(f32::to_bits),
            );
        }
    }
}

#[test]
fn optional_vertex_rejects_missing_out_of_bounds_and_nonfinite_data() {
    let valid = terrain([0.0; 2], 0.25, [5, 5]);
    assert_eq!(valid.vertex(5, 0), None);
    assert_eq!(valid.vertex(0, 5), None);
    assert_eq!(valid.vertex(usize::MAX, usize::MAX), None);
    let mut missing = valid.clone();
    missing.heights.pop();
    assert_eq!(missing.vertex(4, 4), None);
    let mut bad = valid.clone();
    bad.origin[0] = f32::NAN;
    assert_eq!(bad.vertex(0, 0), None);
    bad = valid.clone();
    bad.spacing = f32::INFINITY;
    assert_eq!(bad.vertex(1, 0), None);
    bad = valid.clone();
    bad.heights[0] = f32::NEG_INFINITY;
    assert_eq!(bad.vertex(0, 0), None);
    bad = valid;
    bad.origin[0] = f32::MAX;
    bad.spacing = f32::MAX;
    assert_eq!(bad.vertex(1, 0), None);
}
