use super::*;
use crate::cache::{
    SCHEMA as SCENE_SCHEMA,
    materials::SourceOrigin,
    surfaces::{PhysicalMaterial, QueryFacts},
};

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
fn terrain() -> TerrainEvidence {
    TerrainEvidence {
        sdk_path: "Assets/Runtime/Assembly-CSharp/Unturned/Landscape/Fixture.cs".into(),
        sdk_sha256: "f".repeat(64),
        query: query(20, "Ground"),
    }
}
fn source(instance: &str, path: i64, geometry: GeometryRange) -> ColliderRecord {
    ColliderRecord {
        instance_id: instance.into(),
        source_collider: SourceObjectId::new(
            SourceOrigin::Original,
            "c".repeat(64),
            "fixture".into(),
            path,
        )
        .unwrap(),
        collider_object_sha256: "d".repeat(64),
        source_kind: ColliderKind::Box,
        geometry,
        // A missing physical material must not remove an occluder.
        material: PhysicalMaterial::Pending {
            reason: "selected null material".into(),
        },
        // Deliberately contrary to the effective input: no implicit promotion.
        query: QueryFacts::Resolved {
            layer: 17,
            tag: "Small".into(),
            enabled: false,
            active: false,
            trigger: true,
        },
    }
}
fn collision_bytes(boxes: usize, triangles: usize, records: Vec<ColliderRecord>) -> Vec<u8> {
    CollisionSurfaces::new(
        SceneBinding {
            scene_sha256: "a".repeat(64),
            scene_schema: SCENE_SCHEMA,
            map: "fixture".into(),
            sdk_revision: "b".repeat(40),
            box_count: boxes,
            triangle_count: triangles,
        },
        records,
    )
    .unwrap()
    .to_json()
    .unwrap()
}
fn fixture_bytes() -> Vec<u8> {
    let mut mesh = source("mesh", 3, GeometryRange::Triangles { range: [12, 14] });
    mesh.source_kind = ColliderKind::Mesh;
    // Ordering intentionally differs from geometry indices.
    collision_bytes(
        1,
        14,
        vec![
            mesh,
            source(
                "box-triangles",
                2,
                GeometryRange::Triangles { range: [0, 12] },
            ),
            source("box", 1, GeometryRange::Box { index: 0 }),
        ],
    )
}
fn records(bytes: &[u8]) -> Vec<EffectiveRecord> {
    CollisionSurfaces::from_json(bytes)
        .unwrap()
        .colliders()
        .iter()
        .map(|record| EffectiveRecord::from_collision(record, query(16, "Medium")).unwrap())
        .collect()
}
fn new(
    bytes: &[u8],
    records: Vec<EffectiveRecord>,
    terrain: TerrainEvidence,
) -> Result<EffectiveSurfaces> {
    EffectiveSurfaces::new(
        bytes,
        "e".repeat(64),
        RuntimeContext::SettledStaticIntact,
        records,
        terrain,
    )
}
fn fixture() -> EffectiveSurfaces {
    let bytes = fixture_bytes();
    new(&bytes, records(&bytes), terrain()).unwrap()
}
fn json_value() -> serde_json::Value {
    serde_json::from_slice(&fixture().to_json().unwrap()).unwrap()
}
fn load(value: serde_json::Value, bytes: &[u8]) -> Result<EffectiveSurfaces> {
    EffectiveSurfaces::from_json(
        &serde_json::to_vec(&value).unwrap(),
        bytes,
        RuntimeContext::SettledStaticIntact,
    )
}

#[test]
fn exact_codec_roundtrip_owns_collision_and_preserves_every_identity() {
    let before = fixture();
    let collision = fixture_bytes();
    let encoded = before.to_json().unwrap();
    let after =
        EffectiveSurfaces::from_json(&encoded, &collision, RuntimeContext::SettledStaticIntact)
            .unwrap();
    assert_eq!(encoded, after.to_json().unwrap());
    assert_eq!(before.records(), after.records());
    assert_eq!(after.binding(), after.collision().binding());
    assert_eq!(after.context(), RuntimeContext::SettledStaticIntact);
    assert_eq!(after.witness_sha256(), "e".repeat(64));
    assert_eq!(
        after.collision_sha256(),
        format!("{:x}", Sha256::digest(&collision))
    );
    assert_eq!(after.terrain(), &terrain());
    assert_eq!(after.for_box(0).unwrap().instance_id(), "box");
    assert_eq!(after.for_box(0).unwrap().source_collider().path_id(), 1);
    assert_eq!(
        after.for_box(0).unwrap().collider_object_sha256(),
        "d".repeat(64)
    );
    assert!(matches!(
        after.for_box(0).unwrap().geometry(),
        GeometryRange::Box { index: 0 }
    ));
}

#[test]
fn changed_whitespace_or_semantically_equal_collision_bytes_are_not_the_same_binding() {
    let encoded = fixture().to_json().unwrap();
    let mut changed = fixture_bytes();
    changed.push(b' ');
    // C1 still accepts the same semantic snapshot, but its exact bytes differ.
    assert!(CollisionSurfaces::from_json(&changed).is_ok());
    assert!(
        EffectiveSurfaces::from_json(&encoded, &changed, RuntimeContext::SettledStaticIntact,)
            .unwrap_err()
            .contains("different collision bytes")
    );
}

#[test]
fn missing_extra_duplicate_and_reordered_effective_records_are_rejected() {
    let bytes = fixture_bytes();
    let complete = records(&bytes);
    let mut missing = complete.clone();
    missing.pop();
    let mut extra = complete.clone();
    extra.push(complete[0].clone());
    let mut duplicate = complete.clone();
    duplicate[1] = complete[0].clone();
    let mut reordered = complete.clone();
    reordered.swap(0, 1);
    for candidate in [missing, extra, duplicate, reordered] {
        assert!(new(&bytes, candidate, terrain()).is_err());
    }
}

#[test]
fn every_identity_and_geometry_dimension_is_joined_to_ordered_c1() {
    let bytes = fixture_bytes();
    let baseline = records(&bytes);
    let mut variants = Vec::new();
    let mut changed = baseline.clone();
    changed[0].instance_id = "other".into();
    variants.push(changed);
    let mut changed = baseline.clone();
    changed[0].collider_object_sha256 = "a".repeat(64);
    variants.push(changed);
    let mut changed = baseline.clone();
    changed[0].source_kind = ColliderKind::Box;
    variants.push(changed);
    let mut changed = baseline.clone();
    changed[0].geometry = GeometryRange::Triangles { range: [11, 14] };
    variants.push(changed);
    let mut changed = baseline.clone();
    changed[0].source_collider = baseline[1].source_collider.clone();
    variants.push(changed);
    for candidate in variants {
        assert!(
            new(&bytes, candidate, terrain())
                .unwrap_err()
                .contains("exactly match")
        );
    }
}

#[test]
fn original_triangle_indices_and_source_box_kind_control_policy() {
    let surfaces = fixture();
    for index in 0..12 {
        assert_eq!(
            surfaces.for_triangle(index).unwrap().instance_id(),
            "box-triangles"
        );
        assert_eq!(
            surfaces.for_triangle(index).unwrap().source_kind(),
            ColliderKind::Box
        );
        assert_eq!(
            surfaces.triangle_policy(index),
            Some(TrianglePolicy::TwoSided)
        );
    }
    // The metadata maps constructor indices including any native-skipped
    // degenerate triangles; no BVH-compacted index remapping occurs here.
    for index in 12..14 {
        assert_eq!(
            surfaces
                .for_triangle(index)
                .unwrap()
                .source_collider()
                .path_id(),
            3
        );
        assert_eq!(
            surfaces.triangle_policy(index),
            Some(TrianglePolicy::FrontFaceOnly)
        );
    }
    assert_eq!(surfaces.box_included(0), Some(true));
    assert!(surfaces.for_box(1).is_none());
    assert!(surfaces.for_triangle(14).is_none());
    assert_eq!(surfaces.box_included(usize::MAX), None);
    assert_eq!(surfaces.triangle_policy(usize::MAX), None);
}

#[test]
fn mask_and_effective_gates_ignore_authored_flags_and_missing_material() {
    let bytes = fixture_bytes();
    let mut explicit = records(&bytes);
    for layer in 0..32 {
        explicit[0].query.layer = layer;
        let surfaces = new(&bytes, explicit.clone(), terrain()).unwrap();
        let expected = [14, 15, 16, 19, 20, 21, 26, 27, 28].contains(&layer);
        assert_eq!(
            surfaces.for_triangle(12).unwrap().included(),
            expected,
            "layer {layer}"
        );
    }
    let surfaces = new(&bytes, records(&bytes), terrain()).unwrap();
    assert!(surfaces.for_box(0).unwrap().included());
    assert!(matches!(
        surfaces.collision().box_record(0).unwrap().material,
        PhysicalMaterial::Pending { .. }
    ));
    for gate in 0..3 {
        let mut explicit = records(&bytes);
        match gate {
            0 => explicit[0].query.enabled = false,
            1 => explicit[0].query.active = false,
            _ => explicit[0].query.trigger = true,
        }
        let surfaces = new(&bytes, explicit, terrain()).unwrap();
        assert_eq!(surfaces.triangle_policy(12), Some(TrianglePolicy::Ignore));
        assert_eq!(surfaces.triangle_policy(0), Some(TrianglePolicy::TwoSided));
    }
}

#[test]
fn material_routing_uses_exact_effective_hit_tag() {
    let bytes = fixture_bytes();
    for (tag, expected) in [
        ("Ground", MaterialRoute::TerrainAtQueryFeet),
        ("Ground2", MaterialRoute::SharedCollider),
        ("ground", MaterialRoute::SharedCollider),
        ("Clip", MaterialRoute::SharedCollider),
    ] {
        let mut explicit = records(&bytes);
        explicit[0].query.tag = tag.into();
        let surfaces = new(&bytes, explicit, terrain()).unwrap();
        assert_eq!(
            surfaces.for_triangle(12).unwrap().material_route(),
            expected
        );
    }
    assert!(terrain().included());
    let mut excluded = terrain();
    excluded.query.active = false;
    assert!(
        !new(&bytes, records(&bytes), excluded)
            .unwrap()
            .terrain()
            .included()
    );
}

#[test]
fn different_serialized_scene_binding_is_rejected_even_with_matching_collision_hash() {
    let bytes = fixture_bytes();
    let baseline = json_value();
    for field in [
        "scene_sha256",
        "map",
        "sdk_revision",
        "box_count",
        "triangle_count",
    ] {
        let mut changed = baseline.clone();
        changed["binding"][field] = match field {
            "scene_sha256" => "b".repeat(64).into(),
            "map" => "other".into(),
            "sdk_revision" => "c".repeat(40).into(),
            _ => 0.into(),
        };
        assert!(load(changed, &bytes).is_err(), "field {field}");
    }
}

#[test]
fn invalid_provenance_query_and_terrain_route_fail_before_publication() {
    let bytes = fixture_bytes();
    for path in [
        "/absolute.cs",
        "../escape.cs",
        "a/../b.cs",
        "a//b.cs",
        "a/./b.cs",
        "C:/source.cs",
        "a\\b.cs",
        "",
    ] {
        let mut invalid = terrain();
        invalid.sdk_path = path.into();
        assert!(
            new(&bytes, records(&bytes), invalid).is_err(),
            "path {path}"
        );
    }
    for hash in ["A".repeat(64), "g".repeat(64), "e".repeat(63), "".into()] {
        let mut invalid = terrain();
        invalid.sdk_sha256 = hash.clone();
        assert!(new(&bytes, records(&bytes), invalid).is_err());
        assert!(
            EffectiveSurfaces::new(
                &bytes,
                hash,
                RuntimeContext::SettledStaticIntact,
                records(&bytes),
                terrain()
            )
            .is_err()
        );
    }
    for tag in ["", "Ground\n", &"x".repeat(129)] {
        let mut invalid = terrain();
        invalid.query.tag = tag.into();
        assert!(new(&bytes, records(&bytes), invalid).is_err());
    }
    let mut invalid = terrain();
    invalid.query.tag = "Ground2".into();
    assert!(
        new(&bytes, records(&bytes), invalid)
            .unwrap_err()
            .contains("Ground")
    );
    let mut explicit = records(&bytes);
    explicit[0].query.layer = 32;
    assert!(new(&bytes, explicit, terrain()).is_err());
    // Unvalidated input convenience checks never shift by an invalid amount.
    assert!(!query(255, "Ground").included());
}

#[test]
fn unknown_fields_schema_context_and_hit_transform_are_not_silently_accepted() {
    let bytes = fixture_bytes();
    let baseline = json_value();
    let mut variants = Vec::new();
    let mut changed = baseline.clone();
    changed["schema"] = 2.into();
    variants.push(changed);
    let mut changed = baseline.clone();
    changed["format"] = "other".into();
    variants.push(changed);
    let mut changed = baseline.clone();
    changed["context"] = "editor".into();
    variants.push(changed);
    let mut changed = baseline.clone();
    changed["unknown"] = true.into();
    variants.push(changed);
    let mut changed = baseline.clone();
    changed["records"][0]["unknown"] = true.into();
    variants.push(changed);
    let mut changed = baseline.clone();
    changed["records"][0]["query"]["unknown"] = true.into();
    variants.push(changed);
    let mut changed = baseline.clone();
    changed["records"][0]["query"]["hit_transform"] = "rigidbody".into();
    variants.push(changed);
    let mut changed = baseline.clone();
    changed["terrain"]["unknown"] = true.into();
    variants.push(changed);
    for candidate in variants {
        assert!(load(candidate, &bytes).is_err());
    }
    let mut raw = fixture().to_json().unwrap();
    raw.pop();
    raw.extend_from_slice(b",\"schema\":1}");
    assert!(
        EffectiveSurfaces::from_json(&raw, &bytes, RuntimeContext::SettledStaticIntact).is_err()
    );
}

#[test]
fn oversized_json_collision_and_record_sequences_have_explicit_limits() {
    let bytes = fixture_bytes();
    let oversized = vec![b' '; MAX_JSON_BYTES + 1];
    assert!(
        EffectiveSurfaces::from_json(&oversized, &bytes, RuntimeContext::SettledStaticIntact)
            .unwrap_err()
            .contains("8MiB")
    );
    assert!(
        EffectiveSurfaces::from_json(
            &fixture().to_json().unwrap(),
            &oversized,
            RuntimeContext::SettledStaticIntact
        )
        .unwrap_err()
        .contains("8MiB")
    );
    let record = records(&bytes)[0].clone();
    assert!(
        new(&bytes, vec![record.clone(); MAX_COLLIDERS + 1], terrain())
            .unwrap_err()
            .contains("budget")
    );
    // Parse the sequence directly, so record-count protection is tested
    // independently of the outer eight-MiB byte ceiling.
    #[derive(Debug, Deserialize)]
    struct Bounded {
        #[serde(deserialize_with = "bounded_records")]
        records: Vec<EffectiveRecord>,
    }
    let encoded =
        serde_json::to_vec(&serde_json::json!({"records": vec![record; MAX_COLLIDERS + 1]}))
            .unwrap();
    assert!(
        serde_json::from_slice::<Bounded>(&encoded)
            .unwrap_err()
            .to_string()
            .contains("budget")
    );
    let empty: Bounded = serde_json::from_str("{\"records\":[]}").unwrap();
    assert!(empty.records.is_empty());
}

#[test]
fn record_helper_checks_limits_and_requires_explicit_effective_query() {
    let mut source = source("one", 1, GeometryRange::Box { index: 0 });
    let explicit = query(21, "Clip");
    let effective = EffectiveRecord::from_collision(&source, explicit.clone()).unwrap();
    assert_eq!(effective.query(), &explicit);
    source.instance_id = "x".repeat(1025);
    assert!(EffectiveRecord::from_collision(&source, explicit.clone()).is_err());
    source.instance_id = "one".into();
    source.collider_object_sha256 = "D".repeat(64);
    assert!(EffectiveRecord::from_collision(&source, explicit).is_err());
}

#[test]
fn empty_collision_snapshot_is_valid_and_has_no_queryable_records() {
    let bytes = collision_bytes(0, 0, vec![]);
    let empty = new(&bytes, vec![], terrain()).unwrap();
    assert!(empty.records().is_empty());
    assert!(empty.for_box(0).is_none());
    assert!(empty.for_triangle(0).is_none());
}

#[test]
fn valid_individual_records_can_still_exceed_the_total_serialized_budget() {
    let count = 10_000;
    let template = source("one", 1, GeometryRange::Box { index: 0 });
    let fixed_bytes = serde_json::to_vec(&template).unwrap().len() - template.instance_id.len();
    let instance = "i".repeat(MAX_JSON_BYTES / count - fixed_bytes - 100);
    let sources = (0..count)
        .map(|index| source(&instance, index as i64 + 1, GeometryRange::Box { index }))
        .collect();
    let bytes = collision_bytes(count, 0, sources);
    assert!(bytes.len() < MAX_JSON_BYTES);
    // Escaping doubles these 128 valid characters in JSON. The aggregate
    // effective result exceeds the cap although every field is individually valid.
    let records = CollisionSurfaces::from_json(&bytes)
        .unwrap()
        .colliders()
        .iter()
        .map(|record| {
            EffectiveRecord::from_collision(record, query(16, &"\\".repeat(128))).unwrap()
        })
        .collect();
    assert!(
        new(&bytes, records, terrain())
            .unwrap_err()
            .contains("8MiB")
    );
}

#[test]
fn codec_rejects_oversized_individual_text_before_returning_records() {
    let bytes = fixture_bytes();
    for (field, value) in [("tag", "x".repeat(129)), ("tag", "".into())] {
        let mut changed = json_value();
        changed["records"][0]["query"][field] = value.into();
        assert!(load(changed, &bytes).is_err());
    }
    let mut changed = json_value();
    changed["records"][0]["instance_id"] = "x".repeat(1025).into();
    assert!(load(changed, &bytes).is_err());
    let mut changed = json_value();
    changed["terrain"]["sdk_path"] = "x".repeat(1025).into();
    assert!(load(changed, &bytes).is_err());
}
