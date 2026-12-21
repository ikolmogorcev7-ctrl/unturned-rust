//! CONTENT-012 authored resident Float32/UInt32 N2/N4 influence projection.
//! Called ONLY after the existing immutable raw/layout/hash/exact-pin gate and
//! public read_mesh_geometry on that same object. This is not a decoder.
//!
//! Pinned MIT unity-rs-core0.6.3 mesh.rs: MeshBoneWeight::default (116..122)
//! initializes four zero slots; VertexData::decode_skin/decode_skin_vertex
//! (1877..1946) directly copies authored channel components into that prefix.
//! The weight1 synthesis branch requires missing weights and index dimension1;
//! it is explicitly excluded below. Float32/UInt32 component readers copy LE
//! source values without normalization or slot reorder (1989..2055).
use super::{GeometryError, GeometryResult};
use crate::bundle::character::raw_mesh::{RawChannel, RawMeshEvidence, RawStream};
use serde::Serialize;
use unity_rs_core::mesh::Mesh;

const MAX_VERTICES: usize = 50_000;
const MAX_BINDS: usize = 256;
const MAX_COMPONENTS: usize = 4;
const MAX_PAIRS: usize = MAX_VERTICES * MAX_COMPONENTS;
const MAX_NUMERIC: usize = MAX_PAIRS * 8;
const SUM_TOLERANCE: f64 = 1e-4;

/// No Serialize/Deserialize, public mutable fields, interior mutability or Clone.
/// Indices remain SOURCE renderer palette slots, not graph/native bone indices.
pub struct AuthoredInfluences {
    vertex_count: usize,
    dimension: usize,
    weight_bits: Vec<u32>,
    indices: Vec<u32>,
    metadata: InfluenceMetadata,
}
impl AuthoredInfluences {
    pub fn vertex_count(&self) -> usize {
        self.vertex_count
    }
    pub fn dimension(&self) -> usize {
        self.dimension
    }
    pub fn weight_bits(&self) -> &[u32] {
        &self.weight_bits
    }
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }
    pub fn numeric_bytes(&self) -> u64 {
        self.metadata.numeric_bytes as u64
    }
    pub fn metadata(&self) -> &InfluenceMetadata {
        &self.metadata
    }
}
impl std::fmt::Debug for AuthoredInfluences {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("AuthoredInfluences")
            .field("metadata", &self.metadata)
            .finish_non_exhaustive()
    }
}

/// Bounded metadata only. Numeric arrays are deliberately absent.
#[derive(Clone, Debug, Serialize)]
pub struct InfluenceMetadata {
    pub status: &'static str,
    pub vertex_count: usize,
    pub dimension: usize,
    pub weight_scalar_count: usize,
    pub index_scalar_count: usize,
    pub numeric_bytes: usize,
    pub excluded_padding_weight_count: usize,
    pub excluded_padding_index_count: usize,
    /// Old fixed4 decoder result existed concurrently during this projection;
    /// this is a logical buffer size, not allocator capacity or process RSS.
    pub decoded_fixed4_transient_bytes: usize,
    pub weight_sum_tolerance: f64,
    pub minimum_weight_sum: f64,
    pub maximum_weight_sum: f64,
    pub maximum_sum_error: f64,
    pub duplicate_palette_slot_vertices: usize,
    pub weight_channel: RawChannel,
    pub index_channel: RawChannel,
    pub skin_stream: RawStream,
}

/// Root must charge the shared two-mesh retention budget BEFORE this call.
/// Own per-mesh caps/products, complete values and N2 padding are validated
/// before reserve or take(). On validation failure Mesh.skin is untouched.
pub(super) fn retain_influences(
    mesh: &mut Mesh,
    raw: &RawMeshEvidence,
) -> GeometryResult<AuthoredInfluences> {
    let profile = admitted_profile(raw)?;
    let vertices = usize::try_from(raw.vertex_count).map_err(|_| {
        GeometryError::Budget("C012 influence vertex count does not fit usize".into())
    })?;
    if vertices == 0 || vertices > MAX_VERTICES || mesh.vertices.len() > MAX_VERTICES {
        return Err(GeometryError::Budget(
            "C012 influence per-mesh vertex cap before allocation".into(),
        ));
    }
    if mesh.vertices.len() != vertices || mesh.bind_poses.len() != profile.bind_count {
        return Err(GeometryError::Invalid(
            "C012 decoded vertex/bind counts differ from admitted raw influence proof".into(),
        ));
    }
    let skin = mesh.skin.as_ref().ok_or_else(|| {
        GeometryError::Invalid(
            "C012 decoded Mesh.skin missing despite both admitted source channels".into(),
        )
    })?;
    if skin.len() != vertices {
        return Err(GeometryError::Invalid(
            "C012 decoded fixed4 record count differs from source vertices".into(),
        ));
    }
    let pairs = vertices
        .checked_mul(profile.dimension)
        .filter(|n| *n <= MAX_PAIRS)
        .ok_or_else(|| {
            GeometryError::Budget(
                "C012 authored influence V*N pair cap/overflow before allocation".into(),
            )
        })?;
    let numeric_bytes = pairs
        .checked_mul(8)
        .filter(|n| *n <= MAX_NUMERIC)
        .ok_or_else(|| {
            GeometryError::Budget(
                "C012 authored influence numeric byte cap/overflow before allocation".into(),
            )
        })?;
    if raw.skin.weight_value_count != pairs as u64 || raw.skin.index_value_count != pairs as u64 {
        return Err(GeometryError::Invalid(
            "C012 raw influence scalar counts do not equal V*N".into(),
        ));
    }
    let padding = vertices
        .checked_mul(4 - profile.dimension)
        .ok_or_else(|| GeometryError::Budget("C012 excluded padding count overflow".into()))?;
    let fixed4_bytes = vertices
        .checked_mul(std::mem::size_of::<unity_rs_core::mesh::MeshBoneWeight>())
        .ok_or_else(|| GeometryError::Budget("C012 fixed4 transient count overflow".into()))?;
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    let mut maximum_error = 0_f64;
    let mut duplicates = 0;
    // Validate every record BEFORE allocating projected arrays. No sorting,
    // merging, normalization, clamping, sentinel allowance or synthesis.
    for (vertex, record) in skin.iter().enumerate() {
        let mut sum = 0_f64;
        let mut duplicate = false;
        for slot in 0..profile.dimension {
            let weight = record.weights[slot];
            if !weight.is_finite() || !(0.0..=1.0).contains(&weight) {
                return Err(GeometryError::Invalid(format!(
                    "C012 authored influence weight is nonfinite/out-of-range at vertex{vertex} slot{slot}; no repair",
                )));
            }
            if u64::from(record.bone_indices[slot]) >= raw.bind_pose_count {
                return Err(GeometryError::Invalid(format!(
                    "C012 authored source palette index exceeds bind count at vertex{vertex} slot{slot}, including zero-weight slots",
                )));
            }
            duplicate |= record.bone_indices[..slot].contains(&record.bone_indices[slot]);
            sum += f64::from(weight);
        }
        if profile.dimension == 2
            && (record.weights[2..].iter().any(|w| w.to_bits() != 0)
                || record.bone_indices[2..].iter().any(|index| *index != 0))
        {
            return Err(GeometryError::Invalid(format!(
                "C012 N2 omitted decoded slots are not canonical +0 weight bits/index0 at vertex{vertex}; not authored4",
            )));
        }
        if sum == 0.0 {
            return Err(GeometryError::Invalid(format!(
                "C012 influence-domain zero first-N weight sum at vertex{vertex}; this is not the C009 raw-preflight sum gate",
            )));
        }
        let error = (sum - 1.0).abs();
        if !sum.is_finite() || error > SUM_TOLERANCE {
            return Err(GeometryError::Invalid(format!(
                "C012 influence-domain nonunit first-N weight sum at vertex{vertex}; abs(sum-1)>1e-4; no normalization",
            )));
        }
        minimum = minimum.min(sum);
        maximum = maximum.max(sum);
        maximum_error = maximum_error.max(error);
        duplicates += usize::from(duplicate);
    }
    let mut weights = Vec::new();
    let mut indices = Vec::new();
    weights
        .try_reserve_exact(pairs)
        .map_err(|e| GeometryError::Budget(format!("C012 authored weight allocation: {e}")))?;
    indices
        .try_reserve_exact(pairs)
        .map_err(|e| GeometryError::Budget(format!("C012 authored index allocation: {e}")))?;
    // All fallible validation and both reservations precede ownership change.
    let skin = mesh.skin.take().ok_or_else(|| {
        GeometryError::Invalid("C012 influence ownership unexpectedly absent".into())
    })?;
    for record in &skin {
        weights.extend(
            record.weights[..profile.dimension]
                .iter()
                .map(|weight| weight.to_bits()),
        );
        indices.extend_from_slice(&record.bone_indices[..profile.dimension]);
    }
    drop(skin);
    Ok(AuthoredInfluences {
        vertex_count: vertices,
        dimension: profile.dimension,
        weight_bits: weights,
        indices,
        metadata: InfluenceMetadata {
            status: "authored_components_verified_source_only",
            vertex_count: vertices,
            dimension: profile.dimension,
            weight_scalar_count: pairs,
            index_scalar_count: pairs,
            numeric_bytes,
            excluded_padding_weight_count: padding,
            excluded_padding_index_count: padding,
            decoded_fixed4_transient_bytes: fixed4_bytes,
            weight_sum_tolerance: SUM_TOLERANCE,
            minimum_weight_sum: minimum,
            maximum_weight_sum: maximum,
            maximum_sum_error: maximum_error,
            duplicate_palette_slot_vertices: duplicates,
            weight_channel: profile.weights.clone(),
            index_channel: profile.indices.clone(),
            skin_stream: profile.stream.clone(),
        },
    })
}

struct Profile<'a> {
    dimension: usize,
    bind_count: usize,
    weights: &'a RawChannel,
    indices: &'a RawChannel,
    stream: &'a RawStream,
}
fn admitted_profile(raw: &RawMeshEvidence) -> GeometryResult<Profile<'_>> {
    if raw.channels.len() > 16
        || raw.streams.len() > 16
        || raw.packed.len() > 10
        || raw.bind_pose_count > 256
        || raw.vertex_count == 0
        || u64::from(raw.vertex_count) > MAX_VERTICES as u64
    {
        return Err(GeometryError::Budget(
            "C012 influence descriptor/bind cap before inspection".into(),
        ));
    }
    if raw.mesh_compression != 0
        || raw.skin.legacy_skin_serialized
        || raw.variable_bone_weight_count != 0
        || raw.stream_size != 0
        || raw.stream_offset != 0
        || !raw.stream_path.is_empty()
        || raw.uv_info != 0
        || raw
            .packed
            .iter()
            .any(|packet| packet.item_count != 0 || packet.data_bytes != 0)
        || raw.blend_shapes.vertices != 0
        || raw.blend_shapes.frames != 0
        || raw.blend_shapes.channels != 0
        || raw.blend_shapes.full_weights != 0
    {
        return Err(GeometryError::Unsupported("C012 authored influences require resident uncompressed fixed channels without legacy/variable/packed/streamed/blend-shape routes".into()));
    }
    if !raw.skin.weights_present || !raw.skin.indices_present {
        return Err(GeometryError::Unsupported("C012 missing raw weight/index channel; index-only weight1 synthesis is not authored influence admission".into()));
    }
    let weights = raw
        .channels
        .get(12)
        .ok_or_else(|| GeometryError::Unsupported("C012 raw weight descriptor12 missing".into()))?;
    let indices = raw
        .channels
        .get(13)
        .ok_or_else(|| GeometryError::Unsupported("C012 raw index descriptor13 missing".into()))?;
    if weights.ordinal != 12 || indices.ordinal != 13 {
        return Err(GeometryError::Invalid(
            "C012 influence descriptor ordinals differ from source channel array".into(),
        ));
    }
    if !matches!(weights.dimension, 2 | 4)
        || weights.dimension != indices.dimension
        || weights.dimension_raw != weights.dimension
        || indices.dimension_raw != indices.dimension
        || weights.format != 0
        || indices.format != 10
    {
        return Err(GeometryError::Unsupported("C012 authored influences require equal N2/N4, high dimension bits0, Float32 weights and UInt32 indices".into()));
    }
    if raw.skin.weight_dimension_raw != Some(weights.dimension_raw)
        || raw.skin.index_dimension_raw != Some(indices.dimension_raw)
        || raw.skin.weight_components != Some(weights.dimension)
        || raw.skin.index_components != Some(indices.dimension)
    {
        return Err(GeometryError::Invalid(
            "C012 raw influence presence/dimension summaries disagree with channel descriptors"
                .into(),
        ));
    }
    let dimension = usize::from(weights.dimension);
    if weights.stream != 2
        || indices.stream != 2
        || weights.offset != 0
        || usize::from(indices.offset) != dimension * 4
    {
        return Err(GeometryError::Unsupported(
            "C012 authored influence stream/offset outside admitted interleaved skin profile"
                .into(),
        ));
    }
    let stream = raw
        .streams
        .get(2)
        .ok_or_else(|| GeometryError::Invalid("C012 source skin stream2 missing".into()))?;
    if stream.ordinal != 2 || stream.stride != (dimension * 8) as u64 {
        return Err(GeometryError::Unsupported(
            "C012 authored influence stream ordinal/stride outside admitted N2/N4 profile".into(),
        ));
    }
    if raw.resident_vertex_bytes == 0 || raw.resident_vertex_bytes > 4 * 1024 * 1024 {
        return Err(GeometryError::Budget(
            "C012 resident influence byte cap before projection".into(),
        ));
    }
    let stream_end = stream
        .stride
        .checked_mul(u64::from(raw.vertex_count))
        .and_then(|bytes| stream.offset.checked_add(bytes))
        .ok_or_else(|| GeometryError::Invalid("C012 resident skin span overflow".into()))?;
    if stream_end > raw.resident_vertex_bytes {
        return Err(GeometryError::Invalid(
            "C012 resident skin stream exceeds validated source storage".into(),
        ));
    }
    let bind_count = usize::try_from(raw.bind_pose_count)
        .map_err(|_| GeometryError::Budget("C012 influence bind count overflow".into()))?;
    if bind_count == 0 || bind_count > MAX_BINDS {
        return Err(GeometryError::Invalid(
            "C012 authored influence palette requires1..256 source binds".into(),
        ));
    }
    Ok(Profile {
        dimension,
        bind_count,
        weights,
        indices,
        stream,
    })
}

#[cfg(test)]
mod tests;
