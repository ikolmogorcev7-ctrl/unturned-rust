use super::*;
use std::cell::Cell;

fn skin(id: CharacterIdentity) -> SkinBinding {
    SkinBinding {
        node: 0,
        renderer: CharacterIdentity {
            class_id: 137,
            path_id: "77".into(),
            ..id.clone()
        },
        mesh: id,
        bone_palette: vec![3, 1, 2, 0],
        root_bone: None,
        root_bone_status: "legacy unchanged".into(),
        renderer_trailing_bytes: 40,
        evidence: None,
        blocker: None,
    }
}
fn retained(n: usize) -> SourceSkinnedMesh {
    let (bytes, _) = fixtures::fixture(n);
    let file = fixtures::file(&bytes);
    let id = fixtures::identity(&bytes, &file);
    let raw = fixtures::proof(&bytes).unwrap();
    let mut decoded = fixtures::decode(&bytes);
    let digest = projection::geometry_sha256(&decoded.mesh);
    let plan = budget::plan_raw(&raw).unwrap();
    source::retain(
        &skin(id.clone()),
        "graph-generation",
        preflight::BoundMeshPreflight { object: id, raw },
        &mut decoded,
        &digest,
        plan,
    )
    .unwrap()
}
#[test]
fn immutable_owned_geometry_preserves_signed_bits_and_changes_generation() {
    let (mut fixture, _) = fixtures::fixture(2);
    let file = fixtures::file(&fixture);
    let id = fixtures::identity(&fixture, &file);
    let raw = fixtures::proof(&fixture).unwrap();
    let mut geometry = fixtures::decode(&fixture);
    let digest = projection::geometry_sha256(&geometry.mesh);
    let p = budget::plan_raw(&raw).unwrap();
    let a = source::retain(
        &skin(id.clone()),
        "graph-generation",
        preflight::BoundMeshPreflight { object: id, raw },
        &mut geometry,
        &digest,
        p,
    )
    .unwrap();
    let before = a.payload_fingerprint().to_string();
    let b = retained(2);
    fixture.fill(0);
    geometry.mesh.vertices.push([99.0; 3]);
    assert_eq!(a.payload_fingerprint(), before);
    assert_eq!(a.payload_fingerprint(), b.payload_fingerprint());
    assert_eq!(a.attributes().positions()[0][0].to_bits(), 0x80000000);
    assert_eq!(a.influences().dimension(), 2);
    assert_eq!(a.influences().weight_bits().len(), 6);
    assert_eq!(a.sub_meshes()[0].indices(), [2, 0, 1]);
    assert_ne!(a.payload_fingerprint(), retained(4).payload_fingerprint());
    let mut changed = retained(2);
    changed.graph = "another-generation".into();
    assert_ne!(before, fingerprint::mesh(&changed));
    changed.graph = "graph-generation".into();
    changed.renderer.object_sha256 = "f".repeat(64);
    assert_ne!(before, fingerprint::mesh(&changed));
    changed.renderer = a.renderer().clone();
    changed.palette.swap(0, 1);
    assert_ne!(before, fingerprint::mesh(&changed));
}
#[test]
fn canonical_hash_includes_every_source_payload_bit_not_only_graph() {
    let old = retained(2);
    let (mut bytes, offset) = fixtures::fixture(2);
    fixtures::set_f32(&mut bytes, offset.vertex_data, 1.0);
    let file = fixtures::file(&bytes);
    let id = fixtures::identity(&bytes, &file);
    let raw = fixtures::proof(&bytes).unwrap();
    let mut decoded = fixtures::decode(&bytes);
    let digest = projection::geometry_sha256(&decoded.mesh);
    let p = budget::plan_raw(&raw).unwrap();
    let new = source::retain(
        &skin(id.clone()),
        old.graph_fingerprint(),
        preflight::BoundMeshPreflight { object: id, raw },
        &mut decoded,
        &digest,
        p,
    )
    .unwrap();
    assert_eq!(old.graph_fingerprint(), new.graph_fingerprint());
    assert_ne!(old.payload_fingerprint(), new.payload_fingerprint());
    assert_ne!(
        fingerprint::generation(old.graph_fingerprint(), std::slice::from_ref(&old)),
        fingerprint::generation(new.graph_fingerprint(), std::slice::from_ref(&new))
    );
}
#[test]
fn full_attribute_hash_separates_new_payload_from_legacy_projection_and_identity() {
    let original = retained(2);
    let (bytes, _) = fixtures::fixture(2);
    let file = fixtures::file(&bytes);
    let id = fixtures::identity(&bytes, &file);
    let raw = fixtures::proof(&bytes).unwrap();
    let p = budget::plan_raw(&raw).unwrap();
    for channel in 0..3 {
        let mut geometry = fixtures::decode(&bytes);
        match channel {
            0 => geometry.channels.colors.as_mut().unwrap().values[0] = -0.0,
            1 => geometry.channels.tangents.as_mut().unwrap().values[0] = 0.5,
            _ => geometry.mesh.skin.as_mut().unwrap()[0]
                .bone_indices
                .swap(0, 1),
        }
        let mesh = source::retain(
            &skin(id.clone()),
            original.graph_fingerprint(),
            preflight::BoundMeshPreflight {
                object: id.clone(),
                raw: raw.clone(),
            },
            &mut geometry,
            original.legacy_geometry_sha256(),
            p,
        )
        .unwrap();
        assert_eq!(mesh.mesh(), original.mesh());
        assert_eq!(mesh.graph_fingerprint(), original.graph_fingerprint());
        assert_eq!(
            mesh.legacy_geometry_sha256(),
            original.legacy_geometry_sha256()
        );
        assert_ne!(mesh.payload_fingerprint(), original.payload_fingerprint());
    }
}
#[test]
fn second_mesh_failure_never_publishes_partial_pair() {
    let first = retained(2);
    let second = (|| -> GeometryResult<Vec<SourceSkinnedMesh>> {
        let mut meshes = vec![first];
        let (mut bytes, offset) = fixtures::fixture(4);
        fixtures::set_f32(&mut bytes, offset.weights.unwrap(), f32::NAN);
        let raw = fixtures::proof(&bytes).map_err(GeometryError::from)?;
        let _ = budget::plan_raw(&raw)?;
        meshes.push(retained(4));
        Ok(meshes)
    })();
    assert!(matches!(second, Err(GeometryError::Invalid(_))));
}
#[test]
fn per_mesh_and_aggregate_caps_stop_before_decoder_or_retention_callback() {
    let (_, raw) = fixtures::parsed(2);
    let p = budget::plan_raw(&raw).unwrap();
    let calls = Cell::new(0);
    let limits = budget::RetainLimits {
        vertices: 5,
        ..Default::default()
    };
    let mut b = budget::Budget::new(limits).unwrap();
    b.charge(raw.object_bytes, 300, p).unwrap();
    let attempt = (|| -> GeometryResult<()> {
        b.charge(raw.object_bytes, 300, p)?;
        calls.set(calls.get() + 1);
        Ok(())
    })();
    assert!(matches!(attempt, Err(GeometryError::Budget(_))));
    assert_eq!(calls.get(), 0);
    assert_eq!(b.counters.retained_vertices, 3);
    let mut huge = raw.clone();
    huge.vertex_count = u32::MAX;
    assert!(matches!(
        budget::plan_raw(&huge),
        Err(GeometryError::Budget(_))
    ));
    assert!(budget::mul(u64::MAX, 8).is_err());
    assert!(budget::add(u64::MAX, 1).is_err());
    assert!(
        budget::Budget::new(budget::RetainLimits {
            meshes: 3,
            ..Default::default()
        })
        .is_err()
    );
    for limits in [
        budget::RetainLimits {
            raw_bytes: 0,
            ..Default::default()
        },
        budget::RetainLimits {
            numeric_bytes: 0,
            ..Default::default()
        },
        budget::RetainLimits {
            influence_pairs: 0,
            ..Default::default()
        },
        budget::RetainLimits {
            string_bytes: 0,
            ..Default::default()
        },
    ] {
        assert!(
            budget::Budget::new(limits)
                .unwrap()
                .charge(raw.object_bytes, 300, p)
                .is_err()
        );
    }
}
#[test]
fn shared_source_index_ranges_charge_expanded_submesh_arrays_before_decoder() {
    let (mut bytes, offset) = fixtures::fixture_with(fixtures::Options {
        submeshes: 2,
        ..Default::default()
    });
    for &sub in &offset.submeshes {
        fixtures::set_u32(&mut bytes, sub, 0);
    }
    fixtures::set_u32(&mut bytes, offset.index_bytes, 6);
    let mut buffer = bytes[offset.index_data..offset.index_data + 6].to_vec();
    buffer.extend_from_slice(&[0, 0]);
    bytes.splice(offset.index_data..offset.index_data + 12, buffer);
    let raw = fixtures::proof(&bytes).unwrap();
    assert_eq!(raw.index_count, 3);
    let p = budget::plan_raw(&raw).unwrap();
    assert_eq!(p.indices, 6);
    assert_eq!(p.source_indices, 12);
    let calls = Cell::new(0);
    let mut b = budget::Budget::new(budget::RetainLimits {
        numeric_bytes: p.retained - 1,
        ..Default::default()
    })
    .unwrap();
    let result = (|| -> GeometryResult<()> {
        b.charge(raw.object_bytes, 1, p)?;
        calls.set(calls.get() + 1);
        Ok(())
    })();
    assert!(matches!(result, Err(GeometryError::Budget(_))));
    assert_eq!(calls.get(), 0);
    let file = fixtures::file(&bytes);
    let id = fixtures::identity(&bytes, &file);
    let mut geometry = fixtures::decode(&bytes);
    let old = projection::geometry_sha256(&geometry.mesh);
    let mesh = source::retain(
        &skin(id.clone()),
        "graph",
        preflight::BoundMeshPreflight { object: id, raw },
        &mut geometry,
        &old,
        p,
    )
    .unwrap();
    assert_eq!(
        mesh.sub_meshes()[0].indices(),
        mesh.sub_meshes()[1].indices()
    );
    assert_eq!(
        mesh.sub_meshes()
            .iter()
            .map(|s| s.indices().len())
            .sum::<usize>(),
        6
    );
}
#[test]
fn raw_malformed_layout_hash_size_span_shape_errors_never_reach_pinned_callback() {
    let (bytes, offsets) = fixtures::fixture(2);
    for case in 0..10 {
        let mut bytes = bytes.clone();
        if case == 5 {
            fixtures::set_u32(&mut bytes, offsets.vertex_count, u32::MAX);
        }
        if case == 6 {
            bytes.truncate(bytes.len() - 1);
        }
        if case == 7 {
            fixtures::set_u32(&mut bytes, offsets.packed_num_items[4], u32::MAX);
        }
        if case == 8 {
            bytes[offsets.channels + 2 * 4 + 2] = 10;
        }
        if case == 9 {
            fixtures::set_u32(&mut bytes, offsets.stream_size, 4);
        }
        let f = fixtures::file(&bytes);
        let mut id = fixtures::identity(&bytes, &f);
        let mut layout = fixtures::layout(&f);
        match case {
            0 => id.class_id = 1,
            1 => id.object_sha256 = "0".repeat(64),
            2 => id.object_bytes += 1,
            3 => layout.object_byte_start = u64::MAX - 3,
            4 => layout.unity_version = "unknown",
            _ => {}
        }
        let calls = Cell::new(0);
        let r = preflight::before_decoder(
            &bytes,
            &id,
            layout,
            raw_mesh::RawMeshLimits::default(),
            || {
                calls.set(1);
                Ok(())
            },
        );
        assert!(r.is_err(), "case{case}");
        assert_eq!(calls.get(), 0);
    }
}
#[test]
fn submesh_ranges_order_and_decoded_legacy_digest_are_checked() {
    let (bytes, _) = fixtures::fixture_with(fixtures::Options {
        submeshes: 2,
        ..Default::default()
    });
    let file = fixtures::file(&bytes);
    let id = fixtures::identity(&bytes, &file);
    let raw = fixtures::proof(&bytes).unwrap();
    let p = budget::plan_raw(&raw).unwrap();
    let mut decoded = fixtures::decode(&bytes);
    let digest = projection::geometry_sha256(&decoded.mesh);
    let value = source::retain(
        &skin(id.clone()),
        "generation",
        preflight::BoundMeshPreflight {
            object: id.clone(),
            raw: raw.clone(),
        },
        &mut decoded,
        &digest,
        p,
    )
    .unwrap();
    assert_eq!(value.sub_meshes().len(), 2);
    assert_eq!(value.sub_meshes()[1].source().first_byte, 6);
    assert_eq!(value.sub_meshes()[1].indices(), [1, 2, 0]);
    for change in 0..5 {
        let mut decoded = fixtures::decode(&bytes);
        let mut raw = raw.clone();
        match change {
            0 => decoded.mesh.path_id += 1,
            1 => raw.sub_meshes[1].first_byte = u32::MAX,
            2 => decoded.mesh.sub_meshes[0].indices[0] = 99,
            3 => raw.sub_meshes[0].topology = 3,
            _ => {
                decoded.mesh.vertices[0][0] = 42.0;
            }
        }
        assert!(
            source::retain(
                &skin(id.clone()),
                "generation",
                preflight::BoundMeshPreflight {
                    object: id.clone(),
                    raw
                },
                &mut decoded,
                &digest,
                p
            )
            .is_err()
        );
    }
}
#[test]
fn metadata_cap_counts_newline_and_publication_is_create_new_outside_source() {
    let one = fingerprint::canonical(&"x", 4).unwrap();
    assert_eq!(one.bytes, 4);
    assert!(matches!(
        fingerprint::canonical(&"x", 3),
        Err(GeometryError::Budget(_))
    ));
    let root = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let source_root = crate::source_io::plain_directory(root.path()).unwrap();
    let p = out.path().join("metadata.json");
    crate::source_io::save_json_new(&"x", &source_root, &p, 4).unwrap();
    assert!(crate::source_io::save_json_new(&"x", &source_root, &p, 4).is_err());
    let inner = root.path().join("no.json");
    assert!(crate::source_io::save_json_new(&"x", &source_root, &inner, 4).is_err());
    assert!(!inner.exists());
    let tiny = out.path().join("tiny.json");
    assert!(crate::source_io::save_json_new(&"x", &source_root, &tiny, 3).is_err());
    assert!(!tiny.exists());
}
