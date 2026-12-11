//! Grid precision regressions for the actual preview assembler, without source I/O.
use super::*;

type VertexBits = ([u32; 3], [u32; 3], [u32; 2], i32);

fn fixture(origin: [f32; 2], spacing: f32, dimensions: [usize; 2]) -> SceneCache {
    let [columns, rows] = dimensions;
    let heights = (0..rows)
        .flat_map(|z| {
            (0..columns).map(move |x| {
                // Curvature in both axes and a cross term expose swapped rows,
                // a changed diagonal, or interpolation of a flat-plane fixture.
                (x * x % 17) as f32 * 0.0625
                    + (z * z) as f32 * 0.125
                    + (x * z % 11) as f32 * 0.03125
            })
        })
        .collect();
    SceneCache {
        schema: SCHEMA,
        map: "synthetic terrain grid".into(),
        sdk_revision: "c8f74c43e229e0510f246b17c0650c050ae0d203".into(),
        source_version: "synthetic".into(),
        rights_status: "synthetic".into(),
        sources: vec![],
        terrain: Terrain {
            origin,
            spacing,
            dimensions,
            heights,
        },
        spawn: [origin[0], 4., origin[1]],
        yaw_degrees: 0.,
        vertices: vec![],
        terrain_vertices: 0,
        texture_side: 1,
        textures: vec![TextureLayer {
            id: "synthetic/white".into(),
            rgba: vec![255; 4],
        }],
        instances: vec![],
        box_colliders: vec![],
        triangle_colliders: vec![],
        ladders: vec![],
        diagnostics: vec![],
    }
}

fn vertex_bits(vertex: &RenderVertex) -> VertexBits {
    (
        vertex.position.map(f32::to_bits),
        vertex.color.map(f32::to_bits),
        vertex.uv.map(f32::to_bits),
        vertex.texture,
    )
}

#[test]
fn distant_fractional_grid_matches_canonical_positions_and_preserves_object_tail() {
    let mut scene = fixture([2999.7, -2999.7], 1.3, [201, 5]);
    append_terrain(&mut scene).unwrap();
    assert_eq!(scene.terrain_vertices, 200 * 4 * 6);
    let terrain = &scene.terrain;
    let known_x = 3255.800048828125_f64 as f32;
    assert_eq!(
        terrain.vertex(197, 3).unwrap()[0].to_bits(),
        known_x.to_bits()
    );
    // This case really distinguishes double-intermediate construction from the
    // old separately rounded multiply and add; it cannot pass a flat grid test.
    let old_x = terrain.origin[0] + 197_f32 * terrain.spacing;
    assert_ne!(old_x.to_bits(), known_x.to_bits());
    let expected = |x: usize, z: usize| {
        [
            (f64::from(terrain.origin[0]) + x as f64 * f64::from(terrain.spacing)) as f32,
            terrain.heights[z * 201 + x],
            (f64::from(terrain.origin[1]) + z as f64 * f64::from(terrain.spacing)) as f32,
        ]
        .map(f32::to_bits)
    };
    let mut index = 0;
    for z in 0..4 {
        for x in 0..200 {
            for (gx, gz) in [
                (x, z),
                (x, z + 1),
                (x + 1, z + 1),
                (x, z),
                (x + 1, z + 1),
                (x + 1, z),
            ] {
                assert_eq!(
                    scene.vertices[index].position.map(f32::to_bits),
                    expected(gx, gz)
                );
                assert_eq!(scene.vertices[index].texture, 0);
                index += 1;
            }
        }
    }
    scene.validate().unwrap();

    // Preserve a separate source object's exact positions, colours, UVs and
    // texture selection when the assembled scene passes the cache codec.
    let begin = scene.vertices.len();
    let object =
        [[10., 2., -30.], [11., 2.5, -30.], [10., 3., -29.]].map(|position| RenderVertex {
            position,
            color: [0.125, 0.75, 1.],
            uv: [0.25, 0.875],
            texture: 0,
        });
    let expected_object = object.iter().map(vertex_bits).collect::<Vec<_>>();
    scene.vertices.extend(object);
    scene.instances.push(Instance {
        id: "synthetic/object/1".into(),
        asset_guid: "0123456789abcdef0123456789abcdef".into(),
        asset_name: "source triangle".into(),
        vertices: [begin, begin + 3],
    });
    let collider = [[10., 2., -30.], [11., 2.5, -30.], [10., 3., -29.]];
    scene.triangle_colliders.push(collider);
    scene.validate().unwrap();
    let loaded = SceneCache::from_json(&serde_json::to_vec(&scene).unwrap()).unwrap();
    assert_eq!(loaded.terrain_vertices, begin);
    assert_eq!(
        loaded.vertices[begin..]
            .iter()
            .map(vertex_bits)
            .collect::<Vec<_>>(),
        expected_object
    );
    assert_eq!(
        loaded.triangle_colliders[0].map(|p| p.map(f32::to_bits)),
        collider.map(|p| p.map(f32::to_bits))
    );
    assert_eq!(loaded.instances[0].vertices, [begin, begin + 3]);
    assert_eq!(loaded.textures[0].id, "synthetic/white");
    assert_eq!(loaded.textures[0].rgba, [255; 4]);
}

#[test]
fn integer_four_metre_tutorial_prefix_keeps_all_old_render_vertex_bits() {
    let mut scene = fixture([-128., -256.], 4., [65, 65]);
    let expected = old_integer_prefix(&scene.terrain);
    append_terrain(&mut scene).unwrap();
    assert_eq!(scene.terrain_vertices, 64 * 64 * 6);
    assert_eq!(
        scene.vertices.iter().map(vertex_bits).collect::<Vec<_>>(),
        expected
    );
    scene.validate().unwrap();
}

// Compatibility golden: the former f32-only preview path, including lighting
// and UV evaluation order. It intentionally does not call Terrain::vertex or
// any new assembler helper, and is used only on the integer 4m Tutorial grid.
fn old_integer_prefix(terrain: &Terrain) -> Vec<VertexBits> {
    let [columns, rows] = terrain.dimensions;
    let point = |x: usize, z: usize| {
        [
            terrain.origin[0] + x as f32 * terrain.spacing,
            terrain.heights[z * columns + x],
            terrain.origin[1] + z as f32 * terrain.spacing,
        ]
    };
    let mut vertices = Vec::new();
    for z in 0..rows - 1 {
        for x in 0..columns - 1 {
            for position in [
                point(x, z),
                point(x, z + 1),
                point(x + 1, z + 1),
                point(x, z),
                point(x + 1, z + 1),
                point(x + 1, z),
            ] {
                let gx = ((position[0] - terrain.origin[0]) / terrain.spacing).round() as usize;
                let gz = ((position[2] - terrain.origin[1]) / terrain.spacing).round() as usize;
                let x0 = gx.saturating_sub(1);
                let x1 = (gx + 1).min(columns - 1);
                let z0 = gz.saturating_sub(1);
                let z1 = (gz + 1).min(rows - 1);
                let dx = (terrain.heights[gz * columns + x1] - terrain.heights[gz * columns + x0])
                    / ((x1 - x0) as f32 * terrain.spacing);
                let dz = (terrain.heights[z1 * columns + gx] - terrain.heights[z0 * columns + gx])
                    / ((z1 - z0) as f32 * terrain.spacing);
                let normal = Vec3::new(-dx, 1., -dz).normalize();
                let light = 0.65 + 0.35 * normal.dot(Vec3::new(0.3, 1., 0.2).normalize()).max(0.);
                vertices.push(vertex_bits(&RenderVertex {
                    position,
                    color: [light; 3],
                    uv: [
                        (position[0] - terrain.origin[0])
                            / ((columns - 1) as f32 * terrain.spacing),
                        (position[2] - terrain.origin[1]) / ((rows - 1) as f32 * terrain.spacing),
                    ],
                    texture: 0,
                }));
            }
        }
    }
    vertices
}

#[test]
fn malformed_grids_return_errors_without_panicking_in_the_fallible_assembler() {
    let valid = fixture([0., 0.], 1., [2, 2]);
    let mut bad = Vec::new();
    for dimensions in [[0, 2], [1, 2], [2, 0], [2, 1], [usize::MAX, 2]] {
        let mut scene = valid.clone();
        scene.terrain.dimensions = dimensions;
        bad.push(scene);
    }
    let mut short = valid.clone();
    short.terrain.heights.pop();
    bad.push(short);
    let mut extra = valid.clone();
    extra.terrain.heights.push(0.);
    bad.push(extra);
    for spacing in [0., -1., f32::NAN, f32::INFINITY] {
        let mut scene = valid.clone();
        scene.terrain.spacing = spacing;
        bad.push(scene);
    }
    let mut origin = valid.clone();
    origin.terrain.origin[1] = f32::NAN;
    bad.push(origin);
    let mut height = valid;
    height.terrain.heights[3] = f32::INFINITY;
    bad.push(height);
    for (index, mut scene) in bad.into_iter().enumerate() {
        let outcome =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| append_terrain(&mut scene)));
        match outcome {
            Ok(result) => assert!(result.is_err(), "invalid grid {index} was accepted"),
            Err(_) => panic!("invalid grid {index} panicked instead of returning an error"),
        }
    }
}
