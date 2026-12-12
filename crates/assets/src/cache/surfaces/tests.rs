use super::*;

fn binding(boxes: usize, triangles: usize) -> SceneBinding {
    SceneBinding {
        scene_sha256: "a".repeat(64),
        scene_schema: SCENE_SCHEMA,
        map: "fixture".into(),
        sdk_revision: "b".repeat(40),
        box_count: boxes,
        triangle_count: triangles,
    }
}
fn id(path: i64) -> SourceObjectId {
    SourceObjectId::new(
        SourceOrigin::Original,
        "c".repeat(64),
        "assets".into(),
        path,
    )
    .unwrap()
}
fn record(instance: &str, path: i64, geometry: GeometryRange) -> ColliderRecord {
    ColliderRecord {
        instance_id: instance.into(),
        source_collider: id(path),
        collider_object_sha256: "d".repeat(64),
        source_kind: ColliderKind::Box,
        geometry,
        material: PhysicalMaterial::Resolved {
            name: "Wood_Static".into(),
            source_material: id(99),
            material_object_sha256: "e".repeat(64),
        },
        query: QueryFacts::Pending {
            reason: "CONTENT-006 source flags not imported".into(),
        },
    }
}
fn one() -> CollisionSurfaces {
    CollisionSurfaces::new(
        binding(1, 0),
        vec![record("one", 1, GeometryRange::Box { index: 0 })],
    )
    .unwrap()
}

#[test]
fn exact_coverage_preserves_source_kind_and_constant_index_lookup() {
    let mut mesh = record("one", 3, GeometryRange::Triangles { range: [12, 14] });
    mesh.source_kind = ColliderKind::Mesh;
    let records = vec![
        mesh,
        record("one", 2, GeometryRange::Triangles { range: [0, 12] }),
        record("one", 1, GeometryRange::Box { index: 0 }),
    ];
    let surfaces = CollisionSurfaces::new(binding(1, 14), records).unwrap();
    assert_eq!(surfaces.box_record(0).unwrap().source_collider.path_id(), 1);
    assert_eq!(
        surfaces.triangle_record(11).unwrap().source_kind,
        ColliderKind::Box
    );
    assert_eq!(
        surfaces.triangle_record(12).unwrap().source_kind,
        ColliderKind::Mesh
    );
    assert!(surfaces.box_record(1).is_none());
    assert!(surfaces.triangle_record(14).is_none());
}

#[test]
fn same_source_in_different_instances_is_valid_but_duplicate_owner_is_not() {
    let records = vec![
        record("one", 1, GeometryRange::Box { index: 0 }),
        record("two", 1, GeometryRange::Box { index: 1 }),
    ];
    assert!(CollisionSurfaces::new(binding(2, 0), records.clone()).is_ok());
    let mut duplicate = records;
    duplicate[1].instance_id = "one".into();
    assert!(
        CollisionSurfaces::new(binding(2, 0), duplicate)
            .unwrap_err()
            .contains("duplicate")
    );
}

#[test]
fn gaps_overlaps_wrong_kinds_and_overflow_ranges_are_rejected() {
    assert!(CollisionSurfaces::new(binding(1, 0), vec![]).is_err());
    assert!(
        CollisionSurfaces::new(
            binding(2, 0),
            vec![
                record("a", 1, GeometryRange::Box { index: 0 }),
                record("b", 2, GeometryRange::Box { index: 0 })
            ]
        )
        .is_err()
    );
    let mut mesh = record("one", 1, GeometryRange::Box { index: 0 });
    mesh.source_kind = ColliderKind::Mesh;
    assert!(CollisionSurfaces::new(binding(1, 0), vec![mesh]).is_err());
    for range in [[0, 11], [0, 13], [1, 1], [1, 0], [0, usize::MAX]] {
        assert!(
            CollisionSurfaces::new(
                binding(0, 12),
                vec![record("one", 1, GeometryRange::Triangles { range })]
            )
            .is_err()
        );
    }
    let mut a = record("one", 1, GeometryRange::Triangles { range: [0, 2] });
    a.source_kind = ColliderKind::Mesh;
    let mut b = a.clone();
    b.source_collider = id(2);
    b.geometry = GeometryRange::Triangles { range: [1, 3] };
    assert!(CollisionSurfaces::new(binding(0, 3), vec![a, b]).is_err());
}

#[test]
fn pending_query_stays_pending_and_resolved_source_facts_are_not_filtered_away() {
    let original = one();
    assert!(matches!(
        original.box_record(0).unwrap().query,
        QueryFacts::Pending { .. }
    ));
    let mut record = original.colliders()[0].clone();
    record.material = PhysicalMaterial::Pending {
        reason: "authored null".into(),
    };
    record.query = QueryFacts::Resolved {
        layer: 31,
        tag: "Untagged".into(),
        enabled: false,
        active: false,
        trigger: true,
    };
    let surface = CollisionSurfaces::new(binding(1, 0), vec![record]).unwrap();
    let bytes = surface.to_json().unwrap();
    let decoded = CollisionSurfaces::from_json(&bytes).unwrap();
    assert_eq!(surface.colliders(), decoded.colliders());
    assert_eq!(bytes, decoded.to_json().unwrap());
    assert!(String::from_utf8(bytes).unwrap().contains("authored null"));
}

#[test]
fn malformed_hash_names_flags_and_binding_are_rejected() {
    let original = one().colliders()[0].clone();
    for change in 0..5 {
        let mut record = original.clone();
        match change {
            0 => record.collider_object_sha256 = "F".repeat(64),
            1 => record.instance_id = "bad\nname".into(),
            2 => {
                record.material = PhysicalMaterial::Pending {
                    reason: String::new(),
                }
            }
            3 => {
                record.query = QueryFacts::Resolved {
                    layer: 32,
                    tag: "Ground".into(),
                    enabled: true,
                    active: true,
                    trigger: false,
                }
            }
            _ => {
                record.material = PhysicalMaterial::Resolved {
                    name: "x".repeat(129),
                    source_material: id(99),
                    material_object_sha256: "e".repeat(64),
                }
            }
        }
        assert!(CollisionSurfaces::new(binding(1, 0), vec![record]).is_err());
    }
    for (boxes, triangles) in [(MAX_BOXES + 1, 0), (0, MAX_TRIANGLES + 1)] {
        assert!(CollisionSurfaces::new(binding(boxes, triangles), vec![]).is_err());
    }
}

#[test]
fn wire_rejects_unknown_fields_versions_tags_and_numeric_identity() {
    let base: serde_json::Value = serde_json::from_slice(&one().to_json().unwrap()).unwrap();
    for change in 0..7 {
        let mut value = base.clone();
        match change {
            0 => value["schema"] = 2.into(),
            1 => value["format"] = "wrong".into(),
            2 => value["extra"] = true.into(),
            3 => value["colliders"][0]["query"]["extra"] = true.into(),
            4 => value["colliders"][0]["source_collider"]["path_id"] = 1.into(),
            5 => value["binding"]["triangle_count"] = 1.into(),
            _ => value["colliders"][0]["geometry"]["kind"] = "terrain".into(),
        }
        assert!(CollisionSurfaces::from_json(&serde_json::to_vec(&value).unwrap()).is_err());
    }
}

#[test]
fn collection_and_wire_byte_limits_fail_closed() {
    let record = one().colliders()[0].clone();
    assert!(CollisionSurfaces::new(binding(1, 0), vec![record; MAX_COLLIDERS + 1]).is_err());
    assert!(CollisionSurfaces::from_json(&vec![b' '; MAX_JSON_BYTES + 1]).is_err());
    // The collection visitor must stop at its cap, rather than deserialize the
    // excess record (here invalid null) or grow a large typed record array.
    let item = serde_json::to_string(&one().colliders()[0]).unwrap();
    let mut input = "[".to_string();
    for _ in 0..MAX_COLLIDERS {
        input.push_str(&item);
        input.push(',');
    }
    input.push_str("null]");
    #[derive(Debug, Deserialize)]
    struct Probe(#[serde(deserialize_with = "bounded_records")] Vec<ColliderRecord>);
    let error = serde_json::from_str::<Probe>(&input).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("collider record budget exceeded")
    );
    let empty: Probe = serde_json::from_str("[]").unwrap();
    assert!(empty.0.is_empty());
    // Directly exercise bounded serialization without allocating8MiB.
    let mut writer = BudgetWriter {
        written: MAX_JSON_BYTES,
    };
    assert!(io::Write::write(&mut writer, b"x").is_err());
}

fn scene_bytes() -> Vec<u8> {
    use super::super::{RenderVertex, Terrain};
    let points = [
        [0., 0., 0.],
        [0., 0., 4.],
        [4., 0., 4.],
        [0., 0., 0.],
        [4., 0., 4.],
        [4., 0., 0.],
    ];
    let scene = SceneCache {
        schema: SCENE_SCHEMA,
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
    };
    scene.validate().unwrap();
    serde_json::to_vec(&scene).unwrap()
}

#[test]
fn binding_hashes_exact_validated_input_bytes_and_rejects_changed_snapshot() {
    let bytes = scene_bytes();
    let binding = SceneBinding::from_cache_bytes(&bytes).unwrap();
    assert_eq!(
        binding.scene_sha256(),
        format!("{:x}", Sha256::digest(&bytes))
    );
    let surfaces = CollisionSurfaces::new(binding.clone(), vec![]).unwrap();
    surfaces.validate_binding(&binding).unwrap();
    let mut same_json = bytes.clone();
    same_json.push(b'\n');
    let different = SceneBinding::from_cache_bytes(&same_json).unwrap();
    assert_eq!(different.map(), binding.map());
    assert!(surfaces.validate_binding(&different).is_err());
    assert!(SceneBinding::from_cache_bytes(b"{}").is_err());
}

#[test]
fn construction_discards_excess_caller_capacity() {
    let mut record = one().colliders()[0].clone();
    record.instance_id.reserve(1024 * 1024);
    let surfaces = CollisionSurfaces::new(binding(1, 0), vec![record]).unwrap();
    assert!(surfaces.colliders()[0].instance_id.capacity() < 1024);
}
