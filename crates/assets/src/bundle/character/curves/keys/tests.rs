use super::super::{bindings, layout};
use super::*;
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use unity_rs_core::{
    animation_clip::{
        AnimationClip, AnimationClipReadLimits, Keyframe, Vector3, read_animation_clip,
    },
    source::{Region, Source},
};

fn shared() -> RetainBudget {
    RetainBudget::new(RetainLimits::default()).unwrap()
}
fn capture(clip: &AnimationClip) -> SourceClipKeys {
    capture_clip(clip, &mut shared()).unwrap()
}
fn through_gate(
    payload: &[u8],
    limits: AnimationClipReadLimits,
) -> (
    std::result::Result<AnimationClip, layout::LayoutError>,
    usize,
) {
    let file = fixtures::file(payload);
    let object = &file.objects[0];
    let kind = &file.types[object.serialized_type_index.unwrap()];
    let proof = layout::known_layout_proof();
    let sha = format!("{:x}", Sha256::digest(payload));
    let calls = Cell::new(0);
    let context = layout::ClipContext {
        unity_version: &file.unity_version.full_version,
        serialized_version: file.header.version.0,
        endianness: file.header.endianness,
        target_platform: file.target_platform,
        class_id: object.class_id,
        serialized_type_class_id: kind.class_id,
        object_byte_start: object.byte_start,
        object_bytes: object.byte_size,
        expected_sha256: &sha,
        old_type_hash: kind.old_type_hash,
        is_stripped_type: kind.is_stripped_type,
        script_type_index: kind.script_type_index,
        script_id: kind.script_id,
        type_tree_enabled: file.type_tree_enabled,
        layout_proof: &proof,
    };
    let result = layout::read_bound_clip(
        context,
        &file.object_region(0).unwrap(),
        layout::GateLimits::default(),
        &mut layout::GateBudget::default(),
        || {
            calls.set(calls.get() + 1);
            read_animation_clip(&file, 0, limits).map_err(|e| e.to_string())
        },
    );
    (result, calls.get())
}

#[test]
fn public_typed_parser_preserves_weighted_vector_records_and_curve_trailers() {
    let (payload, offsets) = fixtures::fixture();
    let (parsed, calls) = through_gate(&payload, typed_limits());
    let parsed = parsed.unwrap();
    assert_eq!(calls, 1);
    let raw = capture(&parsed);
    let q = &raw.quaternion()[0];
    let key = &q.keys()[0];
    assert_eq!(key.time_bits(), 0x8000_0000);
    assert_eq!(key.value_bits(), &[0, 0, 0, 0x3f80_0000]);
    assert_eq!(key.in_slope_bits()[0], 0x7f80_0000);
    assert_eq!(key.weighted_mode(), Some(-7));
    assert_eq!(
        key.in_weight_bits(),
        Some(&[0x3e00_0000, 0x3e80_0000, 0x3ec0_0000, 0x3f00_0000])
    );
    assert_eq!(
        (q.pre_infinity(), q.post_infinity(), q.rotation_order()),
        (-17, 2, 999)
    );
    let v = &raw.position()[0];
    assert_eq!(
        v.keys()[0].value_bits(),
        &[0x3f80_0000, 0x4000_0000, 0x4040_0000]
    );
    assert_eq!(
        v.keys()[0].out_weight_bits(),
        Some(&[0x3f20_0000, 0x3f40_0000, 0x3f60_0000])
    );
    assert_eq!(
        (v.pre_infinity(), v.post_infinity(), v.rotation_order()),
        (3, 4, 5)
    );
    assert_eq!(offsets.quaternion_trailer - offsets.quaternion_record, 88);
    assert_eq!(offsets.vector_trailer - offsets.vector_record, 68);
    assert_eq!(
        raw.curve_paths()
            .map(|p| (p.group, p.ordinal))
            .collect::<Vec<_>>(),
        vec![
            (CurveGroup::Quaternion, 0),
            (CurveGroup::Position, 0),
            (CurveGroup::Scale, 0)
        ]
    );
    assert_eq!(raw.summary().keys, 3);
    assert_eq!(raw.summary().curves, 3);
}

#[test]
fn every_correct_sha_truncation_reaches_no_successful_typed_or_raw_projection() {
    let (payload, _) = fixtures::fixture();
    for end in 0..payload.len() {
        let (parsed, calls) = through_gate(&payload[..end], typed_limits());
        assert!(parsed.is_err(), "accepted truncated fixture at{end}");
        assert_eq!(calls, usize::from(end != 0));
    }
}

#[test]
fn correct_sha_counts_eof_and_public_parser_allocation_caps_refuse_capture() {
    let (source, offsets) = fixtures::fixture();
    for (offset, value) in [
        (offsets.rotation_count, 65),
        (offsets.position_count, 65),
        (offsets.quaternion_keys, 1025),
        (offsets.vector_keys, u32::MAX),
    ] {
        let mut bytes = source.clone();
        fixtures::set_u32(&mut bytes, offset, value);
        let (parsed, calls) = through_gate(&bytes, typed_limits());
        assert!(parsed.is_err());
        assert_eq!(calls, 1);
    }
    let mut extra = source.clone();
    extra.extend_from_slice(&[0; 4]);
    assert!(through_gate(&extra, typed_limits()).0.is_err());
    for limits in [
        AnimationClipReadLimits {
            maximum_total_allocation_bytes: 1,
            ..typed_limits()
        },
        AnimationClipReadLimits {
            maximum_total_string_bytes: 1,
            ..typed_limits()
        },
        AnimationClipReadLimits {
            maximum_total_keyframes: 2,
            ..typed_limits()
        },
        AnimationClipReadLimits {
            maximum_object_bytes: source.len() as u64 - 1,
            ..typed_limits()
        },
    ] {
        let (parsed, calls) = through_gate(&source, limits);
        assert!(parsed.is_err());
        assert_eq!(calls, 1);
    }
}

#[test]
fn fingerprints_and_owned_payload_equality_bind_bits_order_trailers_and_presence() {
    let mut clip = fixtures::parsed();
    let one = capture(&clip);
    let two = capture(&clip);
    assert!(one == two);
    let original = one.summary().fingerprint.clone();
    clip.rotation_curves[0].curve.keyframes[0].time = 0.0;
    assert_ne!(original, capture(&clip).summary().fingerprint);
    let mut clip = fixtures::parsed();
    clip.rotation_curves[0].curve.rotation_order = 998;
    assert_ne!(original, capture(&clip).summary().fingerprint);
    let mut clip = fixtures::parsed();
    clip.rotation_curves[0].curve.keyframes[0].weighted_mode = None;
    assert_ne!(original, capture(&clip).summary().fingerprint);
    let mut clip = fixtures::parsed();
    clip.rotation_curves[0].curve.keyframes[0].in_slope.x = f32::from_bits(0x7fc0_1234);
    let a = capture(&clip);
    clip.rotation_curves[0].curve.keyframes[0].in_slope.x = f32::from_bits(0x7fc0_1235);
    let b = capture(&clip);
    assert!(a != b);
    assert_ne!(a.summary().fingerprint, b.summary().fingerprint);
    assert_eq!(a.quaternion()[0].keys()[0].in_slope_bits()[0], 0x7fc0_1234);
    let mut clip = fixtures::parsed();
    clip.position_curves.push(clip.position_curves[0].clone());
    clip.position_curves[0].path = "ab".into();
    clip.position_curves[1].path = "c".into();
    let a = capture(&clip);
    clip.position_curves[0].path = "a".into();
    clip.position_curves[1].path = "bc".into();
    let b = capture(&clip);
    assert_ne!(a.summary().fingerprint, b.summary().fingerprint);
    clip.position_curves.swap(0, 1);
    assert_ne!(
        b.summary().fingerprint,
        capture(&clip).summary().fingerprint
    );
}

#[test]
fn nan_infinite_sentinel_slopes_and_zero_quaternion_remain_raw_diagnostics() {
    let mut clip = fixtures::parsed();
    let key = &mut clip.rotation_curves[0].curve.keyframes[0];
    key.value = Vector4 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
    };
    key.time = f32::from_bits(0x7fc0_1234);
    key.out_slope = Vector4 {
        x: f32::NEG_INFINITY,
        y: f32::MAX,
        z: f32::from_bits(0x7fc0_5432),
        w: 0.0,
    };
    key.in_weight.as_mut().unwrap().x = f32::INFINITY;
    key.out_weight.as_mut().unwrap().x = -0.25;
    let raw = capture(&clip);
    let diagnostic = &raw.summary().curve_summaries[0].diagnostics;
    assert_eq!(diagnostic.nonfinite_time_keys, 1);
    assert_eq!(diagnostic.zero_quaternion_keys, 1);
    assert_eq!(diagnostic.nan_slope_components, 1);
    assert_eq!(diagnostic.positive_infinite_slope_components, 1);
    assert_eq!(diagnostic.negative_infinite_slope_components, 1);
    assert_eq!(diagnostic.max_finite_slope_components, 1);
    assert_eq!(diagnostic.nonfinite_weight_components, 1);
    assert_eq!(diagnostic.out_of_unit_range_weight_components, 1);
    assert_eq!(raw.quaternion()[0].keys()[0].time_bits(), 0x7fc0_1234);
    assert_eq!(
        raw.quaternion()[0].keys()[0].out_slope_bits()[2],
        0x7fc0_5432
    );
    assert_eq!(
        raw.summary().evaluator_status,
        "not_assessed_no_evaluator_or_packet_decoder"
    );
    let json = serde_json::to_string(raw.summary()).unwrap();
    assert!(!json.contains("value_bits"));
    assert!(!json.contains("in_slope_bits"));
}

#[test]
fn duplicate_reversed_and_signed_zero_times_are_not_sorted_or_repaired() {
    let mut clip = fixtures::parsed();
    let base = clip.position_curves[0].curve.keyframes[0].clone();
    let times = [1.0, 0.0, -0.0, f32::from_bits(0x7fc0_1111), 2.0, 1.0];
    clip.position_curves[0].curve.keyframes = times
        .iter()
        .map(|&time| Keyframe {
            time,
            ..base.clone()
        })
        .collect();
    let raw = capture(&clip);
    let curve = &raw.position()[0];
    assert_eq!(
        curve
            .keys()
            .iter()
            .map(SourceKey::time_bits)
            .collect::<Vec<_>>(),
        times.map(f32::to_bits)
    );
    let d = &raw.summary().curve_summaries[1].diagnostics;
    // Both finite adjacent pairs1->0 and2->1 run backwards. The NaN breaks
    // adjacency; +0/-0 is one equal transition and one duplicate occurrence.
    assert_eq!(d.reversed_time_transitions, 2);
    assert_eq!(d.equal_time_transitions, 1);
    assert_eq!(d.duplicate_finite_time_keys, 2);
    assert_eq!(d.nonfinite_time_keys, 1);
}

#[test]
fn absent_partial_weight_fields_and_signed_unknown_modes_are_never_defaulted() {
    let mut clip = fixtures::parsed();
    let key = &mut clip.position_curves[0].curve.keyframes[0];
    key.weighted_mode = None;
    key.in_weight = None;
    key.out_weight = None;
    let raw = capture(&clip);
    let key = &raw.position()[0].keys()[0];
    assert_eq!(key.weighted_mode(), None);
    assert_eq!(key.in_weight_bits(), None);
    assert_eq!(key.out_weight_bits(), None);
    let key = &mut clip.position_curves[0].curve.keyframes[0];
    key.weighted_mode = Some(i32::MIN);
    key.in_weight = Some(Vector3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    });
    let raw = capture(&clip);
    assert_eq!(raw.position()[0].keys()[0].weighted_mode(), Some(i32::MIN));
    let s = &raw.summary().curve_summaries[1];
    assert_eq!(s.weighted_modes.outside_0_through_3, 1);
    assert_eq!(s.diagnostics.partial_weighted_fields_keys, 1);
}

#[test]
fn shared_two_clip_key_curve_and_string_caps_refuse_before_projection_callback() {
    let clip = fixtures::parsed();
    let plan = measure(&clip).unwrap();
    for limits in [
        RetainLimits {
            maximum_keys: 5,
            ..RetainLimits::default()
        },
        RetainLimits {
            maximum_curves: 5,
            ..RetainLimits::default()
        },
        RetainLimits {
            maximum_string_bytes: plan.string_bytes + 1,
            ..RetainLimits::default()
        },
        RetainLimits {
            maximum_representation_bytes: plan.representation_bytes + 1,
            ..RetainLimits::default()
        },
    ] {
        let mut budget = RetainBudget::new(limits).unwrap();
        let _first = capture_clip(&clip, &mut budget).unwrap();
        let before = budget.usage();
        let copies = Cell::new(0);
        let result = capture_with(&clip, &mut budget, |_| {
            copies.set(1);
            Ok(())
        });
        assert!(matches!(result, Err(KeysError::Budget(_))));
        assert_eq!(copies.get(), 0);
        assert_eq!(budget.usage(), before);
    }
    let mut budget = shared();
    let _one = capture_clip(&clip, &mut budget).unwrap();
    let _two = capture_clip(&clip, &mut budget).unwrap();
    assert_eq!(budget.usage().clips, 2);
    assert_eq!(budget.usage().curves, 6);
    assert_eq!(budget.usage().keys, 6);
    let copies = Cell::new(0);
    assert!(
        capture_with(&clip, &mut budget, |_| {
            copies.set(1);
            Ok(())
        })
        .is_err()
    );
    assert_eq!(copies.get(), 0);
}

#[test]
fn per_clip_key_and_name_limits_refuse_before_copy() {
    let mut clip = fixtures::parsed();
    let base = clip.position_curves[0].curve.keyframes[0].clone();
    clip.position_curves[0].curve.keyframes = vec![base; 1025];
    let copies = Cell::new(0);
    assert!(matches!(
        capture_with(&clip, &mut shared(), |_| {
            copies.set(1);
            Ok(())
        }),
        Err(KeysError::Budget(_))
    ));
    assert_eq!(copies.get(), 0);
    let mut clip = fixtures::parsed();
    let base = clip.position_curves[0].curve.keyframes[0].clone();
    clip.position_curves[0].curve.keyframes = vec![base; 1023];
    assert!(matches!(
        capture_with(&clip, &mut shared(), |_| {
            copies.set(1);
            Ok(())
        }),
        Err(KeysError::Budget(_))
    ));
    assert_eq!(copies.get(), 0);
    let mut clip = fixtures::parsed();
    clip.name = "x".repeat(1025);
    assert!(matches!(
        capture_with(&clip, &mut shared(), |_| {
            copies.set(1);
            Ok(())
        }),
        Err(KeysError::Budget(_))
    ));
    assert_eq!(copies.get(), 0);
    assert!(product(u64::MAX, 2).is_err());
}

#[test]
fn hard_aggregate_curve_limit_is_distinct_from_each_public_source_list_cap() {
    let second = fixtures::parsed();
    let mut first = fixtures::parsed();
    first.rotation_curves = vec![first.rotation_curves[0].clone(); 64];
    first.position_curves = vec![first.position_curves[0].clone(); 64];
    first.scale_curves.clear();
    let mut budget = shared();
    let retained = capture_clip(&first, &mut budget).unwrap();
    assert_eq!(retained.summary().curves, 128);
    let copies = Cell::new(0);
    assert!(matches!(
        capture_with(&second, &mut budget, |_| {
            copies.set(1);
            Ok(())
        }),
        Err(KeysError::Budget(_))
    ));
    assert_eq!(copies.get(), 0);
    assert_eq!(budget.usage().curves, 128);
}

#[test]
fn metadata_copy_charges_all_owned_slots_and_digest_strings_without_raw_duplication() {
    let clip = fixtures::parsed();
    let plan = measure(&clip).unwrap();
    let mut budget = shared();
    let raw = capture_clip(&clip, &mut budget).unwrap();
    let before = budget.usage();
    let meta = raw.metadata_copy(&mut budget).unwrap();
    assert_eq!(&meta, raw.summary());
    assert_eq!(budget.usage().clips, before.clips);
    assert_eq!(budget.usage().keys, before.keys);
    assert_eq!(budget.usage().curves, before.curves);
    assert_eq!(budget.usage().string_bytes - before.string_bytes, 64 * 4);
    assert_eq!(plan.string_bytes, clip.name.len() as u64 + 3 * 8 + 4 * 64);
    let limits = RetainLimits {
        maximum_string_bytes: plan.string_bytes + 64 * 4 - 1,
        ..RetainLimits::default()
    };
    let mut budget = RetainBudget::new(limits).unwrap();
    let raw = capture_clip(&clip, &mut budget).unwrap();
    let before = budget.usage();
    assert!(matches!(
        raw.metadata_copy(&mut budget),
        Err(KeysError::Budget(_))
    ));
    assert_eq!(budget.usage(), before);
}

struct NeverRead {
    reads: Arc<AtomicUsize>,
}
impl Source for NeverRead {
    fn len(&self) -> u64 {
        4
    }
    fn read_exact_at(&self, _offset: u64, _output: &mut [u8]) -> std::io::Result<()> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Err(std::io::Error::other("Packet read must stay0"))
    }
}
#[test]
fn unsupported_lists_and_numeric_regions_never_materialize_or_project() {
    use unity_rs_core::{
        animation_clip::{
            AclClip, ByteRegion, CompressedAnimationCurve, PackedFloatVector, PackedIntVector,
            PackedQuaternionVector, U32Array,
        },
        endian::Endian,
    };
    let mut euler = fixtures::parsed();
    euler.euler_curves.push(euler.position_curves[0].clone());
    let mut compressed = fixtures::parsed();
    compressed.compressed = true;
    let mut mappings = fixtures::parsed();
    mappings
        .binding_constant
        .pptr_curve_mapping
        .push(unity_rs_core::serialized::ObjectReference {
            file_id: 0,
            path_id: 3,
        });
    let mut external = fixtures::parsed();
    external.streaming_info = Some(unity_rs_core::animation_clip::AnimationStreamingInfo {
        offset: 0,
        size: 1,
        path: "external".into(),
    });
    let reads = Arc::new(AtomicUsize::new(0));
    let spy = Region::new(
        Arc::new(NeverRead {
            reads: reads.clone(),
        }),
        0,
        4,
    )
    .unwrap();
    let mut streamed = fixtures::parsed();
    let s = &mut streamed.muscle_clip.as_mut().unwrap().clip.streamed;
    s.data.count = 1;
    s.data.region = spy.clone();
    s.curve_count = 1;
    let mut dense = fixtures::parsed();
    let d = &mut dense.muscle_clip.as_mut().unwrap().clip.dense;
    d.frame_count = 1;
    d.curve_count = 1;
    d.samples.count = 1;
    d.samples.region = spy.clone();
    let mut constant = fixtures::parsed();
    let c = &mut constant.muscle_clip.as_mut().unwrap().clip.constant.values;
    c.count = 1;
    c.region = spy.clone();
    let mut acl = fixtures::parsed();
    acl.muscle_clip.as_mut().unwrap().clip.acl = Some(AclClip {
        frame_count: 1,
        bone_count: 1,
        sample_rate_bits: 30.0_f32.to_bits(),
        curve_count: None,
        tracks: ByteRegion {
            region: spy.clone(),
            byte_length: 4,
        },
        decoder_map: U32Array {
            region: Region::from_bytes(Vec::<u8>::new()),
            count: 0,
            endian: Endian::Little,
        },
        use_fast_sample_mode: None,
    });
    let mut packed = fixtures::parsed();
    packed
        .compressed_rotation_curves
        .push(CompressedAnimationCurve {
            path: "Hips".into(),
            times: PackedIntVector {
                item_count: 1,
                data: ByteRegion {
                    region: spy.clone(),
                    byte_length: 4,
                },
                bit_size: 8,
            },
            values: PackedQuaternionVector {
                item_count: 1,
                data: ByteRegion {
                    region: spy.clone(),
                    byte_length: 4,
                },
            },
            slopes: PackedFloatVector {
                item_count: 1,
                range: 1.0,
                start: 0.0,
                data: ByteRegion {
                    region: spy,
                    byte_length: 4,
                },
                bit_size: 8,
            },
            pre_infinity: 0,
            post_infinity: 0,
        });
    for clip in [
        euler, compressed, mappings, external, streamed, dense, constant, acl, packed,
    ] {
        let mut budget = shared();
        let copies = Cell::new(0);
        assert!(matches!(
            capture_with(&clip, &mut budget, |_| {
                copies.set(1);
                Ok(())
            }),
            Err(KeysError::Unsupported(_))
        ));
        assert_eq!(copies.get(), 0);
        assert_eq!(budget.usage(), RetainUsage::default());
    }
    assert_eq!(reads.load(Ordering::SeqCst), 0);
}

#[test]
fn invalid_utf8_public_reader_path_cannot_join_a_replacement_named_transform() {
    use crate::bundle::character::{
        CharacterIdentity, hierarchy::BoneNode, root_bone::joins::graph_fingerprint,
    };
    let (payload, _) = fixtures::fixture_with_path(&[0xff]);
    let parsed = through_gate(&payload, typed_limits()).0.unwrap();
    let raw = capture(&parsed);
    assert_eq!(raw.quaternion()[0].raw_path(), "\u{fffd}");
    let id = |path: i64, class_id| CharacterIdentity {
        serialized_file: "fixture.assets".into(),
        path_id: path.to_string(),
        class_id,
        object_bytes: 128,
        object_sha256: "a".repeat(64),
    };
    let node = |index: usize, parent, children, name: &str| BoneNode {
        game_object: id(100 + index as i64, 1),
        transform: id(200 + index as i64, 4),
        name: name.into(),
        parent,
        children,
        child_ordinal: 0,
        local_position: [0.0; 3],
        local_rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
        local_scale: [1.0; 3],
    };
    let graph = vec![
        node(0, None, vec![1], "Owner"),
        node(1, Some(0), vec![], "\u{fffd}"),
    ];
    let generation = graph_fingerprint(&graph).unwrap();
    let component = id(300, 111);
    let owner = bindings::BindingOwnerInput {
        component: &component,
        node: 0,
        game_object: &graph[0].game_object,
        transform: &graph[0].transform,
        graph_fingerprint: &generation,
    };
    let paths = raw.curve_paths().collect::<Vec<_>>();
    let report = bindings::bind_curves(
        &graph,
        owner,
        &paths,
        &mut bindings::BindingBudget::new(bindings::BindingLimits::default()).unwrap(),
    )
    .unwrap();
    assert!(
        report
            .bindings
            .iter()
            .all(|b| b.status == bindings::CurveBindingStatus::Unsupported
                && b.target_node.is_none())
    );
}

#[test]
fn explicit_typed_limits_are_per_clip_and_do_not_claim_shared_parser_allocation() {
    let limits = typed_limits();
    assert_eq!(limits.maximum_curves, 64);
    assert_eq!(limits.maximum_keyframes_per_curve, 1024);
    assert_eq!(limits.maximum_total_keyframes, 1024);
    assert_eq!(limits.maximum_object_bytes, 64 * 1024);
    assert_eq!(limits.maximum_total_allocation_bytes, 2 * MIB);
    assert_eq!(limits.maximum_reference_bytes, 16 * 1024);
    assert_eq!(limits.maximum_total_string_bytes, 64 * 1024);
    assert_eq!(limits.maximum_total_packed_bytes, 64 * 1024);
}
