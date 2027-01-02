//! CONTENT-012 resident attributes after the unchanged source/hash/pin gate.
//! No decoder, normalization, coordinate/UV conversion or attribute fallback.
//! unity-rs-core0.6.3 mesh.rs: MeshVertexAttribute/Channels/Geometry145..177,
//! read_mesh_geometry220..226, validate_mesh_geometry897..932,
//! plan_extra_channels1776..1814 and decode_attribute1817..1842.
use super::{GeometryError, GeometryResult};
use crate::bundle::character::raw_mesh::{RawChannel, RawMeshEvidence};
use serde::Serialize;
use unity_rs_core::mesh::{MeshGeometry, MeshVertexAttribute};

const MAX_VERTICES: usize = 50_000;
const MAX_NUMERIC: u64 = 8 * 1024 * 1024;
const DIRECTION_TOLERANCE: f64 = 1e-4;
#[derive(Clone, Copy)]
struct Profile {
    channel: usize,
    format: u8,
    dimension: u8,
    stream: u8,
    offset: u8,
}
const PROFILES: [Profile; 5] = [
    Profile {
        channel: 0,
        format: 0,
        dimension: 3,
        stream: 0,
        offset: 0,
    },
    Profile {
        channel: 1,
        format: 0,
        dimension: 3,
        stream: 0,
        offset: 12,
    },
    Profile {
        channel: 2,
        format: 0,
        dimension: 4,
        stream: 0,
        offset: 24,
    },
    Profile {
        channel: 3,
        format: 2,
        dimension: 4,
        stream: 1,
        offset: 0,
    },
    Profile {
        channel: 4,
        format: 0,
        dimension: 2,
        stream: 1,
        offset: 4,
    },
];

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct SourceDescriptor {
    pub ordinal: usize,
    pub stream: u8,
    pub offset: u8,
    pub format: u8,
    pub dimension_raw: u8,
    pub dimension: u8,
}
impl From<&RawChannel> for SourceDescriptor {
    fn from(c: &RawChannel) -> Self {
        Self {
            ordinal: c.ordinal,
            stream: c.stream,
            offset: c.offset,
            format: c.format,
            dimension_raw: c.dimension_raw,
            dimension: c.dimension,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AttributePresence {
    MissingDescriptor,
    DeclaredAbsent,
    Present,
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DecodedRepresentation {
    /// Direct resident Float32 component decoding; source order/bits preserved.
    SourceFloat32,
    /// Public UNorm8 format decoding. These f32 values are NOT original bytes;
    /// no gamma, colour-space conversion or default alpha is applied here.
    Unorm8DecodedF32NotSourceBytes,
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct AttributeMetadata {
    pub channel: usize,
    pub source: Option<SourceDescriptor>,
    pub presence: AttributePresence,
    pub decoded_dimension: Option<usize>,
    pub scalar_values: u64,
    pub decoded_representation: Option<DecodedRepresentation>,
}
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
pub struct DirectionDiagnostics {
    pub zero_length_records: u64,
    pub nonunit_records: u64,
    pub norm_squared_minimum: Option<f64>,
    pub norm_squared_maximum: Option<f64>,
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct AttributeDiagnostics {
    pub normals: DirectionDiagnostics,
    pub tangent_xyz: DirectionDiagnostics,
    pub unusual_tangent_w_records: u64,
    pub squared_norm_warning_tolerance: f64,
    pub normalization_applied: bool,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct AttributePlan {
    pub vertices: u64,
    pub scalar_values: u64,
    pub numeric_bytes: u64,
    pub legacy_uv0_bytes: u64,
    pub metadata: [AttributeMetadata; 12],
    pub diagnostics: AttributeDiagnostics,
}

/// Immutable owned decoded components. No raw serialization or full clone.
pub struct RetainedAttribute {
    dimension: usize,
    values: Vec<f32>,
    source: SourceDescriptor,
    representation: DecodedRepresentation,
}
impl RetainedAttribute {
    pub fn dimension(&self) -> usize {
        self.dimension
    }
    pub fn values(&self) -> &[f32] {
        &self.values
    }
    pub fn source(&self) -> &SourceDescriptor {
        &self.source
    }
    pub fn representation(&self) -> DecodedRepresentation {
        self.representation
    }
}
impl PartialEq for RetainedAttribute {
    fn eq(&self, other: &Self) -> bool {
        self.dimension == other.dimension
            && self.source == other.source
            && self.representation == other.representation
            && bits_equal(&self.values, &other.values)
    }
}
impl Eq for RetainedAttribute {}
impl std::fmt::Debug for RetainedAttribute {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("RetainedAttribute")
            .field("dimension", &self.dimension)
            .field("scalars", &self.values.len())
            .field("source", &self.source)
            .field("representation", &self.representation)
            .finish()
    }
}

pub struct RetainedAttributes {
    positions: Vec<[f32; 3]>,
    normals: Option<Vec<[f32; 3]>>,
    tangents: Option<RetainedAttribute>,
    colors: Option<RetainedAttribute>,
    uvs: [Option<RetainedAttribute>; 8],
    plan: AttributePlan,
}
impl RetainedAttributes {
    pub fn positions(&self) -> &[[f32; 3]] {
        &self.positions
    }
    pub fn normals(&self) -> Option<&[[f32; 3]]> {
        self.normals.as_deref()
    }
    pub fn tangents(&self) -> Option<&RetainedAttribute> {
        self.tangents.as_ref()
    }
    pub fn colors(&self) -> Option<&RetainedAttribute> {
        self.colors.as_ref()
    }
    pub fn uv(&self, index: usize) -> Option<&RetainedAttribute> {
        self.uvs.get(index).and_then(Option::as_ref)
    }
    pub fn uvs(&self) -> &[Option<RetainedAttribute>; 8] {
        &self.uvs
    }
    pub fn numeric_bytes(&self) -> u64 {
        self.plan.numeric_bytes
    }
    pub fn metadata(&self) -> &[AttributeMetadata; 12] {
        &self.plan.metadata
    }
    pub fn diagnostics(&self) -> &AttributeDiagnostics {
        &self.plan.diagnostics
    }
}
impl PartialEq for RetainedAttributes {
    fn eq(&self, other: &Self) -> bool {
        let normals_equal = match (&self.normals, &other.normals) {
            (Some(a), Some(b)) => records_equal(a, b),
            (None, None) => true,
            _ => false,
        };
        records_equal(&self.positions, &other.positions)
            && normals_equal
            && self.tangents == other.tangents
            && self.colors == other.colors
            && self.uvs == other.uvs
            && self.plan.metadata == other.plan.metadata
    }
}
impl Eq for RetainedAttributes {}
impl std::fmt::Debug for RetainedAttributes {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("RetainedAttributes")
            .field("plan", &self.plan)
            .finish_non_exhaustive()
    }
}

/// Pure pre-retention plan. Caller charges the shared two-mesh budget before
/// ownership transfer. This function neither authorizes a decoder nor clones.
pub fn validate_attributes(
    geometry: &MeshGeometry,
    raw: &RawMeshEvidence,
) -> GeometryResult<AttributePlan> {
    let vertices = geometry.mesh.vertices.len();
    if vertices > MAX_VERTICES || raw.channels.len() > 16 {
        return Err(budget("Attribute vertex/channel count cap before scans"));
    }
    if vertices == 0 {
        return Err(unsupported(
            "Empty geometry has no usable source position attribute",
        ));
    }
    if u64::from(raw.vertex_count) != vertices as u64 {
        return Err(invalid(
            "Decoded position count differs from raw source vertex count",
        ));
    }
    for (ordinal, c) in raw.channels.iter().enumerate() {
        if c.ordinal != ordinal || c.dimension != c.dimension_raw & 15 {
            return Err(invalid("Raw channel ordinal/dimension fields disagree"));
        }
        if c.dimension_raw & 0xf0 != 0 {
            return Err(unsupported(
                "Unverified raw attribute/skin dimension high bits; not masked",
            ));
        }
        if ordinal >= 14 && c.dimension != 0 {
            return Err(unsupported(
                "Unknown present channel beyond the confirmed source profile",
            ));
        }
    }
    if raw.mesh_compression != 0
        || raw.uv_info != 0
        || raw
            .packed
            .iter()
            .any(|p| p.item_count != 0 || p.data_bytes != 0)
        || raw.stream_offset != 0
        || raw.stream_size != 0
        || !raw.stream_path.is_empty()
    {
        return Err(unsupported(
            "Attributes require confirmed resident/uncompressed data with empty packed/streamed payloads",
        ));
    }
    let mut metadata = std::array::from_fn(|channel| absent_metadata(raw, channel));
    metadata[0] = required(raw, PROFILES[0], vertices)?;
    metadata[1] = base_optional(raw, PROFILES[1], geometry.mesh.normals.as_deref(), vertices)?;
    metadata[2] = extra(
        raw,
        PROFILES[2],
        geometry.channels.tangents.as_ref(),
        vertices,
    )?;
    metadata[3] = extra(
        raw,
        PROFILES[3],
        geometry.channels.colors.as_ref(),
        vertices,
    )?;
    metadata[4] = extra(
        raw,
        PROFILES[4],
        geometry.channels.uvs[0].as_ref(),
        vertices,
    )?;
    for (uv, attribute) in geometry.channels.uvs.iter().enumerate().skip(1) {
        if attribute.is_some() || raw.channels.get(4 + uv).is_some_and(|c| c.dimension != 0) {
            return Err(unsupported(
                "UV1..7 are outside the initial exact source profile; no channel discarded",
            ));
        }
    }
    let mut scalar_values = 0_u64;
    for field in &metadata {
        scalar_values = add(scalar_values, field.scalar_values)?;
    }
    let numeric_bytes = mul(scalar_values, 4)?;
    if numeric_bytes > MAX_NUMERIC {
        return Err(budget(
            "Attribute numeric representation exceeds8MiB before retention",
        ));
    }
    let legacy_uv0_bytes = validate_legacy_uv0(geometry, vertices)?;
    // Length/product/profile checks precede every value scan. Zero/nonunit
    // directions and unusual finite w are evidence, not repaired directions.
    for position in &geometry.mesh.vertices {
        finite(position, "position")?;
    }
    let mut normals = DirectionDiagnostics::default();
    if let Some(values) = &geometry.mesh.normals {
        for value in values {
            finite(value, "normal")?;
            direction(value, &mut normals);
        }
    }
    let mut tangent_xyz = DirectionDiagnostics::default();
    let mut unusual_tangent_w_records = 0;
    if let Some(values) = &geometry.channels.tangents {
        finite(&values.values, "tangent")?;
        for value in values.values.as_chunks::<4>().0 {
            direction(&value[..3], &mut tangent_xyz);
            unusual_tangent_w_records += u64::from(value[3] != -1.0 && value[3] != 1.0);
        }
    }
    if let Some(values) = &geometry.channels.colors {
        finite(&values.values, "decoded UNorm8 color")?;
        if values.values.iter().any(|v| !(0.0..=1.0).contains(v)) {
            return Err(invalid(
                "Decoded UNorm8 color outside unit range; no clamp applied",
            ));
        }
    }
    if let Some(values) = &geometry.channels.uvs[0] {
        finite(&values.values, "UV0")?;
    }
    Ok(AttributePlan {
        vertices: vertices as u64,
        scalar_values,
        numeric_bytes,
        legacy_uv0_bytes,
        metadata,
        diagnostics: AttributeDiagnostics {
            normals,
            tangent_xyz,
            unusual_tangent_w_records,
            squared_norm_warning_tolerance: DIRECTION_TOLERANCE,
            normalization_applied: false,
        },
    })
}

/// Validate fully before moving ANY array. UV0's full-dimensional extra channel
/// is authoritative; its verified legacy Vec2 duplicate is explicitly dropped.
/// The caller computes the accepted legacy geometry digest BEFORE this function.
pub fn retain_attributes(
    geometry: &mut MeshGeometry,
    raw: &RawMeshEvidence,
) -> GeometryResult<RetainedAttributes> {
    let plan = validate_attributes(geometry, raw)?;
    let positions = std::mem::take(&mut geometry.mesh.vertices);
    let normals = geometry.mesh.normals.take();
    let tangents = geometry
        .channels
        .tangents
        .take()
        .map(|attribute| take_attribute(attribute, plan.metadata[2]));
    let colors = geometry
        .channels
        .colors
        .take()
        .map(|attribute| take_attribute(attribute, plan.metadata[3]));
    let uvs = std::array::from_fn(|index| {
        geometry.channels.uvs[index]
            .take()
            .map(|attribute| take_attribute(attribute, plan.metadata[4 + index]))
    });
    drop(geometry.mesh.uv0.take());
    Ok(RetainedAttributes {
        positions,
        normals,
        tangents,
        colors,
        uvs,
        plan,
    })
}
fn take_attribute(
    attribute: MeshVertexAttribute,
    metadata: AttributeMetadata,
) -> RetainedAttribute {
    // Non-exhaustive public structs are only consumed through their public
    // fields. Source presence/representation were established before any take.
    RetainedAttribute {
        dimension: attribute.dimension,
        values: attribute.values,
        source: metadata
            .source
            .expect("validated present source descriptor"),
        representation: metadata
            .decoded_representation
            .expect("validated decoded representation"),
    }
}

fn absent_metadata(raw: &RawMeshEvidence, channel: usize) -> AttributeMetadata {
    AttributeMetadata {
        channel,
        source: raw.channels.get(channel).map(SourceDescriptor::from),
        presence: if raw.channels.get(channel).is_some() {
            AttributePresence::DeclaredAbsent
        } else {
            AttributePresence::MissingDescriptor
        },
        decoded_dimension: None,
        scalar_values: 0,
        decoded_representation: None,
    }
}
fn required(
    raw: &RawMeshEvidence,
    profile: Profile,
    vertices: usize,
) -> GeometryResult<AttributeMetadata> {
    let source = raw
        .channels
        .get(profile.channel)
        .filter(|c| c.dimension != 0)
        .ok_or_else(|| invalid("Required source attribute descriptor is missing/absent"))?;
    if (
        source.format,
        source.dimension,
        source.stream,
        source.offset,
    ) != (
        profile.format,
        profile.dimension,
        profile.stream,
        profile.offset,
    ) {
        return Err(unsupported(
            "Unverified source attribute format/dimension/stream/offset; no component/default conversion",
        ));
    }
    Ok(AttributeMetadata {
        channel: profile.channel,
        source: Some(SourceDescriptor::from(source)),
        presence: AttributePresence::Present,
        decoded_dimension: Some(usize::from(profile.dimension)),
        scalar_values: mul(vertices as u64, u64::from(profile.dimension))?,
        decoded_representation: Some(if profile.format == 2 {
            DecodedRepresentation::Unorm8DecodedF32NotSourceBytes
        } else {
            DecodedRepresentation::SourceFloat32
        }),
    })
}
fn base_optional(
    raw: &RawMeshEvidence,
    profile: Profile,
    values: Option<&[[f32; 3]]>,
    vertices: usize,
) -> GeometryResult<AttributeMetadata> {
    let source_present = raw
        .channels
        .get(profile.channel)
        .is_some_and(|c| c.dimension != 0);
    if source_present != values.is_some() {
        return Err(invalid("Raw/decoded normal presence differs; no fallback"));
    }
    if let Some(values) = values {
        if values.len() != vertices {
            return Err(invalid("Decoded normal length differs from vertex count"));
        }
        required(raw, profile, vertices)
    } else {
        Ok(absent_metadata(raw, profile.channel))
    }
}
fn extra(
    raw: &RawMeshEvidence,
    profile: Profile,
    values: Option<&MeshVertexAttribute>,
    vertices: usize,
) -> GeometryResult<AttributeMetadata> {
    let source_present = raw
        .channels
        .get(profile.channel)
        .is_some_and(|c| c.dimension != 0);
    if source_present != values.is_some() {
        return Err(invalid(
            "Raw/decoded extra attribute presence differs; no fallback",
        ));
    }
    let Some(values) = values else {
        return Ok(absent_metadata(raw, profile.channel));
    };
    let meta = required(raw, profile, vertices)?;
    if values.dimension != usize::from(profile.dimension)
        || values.values.len() as u64 != meta.scalar_values
    {
        return Err(invalid(
            "Decoded attribute dimension/length differs from source V*dimension",
        ));
    }
    Ok(meta)
}
fn validate_legacy_uv0(geometry: &MeshGeometry, vertices: usize) -> GeometryResult<u64> {
    match (&geometry.channels.uvs[0], &geometry.mesh.uv0) {
        (None, None) => Ok(0),
        (Some(full), Some(legacy)) => {
            if legacy.len() != vertices {
                return Err(invalid("Legacy UV0 duplicate has wrong vertex count"));
            }
            for (record, legacy) in full.values.as_chunks::<2>().0.iter().zip(legacy) {
                if record[0].to_bits() != legacy[0].to_bits()
                    || record[1].to_bits() != legacy[1].to_bits()
                {
                    return Err(invalid(
                        "Legacy UV0 projection differs in bits from authoritative full source channel",
                    ));
                }
            }
            mul(vertices as u64, 8)
        }
        _ => Err(invalid(
            "Legacy/full-dimensional UV0 presence differs; no fallback",
        )),
    }
}
fn finite(values: &[f32], field: &str) -> GeometryResult<()> {
    if values.iter().any(|v| !v.is_finite()) {
        return Err(invalid(&format!("Nonfinite source {field}; no repair")));
    }
    Ok(())
}
fn direction(value: &[f32], out: &mut DirectionDiagnostics) {
    let norm = value.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
    out.zero_length_records += u64::from(norm == 0.0);
    out.nonunit_records += u64::from((norm - 1.0).abs() > DIRECTION_TOLERANCE);
    out.norm_squared_minimum = Some(out.norm_squared_minimum.map_or(norm, |n| n.min(norm)));
    out.norm_squared_maximum = Some(out.norm_squared_maximum.map_or(norm, |n| n.max(norm)));
}
fn bits_equal(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
}
fn records_equal(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| bits_equal(a, b))
}
fn add(a: u64, b: u64) -> GeometryResult<u64> {
    a.checked_add(b)
        .ok_or_else(|| budget("Attribute scalar count overflow before retention"))
}
fn mul(a: u64, b: u64) -> GeometryResult<u64> {
    a.checked_mul(b)
        .ok_or_else(|| budget("Attribute size product overflow before retention"))
}
fn invalid(message: &str) -> GeometryError {
    GeometryError::Invalid(message.into())
}
fn unsupported(message: &str) -> GeometryError {
    GeometryError::Unsupported(message.into())
}
fn budget(message: &str) -> GeometryError {
    GeometryError::Budget(message.into())
}

#[cfg(test)]
mod tests;
