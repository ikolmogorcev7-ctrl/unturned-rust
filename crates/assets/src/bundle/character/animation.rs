//! Source AnimationClip metadata, never an animation decoder. The caller must
//! bound object I/O and TypeTree construction before calling this pure audit.
//! Raw scalar evidence and references remain in their authored Unity space.
use crate::bundle::surfaces::{
    RawMaterialPointer, field_unique,
    query::{FactStatus, SourceFact, boolean, fact},
    raw_pointer,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use unity_rs_core::type_tree::TypeValue;
use unity_rs_core::{animation_clip::AnimationClip, serialized::ObjectReference};

const MAX_CURVES: usize = 512;
const MAX_KEYS: usize = 16_384;
const MAX_REFS: usize = 4096;
const MAX_STRING: usize = 1024;
const MAX_PACKED: usize = 4 * 1024 * 1024;
const MAX_METADATA: usize = 2 * 1024 * 1024;
const MAX_VALUES: usize = 262_144;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct AnimationAuditLimits {
    pub maximum_curves: usize,
    pub maximum_keyframes: usize,
    pub maximum_references: usize,
    pub maximum_string_bytes: usize,
    pub maximum_packed_bytes: usize,
    pub maximum_metadata_bytes: usize,
}
impl Default for AnimationAuditLimits {
    fn default() -> Self {
        Self {
            maximum_curves: MAX_CURVES,
            maximum_keyframes: MAX_KEYS,
            maximum_references: MAX_REFS,
            maximum_string_bytes: MAX_STRING,
            maximum_packed_bytes: MAX_PACKED,
            maximum_metadata_bytes: MAX_METADATA,
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AnimationDecodeStatus {
    /// Metadata is available; neither keyframes nor motion samples are imported.
    NotAttempted,
    /// Packed/streamed/muscle data is preserved as evidence, without a decoder.
    UnsupportedCompressedData,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnimationTimeRange {
    pub source: &'static str,
    pub start: SourceFact<f64>,
    pub stop: SourceFact<f64>,
    /// Derived only from two finite, ordered, explicit source timestamps.
    pub length_seconds: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnimationPointerKey {
    pub ordinal: usize,
    pub time: SourceFact<f64>,
    /// PPtr remains scoped to the AnimationClip serialized file. Resolution is
    /// the reader's job; a path id alone is never a global asset identity.
    pub target: SourceFact<RawMaterialPointer>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CurveBinding {
    pub ordinal: usize,
    pub path: SourceFact<String>,
    pub attribute: SourceFact<String>,
    pub class_id: SourceFact<i64>,
    pub script: SourceFact<RawMaterialPointer>,
    pub keyframe_count: SourceFact<usize>,
    pub pointer_keys: Vec<AnimationPointerKey>,
    pub packed: Vec<PackedEvidence>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CurveInventory {
    pub source_field: &'static str,
    pub curve_type: &'static str,
    pub count: SourceFact<usize>,
    /// Authored array order, not alphabetical order or an inferred bone map.
    pub curves: Vec<CurveBinding>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PackedEvidence {
    pub source_field: String,
    pub representation: &'static str,
    pub byte_count: Option<u64>,
    pub element_count: Option<usize>,
    /// Only actual materialized bytes are hashed. Typeless offsets are never
    /// mistaken for bytes or read by this pure function.
    pub sha256: Option<String>,
    pub status: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct GenericAnimationBinding {
    pub ordinal: usize,
    /// Unity path hash; no hash-to-bone-name resolution is inferred here.
    pub path_hash: SourceFact<i64>,
    pub attribute: SourceFact<i64>,
    pub type_id: SourceFact<i64>,
    pub custom_type: SourceFact<i64>,
    pub is_pptr_curve: SourceFact<i64>,
    pub is_int_curve: SourceFact<i64>,
    pub is_serialize_reference_curve: SourceFact<i64>,
    pub script: SourceFact<RawMaterialPointer>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnimationBindingInventory {
    pub source_field: &'static str,
    pub status: FactStatus,
    pub generic_binding_count: SourceFact<usize>,
    pub generic_bindings: Vec<GenericAnimationBinding>,
    pub pptr_mapping_count: SourceFact<usize>,
    pub pptr_mapping: Vec<SourceFact<RawMaterialPointer>>,
    pub diagnostic: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnimationStreamingEvidence {
    pub source_field: &'static str,
    pub status: FactStatus,
    pub path: SourceFact<String>,
    pub offset: SourceFact<i64>,
    pub size: SourceFact<i64>,
    /// External bytes are never opened by either metadata adapter.
    pub diagnostic: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnimationAudit {
    pub name: SourceFact<String>,
    pub legacy: SourceFact<bool>,
    pub compressed: SourceFact<bool>,
    pub high_quality_curve: SourceFact<bool>,
    pub sample_rate: SourceFact<f64>,
    pub wrap_mode: SourceFact<i64>,
    pub time_ranges: Vec<AnimationTimeRange>,
    /// None when timestamps are missing, malformed, reversed, or disagree.
    /// This is never inferred from a clip name or the extrema of sparse keys.
    pub length_seconds: Option<f64>,
    pub curves: Vec<CurveInventory>,
    pub binding_constant: AnimationBindingInventory,
    pub streaming_info: AnimationStreamingEvidence,
    pub muscle_clip_present: bool,
    pub packed_evidence: Vec<PackedEvidence>,
    pub decoded_animation: bool,
    pub decode_status: AnimationDecodeStatus,
    pub diagnostics: Vec<String>,
}

/// Audit already bounded TypeTree evidence. Caps are checked before copying
/// strings, expanding curve/reference arrays, hashing bytes, or publication.
/// Budget violations abort; unavailable fields remain explicit SourceFacts.
pub fn audit_animation(
    tree: &TypeValue,
    limits: AnimationAuditLimits,
) -> Result<AnimationAudit, String> {
    validate_limits(limits)?;
    let mut budget = Budget::default();
    preflight(tree, 0, limits, &mut budget)?;
    if !matches!(tree, TypeValue::Object(_)) {
        return Err("AnimationClip audit requires an object TypeTree".into());
    }
    let mut diagnostics = Vec::new();
    let mut time_ranges = Vec::new();
    for (field, source) in [
        ("m_MuscleClip", "m_MuscleClip.m_StartTime/m_StopTime"),
        (
            "m_AnimationClipSettings",
            "m_AnimationClipSettings.m_StartTime/m_StopTime",
        ),
    ] {
        match field_unique(tree, field) {
            Ok(Some(value)) => {
                let start = float_fact(value, "m_StartTime", false);
                let stop = float_fact(value, "m_StopTime", false);
                let length_seconds = start.value.zip(stop.value).and_then(|(a, b)| {
                    let length = b - a;
                    (b >= a && length.is_finite()).then_some(length)
                });
                if length_seconds.is_none() {
                    diagnostics.push(format!(
                        "{source}: explicit finite ordered range unavailable"
                    ));
                }
                time_ranges.push(AnimationTimeRange {
                    source,
                    start,
                    stop,
                    length_seconds,
                });
            }
            Ok(None) => {}
            Err(error) => diagnostics.push(error),
        }
    }
    let length_seconds = time_ranges.first().and_then(|first| {
        let value = first.length_seconds?;
        time_ranges
            .iter()
            .all(|range| range.length_seconds == Some(value))
            .then_some(value)
    });
    if time_ranges.is_empty() {
        diagnostics
            .push("No explicit clip time range; duration not inferred from keys/name".into());
    } else if length_seconds.is_none() {
        diagnostics.push("Clip duration unavailable or conflicting explicit ranges".into());
    }
    let mut curves = Vec::with_capacity(7);
    let mut curve_count = 0_usize;
    let mut key_count = 0_usize;
    let mut reference_count = 0_usize;
    for (source_field, curve_type) in [
        ("m_RotationCurves", "quaternion"),
        ("m_CompressedRotationCurves", "packed_quaternion"),
        ("m_EulerCurves", "euler"),
        ("m_PositionCurves", "position_vector3"),
        ("m_ScaleCurves", "scale_vector3"),
        ("m_FloatCurves", "float"),
        ("m_PPtrCurves", "object_reference"),
    ] {
        let count = fact(tree, source_field, array_count);
        if let Some(count) = count.value {
            curve_count = add_cap(curve_count, count, limits.maximum_curves, "curves")?;
        }
        let mut inventory = CurveInventory {
            source_field,
            curve_type,
            count,
            curves: Vec::new(),
        };
        if let Ok(Some(TypeValue::Array(entries))) = field_unique(tree, source_field) {
            for (ordinal, curve) in entries.iter().enumerate() {
                let keys = key_array(curve, source_field == "m_PPtrCurves");
                let keyframe_count = match &keys {
                    Ok(Some(keys)) => {
                        key_count =
                            add_cap(key_count, keys.len(), limits.maximum_keyframes, "keyframes")?;
                        if source_field == "m_PPtrCurves" {
                            reference_count = add_cap(
                                reference_count,
                                keys.len(),
                                limits.maximum_references,
                                "PPtr references",
                            )?;
                        }
                        count_fact(keys.len())
                    }
                    Ok(None) => missing("curve.m_Curve"),
                    Err(error) => malformed(error.clone()),
                };
                let mut pointer_keys = Vec::new();
                if source_field == "m_PPtrCurves"
                    && let Ok(Some(keys)) = keys
                {
                    for (ordinal, key) in keys.iter().enumerate() {
                        pointer_keys.push(AnimationPointerKey {
                            ordinal,
                            time: float_fact(key, "time", false),
                            target: pointer_fact(key, "value"),
                        });
                    }
                }
                let mut packed = Vec::new();
                if source_field == "m_CompressedRotationCurves" {
                    for field in [
                        "m_Times", "m_Values", "m_Slopes", "times", "values", "slopes",
                    ] {
                        if let Ok(Some(value)) = field_unique(curve, field) {
                            packed.push(packed_evidence(
                                &format!("{source_field}[{ordinal}].{field}"),
                                value,
                                limits,
                            )?);
                        }
                    }
                }
                inventory.curves.push(CurveBinding {
                    ordinal,
                    path: string_fact(curve, "path"),
                    attribute: string_fact(curve, "attribute"),
                    class_id: fact(curve, "classID", integer),
                    script: pointer_fact(curve, "script"),
                    keyframe_count,
                    pointer_keys,
                    packed,
                });
            }
        }
        curves.push(inventory);
    }
    let binding_constant = binding_inventory(tree, limits, &mut curve_count, &mut reference_count)?;
    let mut packed_evidence_list = Vec::new();
    if let Ok(Some(value)) = field_unique(tree, "m_CompressedRotationCurves")
        && array_count(value).is_none()
    {
        packed_evidence_list.push(packed_evidence(
            "m_CompressedRotationCurves",
            value,
            limits,
        )?);
    }
    for field in [
        "m_StreamedClip",
        "m_DenseClip",
        "m_ConstantClip",
        "m_AnimData",
    ] {
        if let Ok(Some(value)) = field_unique(tree, field) {
            packed_evidence_list.push(packed_evidence(field, value, limits)?);
        }
    }
    // Both names below occur in versioned Unity muscle structures. Their exact
    // source paths remain in the receipt; aliases are not merged or decoded.
    if let Ok(Some(muscle)) = field_unique(tree, "m_MuscleClip") {
        for clip_name in ["m_Clip", "clip"] {
            if let Ok(Some(clip)) = field_unique(muscle, clip_name) {
                for field in [
                    "m_StreamedClip",
                    "m_DenseClip",
                    "m_ConstantClip",
                    "m_ACLClip",
                ] {
                    if let Ok(Some(value)) = field_unique(clip, field) {
                        packed_evidence_list.push(packed_evidence(
                            &format!("m_MuscleClip.{clip_name}.{field}"),
                            value,
                            limits,
                        )?);
                    }
                }
            }
        }
    }
    let muscle_clip_present = matches!(field_unique(tree, "m_MuscleClip"), Ok(Some(_)));
    if muscle_clip_present {
        diagnostics.push("Muscle/streamed/dense/binding decoding unsupported in this slice".into());
    }
    let compressed = boolean(tree, "m_Compressed");
    let compressed_curves = curves
        .iter()
        .find(|inventory| inventory.source_field == "m_CompressedRotationCurves")
        .and_then(|inventory| inventory.count.value);
    let compressed_inventory_unknown = curves.iter().any(|inventory| {
        inventory.source_field == "m_CompressedRotationCurves"
            && inventory.count.status == FactStatus::Malformed
    });
    let streaming_info = streaming_evidence(tree);
    let unsupported = compressed.value == Some(true)
        || compressed.status == FactStatus::Malformed
        || compressed_inventory_unknown
        || compressed_curves.is_some_and(|count| count > 0)
        || muscle_clip_present
        || streaming_info.status != FactStatus::Missing
        || !packed_evidence_list.is_empty();
    let result = AnimationAudit {
        name: string_fact(tree, "m_Name"),
        legacy: boolean(tree, "m_Legacy"),
        compressed,
        high_quality_curve: boolean(tree, "m_UseHighQualityCurve"),
        sample_rate: float_fact(tree, "m_SampleRate", true),
        wrap_mode: fact(tree, "m_WrapMode", integer),
        time_ranges,
        length_seconds,
        curves,
        binding_constant,
        streaming_info,
        muscle_clip_present,
        packed_evidence: packed_evidence_list,
        decoded_animation: false,
        decode_status: if unsupported {
            AnimationDecodeStatus::UnsupportedCompressedData
        } else {
            AnimationDecodeStatus::NotAttempted
        },
        diagnostics,
    };
    let mut writer = SizeWriter {
        used: 0,
        cap: limits.maximum_metadata_bytes,
    };
    serde_json::to_writer(&mut writer, &result)
        .map_err(|error| format!("Animation audit metadata budget: {error}"))?;
    Ok(result)
}

/// Metadata adapter for the dependency's version-gated binary reader. The
/// caller must supply tight AnimationClipReadLimits BEFORE parsing the object.
/// This function reads no Region, samples no curves, and performs no decoding.
/// Packet byte regions retain exact lengths; their bytes are bound by the
/// caller's independently recorded source object SHA, not a fabricated hash.
pub fn audit_parsed_animation(
    clip: &AnimationClip,
    limits: AnimationAuditLimits,
) -> Result<AnimationAudit, String> {
    validate_limits(limits)?;
    let mut count = 0;
    for len in [
        clip.rotation_curves.len(),
        clip.compressed_rotation_curves.len(),
        clip.euler_curves.len(),
        clip.position_curves.len(),
        clip.scale_curves.len(),
        clip.float_curves.len(),
        clip.pptr_curves.len(),
        clip.binding_constant.generic_bindings.len(),
    ] {
        count = add_cap(count, len, limits.maximum_curves, "curves/generic bindings")?;
    }
    let mut keys = 0;
    for len in clip
        .rotation_curves
        .iter()
        .map(|c| c.curve.keyframes.len())
        .chain(clip.euler_curves.iter().map(|c| c.curve.keyframes.len()))
        .chain(clip.position_curves.iter().map(|c| c.curve.keyframes.len()))
        .chain(clip.scale_curves.iter().map(|c| c.curve.keyframes.len()))
        .chain(clip.float_curves.iter().map(|c| c.curve.keyframes.len()))
        .chain(clip.pptr_curves.iter().map(|c| c.keyframes.len()))
    {
        keys = add_cap(keys, len, limits.maximum_keyframes, "keyframes")?;
    }
    let mut refs = clip.binding_constant.pptr_curve_mapping.len();
    if refs > limits.maximum_references {
        return Err("Animation PPtr mapping budget before expansion".into());
    }
    for curve in &clip.pptr_curves {
        refs = add_cap(
            refs,
            curve.keyframes.len(),
            limits.maximum_references,
            "PPtr references",
        )?;
    }
    let mut string_bytes = 0;
    for value in std::iter::once(clip.name.as_str())
        .chain(clip.rotation_curves.iter().map(|c| c.path.as_str()))
        .chain(
            clip.compressed_rotation_curves
                .iter()
                .map(|c| c.path.as_str()),
        )
        .chain(clip.euler_curves.iter().map(|c| c.path.as_str()))
        .chain(clip.position_curves.iter().map(|c| c.path.as_str()))
        .chain(clip.scale_curves.iter().map(|c| c.path.as_str()))
        .chain(
            clip.float_curves
                .iter()
                .flat_map(|c| [c.path.as_str(), c.attribute.as_str()]),
        )
        .chain(
            clip.pptr_curves
                .iter()
                .flat_map(|c| [c.path.as_str(), c.attribute.as_str()]),
        )
        .chain(
            clip.streaming_info
                .iter()
                .map(|stream| stream.path.as_str()),
        )
    {
        check_string(value, limits)?;
        string_bytes = add_cap(
            string_bytes,
            value.len(),
            limits.maximum_metadata_bytes,
            "retained strings",
        )?;
    }
    let mut packed_bytes = 0;
    let mut packet =
        |name: String, bytes: u64, elements: usize| -> Result<PackedEvidence, String> {
            let size = usize::try_from(bytes)
                .map_err(|_| "Animation packet length overflow".to_string())?;
            packed_bytes = add_cap(
                packed_bytes,
                size,
                limits.maximum_packed_bytes,
                "source packet bytes",
            )?;
            Ok(PackedEvidence {
                source_field: name,
                representation: "source_region_not_read",
                byte_count: Some(bytes),
                element_count: Some(elements),
                sha256: None,
                status: "unsupported_not_decoded",
            })
        };
    let mut inventories = Vec::with_capacity(7);
    let mut inventory = |field, kind, curves: Vec<CurveBinding>| {
        let len = curves.len();
        inventories.push(CurveInventory {
            source_field: field,
            curve_type: kind,
            count: count_fact(len),
            curves,
        });
    };
    let simple = |ordinal, path: &str, keys| parsed_curve(ordinal, path, keys, None, None, None);
    inventory(
        "m_RotationCurves",
        "quaternion",
        clip.rotation_curves
            .iter()
            .enumerate()
            .map(|(i, c)| simple(i, &c.path, c.curve.keyframes.len()))
            .collect(),
    );
    let mut compressed_curves = Vec::new();
    for (i, c) in clip.compressed_rotation_curves.iter().enumerate() {
        let mut curve = parsed_curve(i, &c.path, 0, None, None, None);
        curve.keyframe_count =
            missing("compressed keyframe count; packed item counts are not decoded keys");
        curve.packed = vec![
            packet(
                format!("m_CompressedRotationCurves[{i}].times"),
                c.times.data.byte_length,
                c.times.item_count as usize,
            )?,
            packet(
                format!("m_CompressedRotationCurves[{i}].values"),
                c.values.data.byte_length,
                c.values.item_count as usize,
            )?,
            packet(
                format!("m_CompressedRotationCurves[{i}].slopes"),
                c.slopes.data.byte_length,
                c.slopes.item_count as usize,
            )?,
        ];
        compressed_curves.push(curve);
    }
    inventory(
        "m_CompressedRotationCurves",
        "packed_quaternion",
        compressed_curves,
    );
    inventory(
        "m_EulerCurves",
        "euler",
        clip.euler_curves
            .iter()
            .enumerate()
            .map(|(i, c)| simple(i, &c.path, c.curve.keyframes.len()))
            .collect(),
    );
    inventory(
        "m_PositionCurves",
        "position_vector3",
        clip.position_curves
            .iter()
            .enumerate()
            .map(|(i, c)| simple(i, &c.path, c.curve.keyframes.len()))
            .collect(),
    );
    inventory(
        "m_ScaleCurves",
        "scale_vector3",
        clip.scale_curves
            .iter()
            .enumerate()
            .map(|(i, c)| simple(i, &c.path, c.curve.keyframes.len()))
            .collect(),
    );
    inventory(
        "m_FloatCurves",
        "float",
        clip.float_curves
            .iter()
            .enumerate()
            .map(|(i, c)| {
                parsed_curve(
                    i,
                    &c.path,
                    c.curve.keyframes.len(),
                    Some(&c.attribute),
                    Some(c.class_id),
                    Some(c.script),
                )
            })
            .collect(),
    );
    let mut pptr_curves = Vec::new();
    for (i, c) in clip.pptr_curves.iter().enumerate() {
        let mut curve = parsed_curve(
            i,
            &c.path,
            c.keyframes.len(),
            Some(&c.attribute),
            Some(c.class_id),
            Some(c.script),
        );
        curve.pointer_keys = c
            .keyframes
            .iter()
            .enumerate()
            .map(|(ordinal, key)| AnimationPointerKey {
                ordinal,
                time: parsed_float(key.time, false),
                target: parsed_pointer(key.value),
            })
            .collect();
        pptr_curves.push(curve);
    }
    inventory("m_PPtrCurves", "object_reference", pptr_curves);
    let generic_bindings = clip
        .binding_constant
        .generic_bindings
        .iter()
        .enumerate()
        .map(|(ordinal, b)| GenericAnimationBinding {
            ordinal,
            path_hash: parsed_unsigned(u64::from(b.path)),
            attribute: parsed_unsigned(u64::from(b.attribute)),
            type_id: parsed_integer(i64::from(b.type_id)),
            custom_type: parsed_unsigned(u64::from(b.custom_type)),
            is_pptr_curve: parsed_unsigned(u64::from(b.is_pptr_curve)),
            is_int_curve: b
                .is_int_curve
                .map(|v| parsed_unsigned(u64::from(v)))
                .unwrap_or_else(|| missing("isIntCurve")),
            is_serialize_reference_curve: b
                .is_serialize_reference_curve
                .map(|v| parsed_unsigned(u64::from(v)))
                .unwrap_or_else(|| missing("isSerializeReferenceCurve")),
            script: parsed_pointer(b.script),
        })
        .collect();
    let binding_constant = AnimationBindingInventory {
        source_field: "m_ClipBindingConstant",
        status: FactStatus::Present,
        generic_binding_count: count_fact(clip.binding_constant.generic_bindings.len()),
        generic_bindings,
        pptr_mapping_count: count_fact(clip.binding_constant.pptr_curve_mapping.len()),
        pptr_mapping: clip
            .binding_constant
            .pptr_curve_mapping
            .iter()
            .map(|v| parsed_pointer(*v))
            .collect(),
        diagnostic: None,
    };
    let mut time_ranges = Vec::new();
    let mut packed_evidence = Vec::new();
    if let Some(muscle) = &clip.muscle_clip {
        let start = parsed_float(muscle.start_time, false);
        let stop = parsed_float(muscle.stop_time, false);
        let length_seconds = start.value.zip(stop.value).and_then(|(a, b)| {
            let length = b - a;
            (b >= a && length.is_finite()).then_some(length)
        });
        time_ranges.push(AnimationTimeRange {
            source: "m_MuscleClip.m_StartTime/m_StopTime",
            start,
            stop,
            length_seconds,
        });
        let m = &muscle.clip;
        packed_evidence.push(packet(
            "m_MuscleClip.m_Clip.m_StreamedClip.data".into(),
            m.streamed.data.region.len(),
            m.streamed.data.count,
        )?);
        packed_evidence.push(packet(
            "m_MuscleClip.m_Clip.m_DenseClip.m_SampleArray".into(),
            m.dense.samples.region.len(),
            m.dense.samples.count,
        )?);
        packed_evidence.push(packet(
            "m_MuscleClip.m_Clip.m_ConstantClip.data".into(),
            m.constant.values.region.len(),
            m.constant.values.count,
        )?);
        if let Some(acl) = &m.acl {
            packed_evidence.push(packet(
                "m_MuscleClip.m_Clip.m_ACLClip.tracks".into(),
                acl.tracks.byte_length,
                acl.frame_count as usize,
            )?);
            packed_evidence.push(packet(
                "m_MuscleClip.m_Clip.m_ACLClip.decoder_map".into(),
                acl.decoder_map.region.len(),
                acl.decoder_map.count,
            )?);
        }
    }
    let unsupported = clip.compressed
        || !clip.compressed_rotation_curves.is_empty()
        || clip.muscle_clip.is_some()
        || clip.streaming_info.is_some();
    let streaming_info = match &clip.streaming_info {
        Some(info) => AnimationStreamingEvidence {
            source_field: "m_StreamingInfo", status: FactStatus::Present,
            path: parsed_string(&info.path), offset: parsed_integer(info.offset),
            size: parsed_unsigned(u64::from(info.size)),
            diagnostic: Some("External source stream metadata only; bytes not opened, range not validated, animation not decoded".into()),
        },
        None => absent_streaming(),
    };
    let result = AnimationAudit {
        name: parsed_string(&clip.name), legacy: parsed_bool(clip.legacy), compressed: parsed_bool(clip.compressed),
        high_quality_curve: parsed_bool(clip.use_high_quality_curve), sample_rate: parsed_float(clip.sample_rate,true),
        wrap_mode: parsed_integer(i64::from(clip.wrap_mode)),
        length_seconds: time_ranges.first().and_then(|v|v.length_seconds), time_ranges,
        curves: inventories, binding_constant, streaming_info, muscle_clip_present:clip.muscle_clip.is_some(), packed_evidence,
        decoded_animation:false,
        decode_status: if unsupported {AnimationDecodeStatus::UnsupportedCompressedData} else {AnimationDecodeStatus::NotAttempted},
        diagnostics: vec!["Version-gated binary metadata only; packet Regions not read and motion samples not decoded".into()],
    };
    let mut writer = SizeWriter {
        used: 0,
        cap: limits.maximum_metadata_bytes,
    };
    serde_json::to_writer(&mut writer, &result)
        .map_err(|e| format!("Animation audit metadata budget: {e}"))?;
    Ok(result)
}

fn parsed_curve(
    ordinal: usize,
    path: &str,
    keys: usize,
    attribute: Option<&str>,
    class: Option<i32>,
    script: Option<ObjectReference>,
) -> CurveBinding {
    CurveBinding {
        ordinal,
        path: parsed_string(path),
        attribute: attribute
            .map(parsed_string)
            .unwrap_or_else(|| missing("attribute not applicable to this curve type")),
        class_id: class
            .map(|v| parsed_integer(i64::from(v)))
            .unwrap_or_else(|| missing("classID not applicable to this curve type")),
        script: script
            .map(parsed_pointer)
            .unwrap_or_else(|| missing("script not applicable to this curve type")),
        keyframe_count: count_fact(keys),
        pointer_keys: Vec::new(),
        packed: Vec::new(),
    }
}
fn parsed_string(value: &str) -> SourceFact<String> {
    use crate::bundle::surfaces::query::RawScalar;
    SourceFact {
        status: FactStatus::Present,
        raw: Some(RawScalar::String(value.into())),
        value: Some(value.into()),
        diagnostic: None,
    }
}
fn parsed_bool(value: bool) -> SourceFact<bool> {
    use crate::bundle::surfaces::query::RawScalar;
    SourceFact {
        status: FactStatus::Present,
        raw: Some(RawScalar::Boolean(value)),
        value: Some(value),
        diagnostic: None,
    }
}
fn parsed_integer(value: i64) -> SourceFact<i64> {
    use crate::bundle::surfaces::query::RawScalar;
    SourceFact {
        status: FactStatus::Present,
        raw: Some(RawScalar::Signed(value.to_string())),
        value: Some(value),
        diagnostic: None,
    }
}
fn parsed_unsigned(value: u64) -> SourceFact<i64> {
    use crate::bundle::surfaces::query::RawScalar;
    let parsed = i64::try_from(value).ok();
    SourceFact {
        status: if parsed.is_some() {
            FactStatus::Present
        } else {
            FactStatus::Malformed
        },
        raw: Some(RawScalar::Unsigned(value.to_string())),
        value: parsed,
        diagnostic: None,
    }
}

fn absent_streaming() -> AnimationStreamingEvidence {
    AnimationStreamingEvidence {
        source_field: "m_StreamingInfo",
        status: FactStatus::Missing,
        path: missing("m_StreamingInfo.path"),
        offset: missing("m_StreamingInfo.offset"),
        size: missing("m_StreamingInfo.size"),
        diagnostic: None,
    }
}
fn streaming_evidence(tree: &TypeValue) -> AnimationStreamingEvidence {
    let mut result = absent_streaming();
    match field_unique(tree, "m_StreamingInfo") {
        Ok(Some(value)) => {
            result.status = if matches!(value, TypeValue::Object(_)) {
                FactStatus::Present
            } else {
                FactStatus::Malformed
            };
            result.path = string_fact(value, "path");
            result.offset = fact(value, "offset", integer);
            result.size = fact(value, "size", integer);
            result.diagnostic = Some("External source stream metadata only; bytes not opened, range not validated, animation not decoded".into());
        }
        Ok(None) => {}
        Err(error) => {
            result.status = FactStatus::Malformed;
            result.diagnostic = Some(error);
        }
    }
    result
}
fn parsed_float(value: f32, positive: bool) -> SourceFact<f64> {
    use crate::bundle::surfaces::query::RawScalar;
    let valid = value.is_finite() && (!positive || value > 0.0);
    SourceFact {
        status: if valid {
            FactStatus::Present
        } else {
            FactStatus::Malformed
        },
        raw: Some(RawScalar::Float32Bits(value.to_bits())),
        value: valid.then_some(f64::from(value)),
        diagnostic: (!valid).then(|| "Invalid finite/positive float; raw bits preserved".into()),
    }
}
fn parsed_pointer(value: ObjectReference) -> SourceFact<RawMaterialPointer> {
    SourceFact {
        status: FactStatus::Present,
        raw: None,
        value: Some(RawMaterialPointer {
            file_id: value.file_id,
            path_id: value.path_id.to_string(),
        }),
        diagnostic: None,
    }
}

fn binding_inventory(
    tree: &TypeValue,
    limits: AnimationAuditLimits,
    curve_count: &mut usize,
    reference_count: &mut usize,
) -> Result<AnimationBindingInventory, String> {
    let source_field = "m_ClipBindingConstant";
    let mut result = AnimationBindingInventory {
        source_field,
        status: FactStatus::Missing,
        generic_binding_count: missing("genericBindings"),
        generic_bindings: Vec::new(),
        pptr_mapping_count: missing("pptrCurveMapping"),
        pptr_mapping: Vec::new(),
        diagnostic: None,
    };
    let value = match field_unique(tree, source_field) {
        Ok(Some(value @ TypeValue::Object(_))) => value,
        Ok(Some(_)) => {
            result.status = FactStatus::Malformed;
            result.diagnostic = Some("Animation binding constant is not an object".into());
            return Ok(result);
        }
        Ok(None) => return Ok(result),
        Err(error) => {
            result.status = FactStatus::Malformed;
            result.diagnostic = Some(error);
            return Ok(result);
        }
    };
    result.status = FactStatus::Present;
    result.generic_binding_count = fact(value, "genericBindings", array_count);
    result.pptr_mapping_count = fact(value, "pptrCurveMapping", array_count);
    if let Some(count) = result.generic_binding_count.value {
        *curve_count = add_cap(
            *curve_count,
            count,
            limits.maximum_curves,
            "generic bindings/curves",
        )?;
    }
    if let Some(count) = result.pptr_mapping_count.value {
        *reference_count = add_cap(
            *reference_count,
            count,
            limits.maximum_references,
            "PPtr references/mappings",
        )?;
    }
    if let Ok(Some(TypeValue::Array(entries))) = field_unique(value, "genericBindings") {
        for (ordinal, binding) in entries.iter().enumerate() {
            result.generic_bindings.push(GenericAnimationBinding {
                ordinal,
                path_hash: fact(binding, "path", integer),
                attribute: fact(binding, "attribute", integer),
                type_id: fact(binding, "typeID", integer),
                custom_type: fact(binding, "customType", integer),
                is_pptr_curve: fact(binding, "isPPtrCurve", integer),
                is_int_curve: fact(binding, "isIntCurve", integer),
                is_serialize_reference_curve: fact(binding, "isSerializeReferenceCurve", integer),
                script: pointer_fact(binding, "script"),
            });
        }
    }
    if let Ok(Some(TypeValue::Array(entries))) = field_unique(value, "pptrCurveMapping") {
        for entry in entries {
            // Using the shared PPtr parser preserves external file ids and
            // full signed64 path ids without inventing target identities.
            let parsed = raw_pointer(entry).ok().map(|pointer| RawMaterialPointer {
                file_id: pointer.file_id,
                path_id: pointer.path_id.to_string(),
            });
            result.pptr_mapping.push(SourceFact {
                status: if parsed.is_some() {
                    FactStatus::Present
                } else {
                    FactStatus::Malformed
                },
                raw: None,
                value: parsed,
                diagnostic: None,
            });
        }
    }
    Ok(result)
}

fn validate_limits(limits: AnimationAuditLimits) -> Result<(), String> {
    for (value, max) in [
        (limits.maximum_curves, MAX_CURVES),
        (limits.maximum_keyframes, MAX_KEYS),
        (limits.maximum_references, MAX_REFS),
        (limits.maximum_string_bytes, MAX_STRING),
        (limits.maximum_packed_bytes, MAX_PACKED),
        (limits.maximum_metadata_bytes, MAX_METADATA),
    ] {
        if value == 0 || value > max {
            return Err("Invalid/excessive animation audit limits".into());
        }
    }
    Ok(())
}

#[derive(Default)]
struct Budget {
    values: usize,
    packed: usize,
}
fn preflight(
    tree: &TypeValue,
    depth: usize,
    limits: AnimationAuditLimits,
    budget: &mut Budget,
) -> Result<(), String> {
    if depth > 32 {
        return Err("Animation audit depth exceeds32 before recursive expansion".into());
    }
    budget.values = add_cap(budget.values, 1, MAX_VALUES, "TypeTree values")?;
    match tree {
        TypeValue::String(value) => check_string(value, limits)?,
        TypeValue::Array(values) => {
            if values.len() > MAX_VALUES.saturating_sub(budget.values) {
                return Err("Animation audit array exceeds value budget before traversal".into());
            }
            for value in values {
                preflight(value, depth + 1, limits, budget)?;
            }
        }
        TypeValue::ByteArray { bytes, .. } => {
            budget.packed = add_cap(
                budget.packed,
                bytes.len(),
                limits.maximum_packed_bytes,
                "packed bytes",
            )?;
        }
        TypeValue::TypelessData { size, .. } => {
            let size = usize::try_from(*size)
                .map_err(|_| "Typeless animation size overflow".to_string())?;
            budget.packed = add_cap(
                budget.packed,
                size,
                limits.maximum_packed_bytes,
                "typeless bytes",
            )?;
        }
        TypeValue::Object(fields) => {
            if fields.len() > 128 {
                return Err("Animation object exceeds128fields before traversal".into());
            }
            for field in fields {
                check_string(&field.name, limits)?;
                preflight(&field.value, depth + 1, limits, budget)?;
            }
        }
        TypeValue::Map(_) => return Err("Animation TypeTree map representation unsupported".into()),
        _ => {}
    }
    Ok(())
}

fn add_cap(used: usize, count: usize, cap: usize, label: &str) -> Result<usize, String> {
    used.checked_add(count)
        .filter(|total| *total <= cap)
        .ok_or_else(|| format!("Animation {label} budget exceeded before expansion"))
}
fn check_string(value: &str, limits: AnimationAuditLimits) -> Result<(), String> {
    if value.len() > limits.maximum_string_bytes {
        Err("Animation string budget exceeded before retention".into())
    } else {
        Ok(())
    }
}
fn string_fact(tree: &TypeValue, name: &str) -> SourceFact<String> {
    fact(tree, name, |value| match value {
        TypeValue::String(value) => Some(value.clone()),
        _ => None,
    })
}
fn float_fact(tree: &TypeValue, name: &str, positive: bool) -> SourceFact<f64> {
    fact(tree, name, |value| {
        value
            .as_f64()
            .filter(|v| v.is_finite() && (!positive || *v > 0.0))
    })
}
fn integer(value: &TypeValue) -> Option<i64> {
    match value {
        TypeValue::Signed(value) => Some(*value),
        TypeValue::Unsigned(value) => i64::try_from(*value).ok(),
        _ => None,
    }
}
fn pointer_fact(tree: &TypeValue, name: &str) -> SourceFact<RawMaterialPointer> {
    fact(tree, name, |value| {
        raw_pointer(value).ok().map(|pointer| RawMaterialPointer {
            file_id: pointer.file_id,
            path_id: pointer.path_id.to_string(),
        })
    })
}
fn array_count(value: &TypeValue) -> Option<usize> {
    match value {
        TypeValue::Array(values) => Some(values.len()),
        TypeValue::ByteArray { bytes, .. } if bytes.is_empty() => Some(0),
        _ => None,
    }
}
fn missing<T>(name: &str) -> SourceFact<T> {
    SourceFact {
        status: FactStatus::Missing,
        raw: None,
        value: None,
        diagnostic: Some(format!("Missing {name}")),
    }
}
fn malformed<T>(reason: String) -> SourceFact<T> {
    SourceFact {
        status: FactStatus::Malformed,
        raw: None,
        value: None,
        diagnostic: Some(reason),
    }
}
fn count_fact(count: usize) -> SourceFact<usize> {
    SourceFact {
        status: FactStatus::Present,
        raw: None,
        value: Some(count),
        diagnostic: None,
    }
}
fn key_array(curve: &TypeValue, pointer: bool) -> Result<Option<&[TypeValue]>, String> {
    let direct = field_unique(curve, "curve")?;
    let curve = if pointer {
        let alternate = field_unique(curve, "m_Curve")?;
        if direct.is_some() && alternate.is_some() {
            return Err("Ambiguous PPtr keyframe array aliases".into());
        }
        direct.or(alternate)
    } else {
        match direct {
            Some(value) => field_unique(value, "m_Curve")?,
            None => None,
        }
    };
    match curve {
        Some(TypeValue::Array(keys)) => Ok(Some(keys)),
        Some(TypeValue::ByteArray { bytes, .. }) if bytes.is_empty() => Ok(Some(&[])),
        Some(_) => Err("Animation keyframe array malformed; no keys inferred".into()),
        None => Ok(None),
    }
}
fn packed_evidence(
    name: &str,
    value: &TypeValue,
    limits: AnimationAuditLimits,
) -> Result<PackedEvidence, String> {
    let (representation, byte_count, element_count, sha256) = match value {
        TypeValue::ByteArray { bytes, .. } => {
            if bytes.len() > limits.maximum_packed_bytes {
                return Err("Animation packed bytes exceed cap before hashing".into());
            }
            (
                "byte_array",
                Some(bytes.len() as u64),
                Some(bytes.len()),
                Some(format!("{:x}", Sha256::digest(bytes))),
            )
        }
        TypeValue::TypelessData { size, .. } => {
            ("typeless_region_not_read", Some(*size), None, None)
        }
        TypeValue::Array(values) => ("typed_array_not_decoded", None, Some(values.len()), None),
        TypeValue::Object(_) => {
            for field in ["m_Data", "data"] {
                if let Some(data) = field_unique(value, field)? {
                    return packed_evidence(&format!("{name}.{field}"), data, limits);
                }
            }
            ("structured_encoding_unknown", None, None, None)
        }
        _ => ("unknown_encoding", None, None, None),
    };
    Ok(PackedEvidence {
        source_field: name.into(),
        representation,
        byte_count,
        element_count,
        sha256,
        status: "unsupported_not_decoded",
    })
}
struct SizeWriter {
    used: usize,
    cap: usize,
}
impl std::io::Write for SizeWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let next = self
            .used
            .checked_add(bytes.len())
            .filter(|value| *value <= self.cap)
            .ok_or_else(|| std::io::Error::other("animation metadata cap exceeded"))?;
        self.used = next;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::surfaces::query::RawScalar;
    use unity_rs_core::type_tree::{ByteElement, TypeField};

    fn object(fields: Vec<(&str, TypeValue)>) -> TypeValue {
        TypeValue::Object(
            fields
                .into_iter()
                .map(|(name, value)| TypeField {
                    name: name.into(),
                    value,
                })
                .collect(),
        )
    }
    fn float(value: f32) -> TypeValue {
        TypeValue::Float32(value)
    }
    fn text(value: &str) -> TypeValue {
        TypeValue::String(value.into())
    }
    fn pointer(file: i64, path: i64) -> TypeValue {
        object(vec![
            ("m_FileID", TypeValue::Signed(file)),
            ("m_PathID", TypeValue::Signed(path)),
        ])
    }
    fn bytes(value: &[u8]) -> TypeValue {
        TypeValue::ByteArray {
            element: ByteElement::Unsigned8,
            bytes: value.into(),
        }
    }
    fn audit(tree: &TypeValue) -> AnimationAudit {
        audit_animation(tree, AnimationAuditLimits::default()).expect("synthetic metadata")
    }
    fn range(start: f32, stop: f32) -> TypeValue {
        object(vec![
            ("m_StartTime", float(start)),
            ("m_StopTime", float(stop)),
        ])
    }
    fn curve(path: &str, keys: Vec<TypeValue>) -> TypeValue {
        object(vec![
            ("path", text(path)),
            ("curve", object(vec![("m_Curve", TypeValue::Array(keys))])),
        ])
    }

    #[test]
    fn animation_names_and_sparse_keys_do_not_prove_duration_or_decoding() {
        let result = audit(&object(vec![
            ("m_Name", text("Walk_60fps_2seconds")),
            (
                "m_PositionCurves",
                TypeValue::Array(vec![curve(
                    "Skeleton/Hips",
                    vec![object(vec![("time", float(19.0))])],
                )]),
            ),
        ]));
        assert_eq!(result.name.value.as_deref(), Some("Walk_60fps_2seconds"));
        assert_eq!(result.length_seconds, None);
        assert_eq!(result.sample_rate.status, FactStatus::Missing);
        assert!(!result.decoded_animation);
        assert_eq!(result.decode_status, AnimationDecodeStatus::NotAttempted);
        assert_eq!(result.curves[3].curves[0].keyframe_count.value, Some(1));
    }

    #[test]
    fn animation_explicit_time_range_is_kept_separate_from_sparse_keys() {
        let result = audit(&object(vec![
            ("m_MuscleClip", range(1.0, 3.5)),
            ("m_SampleRate", float(24.0)),
            ("m_Legacy", TypeValue::Boolean(true)),
            ("m_Compressed", TypeValue::Boolean(false)),
        ]));
        assert_eq!(result.length_seconds, Some(2.5));
        assert_eq!(result.sample_rate.value, Some(24.0));
        assert_eq!(result.legacy.value, Some(true));
        assert_eq!(
            result.time_ranges[0].source,
            "m_MuscleClip.m_StartTime/m_StopTime"
        );
        assert!(!result.decoded_animation);
        assert_eq!(
            result.decode_status,
            AnimationDecodeStatus::UnsupportedCompressedData
        );
    }

    #[test]
    fn animation_conflicting_reversed_and_nonfinite_ranges_are_not_repaired() {
        for value in [range(3.0, 1.0), range(f32::NAN, 1.0)] {
            let result = audit(&object(vec![("m_MuscleClip", value)]));
            assert_eq!(result.length_seconds, None);
        }
        let result = audit(&object(vec![
            ("m_MuscleClip", range(1.0, 2.0)),
            ("m_AnimationClipSettings", range(1.0, 3.0)),
        ]));
        assert_eq!(result.length_seconds, None);
        assert_eq!(result.time_ranges[0].length_seconds, Some(1.0));
        assert_eq!(result.time_ranges[1].length_seconds, Some(2.0));
    }

    #[test]
    fn animation_malformed_numeric_facts_preserve_raw_bits() {
        for source in [0.0, -30.0, f32::INFINITY, f32::NAN] {
            let result = audit(&object(vec![("m_SampleRate", float(source))]));
            assert_eq!(result.sample_rate.status, FactStatus::Malformed);
            assert!(
                matches!(result.sample_rate.raw, Some(RawScalar::Float32Bits(bits)) if bits == source.to_bits())
            );
            assert!(serde_json::to_string(&result).is_ok());
        }
        let result = audit(&object(vec![("m_Legacy", TypeValue::Signed(1))]));
        assert_eq!(result.legacy.status, FactStatus::Malformed);
    }

    #[test]
    fn animation_duplicate_fields_are_not_selected_by_order() {
        let result = audit(&object(vec![
            ("m_SampleRate", float(24.0)),
            ("m_SampleRate", float(60.0)),
        ]));
        assert_eq!(result.sample_rate.status, FactStatus::Malformed);
        assert_eq!(result.sample_rate.value, None);
    }

    #[test]
    fn animation_ambiguous_compression_inventory_stays_unsupported() {
        let result = audit(&object(vec![
            ("m_Compressed", TypeValue::Boolean(false)),
            ("m_CompressedRotationCurves", TypeValue::Array(vec![])),
            ("m_CompressedRotationCurves", TypeValue::Array(vec![])),
        ]));
        assert_eq!(result.curves[1].count.status, FactStatus::Malformed);
        assert_eq!(
            result.decode_status,
            AnimationDecodeStatus::UnsupportedCompressedData
        );
        assert!(!result.decoded_animation);
    }

    #[test]
    fn animation_curve_and_reference_order_preserves_file_scope_and_full_path_id() {
        let key =
            |time, file, path| object(vec![("time", float(time)), ("value", pointer(file, path))]);
        let binding = |path, keys| {
            object(vec![
                ("path", text(path)),
                ("attribute", text("m_Material")),
                ("classID", TypeValue::Signed(23)),
                ("script", pointer(0, 0)),
                ("curve", TypeValue::Array(keys)),
            ])
        };
        let result = audit(&object(vec![(
            "m_PPtrCurves",
            TypeValue::Array(vec![
                binding("Z", vec![key(0.0, 2, i64::MAX), key(1.0, 0, 0)]),
                binding("A", vec![key(0.0, 3, 42)]),
            ]),
        )]));
        let curves = &result.curves[6].curves;
        assert_eq!(curves[0].path.value.as_deref(), Some("Z"));
        assert_eq!(curves[1].path.value.as_deref(), Some("A"));
        assert_eq!(
            curves[0].pointer_keys[0]
                .target
                .value
                .as_ref()
                .unwrap()
                .file_id,
            2
        );
        assert_eq!(
            curves[0].pointer_keys[0]
                .target
                .value
                .as_ref()
                .unwrap()
                .path_id,
            i64::MAX.to_string()
        );
        assert_eq!(
            curves[0].pointer_keys[1]
                .target
                .value
                .as_ref()
                .unwrap()
                .path_id,
            "0"
        );
        assert_eq!(curves[0].script.value.as_ref().unwrap().path_id, "0");
        assert_eq!(curves[0].class_id.value, Some(23));
    }

    #[test]
    fn animation_missing_curve_list_differs_from_authored_empty_array() {
        let result = audit(&object(vec![(
            "m_RotationCurves",
            TypeValue::Array(vec![]),
        )]));
        assert_eq!(result.curves[0].count.status, FactStatus::Present);
        assert_eq!(result.curves[0].count.value, Some(0));
        assert_eq!(result.curves[1].count.status, FactStatus::Missing);
    }

    #[test]
    fn animation_unknown_compressed_bytes_are_hashed_without_becoming_motion() {
        let result = audit(&object(vec![(
            "m_CompressedRotationCurves",
            bytes(&[1, 2, 255]),
        )]));
        assert_eq!(
            result.decode_status,
            AnimationDecodeStatus::UnsupportedCompressedData
        );
        assert!(!result.decoded_animation);
        assert_eq!(result.curves[1].count.status, FactStatus::Malformed);
        assert_eq!(result.packed_evidence[0].byte_count, Some(3));
        assert_eq!(
            result.packed_evidence[0].sha256.as_deref(),
            Some(format!("{:x}", Sha256::digest([1, 2, 255])).as_str())
        );
        let typeless = audit(&object(vec![(
            "m_AnimData",
            TypeValue::TypelessData {
                offset: 123,
                size: 12,
            },
        )]));
        assert_eq!(
            typeless.packed_evidence[0].representation,
            "typeless_region_not_read"
        );
        assert_eq!(typeless.packed_evidence[0].sha256, None);
    }

    #[test]
    fn animation_curve_reference_and_key_budgets_are_aggregate() {
        let limits = AnimationAuditLimits {
            maximum_curves: 1,
            ..Default::default()
        };
        let tree = object(vec![
            (
                "m_PositionCurves",
                TypeValue::Array(vec![curve("A", vec![])]),
            ),
            ("m_ScaleCurves", TypeValue::Array(vec![curve("B", vec![])])),
        ]);
        assert!(
            audit_animation(&tree, limits)
                .unwrap_err()
                .contains("curves budget")
        );
        let limits = AnimationAuditLimits {
            maximum_keyframes: 1,
            ..Default::default()
        };
        let tree = object(vec![(
            "m_PositionCurves",
            TypeValue::Array(vec![curve("A", vec![object(vec![]), object(vec![])])]),
        )]);
        assert!(
            audit_animation(&tree, limits)
                .unwrap_err()
                .contains("keyframes budget")
        );
        let limits = AnimationAuditLimits {
            maximum_references: 1,
            ..Default::default()
        };
        let tree = object(vec![(
            "m_PPtrCurves",
            TypeValue::Array(vec![object(vec![(
                "curve",
                TypeValue::Array(vec![object(vec![]), object(vec![])]),
            )])]),
        )]);
        assert!(
            audit_animation(&tree, limits)
                .unwrap_err()
                .contains("PPtr references budget")
        );
    }

    #[test]
    fn animation_packed_and_string_limits_precede_hash_and_fact_cloning() {
        let mut limits = AnimationAuditLimits {
            maximum_packed_bytes: 3,
            ..Default::default()
        };
        let tree = object(vec![
            ("m_AnimData", bytes(&[1, 2])),
            ("other", bytes(&[3, 4])),
        ]);
        assert!(
            audit_animation(&tree, limits)
                .unwrap_err()
                .contains("packed bytes budget")
        );
        let tree = object(vec![(
            "m_AnimData",
            TypeValue::TypelessData {
                offset: 0,
                size: u64::MAX,
            },
        )]);
        assert!(audit_animation(&tree, limits).is_err());
        limits.maximum_string_bytes = 10;
        assert!(
            audit_animation(&object(vec![("m_Name", text("too_long_to_clone"))]), limits)
                .unwrap_err()
                .contains("string budget")
        );
    }

    #[test]
    fn animation_metadata_and_depth_publication_caps_are_enforced() {
        let limits = AnimationAuditLimits {
            maximum_metadata_bytes: 1,
            ..Default::default()
        };
        assert!(
            audit_animation(&object(vec![]), limits)
                .unwrap_err()
                .contains("metadata budget")
        );
        let mut tree = object(vec![]);
        for _ in 0..34 {
            tree = TypeValue::Array(vec![tree]);
        }
        assert!(
            audit_animation(&tree, AnimationAuditLimits::default())
                .unwrap_err()
                .contains("depth")
        );
    }

    fn parsed_clip() -> AnimationClip {
        use unity_rs_core::animation_clip::{Aabb, AnimationClipBindingConstant, Vector3};
        AnimationClip {
            path_id: 74,
            name: "Synthetic metadata only".into(),
            legacy: true,
            compressed: false,
            use_high_quality_curve: false,
            rotation_curves: vec![],
            compressed_rotation_curves: vec![],
            euler_curves: vec![],
            position_curves: vec![],
            scale_curves: vec![],
            float_curves: vec![],
            pptr_curves: vec![],
            sample_rate: 30.0,
            wrap_mode: 0,
            bounds: Aabb {
                center: Vector3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                extent: Vector3 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
            },
            muscle_clip_size: 0,
            muscle_clip: None,
            streaming_info: None,
            binding_constant: AnimationClipBindingConstant {
                generic_bindings: vec![],
                pptr_curve_mapping: vec![],
            },
            has_generic_root_transform: None,
            has_motion_float_curves: None,
            events: vec![],
        }
    }

    #[test]
    fn parsed_animation_compression_flag_and_reference_maps_are_metadata_only() {
        let mut clip = parsed_clip();
        clip.compressed = true;
        clip.binding_constant.pptr_curve_mapping = vec![
            ObjectReference {
                file_id: 5,
                path_id: i64::MAX,
            },
            ObjectReference {
                file_id: 0,
                path_id: 0,
            },
        ];
        let result = audit_parsed_animation(&clip, AnimationAuditLimits::default()).unwrap();
        assert_eq!(
            result.decode_status,
            AnimationDecodeStatus::UnsupportedCompressedData
        );
        assert!(!result.decoded_animation);
        assert_eq!(result.length_seconds, None);
        assert_eq!(result.sample_rate.value, Some(30.0));
        assert_eq!(
            result.binding_constant.pptr_mapping[0]
                .value
                .as_ref()
                .unwrap()
                .file_id,
            5
        );
        assert_eq!(
            result.binding_constant.pptr_mapping[0]
                .value
                .as_ref()
                .unwrap()
                .path_id,
            i64::MAX.to_string()
        );
        assert_eq!(
            result.binding_constant.pptr_mapping[1]
                .value
                .as_ref()
                .unwrap()
                .path_id,
            "0"
        );
    }

    #[test]
    fn parsed_animation_unsigned_raw_and_unopened_stream_reference_are_exact() {
        use unity_rs_core::animation_clip::{AnimationStreamingInfo, GenericBinding};
        let mut clip = parsed_clip();
        clip.streaming_info = Some(AnimationStreamingInfo {
            path: "never_opened/resource.anim".into(),
            offset: i64::MAX,
            size: u32::MAX,
        });
        clip.binding_constant.generic_bindings.push(GenericBinding {
            path: u32::MAX,
            attribute: 2,
            script: ObjectReference {
                file_id: 0,
                path_id: 0,
            },
            type_id: 4,
            custom_type: 255,
            is_pptr_curve: 0,
            is_int_curve: Some(0),
            is_serialize_reference_curve: Some(0),
        });
        let result = audit_parsed_animation(&clip, AnimationAuditLimits::default()).unwrap();
        assert!(
            matches!(result.binding_constant.generic_bindings[0].path_hash.raw, Some(RawScalar::Unsigned(ref value)) if value == "4294967295")
        );
        assert!(
            matches!(result.binding_constant.generic_bindings[0].custom_type.raw, Some(RawScalar::Unsigned(ref value)) if value == "255")
        );
        assert_eq!(
            result.streaming_info.path.value.as_deref(),
            Some("never_opened/resource.anim")
        );
        assert_eq!(result.streaming_info.offset.value, Some(i64::MAX));
        assert_eq!(result.streaming_info.size.value, Some(i64::from(u32::MAX)));
        assert!(
            matches!(result.streaming_info.size.raw, Some(RawScalar::Unsigned(ref value)) if value == "4294967295")
        );
        assert_eq!(
            result.decode_status,
            AnimationDecodeStatus::UnsupportedCompressedData
        );
        assert!(!result.decoded_animation);
    }

    #[test]
    fn parsed_animation_reference_and_string_budgets_are_checked_before_copy() {
        let mut clip = parsed_clip();
        clip.binding_constant.pptr_curve_mapping = vec![
            ObjectReference {
                file_id: 0,
                path_id: 1
            };
            2
        ];
        let mut limits = AnimationAuditLimits {
            maximum_references: 1,
            ..Default::default()
        };
        assert!(
            audit_parsed_animation(&clip, limits)
                .unwrap_err()
                .contains("mapping budget")
        );
        clip.binding_constant.pptr_curve_mapping.clear();
        limits.maximum_string_bytes = 4;
        assert!(
            audit_parsed_animation(&clip, limits)
                .unwrap_err()
                .contains("string budget")
        );
    }
}
