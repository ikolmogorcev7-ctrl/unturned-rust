use super::super::fixtures::{self, Options};
use super::*;

fn decode(options: Options) -> (MeshGeometry, RawMeshEvidence) {
    let (bytes, _) = fixtures::fixture_with(options);
    (fixtures::decode(&bytes), fixtures::proof(&bytes).unwrap())
}
fn assert_bits<const N: usize>(actual: &[f32], expected: &[f32; N]) {
    assert_eq!(actual.len(), N);
    for (a, b) in actual.iter().zip(expected) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn independent_public_reader_attributes_preserve_components_order_and_decoded_provenance() {
    for n in [2, 4] {
        let (mut geometry, raw) = fixtures::parsed(n);
        let plan = validate_attributes(&geometry, &raw).unwrap();
        assert_eq!(plan.vertices, 3);
        assert_eq!(plan.scalar_values, 48);
        assert_eq!(plan.numeric_bytes, 192);
        assert_eq!(plan.legacy_uv0_bytes, 24);
        let positions = geometry.mesh.vertices.as_ptr();
        let normals = geometry.mesh.normals.as_ref().unwrap().as_ptr();
        let tangent = geometry.channels.tangents.as_ref().unwrap().values.as_ptr();
        let color = geometry.channels.colors.as_ref().unwrap().values.as_ptr();
        let uv = geometry.channels.uvs[0].as_ref().unwrap().values.as_ptr();
        let retained = retain_attributes(&mut geometry, &raw).unwrap();
        assert_eq!(retained.positions().as_ptr(), positions);
        assert_eq!(retained.normals().unwrap().as_ptr(), normals);
        assert_eq!(retained.tangents().unwrap().values().as_ptr(), tangent);
        assert_eq!(retained.colors().unwrap().values().as_ptr(), color);
        assert_eq!(retained.uv(0).unwrap().values().as_ptr(), uv);
        assert!(geometry.mesh.uv0.is_none());
        assert!(geometry.mesh.vertices.is_empty());
        for vertex in 0..3 {
            assert_bits(&retained.positions()[vertex], &fixtures::POSITIONS[vertex]);
            assert_bits(
                &retained.normals().unwrap()[vertex],
                &fixtures::NORMALS[vertex],
            );
            assert_bits(
                &retained.tangents().unwrap().values()[vertex * 4..vertex * 4 + 4],
                &fixtures::TANGENTS[vertex],
            );
            assert_bits(
                &retained.uv(0).unwrap().values()[vertex * 2..vertex * 2 + 2],
                &[fixtures::UV0[vertex][0], fixtures::UV0[vertex][1]],
            );
            for component in 0..4 {
                // Independent specified UNorm8 arithmetic; no gamma/default alpha.
                let expected = f32::from(fixtures::COLORS[vertex][component]) / 255.0;
                assert_eq!(
                    retained.colors().unwrap().values()[vertex * 4 + component].to_bits(),
                    expected.to_bits()
                );
            }
        }
        assert_eq!(retained.metadata()[3].source.unwrap().format, 2);
        assert_eq!(
            retained.metadata()[3].decoded_representation,
            Some(DecodedRepresentation::Unorm8DecodedF32NotSourceBytes)
        );
        assert_eq!(retained.uv(0).unwrap().dimension(), 2);
        assert!((1..8).all(|uv| retained.uv(uv).is_none()));
        assert_eq!(retained.diagnostics().normals.nonunit_records, 3);
        assert_eq!(retained.diagnostics().tangent_xyz.nonunit_records, 3);
        assert_eq!(retained.diagnostics().unusual_tangent_w_records, 1);
        assert!(!retained.diagnostics().normalization_applied);
        assert_eq!(geometry.mesh.bind_poses.len(), 4);
        assert_eq!(geometry.mesh.skin.as_ref().unwrap().len(), 3);
        assert_eq!(geometry.mesh.sub_meshes[0].indices, [2, 0, 1]);
    }
}

#[test]
fn absent_declared_and_missing_descriptors_differ_from_present_zero_attributes() {
    let absent = Options {
        normal_dimension: 0,
        tangent_dimension: 0,
        color_dimension: 0,
        uv0_dimension: 0,
        ..Options::default()
    };
    let (mut geometry, raw) = decode(absent);
    let retained = retain_attributes(&mut geometry, &raw).unwrap();
    assert!(retained.normals().is_none());
    assert!(retained.tangents().is_none());
    assert!(retained.colors().is_none());
    assert!(retained.uv(0).is_none());
    assert_eq!(retained.numeric_bytes(), 36);
    assert_eq!(
        retained.metadata()[1].presence,
        AttributePresence::DeclaredAbsent
    );
    assert_eq!(retained.metadata()[1].source.unwrap().dimension_raw, 0);
    // A real handwritten one-descriptor array, not a forged projection: remove
    // only inactive descriptor records from the generated resident object.
    let (mut bytes, offsets) = fixtures::fixture_with(Options {
        weight_dimension: 0,
        index_dimension: 0,
        ..absent
    });
    bytes.drain(offsets.channels + 4..offsets.channels + 14 * 4);
    fixtures::set_u32(&mut bytes, offsets.channel_count, 1);
    let mut geometry = fixtures::decode(&bytes);
    let raw = fixtures::proof(&bytes).unwrap();
    let retained = retain_attributes(&mut geometry, &raw).unwrap();
    assert_eq!(
        retained.metadata()[1].presence,
        AttributePresence::MissingDescriptor
    );
    assert!(retained.metadata()[1].source.is_none());
    let (mut bytes, offsets) = fixtures::fixture(2);
    for vertex in 0..3 {
        for component in 0..3 {
            fixtures::set_f32(
                &mut bytes,
                offsets.stream_starts[0] + vertex * offsets.stream_strides[0] + 12 + component * 4,
                0.0,
            );
        }
        bytes[offsets.stream_starts[1] + vertex * offsets.stream_strides[1]
            ..offsets.stream_starts[1] + vertex * offsets.stream_strides[1] + 4]
            .fill(0);
    }
    let mut geometry = fixtures::decode(&bytes);
    let raw = fixtures::proof(&bytes).unwrap();
    let retained = retain_attributes(&mut geometry, &raw).unwrap();
    assert_eq!(retained.metadata()[1].presence, AttributePresence::Present);
    assert_eq!(retained.metadata()[3].presence, AttributePresence::Present);
    assert!(
        retained
            .normals()
            .unwrap()
            .iter()
            .flatten()
            .all(|v| v.to_bits() == 0)
    );
    assert!(
        retained
            .colors()
            .unwrap()
            .values()
            .iter()
            .all(|v| v.to_bits() == 0)
    );
    assert_eq!(retained.diagnostics().normals.zero_length_records, 3);
    assert_eq!(retained.diagnostics().normals.nonunit_records, 3);
}

#[test]
fn full_uv_rgb_and_tangent_dimensions_outside_profile_are_refused_without_truncation_or_defaults() {
    for options in [
        Options {
            uv0_dimension: 3,
            ..Options::default()
        },
        Options {
            uv0_dimension: 4,
            ..Options::default()
        },
        Options {
            uv1_dimension: 2,
            ..Options::default()
        },
        Options {
            color_dimension: 3,
            ..Options::default()
        },
        Options {
            tangent_dimension: 3,
            ..Options::default()
        },
    ] {
        let (mut geometry, raw) = decode(options);
        let position = geometry.mesh.vertices.as_ptr();
        assert!(matches!(
            retain_attributes(&mut geometry, &raw),
            Err(GeometryError::Unsupported(_))
        ));
        assert_eq!(geometry.mesh.vertices.as_ptr(), position);
        assert_eq!(geometry.mesh.vertices.len(), 3);
        assert_eq!(
            geometry.channels.uvs[0].as_ref().unwrap().dimension,
            options.uv0_dimension
        );
        if options.uv0_dimension > 2 {
            assert_eq!(
                geometry.channels.uvs[0].as_ref().unwrap().values[2].to_bits(),
                fixtures::UV0[0][2].to_bits()
            );
        }
        assert_eq!(
            geometry.channels.colors.as_ref().unwrap().dimension,
            options.color_dimension
        );
        assert_eq!(
            geometry.channels.colors.as_ref().unwrap().values.len(),
            3 * options.color_dimension
        );
        assert_eq!(
            geometry.channels.tangents.as_ref().unwrap().dimension,
            options.tangent_dimension
        );
    }
}

#[test]
fn public_source_nonfinite_values_are_rejected_before_any_ownership_transfer() {
    let (source, offsets) = fixtures::fixture(2);
    for offset in [
        offsets.stream_starts[0],
        offsets.stream_starts[0] + 12,
        offsets.stream_starts[0] + 24,
        offsets.stream_starts[1] + 4,
    ] {
        for value in [f32::NAN, f32::INFINITY] {
            let mut bytes = source.clone();
            fixtures::set_f32(&mut bytes, offset, value);
            let raw = fixtures::proof(&bytes).unwrap();
            let mut geometry = fixtures::decode(&bytes);
            let positions = geometry.mesh.vertices.as_ptr();
            assert!(matches!(
                retain_attributes(&mut geometry, &raw),
                Err(GeometryError::Invalid(_))
            ));
            assert_eq!(geometry.mesh.vertices.as_ptr(), positions);
            assert!(geometry.mesh.normals.is_some());
            assert!(geometry.channels.colors.is_some());
        }
    }
    let (mut geometry, raw) = fixtures::parsed(2);
    geometry.channels.colors.as_mut().unwrap().values[0] = f32::NEG_INFINITY;
    assert!(matches!(
        retain_attributes(&mut geometry, &raw),
        Err(GeometryError::Invalid(_))
    ));
    assert_eq!(geometry.mesh.vertices.len(), 3);
}

#[test]
fn authoritative_uv0_and_legacy_duplicate_must_agree_in_bits_and_presence() {
    let (mut geometry, raw) = fixtures::parsed(2);
    assert_eq!(
        geometry.channels.uvs[0].as_ref().unwrap().values[5].to_bits(),
        0x8000_0000
    );
    geometry.mesh.uv0.as_mut().unwrap()[2][1] = 0.0;
    assert!(matches!(
        retain_attributes(&mut geometry, &raw),
        Err(GeometryError::Invalid(_))
    ));
    assert_eq!(geometry.mesh.vertices.len(), 3);
    let (mut geometry, raw) = fixtures::parsed(2);
    geometry.mesh.uv0 = None;
    assert!(matches!(
        retain_attributes(&mut geometry, &raw),
        Err(GeometryError::Invalid(_))
    ));
    assert!(geometry.channels.uvs[0].is_some());
    let (mut geometry, raw) = fixtures::parsed(2);
    geometry.channels.uvs[0].as_mut().unwrap().values.pop();
    assert!(matches!(
        retain_attributes(&mut geometry, &raw),
        Err(GeometryError::Invalid(_))
    ));
    assert!(geometry.mesh.uv0.is_some());
}

#[test]
fn inconsistent_presence_lengths_formats_and_unverified_descriptor_flags_are_not_guessed() {
    let (mut geometry, mut raw) = fixtures::parsed(2);
    raw.channels[1].dimension = 0;
    raw.channels[1].dimension_raw = 0;
    assert!(matches!(
        retain_attributes(&mut geometry, &raw),
        Err(GeometryError::Invalid(_))
    ));
    let (mut geometry, raw) = fixtures::parsed(2);
    geometry.channels.colors = None;
    assert!(matches!(
        retain_attributes(&mut geometry, &raw),
        Err(GeometryError::Invalid(_))
    ));
    let (mut geometry, raw) = fixtures::parsed(2);
    geometry.mesh.normals.as_mut().unwrap().pop();
    assert!(matches!(
        retain_attributes(&mut geometry, &raw),
        Err(GeometryError::Invalid(_))
    ));
    let (mut geometry, raw) = fixtures::parsed(2);
    geometry.channels.tangents.as_mut().unwrap().dimension = 3;
    assert!(matches!(
        retain_attributes(&mut geometry, &raw),
        Err(GeometryError::Invalid(_))
    ));
    for change in 0..5 {
        let (mut geometry, mut raw) = fixtures::parsed(2);
        match change {
            0 => raw.channels[3].format = 0,
            1 => raw.channels[2].dimension_raw = 0x84,
            2 => raw.channels[1].offset = 13,
            3 => raw.mesh_compression = 1,
            _ => raw.uv_info = 1,
        }
        assert!(matches!(
            retain_attributes(&mut geometry, &raw),
            Err(GeometryError::Unsupported(_))
        ));
        assert_eq!(geometry.mesh.vertices.len(), 3);
    }
}

#[test]
fn source_bitwise_equality_distinguishes_signed_zero_and_retained_generation_is_independent() {
    let (mut first, raw) = fixtures::parsed(2);
    let a = retain_attributes(&mut first, &raw).unwrap();
    let (mut second, raw) = fixtures::parsed(2);
    let b = retain_attributes(&mut second, &raw).unwrap();
    assert!(a == b);
    let (mut bytes, offsets) = fixtures::fixture(2);
    fixtures::set_f32(&mut bytes, offsets.stream_starts[0], 0.0);
    let raw = fixtures::proof(&bytes).unwrap();
    let mut changed = fixtures::decode(&bytes);
    let c = retain_attributes(&mut changed, &raw).unwrap();
    assert_eq!(a.positions()[0][0], c.positions()[0][0]);
    assert_ne!(a.positions()[0][0].to_bits(), c.positions()[0][0].to_bits());
    assert!(a != c);
    first.mesh.vertices.push([99.0; 3]);
    assert_eq!(a.positions().len(), 3);
    assert_eq!(a.positions()[0][0].to_bits(), 0x8000_0000);
    let metadata = serde_json::to_string(a.metadata()).unwrap();
    assert!(!metadata.contains("\"values\":"));
    assert!(!metadata.contains("\"positions\":"));
}

#[test]
fn attribute_caps_and_checked_products_refuse_before_retention() {
    let (mut geometry, mut raw) = fixtures::parsed(2);
    geometry.mesh.vertices.resize(50_001, [0.0; 3]);
    raw.vertex_count = 50_001;
    assert!(matches!(
        retain_attributes(&mut geometry, &raw),
        Err(GeometryError::Budget(_))
    ));
    assert_eq!(geometry.mesh.vertices.len(), 50_001);
    assert!(matches!(mul(u64::MAX, 4), Err(GeometryError::Budget(_))));
    assert!(matches!(add(u64::MAX, 1), Err(GeometryError::Budget(_))));
}
