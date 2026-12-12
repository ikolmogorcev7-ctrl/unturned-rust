use super::*;
use crate::bundle::character::raw_mesh::{
    BlendShapeCounts, LayoutEvidence, RawMeshLimits, RawMeshUsage, RawSkinPresence,
};

/// Author-created array views; this owns no SourceRig, live pair or decoder proof.
struct Fixture {
    raw: RawMeshEvidence,
    positions: Vec<[f32; 3]>,
    normals: Option<Vec<[f32; 3]>>,
    extras: [Option<Vec<f32>>; 10],
    descriptors: [SourceDescriptor; 12],
    metadata: [AttributeMetadata; 12],
    influence_metadata: InfluenceMetadata,
    weights: Vec<u32>,
    slots: Vec<u32>,
    dimension: usize,
}
impl Fixture {
    fn new(dimension: usize) -> Self {
        let mut channels: Vec<_> = (0..14)
            .map(|ordinal| RawChannel {
                ordinal,
                stream: 0,
                offset: 0,
                format: 0,
                dimension_raw: 0,
                dimension: 0,
            })
            .collect();
        for (ordinal, stream, offset, format, n) in [
            (0, 0, 0, 0, 3),
            (1, 0, 12, 0, 3),
            (2, 0, 24, 0, 4),
            (3, 1, 0, 2, 4),
            (4, 1, 4, 0, 2),
            (12, 2, 0, 0, dimension as u8),
            (13, 2, (dimension * 4) as u8, 10, dimension as u8),
        ] {
            channels[ordinal] = RawChannel {
                ordinal,
                stream,
                offset,
                format,
                dimension_raw: n,
                dimension: n,
            };
        }
        let streams = vec![
            RawStream {
                ordinal: 0,
                offset: 0,
                stride: 40,
            },
            RawStream {
                ordinal: 1,
                offset: 128,
                stride: 12,
            },
            RawStream {
                ordinal: 2,
                offset: 176,
                stride: (dimension * 8) as u64,
            },
        ];
        let raw = RawMeshEvidence {
            schema: 1,
            layout: LayoutEvidence {
                unity_version: "2022.3.62f3",
                serialized_version: 22,
                endianness: 0,
                target_platform: 19,
                class_id: 43,
                old_type_hash_hex: "c18fd529f71dbfc0f9b3cdbfb98ea7cd",
                object_byte_start: 0,
                is_stripped_type: false,
                script_type_index: -1,
                type_tree_enabled: false,
            },
            limits: RawMeshLimits::default(),
            name: "author-created-export-payload".into(),
            object_bytes: 1024,
            consumed_bytes: 1024,
            sub_meshes: vec![],
            blend_shapes: BlendShapeCounts::default(),
            bind_pose_count: 4,
            bone_hash_count: 4,
            root_bone_name_hash: 0,
            bone_aabb_count: 0,
            variable_bone_weight_count: 0,
            mesh_compression: 0,
            readability_raw: [0; 3],
            index_format: 0,
            index_count: 3,
            index_bytes: 6,
            vertex_count: 3,
            resident_vertex_bytes: 176 + (3 * dimension * 8) as u64,
            skin: RawSkinPresence {
                legacy_skin_serialized: false,
                weights_present: true,
                indices_present: true,
                weight_dimension_raw: Some(dimension as u8),
                index_dimension_raw: Some(dimension as u8),
                weight_components: Some(dimension as u8),
                index_components: Some(dimension as u8),
                weight_value_count: (3 * dimension) as u64,
                index_value_count: (3 * dimension) as u64,
                projection_status: "unverified_no_padding_synthesis_or_palette_join_claimed",
            },
            channels,
            streams,
            packed: vec![],
            uv_info: 0,
            usage_flags: 0,
            cooking_options: 0,
            baked_convex_bytes: 0,
            baked_triangle_bytes: 0,
            stream_offset: 0,
            stream_size: 0,
            stream_path: String::new(),
            usage: RawMeshUsage::default(),
        };
        let descriptors = std::array::from_fn(|i| SourceDescriptor::from(&raw.channels[i]));
        let metadata = std::array::from_fn(|channel| {
            let source = descriptors[channel];
            let present = source.dimension != 0;
            AttributeMetadata {
                channel,
                source: Some(source),
                presence: if present {
                    AttributePresence::Present
                } else {
                    AttributePresence::DeclaredAbsent
                },
                decoded_dimension: present.then_some(usize::from(source.dimension)),
                scalar_values: u64::from(source.dimension) * 3,
                decoded_representation: present.then_some(if channel == 3 {
                    DecodedRepresentation::Unorm8DecodedF32NotSourceBytes
                } else {
                    DecodedRepresentation::SourceFloat32
                }),
            }
        });
        let mut extras = std::array::from_fn(|_| None);
        // Nonunit, zero directions and an unusual tangent w are retained verbatim.
        extras[0] = Some(vec![
            2.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, -0.0, 1.0, 2.0, 3.0, -1.0,
        ]);
        extras[1] = Some(vec![
            0.0, 0.5, 1.0, 0.25, 1.0, 0.0, 0.5, 1.0, 0.25, 0.5, 0.75, 1.0,
        ]);
        extras[2] = Some(vec![0.0, -0.0, 0.5, 1.0, 1.0, 0.0]);
        let (weights, slots) = if dimension == 2 {
            (
                vec![0.25_f32, 0.75, 0.625, 0.375, 1.0, -0.0],
                vec![3, 1, 0, 2, 2, 3],
            )
        } else {
            (
                vec![
                    0.125_f32, 0.25, 0.5, 0.125, 0.5, 0.25, 0.125, 0.125, 0.0, 0.75, 0.25, -0.0,
                ],
                vec![3, 1, 2, 0, 0, 2, 1, 3, 2, 3, 0, 1],
            )
        };
        Self {
            influence_metadata: InfluenceMetadata {
                status: "authored_components_verified_source_only",
                vertex_count: 3,
                dimension,
                weight_scalar_count: 3 * dimension,
                index_scalar_count: 3 * dimension,
                numeric_bytes: 3 * dimension * 8,
                excluded_padding_weight_count: 3 * (4 - dimension),
                excluded_padding_index_count: 3 * (4 - dimension),
                decoded_fixed4_transient_bytes: 96,
                weight_sum_tolerance: 1e-4,
                minimum_weight_sum: 1.0,
                maximum_weight_sum: 1.0,
                maximum_sum_error: 0.0,
                duplicate_palette_slot_vertices: 0,
                weight_channel: raw.channels[12].clone(),
                index_channel: raw.channels[13].clone(),
                skin_stream: raw.streams[2].clone(),
            },
            raw,
            positions: vec![[-0.0, 0.0, 0.0], [1.0, 2.0, 3.0], [2.0, 1.0, -3.0]],
            normals: Some(vec![[0.0; 3], [0.0, 2.0, 0.0], [1.0, 2.0, 3.0]]),
            extras,
            descriptors,
            metadata,
            weights: weights.into_iter().map(f32::to_bits).collect(),
            slots,
            dimension,
        }
    }
    fn views(&self) -> (AttributeView<'_>, InfluenceView<'_>) {
        (
            AttributeView {
                positions: &self.positions,
                normals: self.normals.as_deref(),
                extras: std::array::from_fn(|index| {
                    self.extras[index].as_ref().map(|values| ExtraView {
                        dimension: usize::from(self.descriptors[index + 2].dimension),
                        values,
                        source: &self.descriptors[index + 2],
                        representation: if index == 1 {
                            DecodedRepresentation::Unorm8DecodedF32NotSourceBytes
                        } else {
                            DecodedRepresentation::SourceFloat32
                        },
                    })
                }),
                metadata: &self.metadata,
                normalization_applied: false,
                numeric_bytes: self.metadata.iter().map(|m| m.scalar_values * 4).sum(),
            },
            InfluenceView {
                vertex_count: self.positions.len(),
                dimension: self.dimension,
                weights: &self.weights,
                slots: &self.slots,
                metadata: &self.influence_metadata,
            },
        )
    }
    fn check(&self) -> Result<()> {
        let (attributes, influences) = self.views();
        validate(&attributes, &influences, &self.raw, 4)
    }
}

#[test]
fn author_created_n2_n4_and_signed_zero_preserved_without_direction_normalization() {
    for n in [2, 4] {
        let fixture = Fixture::new(n);
        fixture.check().unwrap();
        let (attributes, influences) = fixture.views();
        assert_eq!(attributes.positions[0][0].to_bits(), (-0.0_f32).to_bits());
        assert_eq!(*influences.weights.last().unwrap(), (-0.0_f32).to_bits());
        assert_eq!(influences.weights.len(), 3 * n);
        assert_eq!(influences.slots.len(), 3 * n);
        assert_eq!(attributes.normals.unwrap()[1], [0.0, 2.0, 0.0]);
    }
}

#[test]
fn every_optional_attribute_presence_is_joined_to_raw_and_metadata() {
    for channel in 1..12 {
        let mut fixture = Fixture::new(2);
        if channel == 1 {
            fixture.normals = None;
        } else if channel < 5 {
            fixture.extras[channel - 2] = None;
        } else {
            fixture.extras[channel - 2] = Some(vec![]);
        }
        assert!(fixture.check().is_err(), "channel{channel}");
    }
    let mut fixture = Fixture::new(2);
    fixture.metadata[5].presence = AttributePresence::MissingDescriptor;
    assert!(fixture.check().is_err());
}

#[test]
fn absent_channels_stay_absent_and_retain_their_descriptor_metadata() {
    let mut fixture = Fixture::new(2);
    fixture.normals = None;
    fixture.extras = std::array::from_fn(|_| None);
    for channel in 1..12 {
        fixture.raw.channels[channel].dimension = 0;
        fixture.raw.channels[channel].dimension_raw = 0;
        fixture.descriptors[channel] = SourceDescriptor::from(&fixture.raw.channels[channel]);
        fixture.metadata[channel] = AttributeMetadata {
            channel,
            source: Some(fixture.descriptors[channel]),
            presence: AttributePresence::DeclaredAbsent,
            decoded_dimension: None,
            scalar_values: 0,
            decoded_representation: None,
        };
    }
    fixture.raw.streams[0].stride = 12;
    fixture.raw.streams[1].offset = 48;
    fixture.raw.streams[1].stride = 0;
    fixture.raw.streams[2].offset = 48;
    fixture.influence_metadata.skin_stream = fixture.raw.streams[2].clone();
    fixture.raw.resident_vertex_bytes = 48 + 48;
    fixture.check().unwrap();
}

#[test]
fn omitted_attribute_descriptors_dimensions_lengths_and_representation_are_checked() {
    for change in 0..7 {
        let mut fixture = Fixture::new(4);
        match change {
            0 => fixture.descriptors[2].offset += 1,
            1 => fixture.extras[0]
                .as_mut()
                .unwrap()
                .pop()
                .map(|_| ())
                .unwrap(),
            2 => fixture.metadata[4].decoded_dimension = Some(3),
            3 => {
                fixture.metadata[3].decoded_representation =
                    Some(DecodedRepresentation::SourceFloat32)
            }
            4 => fixture.metadata[1].scalar_values += 1,
            5 => fixture.metadata[2].source.as_mut().unwrap().stream = 1,
            _ => fixture.raw.channels[4].ordinal = 3,
        }
        assert!(fixture.check().is_err(), "change{change}");
    }
}

#[test]
fn nonfinite_optional_values_color_range_and_position_bound_are_checked() {
    for change in 0..6 {
        let mut fixture = Fixture::new(2);
        match change {
            0 => fixture.normals.as_mut().unwrap()[0][0] = f32::NAN,
            1 => fixture.extras[0].as_mut().unwrap()[0] = f32::INFINITY,
            2 => fixture.extras[1].as_mut().unwrap()[0] = 1.01,
            3 => fixture.extras[2].as_mut().unwrap()[0] = f32::NAN,
            4 => fixture.positions[0][0] = 1_000_001.0,
            _ => fixture.positions[0][0] = f32::NAN,
        }
        assert!(fixture.check().is_err(), "change{change}");
    }
}

#[test]
fn source_and_retained_influence_counts_are_independently_checked() {
    for change in 0..12 {
        let mut fixture = Fixture::new(2);
        match change {
            0 => fixture.dimension = 3,
            1 => fixture.weights.pop().map(|_| ()).unwrap(),
            2 => fixture.slots.push(0),
            3 => fixture.raw.skin.weight_value_count += 1,
            4 => fixture.raw.skin.index_components = Some(4),
            5 => fixture.raw.skin.weights_present = false,
            6 => fixture.influence_metadata.dimension = 4,
            7 => fixture.influence_metadata.weight_scalar_count += 1,
            8 => fixture.influence_metadata.excluded_padding_index_count += 1,
            9 => fixture.influence_metadata.vertex_count += 1,
            10 => fixture.influence_metadata.numeric_bytes += 1,
            _ => fixture.raw.vertex_count += 1,
        }
        assert!(fixture.check().is_err(), "change{change}");
    }
}

#[test]
fn every_authored_slot_is_checked_including_negative_zero_weight() {
    for n in [2, 4] {
        let mut fixture = Fixture::new(n);
        *fixture.slots.last_mut().unwrap() = 4;
        assert_eq!(*fixture.weights.last().unwrap(), (-0.0_f32).to_bits());
        assert!(
            fixture
                .check()
                .unwrap_err()
                .contains("including zero weight")
        );
    }
}

#[test]
fn influence_weights_reject_invalid_values_and_nonunit_sums_without_repair() {
    for value in [f32::NAN, f32::INFINITY, -0.25, 1.25, 0.0] {
        let mut fixture = Fixture::new(2);
        fixture.weights[0] = value.to_bits();
        assert!(fixture.check().is_err());
        assert_eq!(fixture.weights[0], value.to_bits());
    }
}

#[test]
fn raw_influence_channels_and_streams_match_metadata_exactly() {
    for change in 0..9 {
        let mut fixture = Fixture::new(4);
        match change {
            0 => fixture.raw.channels[12].format = 10,
            1 => fixture.raw.channels[13].dimension_raw = 2,
            2 => fixture.raw.channels[13].offset += 4,
            3 => fixture.raw.streams[2].stride += 4,
            4 => fixture.raw.streams[2].offset += 16,
            5 => fixture.influence_metadata.index_channel.stream = 1,
            6 => fixture.influence_metadata.skin_stream.stride += 4,
            7 => fixture.raw.resident_vertex_bytes -= 1,
            _ => fixture.raw.channels[12].dimension_raw |= 0x10,
        }
        assert!(fixture.check().is_err(), "change{change}");
    }
}

#[test]
fn influence_diagnostics_are_checked_against_all_authored_components() {
    for change in 0..5 {
        let mut fixture = Fixture::new(2);
        match change {
            0 => fixture.influence_metadata.maximum_weight_sum = 0.99,
            1 => fixture.influence_metadata.maximum_sum_error = 1e-5,
            2 => fixture.influence_metadata.duplicate_palette_slot_vertices = 1,
            3 => fixture.influence_metadata.weight_sum_tolerance = 1e-3,
            _ => fixture.influence_metadata.minimum_weight_sum = 0.99,
        }
        assert!(fixture.check().is_err(), "change{change}");
    }
}

#[test]
fn unsupported_source_routes_and_profile_caps_reject_before_value_scans() {
    for change in 0..8 {
        let mut fixture = Fixture::new(2);
        match change {
            0 => fixture.raw.mesh_compression = 1,
            1 => fixture.raw.stream_size = 1,
            2 => fixture.raw.skin.legacy_skin_serialized = true,
            3 => fixture.raw.variable_bone_weight_count = 1,
            4 => fixture.raw.blend_shapes.channels = 1,
            5 => fixture.raw.bind_pose_count = 257,
            6 => fixture
                .raw
                .channels
                .resize(17, fixture.raw.channels[0].clone()),
            _ => fixture
                .raw
                .streams
                .resize(17, fixture.raw.streams[0].clone()),
        }
        assert!(fixture.check().is_err(), "change{change}");
    }
    let mut fixture = Fixture::new(2);
    fixture.positions.resize(50_001, [0.0; 3]);
    assert!(fixture.check().is_err());
}

#[test]
fn borrowed_metadata_changes_are_rejected_without_array_mutation() {
    let fixture = Fixture::new(2);
    let (mut attributes, influences) = fixture.views();
    attributes.numeric_bytes += 1;
    assert!(validate(&attributes, &influences, &fixture.raw, 4).is_err());
    attributes.numeric_bytes -= 1;
    attributes.normalization_applied = true;
    assert!(validate(&attributes, &influences, &fixture.raw, 4).is_err());
    assert_eq!(attributes.positions.as_ptr(), fixture.positions.as_ptr());
    assert_eq!(influences.weights.as_ptr(), fixture.weights.as_ptr());
}

#[test]
fn near_unit_weights_and_duplicate_authored_slots_are_not_repaired() {
    let mut fixture = Fixture::new(2);
    fixture.weights[..2].copy_from_slice(&[0.50002_f32.to_bits(), 0.5_f32.to_bits()]);
    fixture.slots[..2].copy_from_slice(&[3, 3]);
    let sum = f64::from(0.50002_f32) + 0.5;
    fixture.influence_metadata.maximum_weight_sum = sum;
    fixture.influence_metadata.maximum_sum_error = (sum - 1.0).abs();
    fixture.influence_metadata.duplicate_palette_slot_vertices = 1;
    fixture.check().unwrap();
    assert_eq!(fixture.weights[0], 0.50002_f32.to_bits());
    assert_eq!(&fixture.slots[..2], &[3, 3]);
}

#[test]
fn vertex_and_palette_maxima_accept_consistent_current_profile_metadata() {
    let mut fixture = Fixture::new(2);
    let vertices = 50_000;
    fixture.positions.resize(vertices, [0.0; 3]);
    fixture
        .normals
        .as_mut()
        .unwrap()
        .resize(vertices, [0.0, 2.0, 0.0]);
    for (index, extra) in fixture.extras.iter_mut().enumerate() {
        if let Some(extra) = extra {
            extra.resize(
                vertices * usize::from(fixture.descriptors[index + 2].dimension),
                0.0,
            );
        }
    }
    for metadata in &mut fixture.metadata {
        metadata.scalar_values = metadata
            .decoded_dimension
            .map_or(0, |dimension| (vertices * dimension) as u64);
    }
    fixture.weights = [1.0_f32.to_bits(), (-0.0_f32).to_bits()].repeat(vertices);
    fixture.slots = [255, 0].repeat(vertices);
    let metadata = &mut fixture.influence_metadata;
    metadata.vertex_count = vertices;
    metadata.weight_scalar_count = vertices * 2;
    metadata.index_scalar_count = vertices * 2;
    metadata.numeric_bytes = vertices * 16;
    metadata.excluded_padding_weight_count = vertices * 2;
    metadata.excluded_padding_index_count = vertices * 2;
    metadata.decoded_fixed4_transient_bytes = vertices * 32;
    fixture.raw.vertex_count = vertices as u32;
    fixture.raw.bind_pose_count = 256;
    fixture.raw.skin.weight_value_count = (vertices * 2) as u64;
    fixture.raw.skin.index_value_count = (vertices * 2) as u64;
    // At50k vertices all these stream lengths are already16-byte aligned.
    fixture.raw.streams[1].offset = (vertices * 40) as u64;
    fixture.raw.streams[2].offset = (vertices * 52) as u64;
    fixture.raw.resident_vertex_bytes = (vertices * 68) as u64;
    fixture.influence_metadata.skin_stream = fixture.raw.streams[2].clone();
    let (attributes, influences) = fixture.views();
    validate(&attributes, &influences, &fixture.raw, 256).unwrap();
    assert_eq!(influences.slots[0], 255);
    assert_eq!(influences.weights[1], (-0.0_f32).to_bits());
    assert!(validate(&attributes, &influences, &fixture.raw, 257).is_err());
}
