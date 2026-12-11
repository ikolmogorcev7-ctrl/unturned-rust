use super::*;
use crate::bundle::character::{geometry::fixtures, raw_mesh::PreflightError};
use std::cell::Cell;

fn bits(values: &[f32]) -> Vec<u32> {
    values.iter().map(|value| value.to_bits()).collect()
}

#[test]
fn public_reader_n2_prefix_preserves_vertex_slot_bits_and_excludes_padding() {
    let (mut geometry, raw) = fixtures::parsed(2);
    let source = retain_influences(&mut geometry.mesh, &raw).unwrap();
    assert_eq!(source.vertex_count(), 3);
    assert_eq!(source.dimension(), 2);
    assert_eq!(
        source.weight_bits(),
        bits(&[0.25, 0.75, 0.625, 0.375, 1.0, -0.0])
    );
    assert_eq!(source.indices(), [3, 1, 0, 2, 2, 3]);
    assert_eq!(source.numeric_bytes(), 48);
    assert_eq!(source.metadata().weight_scalar_count, 6);
    assert_eq!(source.metadata().index_scalar_count, 6);
    assert_eq!(source.metadata().excluded_padding_weight_count, 6);
    assert_eq!(source.metadata().excluded_padding_index_count, 6);
    assert_eq!(source.metadata().decoded_fixed4_transient_bytes, 96);
    assert!(geometry.mesh.skin.is_none());
}

#[test]
fn public_reader_n4_preserves_all_authored_components_including_signed_zero() {
    let (mut geometry, raw) = fixtures::parsed(4);
    let source = retain_influences(&mut geometry.mesh, &raw).unwrap();
    assert_eq!(source.dimension(), 4);
    assert_eq!(
        source.weight_bits(),
        bits(&[
            0.125, 0.25, 0.5, 0.125, 0.5, 0.25, 0.125, 0.125, 0.0, 0.75, 0.25, -0.0
        ])
    );
    assert_eq!(source.indices(), [3, 1, 2, 0, 0, 2, 1, 3, 2, 3, 0, 1]);
    assert_eq!(source.metadata().excluded_padding_weight_count, 0);
    assert_eq!(source.metadata().excluded_padding_index_count, 0);
    assert_eq!(source.numeric_bytes(), 96);
}

#[test]
fn noncanonical_n2_decoded_tail_is_rejected_without_consuming_skin() {
    for change in 0..4 {
        let (mut geometry, raw) = fixtures::parsed(2);
        let row = &mut geometry.mesh.skin.as_mut().unwrap()[0];
        match change {
            0 => row.weights[2] = 0.25,
            1 => row.weights[2] = -0.0,
            2 => row.bone_indices[3] = 1,
            _ => row.weights[3] = f32::NAN,
        }
        let result = retain_influences(&mut geometry.mesh, &raw);
        assert!(
            matches!(result,Err(GeometryError::Invalid(reason)) if reason.contains("canonical +0"))
        );
        assert!(geometry.mesh.skin.is_some());
    }
}

#[test]
fn corrupted_decoded_weights_and_zero_weight_out_of_range_indices_do_not_pass() {
    for value in [f32::NAN, f32::INFINITY, -0.25, 1.25] {
        let (mut geometry, raw) = fixtures::parsed(2);
        geometry.mesh.skin.as_mut().unwrap()[0].weights[0] = value;
        assert!(matches!(
            retain_influences(&mut geometry.mesh, &raw),
            Err(GeometryError::Invalid(_))
        ));
        assert!(geometry.mesh.skin.is_some());
    }
    let (mut geometry, raw) = fixtures::parsed(2);
    geometry.mesh.skin.as_mut().unwrap()[0].weights = [0., 1., 0., 0.];
    geometry.mesh.skin.as_mut().unwrap()[0].bone_indices[0] = 4;
    assert!(
        matches!(retain_influences(&mut geometry.mesh,&raw),Err(GeometryError::Invalid(reason)) if reason.contains("including zero-weight"))
    );
}

#[test]
fn source_invalid_weights_and_zero_weight_indices_stop_existing_guard_before_decoder() {
    use crate::bundle::character::{preflight, raw_mesh, skin_read_limits};
    use unity_rs_core::mesh::read_mesh_geometry;
    for invalid_index in [false, true] {
        let (mut payload, offsets) = fixtures::fixture(2);
        if invalid_index {
            fixtures::set_f32(&mut payload, offsets.weights.unwrap(), 0.0);
            fixtures::set_f32(&mut payload, offsets.weights.unwrap() + 4, 1.0);
            fixtures::set_u32(&mut payload, offsets.indices.unwrap(), 4);
        } else {
            fixtures::set_f32(&mut payload, offsets.weights.unwrap(), f32::NAN);
        }
        let file = fixtures::file(&payload);
        let identity = fixtures::identity(&payload, &file);
        let calls = Cell::new(0);
        let result = preflight::before_decoder(
            &payload,
            &identity,
            fixtures::layout(&file),
            raw_mesh::RawMeshLimits::default(),
            || {
                calls.set(calls.get() + 1);
                read_mesh_geometry(&file, 0, skin_read_limits()).map_err(|error| error.to_string())
            },
        );
        assert!(matches!(result, Err(PreflightError::Invalid(_))));
        assert_eq!(calls.get(), 0);
    }
}

#[test]
fn zero_and_nonunit_sums_are_new_influence_domain_failures_not_raw_preflight() {
    for weights in [[0_f32, 0.0], [0.5, 0.25]] {
        let (mut payload, offsets) = fixtures::fixture(2);
        fixtures::set_f32(&mut payload, offsets.weights.unwrap(), weights[0]);
        fixtures::set_f32(&mut payload, offsets.weights.unwrap() + 4, weights[1]);
        let raw = fixtures::proof(&payload).expect("C009 raw gate does not check sums");
        let mut geometry = fixtures::decode(&payload);
        let result = retain_influences(&mut geometry.mesh, &raw);
        assert!(
            matches!(result,Err(GeometryError::Invalid(reason)) if reason.contains("influence-domain") && reason.contains("weight sum"))
        );
        assert!(geometry.mesh.skin.is_some());
    }
}

#[test]
fn near_unit_transmitted_sums_are_accepted_without_normalizing_bits() {
    let (mut payload, offsets) = fixtures::fixture(2);
    fixtures::set_f32(&mut payload, offsets.weights.unwrap(), 0.50002);
    fixtures::set_f32(&mut payload, offsets.weights.unwrap() + 4, 0.5);
    let raw = fixtures::proof(&payload).unwrap();
    let mut geometry = fixtures::decode(&payload);
    let source = retain_influences(&mut geometry.mesh, &raw).unwrap();
    assert_eq!(source.weight_bits()[0], 0.50002_f32.to_bits());
    assert_eq!(source.weight_bits()[1], 0.5_f32.to_bits());
    assert!(source.metadata().maximum_weight_sum > 1.0);
    assert!(source.metadata().maximum_sum_error <= 1e-4);
    fixtures::set_f32(&mut payload, offsets.weights.unwrap(), 0.5002);
    let raw = fixtures::proof(&payload).unwrap();
    let mut geometry = fixtures::decode(&payload);
    assert!(matches!(
        retain_influences(&mut geometry.mesh, &raw),
        Err(GeometryError::Invalid(_))
    ));
}

#[test]
fn duplicate_authored_palette_slots_are_preserved_without_merging() {
    let (mut payload, offsets) = fixtures::fixture(2);
    fixtures::set_u32(&mut payload, offsets.indices.unwrap() + 4, 3);
    let raw = fixtures::proof(&payload).unwrap();
    let mut geometry = fixtures::decode(&payload);
    let source = retain_influences(&mut geometry.mesh, &raw).unwrap();
    assert_eq!(&source.indices()[..2], &[3, 3]);
    assert_eq!(&source.weight_bits()[..2], bits(&[0.25, 0.75]));
    assert_eq!(source.metadata().duplicate_palette_slot_vertices, 1);
}

#[test]
fn missing_weights_or_indices_and_index_only_synthesis_are_not_authored_influences() {
    for (weights, indices) in [(0, 1), (2, 0), (0, 0)] {
        let (payload, _) = fixtures::fixture_with(fixtures::Options {
            weight_dimension: weights,
            index_dimension: indices,
            ..Default::default()
        });
        let raw = fixtures::proof(&payload).unwrap();
        let mut geometry = fixtures::decode(&payload);
        if weights == 0 && indices == 1 {
            assert_eq!(
                geometry.mesh.skin.as_ref().unwrap()[0].weights[0],
                1.0,
                "Public reader synthesis branch is actually exercised"
            );
        }
        assert!(matches!(
            retain_influences(&mut geometry.mesh, &raw),
            Err(GeometryError::Unsupported(_))
        ));
    }
}

#[test]
fn n1_n3_unequal_high_bit_and_other_formats_cannot_gain_prefix_authority() {
    for (weights, indices) in [(1, 1), (3, 3), (2, 4)] {
        let (payload, _) = fixtures::fixture_with(fixtures::Options {
            weight_dimension: weights,
            index_dimension: indices,
            ..Default::default()
        });
        let raw = fixtures::proof(&payload).unwrap();
        let mut geometry = fixtures::decode(&payload);
        assert!(matches!(
            retain_influences(&mut geometry.mesh, &raw),
            Err(GeometryError::Unsupported(_))
        ));
    }
    let changes: [fn(&mut RawMeshEvidence); 4] = [
        |r| r.channels[12].dimension_raw |= 0x10,
        |r| r.channels[13].dimension_raw |= 0x10,
        |r| r.channels[12].format = 1,
        |r| r.channels[13].format = 8,
    ];
    for change in changes {
        let (mut geometry, mut raw) = fixtures::parsed(2);
        change(&mut raw);
        assert!(matches!(
            retain_influences(&mut geometry.mesh, &raw),
            Err(GeometryError::Unsupported(_))
        ));
        assert!(geometry.mesh.skin.is_some());
    }
}

#[test]
fn alternate_legacy_variable_packed_compressed_or_streamed_routes_stay_unsupported() {
    let changes: [fn(&mut RawMeshEvidence); 7] = [
        |r| r.skin.legacy_skin_serialized = true,
        |r| r.variable_bone_weight_count = 1,
        |r| r.mesh_compression = 1,
        |r| r.packed[0].item_count = 1,
        |r| r.packed[0].data_bytes = 1,
        |r| {
            r.stream_size = 1;
            r.stream_path = "unopened.external".into();
        },
        |r| r.uv_info = 1,
    ];
    for change in changes {
        let (mut geometry, mut raw) = fixtures::parsed(2);
        change(&mut raw);
        assert!(matches!(
            retain_influences(&mut geometry.mesh, &raw),
            Err(GeometryError::Unsupported(_))
        ));
        assert!(geometry.mesh.skin.is_some());
    }
}

#[test]
fn record_count_presence_bind_and_descriptor_mismatches_fail_without_consuming_skin() {
    for missing in [false, true] {
        let (mut geometry, raw) = fixtures::parsed(2);
        if missing {
            geometry.mesh.skin = None;
        } else {
            geometry.mesh.skin.as_mut().unwrap().pop();
        }
        assert!(matches!(
            retain_influences(&mut geometry.mesh, &raw),
            Err(GeometryError::Invalid(_))
        ));
    }
    let changes: [fn(&mut RawMeshEvidence); 5] = [
        |r| r.skin.weight_value_count -= 1,
        |r| r.skin.index_components = Some(4),
        |r| r.bind_pose_count -= 1,
        |r| r.channels[12].ordinal = 13,
        |r| r.resident_vertex_bytes = 1,
    ];
    for change in changes {
        let (mut geometry, mut raw) = fixtures::parsed(2);
        change(&mut raw);
        assert!(matches!(
            retain_influences(&mut geometry.mesh, &raw),
            Err(GeometryError::Invalid(_))
        ));
        assert!(geometry.mesh.skin.is_some());
    }
}

#[test]
fn prefix_counts_and_resident_spans_are_bounded_before_owned_array_allocation() {
    let changes: [fn(&mut RawMeshEvidence); 4] = [
        |r| r.vertex_count = 50_001,
        |r| r.bind_pose_count = 257,
        |r| r.resident_vertex_bytes = 4 * 1024 * 1024 + 1,
        |r| r.streams[2].offset = u64::MAX,
    ];
    for change in changes {
        let (mut geometry, mut raw) = fixtures::parsed(2);
        change(&mut raw);
        assert!(retain_influences(&mut geometry.mesh, &raw).is_err());
        assert!(geometry.mesh.skin.is_some());
    }
}

#[test]
fn owned_result_survives_fixture_mutation_and_has_no_raw_array_metadata() {
    let (mut payload, offsets) = fixtures::fixture(2);
    let raw = fixtures::proof(&payload).unwrap();
    let mut geometry = fixtures::decode(&payload);
    let first = retain_influences(&mut geometry.mesh, &raw).unwrap();
    fixtures::set_f32(&mut payload, offsets.weights.unwrap(), 0.5);
    fixtures::set_f32(&mut payload, offsets.weights.unwrap() + 4, 0.5);
    let raw = fixtures::proof(&payload).unwrap();
    let mut geometry = fixtures::decode(&payload);
    let second = retain_influences(&mut geometry.mesh, &raw).unwrap();
    assert_eq!(first.weight_bits()[0], 0.25_f32.to_bits());
    assert_eq!(second.weight_bits()[0], 0.5_f32.to_bits());
    assert_ne!(first.weight_bits(), second.weight_bits());
    let metadata = serde_json::to_string(first.metadata()).unwrap();
    assert!(!metadata.contains("weight_bits"));
    assert!(!metadata.contains("\"indices\""));
    assert!(!format!("{first:?}").contains("weight_bits"));
}
