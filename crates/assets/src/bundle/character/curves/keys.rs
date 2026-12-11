//! CONTENT-011: immutable ordinary source key bits, never an evaluator.
//! The caller must pass the existing bounded public parser through its sealed
//! layout/context/SHA/selection gate. This module does not parse binary data,
//! read numeric Regions, decode packets, normalize values or evaluate curves.
use super::bindings::{CurveGroup, CurvePathRef};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::mem::size_of;
use unity_rs_core::animation_clip::{
    AnimationClip, AnimationClipReadLimits, AnimationCurve, Vector3, Vector4,
};

const MIB: u64 = 1024 * 1024;
const CURVE_DOMAIN: &[u8] = b"unturned-content011-source-trs-curve-v1\0unity-rs-core=0.6.3\0";
const CLIP_DOMAIN: &[u8] = b"unturned-content011-source-trs-clip-v1\0unity-rs-core=0.6.3\0";
const NORM_SQUARED_WARNING_TOLERANCE: f64 = 0.0001;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum KeysError {
    Budget(String),
    Unsupported(String),
    Invalid(String),
}
impl std::fmt::Display for KeysError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Budget(e) | Self::Unsupported(e) | Self::Invalid(e) => out.write_str(e),
        }
    }
}
impl std::error::Error for KeysError {}
type Result<T> = std::result::Result<T, KeysError>;

/// Per-clip typed-parser ceilings, distinct from the shared retention budget.
/// Numeric Regions remain lazy; no ByteRegion/F32Array/U32Array read occurs.
pub fn typed_limits() -> AnimationClipReadLimits {
    AnimationClipReadLimits {
        maximum_object_bytes: 64 * 1024,
        maximum_string_bytes: 1024,
        maximum_total_string_bytes: 64 * 1024,
        maximum_curves: 64,
        maximum_keyframes_per_curve: 1024,
        maximum_total_keyframes: 1024,
        maximum_array_elements: 16_384,
        maximum_total_array_elements: 32_768,
        maximum_packed_bytes: 64 * 1024,
        maximum_total_packed_bytes: 64 * 1024,
        maximum_streamed_words: 32_768,
        maximum_sample_values: 65_536,
        maximum_total_sample_values: 65_536,
        maximum_reference_bytes: 16 * 1024,
        maximum_total_allocation_bytes: 2 * MIB,
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RetainLimits {
    pub maximum_clips: u64,
    pub maximum_curves: u64,
    pub maximum_keys: u64,
    pub maximum_string_bytes: u64,
    pub maximum_representation_bytes: u64,
}
impl Default for RetainLimits {
    fn default() -> Self {
        Self {
            maximum_clips: 2,
            maximum_curves: 128,
            maximum_keys: 2048,
            maximum_string_bytes: 64 * 1024,
            maximum_representation_bytes: 2 * MIB,
        }
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct RetainUsage {
    pub clips: u64,
    pub curves: u64,
    pub keys: u64,
    pub string_bytes: u64,
    pub representation_bytes: u64,
}
#[derive(Debug)]
pub struct RetainBudget {
    limits: RetainLimits,
    usage: RetainUsage,
}
impl RetainBudget {
    pub fn new(limits: RetainLimits) -> Result<Self> {
        let hard = RetainLimits::default();
        for (limit, cap) in [
            (limits.maximum_clips, hard.maximum_clips),
            (limits.maximum_curves, hard.maximum_curves),
            (limits.maximum_keys, hard.maximum_keys),
            (limits.maximum_string_bytes, hard.maximum_string_bytes),
            (
                limits.maximum_representation_bytes,
                hard.maximum_representation_bytes,
            ),
        ] {
            if limit == 0 || limit > cap {
                return Err(budget("Invalid/excessive source-key retention limits"));
            }
        }
        Ok(Self {
            limits,
            usage: RetainUsage::default(),
        })
    }
    pub fn usage(&self) -> RetainUsage {
        self.usage
    }
    fn retain<T>(&mut self, delta: RetainUsage, copy: impl FnOnce() -> Result<T>) -> Result<T> {
        let next = RetainUsage {
            clips: capped(
                self.usage.clips,
                delta.clips,
                self.limits.maximum_clips,
                "clips",
            )?,
            curves: capped(
                self.usage.curves,
                delta.curves,
                self.limits.maximum_curves,
                "curves",
            )?,
            keys: capped(
                self.usage.keys,
                delta.keys,
                self.limits.maximum_keys,
                "keys",
            )?,
            string_bytes: capped(
                self.usage.string_bytes,
                delta.string_bytes,
                self.limits.maximum_string_bytes,
                "strings",
            )?,
            representation_bytes: capped(
                self.usage.representation_bytes,
                delta.representation_bytes,
                self.limits.maximum_representation_bytes,
                "representation",
            )?,
        };
        // Charge before any clone/reserve. A later allocation error leaves a
        // conservative charge; the caller aborts the complete companion.
        self.usage = next;
        copy()
    }
}

/// Private fields and shared getters preserve the captured source evidence.
/// No Serialize/Deserialize/Clone on raw containers or numeric key records.
#[derive(Debug, PartialEq, Eq)]
pub struct SourceKey<const N: usize> {
    time_bits: u32,
    value_bits: [u32; N],
    in_slope_bits: [u32; N],
    out_slope_bits: [u32; N],
    weighted_mode: Option<i32>,
    in_weight_bits: Option<[u32; N]>,
    out_weight_bits: Option<[u32; N]>,
}
impl<const N: usize> SourceKey<N> {
    pub fn time_bits(&self) -> u32 {
        self.time_bits
    }
    pub fn value_bits(&self) -> &[u32; N] {
        &self.value_bits
    }
    pub fn in_slope_bits(&self) -> &[u32; N] {
        &self.in_slope_bits
    }
    pub fn out_slope_bits(&self) -> &[u32; N] {
        &self.out_slope_bits
    }
    pub fn weighted_mode(&self) -> Option<i32> {
        self.weighted_mode
    }
    pub fn in_weight_bits(&self) -> Option<&[u32; N]> {
        self.in_weight_bits.as_ref()
    }
    pub fn out_weight_bits(&self) -> Option<&[u32; N]> {
        self.out_weight_bits.as_ref()
    }
}
#[derive(Debug, PartialEq, Eq)]
pub struct SourceCurve<const N: usize> {
    group: CurveGroup,
    ordinal: usize,
    path: String,
    keys: Vec<SourceKey<N>>,
    pre_infinity: i32,
    post_infinity: i32,
    rotation_order: i32,
    digest: [u8; 32],
}
impl<const N: usize> SourceCurve<N> {
    pub fn group(&self) -> CurveGroup {
        self.group
    }
    pub fn ordinal(&self) -> usize {
        self.ordinal
    }
    /// Decoded source string: not a claim of lossless original UTF8 bytes.
    pub fn raw_path(&self) -> &str {
        &self.path
    }
    pub fn keys(&self) -> &[SourceKey<N>] {
        &self.keys
    }
    pub fn pre_infinity(&self) -> i32 {
        self.pre_infinity
    }
    pub fn post_infinity(&self) -> i32 {
        self.post_infinity
    }
    pub fn rotation_order(&self) -> i32 {
        self.rotation_order
    }
    fn path_ref(&self) -> CurvePathRef<'_> {
        CurvePathRef {
            group: self.group,
            ordinal: self.ordinal,
            raw_path: &self.path,
        }
    }
}
#[derive(Debug, PartialEq)]
pub struct SourceClipKeys {
    path_id: i64,
    name: String,
    quaternion: Vec<SourceCurve<4>>,
    position: Vec<SourceCurve<3>>,
    scale: Vec<SourceCurve<3>>,
    summary: ClipSummary,
}
// Private construction guarantees all derived f64 summary statistics are finite;
// actual source values (including NaNs/signed zero) compare through u32 bits.
impl Eq for SourceClipKeys {}
impl SourceClipKeys {
    pub fn path_id(&self) -> i64 {
        self.path_id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn quaternion(&self) -> &[SourceCurve<4>] {
        &self.quaternion
    }
    pub fn position(&self) -> &[SourceCurve<3>] {
        &self.position
    }
    pub fn scale(&self) -> &[SourceCurve<3>] {
        &self.scale
    }
    pub fn summary(&self) -> &ClipSummary {
        &self.summary
    }
    /// One independent metadata report copy, charged before all owned copies.
    /// Source name/path strings and numeric records are never copied here.
    pub fn metadata_copy(&self, budget: &mut RetainBudget) -> Result<ClipSummary> {
        let s = &self.summary;
        let strings = product(s.curve_summaries.len() as u64 + 1, 64)?;
        let slots = product(
            s.curve_summaries.len() as u64,
            size_of::<CurveSummary>() as u64,
        )?;
        let bytes = (size_of::<ClipSummary>() as u64)
            .checked_add(slots)
            .and_then(|n| n.checked_add(strings))
            .ok_or_else(|| self::budget("Metadata copy size overflow"))?;
        budget.retain(
            RetainUsage {
                string_bytes: strings,
                representation_bytes: bytes,
                ..RetainUsage::default()
            },
            || {
                let mut curve_summaries = reserve(s.curve_summaries.len())?;
                for c in &s.curve_summaries {
                    curve_summaries.push(CurveSummary {
                        group: c.group,
                        ordinal: c.ordinal,
                        dimensions: c.dimensions,
                        keys: c.keys,
                        pre_infinity: c.pre_infinity,
                        post_infinity: c.post_infinity,
                        rotation_order: c.rotation_order,
                        infinity_outside_inspection_range_0_through_5: c
                            .infinity_outside_inspection_range_0_through_5,
                        rotation_order_outside_inspection_range_0_through_5: c
                            .rotation_order_outside_inspection_range_0_through_5,
                        weighted_modes: c.weighted_modes,
                        diagnostics: c.diagnostics,
                        fingerprint: copy_string(&c.fingerprint)?,
                    });
                }
                Ok(ClipSummary {
                    schema: s.schema,
                    fingerprint: copy_string(&s.fingerprint)?,
                    curves: s.curves,
                    keys: s.keys,
                    quaternion_curves: s.quaternion_curves,
                    position_curves: s.position_curves,
                    scale_curves: s.scale_curves,
                    sample_rate_bits: s.sample_rate_bits,
                    wrap_mode: s.wrap_mode,
                    legacy: s.legacy,
                    compressed: s.compressed,
                    high_quality_curve: s.high_quality_curve,
                    muscle_container_present: s.muscle_container_present,
                    events_not_captured: s.events_not_captured,
                    evaluator_status: s.evaluator_status,
                    mode_semantics: s.mode_semantics,
                    quaternion_norm_squared_warning_tolerance: s
                        .quaternion_norm_squared_warning_tolerance,
                    retention_charge: s.retention_charge,
                    curve_summaries,
                })
            },
        )
    }
    pub fn curve_paths(&self) -> impl Iterator<Item = CurvePathRef<'_>> {
        self.quaternion
            .iter()
            .map(SourceCurve::path_ref)
            .chain(self.position.iter().map(SourceCurve::path_ref))
            .chain(self.scale.iter().map(SourceCurve::path_ref))
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct CurveDiagnostics {
    pub nonfinite_time_keys: u64,
    pub reversed_time_transitions: u64,
    pub equal_time_transitions: u64,
    pub duplicate_finite_time_keys: u64,
    pub nonfinite_value_components: u64,
    pub nan_slope_components: u64,
    pub positive_infinite_slope_components: u64,
    pub negative_infinite_slope_components: u64,
    pub max_finite_slope_components: u64,
    pub nonfinite_weight_components: u64,
    pub out_of_unit_range_weight_components: u64,
    pub partial_weighted_fields_keys: u64,
    pub zero_quaternion_keys: u64,
    pub nonunit_quaternion_keys: u64,
    pub quaternion_norm_squared_minimum: Option<f64>,
    pub quaternion_norm_squared_maximum: Option<f64>,
}
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
pub struct WeightedModeSummary {
    pub absent: u64,
    pub counts_0_through_3: [u64; 4],
    pub outside_0_through_3: u64,
    pub in_weight_absent: u64,
    pub out_weight_absent: u64,
}
#[derive(Debug, Serialize, PartialEq)]
pub struct CurveSummary {
    pub group: CurveGroup,
    pub ordinal: usize,
    pub dimensions: usize,
    pub keys: u64,
    pub pre_infinity: i32,
    pub post_infinity: i32,
    pub rotation_order: i32,
    /// Inspection ranges only, not a Unity enum interpretation or acceptance gate.
    pub infinity_outside_inspection_range_0_through_5: bool,
    pub rotation_order_outside_inspection_range_0_through_5: bool,
    pub weighted_modes: WeightedModeSummary,
    pub diagnostics: CurveDiagnostics,
    pub fingerprint: String,
}
#[derive(Debug, Serialize, PartialEq)]
pub struct ClipSummary {
    pub schema: u32,
    pub fingerprint: String,
    pub curves: u64,
    pub keys: u64,
    pub quaternion_curves: u64,
    pub position_curves: u64,
    pub scale_curves: u64,
    pub sample_rate_bits: u32,
    pub wrap_mode: i32,
    pub legacy: bool,
    pub compressed: bool,
    pub high_quality_curve: bool,
    pub muscle_container_present: bool,
    pub events_not_captured: u64,
    pub evaluator_status: &'static str,
    pub mode_semantics: &'static str,
    pub quaternion_norm_squared_warning_tolerance: f64,
    /// Capture plus its internal metadata. Independent report copies also
    /// charge the shared RetainBudget and are visible in its total usage.
    pub retention_charge: RetainUsage,
    pub curve_summaries: Vec<CurveSummary>,
}

pub fn capture_clip(clip: &AnimationClip, budget: &mut RetainBudget) -> Result<SourceClipKeys> {
    capture_with(clip, budget, |charge| {
        let mut quaternion = reserve(clip.rotation_curves.len())?;
        let mut position = reserve(clip.position_curves.len())?;
        let mut scale = reserve(clip.scale_curves.len())?;
        let mut summaries = reserve(charge.curves as usize)?;
        for (ordinal, source) in clip.rotation_curves.iter().enumerate() {
            let (raw, summary) =
                project_curve(&source.curve, &source.path, CurveGroup::Quaternion, ordinal)?;
            quaternion.push(raw);
            summaries.push(summary);
        }
        for (ordinal, source) in clip.position_curves.iter().enumerate() {
            let (raw, summary) =
                project_curve(&source.curve, &source.path, CurveGroup::Position, ordinal)?;
            position.push(raw);
            summaries.push(summary);
        }
        for (ordinal, source) in clip.scale_curves.iter().enumerate() {
            let (raw, summary) =
                project_curve(&source.curve, &source.path, CurveGroup::Scale, ordinal)?;
            scale.push(raw);
            summaries.push(summary);
        }
        let mut raw = SourceClipKeys {
            path_id: clip.path_id,
            name: copy_string(&clip.name)?,
            quaternion,
            position,
            scale,
            summary: ClipSummary {
                schema: 1,
                fingerprint: String::new(),
                curves: charge.curves,
                keys: charge.keys,
                quaternion_curves: clip.rotation_curves.len() as u64,
                position_curves: clip.position_curves.len() as u64,
                scale_curves: clip.scale_curves.len() as u64,
                sample_rate_bits: clip.sample_rate.to_bits(),
                wrap_mode: clip.wrap_mode,
                legacy: clip.legacy,
                compressed: clip.compressed,
                high_quality_curve: clip.use_high_quality_curve,
                muscle_container_present: clip.muscle_clip.is_some(),
                events_not_captured: clip.events.len() as u64,
                evaluator_status: "not_assessed_no_evaluator_or_packet_decoder",
                mode_semantics: "source_i32_modes_and_vector_weights_preserved_not_interpreted",
                quaternion_norm_squared_warning_tolerance: NORM_SQUARED_WARNING_TOLERANCE,
                retention_charge: charge,
                curve_summaries: summaries,
            },
        };
        raw.summary.fingerprint = hex(&clip_digest(&raw));
        Ok(raw)
    })
}
fn budget(message: &str) -> KeysError {
    KeysError::Budget(message.into())
}
fn capped(used: u64, next: u64, cap: u64, label: &str) -> Result<u64> {
    used.checked_add(next).filter(|n| *n <= cap).ok_or_else(|| {
        budget(&format!(
            "Shared source-key {label} cap/overflow before retention"
        ))
    })
}
fn product(count: u64, width: u64) -> Result<u64> {
    count
        .checked_mul(width)
        .ok_or_else(|| budget("Source-key representation product overflow"))
}

fn capture_with<T>(
    clip: &AnimationClip,
    shared: &mut RetainBudget,
    project: impl FnOnce(RetainUsage) -> Result<T>,
) -> Result<T> {
    let plan = measure(clip)?;
    shared.retain(plan, || project(plan))
}
fn unsupported(message: &str) -> KeysError {
    KeysError::Unsupported(message.into())
}
fn ensure_ordinary(clip: &AnimationClip) -> Result<()> {
    if !clip.legacy || clip.compressed {
        return Err(unsupported(
            "This capture accepts only ordinary uncompressed legacy TRS lists",
        ));
    }
    if !clip.compressed_rotation_curves.is_empty()
        || !clip.euler_curves.is_empty()
        || !clip.float_curves.is_empty()
        || !clip.pptr_curves.is_empty()
        || !clip.binding_constant.generic_bindings.is_empty()
        || !clip.binding_constant.pptr_curve_mapping.is_empty()
    {
        return Err(unsupported(
            "Nonempty compressed/Euler/float/PPtr/generic bindings are outside ordinary TRS capture",
        ));
    }
    if clip
        .streaming_info
        .as_ref()
        .is_some_and(|s| s.offset != 0 || s.size != 0 || !s.path.is_empty())
    {
        return Err(unsupported(
            "External animation streaming is outside ordinary TRS capture; no resource read",
        ));
    }
    if clip.muscle_clip.is_none() && clip.muscle_clip_size != 0 {
        return Err(unsupported(
            "Declared muscle bytes have no parsed source container",
        ));
    }
    if let Some(muscle) = &clip.muscle_clip {
        let data = &muscle.clip;
        if data.acl.is_some()
            || data.binding.as_ref().is_some_and(|b| !b.values.is_empty())
            || data.streamed.curve_count != 0
            || data.streamed.discrete_curve_count.is_some_and(|n| n != 0)
            || data.streamed.data.count != 0
            || !data.streamed.data.region.is_empty()
            || data.dense.frame_count != 0
            || data.dense.curve_count != 0
            || data.dense.samples.count != 0
            || !data.dense.samples.region.is_empty()
            || data.constant.values.count != 0
            || !data.constant.values.region.is_empty()
        {
            return Err(unsupported(
                "Nonempty streamed/dense/constant/ACL/muscle binding data: no numeric-region materialization or decoder",
            ));
        }
    }
    Ok(())
}
fn measure(clip: &AnimationClip) -> Result<RetainUsage> {
    ensure_ordinary(clip)?;
    for count in [
        clip.rotation_curves.len(),
        clip.position_curves.len(),
        clip.scale_curves.len(),
    ] {
        if count > 64 {
            return Err(budget("Source list exceeds64curves before retention"));
        }
    }
    let mut plan = RetainUsage {
        clips: 1,
        representation_bytes: size_of::<SourceClipKeys>() as u64,
        ..RetainUsage::default()
    };
    add_string(&mut plan, &clip.name)?;
    // Clip fingerprint is one owned64-byte metadata string. Per-curve digest
    // strings and all source names/paths are included in the SAME string cap.
    add_bytes(&mut plan, 64)?;
    for curve in &clip.rotation_curves {
        measure_curve::<4>(&mut plan, &curve.path, curve.curve.keyframes.len())?;
    }
    for curve in &clip.position_curves {
        measure_curve::<3>(&mut plan, &curve.path, curve.curve.keyframes.len())?;
    }
    for curve in &clip.scale_curves {
        measure_curve::<3>(&mut plan, &curve.path, curve.curve.keyframes.len())?;
    }
    Ok(plan)
}
fn add_bytes(plan: &mut RetainUsage, bytes: u64) -> Result<()> {
    plan.string_bytes = capped(plan.string_bytes, bytes, 64 * 1024, "planned strings")?;
    plan.representation_bytes = capped(
        plan.representation_bytes,
        bytes,
        2 * MIB,
        "planned representation",
    )?;
    Ok(())
}
fn add_string(plan: &mut RetainUsage, value: &str) -> Result<()> {
    if value.len() > 1024 {
        return Err(budget("Source clip name/path exceeds1KiB before clone"));
    }
    add_bytes(plan, value.len() as u64)
}
fn measure_curve<const N: usize>(plan: &mut RetainUsage, path: &str, keys: usize) -> Result<()> {
    if keys > 1024 {
        return Err(budget("Source curve exceeds1024keys before retention"));
    }
    plan.curves = capped(plan.curves, 1, 128, "planned curves")?;
    plan.keys = capped(plan.keys, keys as u64, 1024, "per-clip key count")?;
    add_string(plan, path)?;
    add_bytes(plan, 64)?;
    let slots = (size_of::<SourceCurve<N>>() + size_of::<CurveSummary>()) as u64;
    let key_slots = product(keys as u64, size_of::<SourceKey<N>>() as u64)?;
    plan.representation_bytes = capped(
        plan.representation_bytes,
        slots,
        2 * MIB,
        "planned curve slots",
    )?;
    plan.representation_bytes = capped(
        plan.representation_bytes,
        key_slots,
        2 * MIB,
        "planned key slots",
    )?;
    Ok(())
}
fn reserve<T>(count: usize) -> Result<Vec<T>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|e| budget(&format!("Cannot reserve bounded source-key result: {e}")))?;
    Ok(values)
}
fn copy_string(value: &str) -> Result<String> {
    let mut out = String::new();
    out.try_reserve_exact(value.len())
        .map_err(|e| budget(&format!("Cannot reserve bounded source string: {e}")))?;
    out.push_str(value);
    Ok(out)
}
trait Components<const N: usize>: Copy {
    fn bits(self) -> [u32; N];
}
impl Components<3> for Vector3 {
    fn bits(self) -> [u32; 3] {
        [self.x.to_bits(), self.y.to_bits(), self.z.to_bits()]
    }
}
impl Components<4> for Vector4 {
    fn bits(self) -> [u32; 4] {
        [
            self.x.to_bits(),
            self.y.to_bits(),
            self.z.to_bits(),
            self.w.to_bits(),
        ]
    }
}
fn project_curve<T: Components<N>, const N: usize>(
    source: &AnimationCurve<T>,
    path: &str,
    group: CurveGroup,
    ordinal: usize,
) -> Result<(SourceCurve<N>, CurveSummary)> {
    let mut keys = reserve(source.keyframes.len())?;
    for key in &source.keyframes {
        keys.push(SourceKey {
            time_bits: key.time.to_bits(),
            value_bits: key.value.bits(),
            in_slope_bits: key.in_slope.bits(),
            out_slope_bits: key.out_slope.bits(),
            weighted_mode: key.weighted_mode,
            in_weight_bits: key.in_weight.map(Components::bits),
            out_weight_bits: key.out_weight.map(Components::bits),
        });
    }
    let mut raw = SourceCurve {
        group,
        ordinal,
        path: copy_string(path)?,
        keys,
        pre_infinity: source.pre_infinity,
        post_infinity: source.post_infinity,
        rotation_order: source.rotation_order,
        digest: [0; 32],
    };
    raw.digest = curve_digest(&raw);
    let (diagnostics, weighted_modes) = diagnostics(&raw);
    let summary = CurveSummary {
        group,
        ordinal,
        dimensions: N,
        keys: raw.keys.len() as u64,
        pre_infinity: raw.pre_infinity,
        post_infinity: raw.post_infinity,
        rotation_order: raw.rotation_order,
        infinity_outside_inspection_range_0_through_5: !(0..=5).contains(&raw.pre_infinity)
            || !(0..=5).contains(&raw.post_infinity),
        rotation_order_outside_inspection_range_0_through_5: !(0..=5).contains(&raw.rotation_order),
        weighted_modes,
        diagnostics,
        fingerprint: hex(&raw.digest),
    };
    Ok((raw, summary))
}

fn diagnostics<const N: usize>(curve: &SourceCurve<N>) -> (CurveDiagnostics, WeightedModeSummary) {
    let mut out = CurveDiagnostics::default();
    let mut modes = WeightedModeSummary::default();
    let mut previous: Option<f32> = None;
    // Fixed4KiB scratch, not retained or source reordering. Sorting a copy of
    // finite time bits detects nonadjacent duplicates; signed zeros compare
    // equal numerically while both original bit patterns remain untouched.
    let mut times = [0_u32; 1024];
    let mut finite_times = 0;
    for key in &curve.keys {
        let time = f32::from_bits(key.time_bits);
        if time.is_finite() {
            if let Some(prev) = previous {
                out.reversed_time_transitions += u64::from(time < prev);
                out.equal_time_transitions += u64::from(time == prev);
            }
            times[finite_times] = if time == 0.0 { 0 } else { key.time_bits };
            finite_times += 1;
            previous = Some(time);
        } else {
            out.nonfinite_time_keys += 1;
            previous = None;
        }
        for bits in &key.value_bits {
            out.nonfinite_value_components += u64::from(!f32::from_bits(*bits).is_finite());
        }
        for bits in key.in_slope_bits.iter().chain(&key.out_slope_bits) {
            let value = f32::from_bits(*bits);
            out.nan_slope_components += u64::from(value.is_nan());
            out.positive_infinite_slope_components += u64::from(value == f32::INFINITY);
            out.negative_infinite_slope_components += u64::from(value == f32::NEG_INFINITY);
            out.max_finite_slope_components += u64::from(value.abs() == f32::MAX);
        }
        match key.weighted_mode {
            None => modes.absent += 1,
            Some(mode) if (0..=3).contains(&mode) => modes.counts_0_through_3[mode as usize] += 1,
            _ => modes.outside_0_through_3 += 1,
        }
        modes.in_weight_absent += u64::from(key.in_weight_bits.is_none());
        modes.out_weight_absent += u64::from(key.out_weight_bits.is_none());
        let fields = usize::from(key.weighted_mode.is_some())
            + usize::from(key.in_weight_bits.is_some())
            + usize::from(key.out_weight_bits.is_some());
        out.partial_weighted_fields_keys += u64::from(fields != 0 && fields != 3);
        for weight in key.in_weight_bits.iter().chain(&key.out_weight_bits) {
            for bits in weight {
                let value = f32::from_bits(*bits);
                out.nonfinite_weight_components += u64::from(!value.is_finite());
                out.out_of_unit_range_weight_components +=
                    u64::from(value.is_finite() && !(0.0..=1.0).contains(&value));
            }
        }
        if matches!(curve.group, CurveGroup::Quaternion)
            && key
                .value_bits
                .iter()
                .all(|bits| f32::from_bits(*bits).is_finite())
        {
            let norm = key
                .value_bits
                .iter()
                .map(|bits| f64::from(f32::from_bits(*bits)).powi(2))
                .sum::<f64>();
            out.zero_quaternion_keys += u64::from(norm == 0.0);
            out.nonunit_quaternion_keys +=
                u64::from((norm - 1.0).abs() > NORM_SQUARED_WARNING_TOLERANCE);
            out.quaternion_norm_squared_minimum = Some(
                out.quaternion_norm_squared_minimum
                    .map_or(norm, |n| n.min(norm)),
            );
            out.quaternion_norm_squared_maximum = Some(
                out.quaternion_norm_squared_maximum
                    .map_or(norm, |n| n.max(norm)),
            );
        }
    }
    times[..finite_times].sort_unstable();
    out.duplicate_finite_time_keys = times[..finite_times]
        .windows(2)
        .filter(|pair| pair[0] == pair[1])
        .count() as u64;
    (out, modes)
}

fn group_tag(group: CurveGroup) -> u8 {
    match group {
        CurveGroup::Quaternion => 1,
        CurveGroup::Position => 2,
        CurveGroup::Scale => 3,
    }
}
fn frame(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}
fn hash_bits<const N: usize>(hash: &mut Sha256, bits: &[u32; N]) {
    for value in bits {
        hash.update(value.to_le_bytes());
    }
}
fn hash_optional_bits<const N: usize>(hash: &mut Sha256, value: Option<&[u32; N]>) {
    hash.update([u8::from(value.is_some())]);
    if let Some(bits) = value {
        hash_bits(hash, bits);
    }
}
// Curve framing: domain, groupu8,dimensionsu64,ordinalu64,path(u64byteLen+UTF8),
// pre/post/rotationi32LE,keyCountu64; each keyordinalu64,timeu32LE,value/in/out
// componentu32LE, modepresenceu8+[i32LE], in/outweightpresenceu8+[componentbits].
// Clip framing: separate domain,pathIdi64LE,nameframe,3flagsu8,samplebitsu32LE,
// wrapi32LE,musclepresenceu8,eventcountu64; groups in Q/P/S source order with
// groupu8,countu64, then each sourceordinalu64+raw32-byte curve digest. No
// platform memory layout, decimal floats, sorted keys or omitted presence tags.
fn curve_digest<const N: usize>(curve: &SourceCurve<N>) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(CURVE_DOMAIN);
    hash.update([group_tag(curve.group)]);
    hash.update((N as u64).to_le_bytes());
    hash.update((curve.ordinal as u64).to_le_bytes());
    frame(&mut hash, curve.path.as_bytes());
    for mode in [
        curve.pre_infinity,
        curve.post_infinity,
        curve.rotation_order,
    ] {
        hash.update(mode.to_le_bytes());
    }
    hash.update((curve.keys.len() as u64).to_le_bytes());
    for (ordinal, key) in curve.keys.iter().enumerate() {
        hash.update((ordinal as u64).to_le_bytes());
        hash.update(key.time_bits.to_le_bytes());
        hash_bits(&mut hash, &key.value_bits);
        hash_bits(&mut hash, &key.in_slope_bits);
        hash_bits(&mut hash, &key.out_slope_bits);
        hash.update([u8::from(key.weighted_mode.is_some())]);
        if let Some(mode) = key.weighted_mode {
            hash.update(mode.to_le_bytes());
        }
        hash_optional_bits(&mut hash, key.in_weight_bits.as_ref());
        hash_optional_bits(&mut hash, key.out_weight_bits.as_ref());
    }
    hash.finalize().into()
}
fn hash_group<const N: usize>(hash: &mut Sha256, group: CurveGroup, curves: &[SourceCurve<N>]) {
    hash.update([group_tag(group)]);
    hash.update((curves.len() as u64).to_le_bytes());
    for curve in curves {
        hash.update((curve.ordinal as u64).to_le_bytes());
        hash.update(curve.digest);
    }
}
fn clip_digest(clip: &SourceClipKeys) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(CLIP_DOMAIN);
    hash.update(clip.path_id.to_le_bytes());
    frame(&mut hash, clip.name.as_bytes());
    let s = &clip.summary;
    hash.update([
        u8::from(s.legacy),
        u8::from(s.compressed),
        u8::from(s.high_quality_curve),
    ]);
    hash.update(s.sample_rate_bits.to_le_bytes());
    hash.update(s.wrap_mode.to_le_bytes());
    hash.update([u8::from(s.muscle_container_present)]);
    hash.update(s.events_not_captured.to_le_bytes());
    hash_group(&mut hash, CurveGroup::Quaternion, &clip.quaternion);
    hash_group(&mut hash, CurveGroup::Position, &clip.position);
    hash_group(&mut hash, CurveGroup::Scale, &clip.scale);
    hash.finalize().into()
}
fn hex(digest: &[u8; 32]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut result = String::with_capacity(64);
    for byte in digest {
        result.push(char::from(DIGITS[usize::from(byte >> 4)]));
        result.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    result
}

#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod tests;
