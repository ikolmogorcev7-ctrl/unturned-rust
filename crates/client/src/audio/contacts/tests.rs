use super::*;
use native_assets::cache::{
    RenderVertex, SCHEMA, SceneCache, SourceFile, Terrain,
    materials::{SourceObjectId, SourceOrigin},
    surfaces::{
        ColliderKind, ColliderRecord, CollisionSurfaces, GeometryRange, QueryFacts,
        runtime::{EffectiveQuery, EffectiveRecord, HitTransform, TerrainEvidence},
        terrain::{CELL_COUNT, TerrainContext, TerrainTile},
    },
};

const BOX: [[f32; 3]; 2] = [[1.0, -0.3, -3.0], [3.0, 0.05, -1.0]];
const TRIANGLE: [[f32; 3]; 3] = [[4.0, 0.05, -4.0], [4.0, 0.05, 0.0], [8.0, 0.05, 0.0]];

struct Fixture {
    scene_bytes: Vec<u8>,
    collision_bytes: Vec<u8>,
    effective_bytes: Vec<u8>,
    terrain_bytes: Vec<u8>,
    boxes: Vec<Aabb>,
    meshes: StaticTriangleScene,
    terrain: HeightField,
}

impl Fixture {
    fn new(material: Option<&str>, layer: u8, tag: &str) -> Self {
        Self::with_box(material, layer, tag, BOX)
    }

    fn with_box(material: Option<&str>, layer: u8, tag: &str, bounds: [[f32; 3]; 2]) -> Self {
        // The six render points exactly match the native heightfield topology;
        // no importer, source installation, window or audio device is involved.
        let points = [
            [0.0, 0.0, -8.0],
            [0.0, 0.0, 0.0],
            [8.0, 0.0, 0.0],
            [0.0, 0.0, -8.0],
            [8.0, 0.0, 0.0],
            [8.0, 0.0, -8.0],
        ];
        let scene = SceneCache {
            schema: SCHEMA,
            map: "audio-contact-fixture".into(),
            sdk_revision: "b".repeat(40),
            source_version: "synthetic".into(),
            rights_status: "synthetic".into(),
            sources: vec![],
            terrain: Terrain {
                origin: [0.0, -8.0],
                spacing: 8.0,
                dimensions: [2, 2],
                heights: vec![0.0; 4],
            },
            spawn: [2.0, 1.0, -2.0],
            yaw_degrees: 0.0,
            vertices: points
                .into_iter()
                .map(|position| RenderVertex {
                    position,
                    color: [1.0; 3],
                    uv: [0.0; 2],
                    texture: -1,
                })
                .collect(),
            terrain_vertices: 6,
            texture_side: 1,
            textures: vec![],
            instances: vec![],
            box_colliders: vec![bounds],
            triangle_colliders: vec![TRIANGLE],
            ladders: vec![],
            diagnostics: vec![],
        };
        scene.validate().unwrap();
        let scene_bytes = serde_json::to_vec(&scene).unwrap();
        let binding = SceneBinding::from_cache_bytes(&scene_bytes).unwrap();
        let collision = CollisionSurfaces::new(
            binding.clone(),
            vec![
                collider(
                    1,
                    ColliderKind::Box,
                    GeometryRange::Box { index: 0 },
                    material,
                ),
                collider(
                    2,
                    ColliderKind::Mesh,
                    GeometryRange::Triangles { range: [0, 1] },
                    Some("Metal"),
                ),
            ],
        )
        .unwrap();
        let collision_bytes = collision.to_json().unwrap();
        let records = collision
            .colliders()
            .iter()
            .map(|record| {
                let effective = match record.source_kind {
                    ColliderKind::Box => query(layer, tag),
                    ColliderKind::Mesh => query(16, "Medium"),
                };
                EffectiveRecord::from_collision(record, effective).unwrap()
            })
            .collect();
        let effective_bytes = EffectiveSurfaces::new(
            &collision_bytes,
            "e".repeat(64),
            RuntimeContext::SettledStaticIntact,
            records,
            TerrainEvidence {
                sdk_path: "Synthetic/LandscapeTile.cs".into(),
                sdk_sha256: "f".repeat(64),
                query: query(20, "Ground"),
            },
        )
        .unwrap()
        .to_json()
        .unwrap();
        Self {
            terrain_bytes: terrain_bytes(binding),
            boxes: vec![Aabb {
                min: bounds[0],
                max: bounds[1],
            }],
            meshes: StaticTriangleScene::new(vec![TRIANGLE]).unwrap(),
            terrain: HeightField::new([0.0, -8.0], 8.0, [2, 2], vec![0.0; 4]).unwrap(),
            scene_bytes,
            collision_bytes,
            effective_bytes,
        }
    }

    fn world(&self) -> ContactWorld {
        ContactWorld::from_bytes(
            &self.collision_bytes,
            &self.effective_bytes,
            &self.terrain_bytes,
            &self.scene_bytes,
        )
        .unwrap()
    }

    fn query(&self, world: &mut ContactWorld, feet: [f32; 3]) -> GroundSample<SurfaceToken> {
        world
            .query(feet, false, &self.boxes, &self.meshes, Some(&self.terrain))
            .unwrap()
    }
}

fn query(layer: u8, tag: &str) -> EffectiveQuery {
    EffectiveQuery {
        layer,
        tag: tag.into(),
        enabled: true,
        active: true,
        trigger: false,
        hit_transform: HitTransform::ColliderOwner,
    }
}

fn source_id(path: i64) -> SourceObjectId {
    SourceObjectId::new(
        SourceOrigin::Original,
        "c".repeat(64),
        "fixture".into(),
        path,
    )
    .unwrap()
}

fn collider(
    path: i64,
    source_kind: ColliderKind,
    geometry: GeometryRange,
    material: Option<&str>,
) -> ColliderRecord {
    ColliderRecord {
        instance_id: format!("object-{path}"),
        source_collider: source_id(path),
        collider_object_sha256: "d".repeat(64),
        source_kind,
        geometry,
        material: match material {
            Some(name) => PhysicalMaterial::Resolved {
                name: name.into(),
                source_material: source_id(100 + path),
                material_object_sha256: "a".repeat(64),
            },
            None => PhysicalMaterial::Pending {
                reason: "selected null material".into(),
            },
        },
        // An effective query must not silently reuse authored source flags.
        query: QueryFacts::Pending {
            reason: "synthetic authored flags intentionally unavailable".into(),
        },
    }
}

fn terrain_bytes(binding: SceneBinding) -> Vec<u8> {
    let definitions: Vec<_> = ["Foliage", "Sand"]
        .into_iter()
        .map(|name| SourceFile {
            path: format!("Synthetic/{name}.asset"),
            sha256: "c".repeat(64),
            bytes: 42,
        })
        .collect();
    let palette = definitions
        .iter()
        .enumerate()
        .map(|(index, definition)| TerrainMaterial::Resolved {
            name: if index == 0 { "Foliage" } else { "Sand" }.into(),
            material_guid: if index == 0 { "a" } else { "b" }.repeat(32),
            definition: definition.clone(),
        })
        .collect();
    let mut cells = vec![0; CELL_COUNT];
    // Source cell X=0,Z=1 is deliberately asymmetric: native Z is reflected
    // once, and source row-major indexing must not transpose X and Z.
    cells[256] = 1;
    TerrainSurfaces::new(
        binding,
        TerrainContext::NormalRuntimeNoHoliday,
        palette,
        vec![TerrainTile {
            coord: [0, 0],
            cells,
        }],
        definitions,
    )
    .unwrap()
    .to_json()
    .unwrap()
}

#[test]
fn automatic_object_materials_use_box_and_source_triangle_tokens() {
    let fixture = Fixture::new(Some("Wood"), 16, "Medium");
    let mut world = fixture.world();
    let on_box = fixture.query(&mut world, [2.0, 0.1, -2.0]);
    assert!(on_box.grounded());
    assert_eq!(on_box.material(), Some(SurfaceToken::Box(0)));
    assert_eq!(
        world.material_name(on_box.material().unwrap()),
        Some("Wood")
    );
    let on_mesh = fixture.query(&mut world, [6.0, 0.1, -1.0]);
    assert!(on_mesh.grounded());
    assert_eq!(on_mesh.material(), Some(SurfaceToken::Triangle(0)));
    assert_eq!(
        world.material_name(on_mesh.material().unwrap()),
        Some("Metal")
    );
    let report = world.report();
    assert_eq!(report.statistics.queries, 2);
    assert_eq!(report.statistics.cast_hits, 2);
    assert_eq!(report.statistics.errors, 0);
    assert_eq!(report.selected_materials.get("Wood"), Some(&1));
    assert_eq!(report.selected_materials.get("Metal"), Some(&1));
    assert!(!report.selected_materials.contains_key("Foliage"));
}

#[test]
fn nearest_unknown_object_occludes_resolved_terrain_without_fallback() {
    let fixture = Fixture::new(None, 16, "Medium");
    let mut world = fixture.world();
    let sample = fixture.query(&mut world, [2.0, 0.1, -2.0]);
    assert!(sample.grounded());
    assert_eq!(sample.material(), None);
    let report = world.report();
    assert_eq!(report.statistics.cast_hits, 1);
    assert_eq!(report.statistics.unknown_material_hits, 1);
    assert_eq!(report.statistics.misses, 0);
    assert!(report.selected_materials.is_empty());
}

#[test]
fn excluded_small_layer_allows_eligible_terrain_to_be_selected() {
    let fixture = Fixture::new(Some("Wood"), 17, "Small");
    let mut world = fixture.world();
    let sample = fixture.query(&mut world, [2.0, 0.1, -2.0]);
    assert!(sample.grounded());
    assert_eq!(sample.material(), Some(SurfaceToken::Terrain(0)));
    assert_eq!(
        world.material_name(sample.material().unwrap()),
        Some("Foliage")
    );
    let report = world.report();
    assert_eq!(report.selected_materials.get("Foliage"), Some(&1));
    assert!(!report.selected_materials.contains_key("Wood"));
    assert_eq!(report.statistics.unknown_material_hits, 0);
}

#[test]
fn ground_tag_routes_at_query_feet_across_a_splat_cell_edge() {
    // The sphere is left of source cell X=1. Its nearest box contact is on
    // x=4.1 (Foliage), while its query feet x=3.9 select Sand in cell X=0.
    let fixture = Fixture::with_box(
        Some("Wood"),
        16,
        "Ground",
        [[4.1, -0.3, -7.0], [6.0, 0.15, -5.0]],
    );
    let feet = [3.9, 0.1, -6.0];
    let nearest = ground::probe(
        feet,
        &fixture.boxes,
        &fixture.meshes,
        Some(&fixture.terrain),
    )
    .unwrap()
    .unwrap();
    assert!(matches!(nearest.kind, GroundKind::Box { index: 0 }));
    let mut world = fixture.world();
    let sample = fixture.query(&mut world, feet);
    assert_eq!(sample.query_feet(), feet);
    assert_eq!(sample.material(), Some(SurfaceToken::Terrain(1)));
    assert_eq!(
        world.material_name(sample.material().unwrap()),
        Some("Sand")
    );
    let report = world.report();
    assert_eq!(report.selected_materials.get("Sand"), Some(&1));
    assert!(!report.selected_materials.contains_key("Wood"));
    assert!(!report.selected_materials.contains_key("Foliage"));
}

#[test]
fn native_z_reflection_and_asymmetric_source_cells_keep_stable_palette_tokens() {
    let fixture = Fixture::new(Some("Wood"), 16, "Medium");
    let mut world = fixture.world();
    let sand = fixture.query(&mut world, [2.0, 0.05, -6.0]);
    let foliage = fixture.query(&mut world, [6.0, 0.05, -6.0]);
    assert_eq!(sand.material(), Some(SurfaceToken::Terrain(1)));
    assert_eq!(foliage.material(), Some(SurfaceToken::Terrain(0)));
    assert_eq!(world.material_name(sand.material().unwrap()), Some("Sand"));
    assert_eq!(
        world.material_name(foliage.material().unwrap()),
        Some("Foliage")
    );
    assert_eq!(
        fixture.query(&mut world, [2.0, 0.05, -6.0]).material(),
        sand.material()
    );
    assert_eq!(world.report().selected_materials.get("Sand"), Some(&2));
}

#[test]
fn cct_grounded_miss_does_not_restore_the_previous_material() {
    let fixture = Fixture::new(Some("Wood"), 16, "Medium");
    let mut world = fixture.world();
    assert_eq!(
        fixture.query(&mut world, [2.0, 0.1, -2.0]).material(),
        Some(SurfaceToken::Box(0))
    );
    let sample = world
        .query(
            [2.0, 10.0, -2.0],
            true,
            &fixture.boxes,
            &fixture.meshes,
            Some(&fixture.terrain),
        )
        .unwrap();
    assert!(sample.grounded());
    assert_eq!(sample.material(), None);
    let report = world.report();
    assert_eq!(report.statistics.misses, 1);
    assert_eq!(report.statistics.controller_grounded_misses, 1);
    assert_eq!(report.statistics.unknown_material_hits, 0);
    assert_eq!(report.selected_materials.get("Wood"), Some(&1));
    assert!(!report.selected_materials.contains_key("Foliage"));
}

#[test]
fn excluded_small_camera_support_does_not_invent_metal_or_distant_terrain_sound() {
    // Tutorial Camera uses Small/layer17. Movement may support the player on
    // its box, while SDK BLOCK_COLLISION excludes it from the audio spherecast.
    // No other eligible surface lies within the short .125 ground query here.
    let bounds = [[1.0, 0.0, -3.0], [3.0, 1.0, -1.0]];
    let feet = [2.0, 1.0, -2.0];
    let excluded = Fixture::with_box(Some("Metal_Dynamic"), 17, "Small", bounds);
    let mut world = excluded.world();
    let sample = world
        .query(
            feet,
            true,
            &excluded.boxes,
            &excluded.meshes,
            Some(&excluded.terrain),
        )
        .unwrap();
    assert!(sample.grounded());
    assert_eq!(sample.material(), None);
    let report = world.report();
    assert_eq!(report.statistics.cast_hits, 0);
    assert_eq!(report.statistics.controller_grounded_misses, 1);
    assert_eq!(report.statistics.unknown_material_hits, 0);
    assert!(report.selected_materials.is_empty());

    // A positive control keeps geometry, material and query feet fixed but
    // enables the box for the spherecast. It gets material even without a CCT
    // override. This does not change the original Camera profile.
    let included = Fixture::with_box(Some("Metal_Dynamic"), 16, "Medium", bounds);
    let mut control = included.world();
    let hit = included.query(&mut control, feet);
    assert!(hit.grounded());
    assert_eq!(hit.material(), Some(SurfaceToken::Box(0)));
    assert_eq!(
        control.material_name(hit.material().unwrap()),
        Some("Metal_Dynamic")
    );
    assert_eq!(
        control.report().selected_materials.get("Metal_Dynamic"),
        Some(&1)
    );
}

#[test]
fn exact_scene_collision_and_terrain_binding_mismatches_are_rejected() {
    let fixture = Fixture::new(Some("Wood"), 16, "Medium");
    let mut other_scene = fixture.scene_bytes.clone();
    other_scene.push(b' ');
    assert!(
        ContactWorld::from_bytes(
            &fixture.collision_bytes,
            &fixture.effective_bytes,
            &fixture.terrain_bytes,
            &other_scene
        )
        .is_err()
    );
    let mut other_collision = fixture.collision_bytes.clone();
    other_collision.push(b' ');
    assert!(
        ContactWorld::from_bytes(
            &other_collision,
            &fixture.effective_bytes,
            &fixture.terrain_bytes,
            &fixture.scene_bytes
        )
        .is_err()
    );
    let other_terrain = terrain_bytes(SceneBinding::from_cache_bytes(&other_scene).unwrap());
    assert!(
        ContactWorld::from_bytes(
            &fixture.collision_bytes,
            &fixture.effective_bytes,
            &other_terrain,
            &fixture.scene_bytes
        )
        .is_err()
    );
    // The fixture itself remains accepted; this is not a malformed-input test.
    let report = fixture.world().report();
    assert_eq!(
        report.scene_sha256,
        SceneBinding::from_cache_bytes(&fixture.scene_bytes)
            .unwrap()
            .scene_sha256()
    );
    assert_eq!(report.witness_sha256, "e".repeat(64));
}

#[test]
fn ladder_tile_override_is_independent_of_the_colliders_wood_material() {
    let fixture = Fixture::new(Some("Wood"), 16, "Medium");
    let mut world = fixture.world();
    let feet = [2.0, 0.1, -2.0];
    let object = fixture.query(&mut world, feet);
    assert_eq!(
        world.material_name(object.material().unwrap()),
        Some("Wood")
    );
    let ladder = world.ladder(feet).unwrap();
    assert!(ladder.grounded());
    assert_eq!(ladder.material(), Some(SurfaceToken::Ladder));
    assert_eq!(
        world.material_name(ladder.material().unwrap()),
        Some("Tile")
    );
    let report = world.report();
    assert_eq!(report.statistics.queries, 1);
    assert_eq!(report.statistics.ladder_overrides, 1);
    assert_eq!(report.selected_materials.get("Wood"), Some(&1));
    assert_eq!(report.selected_materials.get("Tile"), Some(&1));
}
