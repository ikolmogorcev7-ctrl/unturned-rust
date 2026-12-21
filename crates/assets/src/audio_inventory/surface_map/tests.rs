use super::*;
use crate::{
    bundle::surfaces::ColliderMaterial,
    cache::{Instance, RenderVertex, SCHEMA, Terrain},
};

const CONTAINER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const GUID: &str = "0123456789abcdef0123456789abcdef";
const INSTANCE: &str = "original/Tutorial/7";

#[test]
fn query_companion_requires_exact_identity_range_order_and_count() {
    use crate::bundle::surfaces::{
        query::{
            ColliderQuery, ColliderQueryRecord, FactStatus, HierarchyActivity, HierarchyStatus,
            ReferenceStatus, SourceFact, SourceLink,
        },
        tags::{TagName, TagNameStatus},
    };
    fn missing<T>() -> SourceFact<T> {
        SourceFact {
            status: FactStatus::Unavailable,
            raw: None,
            value: None,
            diagnostic: None,
        }
    }
    fn unavailable() -> ColliderQuery {
        ColliderQuery {
            owner: SourceLink {
                raw: None,
                status: ReferenceStatus::Unresolved,
                target: None,
                diagnostic: None,
            },
            owner_matches_traversed_game_object: None,
            layer: missing(),
            tag_id: missing(),
            tag_name: TagName {
                status: TagNameStatus::Unavailable,
                name: None,
                diagnostic: None,
            },
            is_trigger: missing(),
            enabled: missing(),
            hierarchy: HierarchyActivity {
                owner_to_root: vec![],
                status: HierarchyStatus::Incomplete,
                authored_active_in_prefab: None,
                diagnostic: None,
                inclusion_context: "synthetic unavailable",
            },
            block_collision_layer_member: None,
        }
    }
    let (mut prefab, scene) = fixture();
    prefab.collider_queries = prefab
        .collider_surfaces
        .iter()
        .map(|surface| ColliderQueryRecord {
            collider: surface.collider.clone(),
            collision: surface.collision.clone(),
            query: unavailable(),
        })
        .collect();
    let scene = bytes(&scene);
    let result = build_companion(&scene, &[placement(&prefab, INSTANCE)], CONTAINER).unwrap();
    assert!(
        result
            .colliders()
            .iter()
            .all(|record| matches!(record.query, QueryFacts::Pending { .. }))
    );
    let original = prefab.collider_queries.clone();
    prefab.collider_queries.swap(0, 1);
    assert!(build_companion(&scene, &[placement(&prefab, INSTANCE)], CONTAINER).is_err());
    prefab.collider_queries = original.clone();
    prefab.collider_queries.pop();
    assert!(build_companion(&scene, &[placement(&prefab, INSTANCE)], CONTAINER).is_err());
    prefab.collider_queries = original.clone();
    prefab.collider_queries[0].collider.path_id = "77".into();
    assert!(build_companion(&scene, &[placement(&prefab, INSTANCE)], CONTAINER).is_err());
    prefab.collider_queries = original;
    prefab.collider_queries[0].collision = CollisionRange::Mesh { triangles: [0, 1] };
    assert!(build_companion(&scene, &[placement(&prefab, INSTANCE)], CONTAINER).is_err());
}

fn object(id: i64, class: i32) -> SurfaceObject {
    SurfaceObject {
        serialized_file: "archive:/Scene/Cells.assets".into(),
        path_id: id.to_string(),
        class_id: class,
        object_bytes: 64,
        object_sha256: "b".repeat(64),
    }
}

fn surface(id: i64, collision: CollisionRange) -> ColliderSurface {
    let class = match collision {
        CollisionRange::Box { .. } => 65,
        CollisionRange::Mesh { .. } => 64,
    };
    ColliderSurface {
        collider: object(id, class),
        material: ColliderMaterial {
            raw: None,
            status: MaterialStatus::AuthoredNull,
            target: None,
            name: None,
            diagnostic: None,
        },
        collision,
    }
}

fn placement<'a>(prefab: &'a ImportedPrefab, id: &'a str) -> PlacementInput<'a> {
    PlacementInput {
        instance_id: id,
        asset_guid: GUID,
        position: [0.; 3],
        euler_degrees: [0.; 3],
        scale: [1.; 3],
        prefab,
    }
}

fn mirror([x, y, z]: [f32; 3]) -> [f32; 3] {
    [x, y, -z]
}

fn scene() -> SceneCache {
    let floor = [
        [0., 0., 0.],
        [0., 0., 4.],
        [4., 0., 4.],
        [0., 0., 0.],
        [4., 0., 4.],
        [4., 0., 0.],
    ];
    SceneCache {
        schema: SCHEMA,
        map: "Tutorial".into(),
        sdk_revision: "c".repeat(40),
        source_version: "test-source".into(),
        rights_status: "synthetic-test".into(),
        sources: vec![],
        terrain: Terrain {
            origin: [0., 0.],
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
        instances: vec![Instance {
            id: INSTANCE.into(),
            asset_guid: GUID.into(),
            asset_name: "fixture".into(),
            vertices: [6, 6],
        }],
        box_colliders: vec![],
        triangle_colliders: vec![],
        ladders: vec![],
        diagnostics: vec![],
    }
}

fn fixture() -> (ImportedPrefab, SceneCache) {
    let axis_box =
        std::array::from_fn(|bits| std::array::from_fn(|axis| 1. + ((bits >> axis) & 1) as f32));
    // Authored rotated/sheared corner positions; placement itself is identity.
    // The X/Z corners include interior AABB values, so this must produce12tris.
    let rotated_box = [
        [5., 1., 1.],
        [6., 1., 2.],
        [5., 2., 1.],
        [6., 2., 2.],
        [4., 1., 2.],
        [5., 1., 3.],
        [4., 2., 2.],
        [5., 2., 3.],
    ];
    let mut tile = surface(2, CollisionRange::Box { ordinal: 0 });
    tile.material.status = MaterialStatus::Resolved;
    tile.material.target = Some(object(20, 134));
    tile.material.name = Some("Tile".into());
    let prefab = ImportedPrefab {
        boxes: vec![axis_box, rotated_box],
        triangles: vec![
            [[9., 1., 1.], [9., 2., 1.], [10., 1., 1.]],
            [[11., 1., 1.]; 3], // Degenerate entries retain their original indices.
        ],
        collider_surfaces: vec![
            surface(1, CollisionRange::Mesh { triangles: [0, 2] }),
            tile,
            surface(3, CollisionRange::Box { ordinal: 1 }),
        ],
        ..ImportedPrefab::default()
    };
    let mut scene = scene();
    scene.box_colliders.push([[1., 1., -2.], [2., 2., -1.]]);
    // Explicit golden index order rather than the mapper's face expansion loop.
    for triangle in [
        [0, 4, 6],
        [0, 6, 2],
        [1, 3, 7],
        [1, 7, 5],
        [0, 1, 5],
        [0, 5, 4],
        [2, 6, 7],
        [2, 7, 3],
        [0, 2, 3],
        [0, 3, 1],
        [4, 5, 7],
        [4, 7, 6],
    ] {
        scene
            .triangle_colliders
            .push(triangle.map(|index| mirror(rotated_box[index])));
    }
    scene.triangle_colliders.extend([
        [[9., 1., -1.], [10., 1., -1.], [9., 2., -1.]],
        [[11., 1., -1.]; 3],
    ]);
    (prefab, scene)
}

fn bytes(scene: &SceneCache) -> Vec<u8> {
    serde_json::to_vec(scene).unwrap()
}

#[test]
fn mixed_source_order_maps_rotated_boxes_before_mesh_and_retains_degenerate_indices() {
    let (prefab, scene) = fixture();
    let input = [placement(&prefab, INSTANCE)];
    let result = build_companion(&bytes(&scene), &input, CONTAINER).unwrap();
    assert_eq!(result.colliders().len(), 3);
    assert_eq!(
        result.colliders()[0].geometry,
        GeometryRange::Triangles { range: [12, 14] }
    );
    assert_eq!(result.box_record(0).unwrap().source_collider.path_id(), 2);
    for index in 0..12 {
        let record = result.triangle_record(index).unwrap();
        assert_eq!(record.source_kind, ColliderKind::Box);
        assert_eq!(record.source_collider.path_id(), 3);
        assert_eq!(record.geometry, GeometryRange::Triangles { range: [0, 12] });
    }
    assert_eq!(
        result
            .triangle_record(13)
            .unwrap()
            .source_collider
            .path_id(),
        1
    );
    assert!(result.triangle_record(14).is_none());
    assert!(matches!(
        result.box_record(0).unwrap().query,
        QueryFacts::Pending { .. }
    ));
    assert!(matches!(&result.box_record(0).unwrap().material,
        PhysicalMaterial::Resolved { name, source_material, .. }
            if name == "Tile" && source_material.serialized_file() == "Scene/Cells.assets"
                && source_material.source_sha256() == CONTAINER));
    let again = build_companion(&bytes(&scene), &input, CONTAINER).unwrap();
    assert_eq!(result.to_json().unwrap(), again.to_json().unwrap());
    let loaded = CollisionSurfaces::from_json(&result.to_json().unwrap()).unwrap();
    loaded.validate_binding(result.binding()).unwrap();
    assert_eq!(loaded.colliders(), result.colliders());
}

#[test]
fn same_prefab_in_two_instances_keeps_distinct_owners_and_global_offsets() {
    let (prefab, mut scene) = fixture();
    scene.instances.push(Instance {
        id: "original/Tutorial/8".into(),
        ..scene.instances[0].clone()
    });
    let second_box = scene.box_colliders[0].map(|point| [point[0] + 20., point[1], point[2]]);
    scene.box_colliders.push(second_box);
    let second_triangles: Vec<_> = scene
        .triangle_colliders
        .iter()
        .map(|triangle| triangle.map(|point| [point[0] + 20., point[1], point[2]]))
        .collect();
    scene.triangle_colliders.extend(second_triangles);
    let mut second = placement(&prefab, "original/Tutorial/8");
    second.position = [20., 0., 0.];
    let result = build_companion(
        &bytes(&scene),
        &[placement(&prefab, INSTANCE), second],
        CONTAINER,
    )
    .unwrap();
    assert_eq!(result.colliders().len(), 6);
    assert_eq!(
        result.box_record(1).unwrap().instance_id,
        "original/Tutorial/8"
    );
    assert_eq!(
        result.triangle_record(14).unwrap().geometry,
        GeometryRange::Triangles { range: [14, 26] }
    );
    assert_eq!(
        result.triangle_record(27).unwrap().geometry,
        GeometryRange::Triangles { range: [26, 28] }
    );
    assert_eq!(
        result.box_record(0).unwrap().source_collider,
        result.box_record(1).unwrap().source_collider
    );
}

#[test]
fn authored_root_scale_policy_and_negative_nonuniform_placement_scale_are_preserved() {
    for use_placement_scale in [false, true] {
        let (mut prefab, mut scene) = fixture();
        prefab.use_placement_scale = use_placement_scale;
        let scale = if use_placement_scale {
            [-2., 3., 4.]
        } else {
            [1.; 3]
        };
        let native = |point: [f32; 3]| {
            [
                point[0] * scale[0] + 30.,
                point[1] * scale[1] + 2.,
                point[2] * scale[2] - 5.,
            ]
        };
        for bounds in &mut scene.box_colliders {
            let ends = bounds.map(native);
            *bounds = [
                std::array::from_fn(|axis| ends[0][axis].min(ends[1][axis])),
                std::array::from_fn(|axis| ends[0][axis].max(ends[1][axis])),
            ];
        }
        for triangle in &mut scene.triangle_colliders {
            *triangle = triangle.map(native);
        }
        let mut input = placement(&prefab, INSTANCE);
        input.position = [30., 2., 5.];
        input.scale = [-2., 3., 4.];
        let result = build_companion(&bytes(&scene), &[input], CONTAINER).unwrap();
        assert_eq!(result.binding().box_count(), 1);
        assert_eq!(result.binding().triangle_count(), 14);
    }
}

#[test]
fn changed_geometry_order_coordinates_signed_zero_or_placement_is_rejected() {
    let (prefab, scene) = fixture();
    let mut reordered = scene.clone();
    reordered.triangle_colliders.swap(0, 1);
    assert!(
        build_companion(
            &bytes(&reordered),
            &[placement(&prefab, INSTANCE)],
            CONTAINER
        )
        .is_err()
    );
    let mut changed = scene.clone();
    let value = changed.triangle_colliders[12][0][0];
    changed.triangle_colliders[12][0][0] = f32::from_bits(value.to_bits() + 1);
    assert!(build_companion(&bytes(&changed), &[placement(&prefab, INSTANCE)], CONTAINER).is_err());
    changed = scene.clone();
    changed.box_colliders[0][1][0] += 0.25;
    assert!(build_companion(&bytes(&changed), &[placement(&prefab, INSTANCE)], CONTAINER).is_err());
    let mut zero_prefab = prefab.clone();
    zero_prefab.triangles[0][0][0] = 0.;
    changed = scene.clone();
    changed.triangle_colliders[12][0][0] = -0.;
    assert!(
        build_companion(
            &bytes(&changed),
            &[placement(&zero_prefab, INSTANCE)],
            CONTAINER
        )
        .is_err()
    );
    let mut input = placement(&prefab, INSTANCE);
    input.position[0] = 0.5;
    assert!(build_companion(&bytes(&scene), &[input], CONTAINER).is_err());
}

#[test]
fn mismatched_instance_identity_order_count_and_nonfinite_transform_are_rejected() {
    let (prefab, scene) = fixture();
    assert!(build_companion(&bytes(&scene), &[], CONTAINER).is_err());
    assert!(build_companion(&bytes(&scene), &[placement(&prefab, "wrong")], CONTAINER).is_err());
    let mut input = placement(&prefab, INSTANCE);
    input.asset_guid = "different";
    assert!(build_companion(&bytes(&scene), &[input], CONTAINER).is_err());
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut input = placement(&prefab, INSTANCE);
        input.euler_degrees[0] = bad;
        assert!(build_companion(&bytes(&scene), &[input], CONTAINER).is_err());
    }
    assert!(build_companion(&bytes(&scene), &[placement(&prefab, INSTANCE)], "bad-hash").is_err());
}

#[test]
fn replay_cannot_ignore_any_placement_rotation_axis_or_their_combination() {
    let (prefab, scene) = fixture();
    // Keep an independently specified, unrotated scene. Ignoring any one of
    // these input axes would wrongly accept it; no expected geometry is built
    // by calling or duplicating the replay implementation.
    for euler in [[17., 0., 0.], [0., 23., 0.], [0., 0., 31.], [17., 23., 31.]] {
        let mut input = placement(&prefab, INSTANCE);
        input.euler_degrees = euler;
        assert!(
            build_companion(&bytes(&scene), &[input], CONTAINER).is_err(),
            "euler={euler:?}"
        );
    }
}

#[test]
fn invalid_source_ranges_identities_and_nonfinite_box_corners_fail_closed() {
    let (prefab, scene) = fixture();
    for edit in 0..7 {
        let mut bad = prefab.clone();
        match edit {
            0 => bad.collider_surfaces[1].collision = CollisionRange::Box { ordinal: 2 },
            1 => bad.collider_surfaces[0].collision = CollisionRange::Mesh { triangles: [1, 2] },
            2 => bad.collider_surfaces[2].collider = bad.collider_surfaces[1].collider.clone(),
            3 => bad.collider_surfaces[0].collider.class_id = 65,
            4 => bad.collider_surfaces[0].collider.path_id = "+1".into(),
            5 => bad.collider_surfaces[0].collider.serialized_file = "archive:/../escape".into(),
            _ => bad.boxes[0][0][0] = f32::NAN,
        }
        assert!(
            build_companion(&bytes(&scene), &[placement(&bad, INSTANCE)], CONTAINER).is_err(),
            "edit {edit}"
        );
    }
}

#[test]
fn empty_mesh_ranges_are_an_explicit_unmapped_geometry_error() {
    let (mut prefab, mut scene) = fixture();
    prefab.triangles.clear();
    prefab.collider_surfaces[0].collision = CollisionRange::Mesh { triangles: [0, 0] };
    scene.triangle_colliders.truncate(12);
    let error =
        build_companion(&bytes(&scene), &[placement(&prefab, INSTANCE)], CONTAINER).unwrap_err();
    assert!(error.contains("empty MeshCollider"), "{error}");
}

#[test]
fn incomplete_or_invalid_physical_materials_remain_pending() {
    let (prefab, scene) = fixture();
    for edit in 0..8 {
        let mut candidate = prefab.clone();
        let material = &mut candidate.collider_surfaces[1].material;
        match edit {
            0 => material.status = MaterialStatus::AuthoredNull,
            1 => material.target = None,
            2 => material.target.as_mut().unwrap().class_id = 28,
            3 => material.name = Some(String::new()),
            4 => material.name = Some("Tile\n".into()),
            5 => material.target.as_mut().unwrap().object_sha256 = "bad".into(),
            6 => material.target.as_mut().unwrap().path_id = "00".into(),
            _ => material.target.as_mut().unwrap().serialized_file = "../escape".into(),
        }
        let result = build_companion(
            &bytes(&scene),
            &[placement(&candidate, INSTANCE)],
            CONTAINER,
        )
        .unwrap();
        assert!(
            matches!(
                result.box_record(0).unwrap().material,
                PhysicalMaterial::Pending { .. }
            ),
            "edit {edit}"
        );
    }
}

#[test]
fn aggregate_source_work_is_bounded_before_geometry_or_range_traversal() {
    let (mut prefab, scene) = fixture();
    prefab.boxes.resize(10_001, [[0.; 3]; 8]);
    let error =
        build_companion(&bytes(&scene), &[placement(&prefab, INSTANCE)], CONTAINER).unwrap_err();
    assert!(error.contains("budgets"), "{error}");
    let (mut prefab, scene) = fixture();
    prefab.triangles.resize(15, [[0.; 3]; 3]);
    let error =
        build_companion(&bytes(&scene), &[placement(&prefab, INSTANCE)], CONTAINER).unwrap_err();
    assert!(error.contains("work exceeds"), "{error}");
}

#[test]
fn exact_json_bytes_are_bound_even_when_geometry_is_the_same() {
    let (prefab, scene) = fixture();
    let compact =
        build_companion(&bytes(&scene), &[placement(&prefab, INSTANCE)], CONTAINER).unwrap();
    let pretty_bytes = serde_json::to_vec_pretty(&scene).unwrap();
    let pretty =
        build_companion(&pretty_bytes, &[placement(&prefab, INSTANCE)], CONTAINER).unwrap();
    assert_eq!(compact.colliders(), pretty.colliders());
    assert_ne!(
        compact.binding().scene_sha256(),
        pretty.binding().scene_sha256()
    );
    assert!(compact.validate_binding(pretty.binding()).is_err());
}

#[test]
fn box_classification_replays_the_legacy_epsilon_and_positive_extent_rule() {
    let axis: [[f32; 3]; 8] = std::array::from_fn(|bits| {
        std::array::from_fn(|dimension| ((bits >> dimension) & 1) as f32)
    });
    assert!(exact_axis_aligned_box(axis).is_some());
    let mut within = axis;
    within[0][0] = 0.00005;
    assert!(exact_axis_aligned_box(within).is_some());
    let mut outside = axis;
    outside[0][0] = 0.0002;
    assert!(exact_axis_aligned_box(outside).is_none());
    let flat = axis.map(|mut point| {
        point[1] = 0.0001;
        point
    });
    assert!(exact_axis_aligned_box(flat).is_none());
}
