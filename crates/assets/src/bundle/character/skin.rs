//! Bounded skin-only source audit. No geometry export, bind-space conversion,
//! influence padding, clamping, or weight normalization is performed here.
//! unity-rs-core =0.6.3's decoded Mesh may synthesize/pad skin components; the
//! decoded-only adapter cannot prove original channel presence and remains blocked.
use serde::Serialize;
use unity_rs_core::{mesh::Mesh, type_tree::TypeValue};

const MAX_VERTICES: usize = 50_000;
const MAX_BONES: usize = 256;
const MAX_RETAINED: usize = 8 * 1024 * 1024;
const MAX_SOURCE_BUFFER: u64 = 16 * 1024 * 1024;
const MAX_FIELDS: usize = 256;
const MAX_CHANNELS: usize = 16;
const SUM_TOLERANCE: f64 = 0.0001;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct SkinLimits {
    pub max_vertices: usize,
    pub max_bones: usize,
    pub max_influences: usize,
    pub retained_numeric_bytes: usize,
}
impl Default for SkinLimits {
    fn default() -> Self {
        Self {
            max_vertices: MAX_VERTICES,
            max_bones: MAX_BONES,
            max_influences: 4,
            retained_numeric_bytes: MAX_RETAINED,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkinStatus {
    Validated,
    Missing,
    Invalid,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkinEvidenceSource {
    TypeTree,
    DecodedLibraryUnverifiedPresence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BindPoseStorage {
    TypeTreeNamedE00RowMajor,
    CoreFlatSerializedOrder,
}

#[derive(Debug, Clone, Serialize)]
pub struct BindPose {
    pub values: [f64; 16],
    pub storage: BindPoseStorage,
    /// bit 0: TypeValue Float32 / decoded f32; bit 1: TypeValue Float(f64).
    pub source_width_mask: u8,
    pub nonsingular: bool,
    /// None means finite nonsingular matrix but determinant overflow/underflow.
    pub determinant: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkinEncoding {
    LegacySkinTypeTree,
    DecodedLibraryUnverifiedPresence,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkinInfluences {
    pub encoding: SkinEncoding,
    pub record_count: usize,
    pub weight_dimension: usize,
    pub index_dimension: usize,
    pub source_width_mask: u8,
    pub weights: Vec<f64>,
    pub bone_indices: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelEvidence {
    pub channel: usize,
    pub stream: u8,
    pub offset: u8,
    pub format: u8,
    pub raw_dimension: u8,
    pub components: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct PackedEvidence {
    pub field: &'static str,
    pub item_count: u64,
    pub data_bytes: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SkinStatistics {
    pub invalid_weight_values: usize,
    pub invalid_bone_indices: usize,
    pub zero_sum_vertices: usize,
    pub non_unit_sum_vertices: usize,
    pub weight_sum_overflow_vertices: usize,
    pub min_weight_sum: Option<f64>,
    pub max_weight_sum: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkinAudit {
    pub status: SkinStatus,
    pub source: SkinEvidenceSource,
    pub vertex_count: Option<usize>,
    pub vertex_count_source: &'static str,
    pub bind_pose_count: Option<usize>,
    pub bind_poses: Vec<BindPose>,
    pub skin_record_count: Option<usize>,
    pub skin: Option<SkinInfluences>,
    pub channels: Vec<ChannelEvidence>,
    pub packed: Vec<PackedEvidence>,
    pub resident_data_bytes: Option<u64>,
    pub streamed_data_bytes: Option<u64>,
    pub variable_weight_records: Option<usize>,
    pub weight_sum_tolerance: f64,
    pub statistics: SkinStatistics,
    pub diagnostics: Vec<&'static str>,
}

pub fn audit_skin(mesh: &TypeValue, limits: SkinLimits) -> Result<SkinAudit, String> {
    validate_limits(limits)?;
    let vertex_data = field(mesh, "m_VertexData")?;
    let nested_count = vertex_data
        .map(|data| field(data, "m_VertexCount"))
        .transpose()?
        .flatten();
    let root_count = field(mesh, "m_VertexCount")?;
    let count = nested_count.or(root_count).map(unsigned).transpose()?;
    if let (Some(nested), Some(root)) = (nested_count, root_count)
        && unsigned(nested)? != unsigned(root)?
    {
        return Err("Conflicting source Mesh vertex counts".into());
    }
    let vertex_count = count
        .map(|count| bounded_count(count, limits.max_vertices, "vertex"))
        .transpose()?;
    let poses = field(mesh, "m_BindPose")?.map(array).transpose()?;
    let legacy = field(mesh, "m_Skin")?.map(array).transpose()?;
    let pose_count = poses.map(<[_]>::len);
    let skin_count = legacy.map(<[_]>::len);
    preflight_counts(pose_count.unwrap_or(0), skin_count.unwrap_or(0), limits)?;
    let mut audit = empty(SkinEvidenceSource::TypeTree);
    audit.vertex_count = vertex_count;
    audit.vertex_count_source = if nested_count.is_some() {
        "m_VertexData.m_VertexCount"
    } else if root_count.is_some() {
        "m_VertexCount"
    } else {
        "missing"
    };
    audit.bind_pose_count = pose_count;
    audit.skin_record_count = skin_count;
    if let Some(poses) = poses {
        audit
            .bind_poses
            .try_reserve_exact(poses.len())
            .map_err(|error| error.to_string())?;
        for matrix in poses {
            if !matches!(matrix, TypeValue::Object(fields) if fields.len() == 16) {
                return Err(
                    "Unsupported bind pose dimensions/layout; expected16 named e00..e33 components"
                        .into(),
                );
            }
            let mut values = [0.0; 16];
            let mut width = 0;
            for row in 0..4 {
                for column in 0..4 {
                    let name = format!("e{row}{column}");
                    let (value, bits) = number(required(matrix, &name)?)?;
                    values[row * 4 + column] = value;
                    width |= bits;
                }
            }
            // Matrix names, not object member order, define the retained rows.
            audit.bind_poses.push(bind_pose(
                values,
                BindPoseStorage::TypeTreeNamedE00RowMajor,
                width,
            )?);
        }
    }
    if let Some(records) = legacy.filter(|records| !records.is_empty()) {
        let mut skin = influences(records.len(), SkinEncoding::LegacySkinTypeTree)?;
        for record in records {
            if !matches!(record, TypeValue::Object(fields) if fields.len() == 8) {
                return Err("Unsupported legacy skin dimensions/layout; expected exactly4weights and4indices".into());
            }
            for influence in 0..4 {
                let (weight, width) = number(required(record, &format!("weight[{influence}]"))?)?;
                skin.weights.push(weight);
                skin.source_width_mask |= width;
            }
            for influence in 0..4 {
                skin.bone_indices.push(index(required(
                    record,
                    &format!("boneIndex[{influence}]"),
                )?)?);
            }
        }
        audit.skin = Some(skin);
    }
    let mut unsupported = false;
    if let Some(data) = vertex_data {
        if let Some(channels) = field(data, "m_Channels")? {
            let channels = array(channels)?;
            if channels.len() > MAX_CHANNELS {
                return Err("Skin channel evidence exceeds16channels".into());
            }
            for (channel, raw) in channels.iter().enumerate() {
                let byte = |name| -> Result<u8, String> {
                    u8::try_from(unsigned(required(raw, name)?)?)
                        .map_err(|_| "Channel byte field exceedsu8".into())
                };
                let raw_dimension = byte("dimension")?;
                audit.channels.push(ChannelEvidence {
                    channel,
                    stream: byte("stream")?,
                    offset: byte("offset")?,
                    format: byte("format")?,
                    raw_dimension,
                    components: raw_dimension & 15,
                });
                if matches!(channel, 12 | 13) && raw_dimension != 0 {
                    unsupported = true;
                }
            }
        }
        audit.resident_data_bytes = field(data, "m_DataSize")?
            .map(buffer_bytes)
            .transpose()?
            .flatten();
    }
    if unsupported {
        audit.diagnostics.push("Modern skin channel12/13 descriptors retained; version/endian/resident byte proof is not present in this TypeValue-only adapter");
    }
    if let Some(compressed) = field(mesh, "m_CompressedMesh")? {
        for (name, factor) in [
            ("m_Vertices", 3_u64),
            ("m_Weights", 4),
            ("m_BoneIndices", 4),
        ] {
            if let Some(packed) = field(compressed, name)? {
                let count = unsigned(required(packed, "m_NumItems")?)?;
                let maximum = (limits.max_vertices as u64)
                    .checked_mul(factor)
                    .ok_or("Packed item count overflow")?;
                if count > maximum {
                    return Err("Packed skin/vertex item count exceeds bounded scope".into());
                }
                let bytes = field(packed, "m_Data")?
                    .map(buffer_bytes)
                    .transpose()?
                    .flatten();
                audit.packed.push(PackedEvidence {
                    field: name,
                    item_count: count,
                    data_bytes: bytes,
                });
                if count != 0 {
                    unsupported = true;
                }
            }
        }
    }
    if field(mesh, "m_MeshCompression")?
        .map(unsigned)
        .transpose()?
        .is_some_and(|value| value != 0)
    {
        unsupported = true;
        audit.diagnostics.push(
            "Compressed Mesh skin/vertex interpretation is unsupported; no unpacking was attempted",
        );
    }
    if audit.packed.iter().any(|packed| packed.item_count != 0) {
        audit.diagnostics.push("Nonempty packed skin/vertex records are retained as counts only; no packed arrays were unpacked");
    }
    if let Some(stream) = field(mesh, "m_StreamData")? {
        audit.streamed_data_bytes = field(stream, "size")?.map(unsigned).transpose()?;
        let path_present = match field(stream, "path")? {
            None => false,
            Some(TypeValue::String(path)) if path.len() <= 1024 => !path.is_empty(),
            Some(_) => return Err("Malformed/oversized Mesh stream path".into()),
        };
        if path_present || audit.streamed_data_bytes.is_some_and(|bytes| bytes != 0) {
            unsupported = true;
            audit.diagnostics.push("External Mesh stream declared; this pure helper does not read or resolve stream payloads");
        }
    }
    if let Some(variable) = field(mesh, "m_VariableBoneCountWeights")? {
        let records = array(variable)?.len();
        if records
            > limits
                .max_vertices
                .checked_mul(4)
                .ok_or("Variable skin count overflow")?
        {
            return Err("Variable skin record count exceeds bounded scope".into());
        }
        audit.variable_weight_records = Some(records);
        if records != 0 {
            unsupported = true;
            audit.diagnostics.push("Variable bone-count weights are unsupported; no four-influence truncation was applied");
        }
    }
    finish(&mut audit, unsupported);
    Ok(audit)
}

/// Decoded numeric witness only. A successful result never certifies source
/// channel presence, dimensions, encoding, or absence: the core may pad/default.
pub fn audit_decoded_skin(mesh: &Mesh, limits: SkinLimits) -> Result<SkinAudit, String> {
    validate_limits(limits)?;
    bounded_count(mesh.vertices.len() as u64, limits.max_vertices, "vertex")?;
    preflight_counts(
        mesh.bind_poses.len(),
        mesh.skin.as_ref().map_or(0, Vec::len),
        limits,
    )?;
    let mut audit = empty(SkinEvidenceSource::DecodedLibraryUnverifiedPresence);
    audit.vertex_count = Some(mesh.vertices.len());
    audit.vertex_count_source = "unity_rs_core.Mesh.vertices.len_decoded_not_raw_presence";
    audit.bind_pose_count = Some(mesh.bind_poses.len());
    audit
        .bind_poses
        .try_reserve_exact(mesh.bind_poses.len())
        .map_err(|error| error.to_string())?;
    for matrix in &mesh.bind_poses {
        audit.bind_poses.push(bind_pose(
            matrix.map(f64::from),
            BindPoseStorage::CoreFlatSerializedOrder,
            1,
        )?);
    }
    audit.skin_record_count = mesh.skin.as_ref().map(Vec::len);
    if let Some(records) = &mesh.skin {
        let mut skin = influences(
            records.len(),
            SkinEncoding::DecodedLibraryUnverifiedPresence,
        )?;
        skin.source_width_mask = 1;
        for record in records {
            for weight in record.weights {
                if !weight.is_finite() {
                    return Err("Nonfinite decoded skin weight".into());
                }
                skin.weights.push(f64::from(weight));
            }
            skin.bone_indices.extend(record.bone_indices.map(i64::from));
        }
        audit.skin = Some(skin);
    }
    audit.diagnostics.push("Decoded-only evidence: unity-rs-core may pad missing components or synthesize index-only weight1; raw source layout/presence is unverified");
    finish(&mut audit, true);
    Ok(audit)
}

fn validate_limits(limits: SkinLimits) -> Result<(), String> {
    if limits.max_vertices == 0
        || limits.max_vertices > MAX_VERTICES
        || limits.max_bones == 0
        || limits.max_bones > MAX_BONES
        || limits.max_influences == 0
        || limits.max_influences > 4
        || limits.retained_numeric_bytes == 0
        || limits.retained_numeric_bytes > MAX_RETAINED
    {
        return Err("Invalid/excessive skin audit limits".into());
    }
    Ok(())
}

fn preflight_counts(bones: usize, records: usize, limits: SkinLimits) -> Result<(), String> {
    if bones > limits.max_bones || records > limits.max_vertices {
        return Err("Skin bone/record count exceeds limits before retention".into());
    }
    if records != 0 && limits.max_influences < 4 {
        return Err("Four-influence records exceed caller influence limit".into());
    }
    let bytes = bones
        .checked_mul(std::mem::size_of::<BindPose>())
        .and_then(|bytes| {
            records
                .checked_mul(4 * (std::mem::size_of::<f64>() + std::mem::size_of::<i64>()))
                .and_then(|skin| bytes.checked_add(skin))
        })
        .ok_or("Retained skin numeric byte count overflow")?;
    if bytes > limits.retained_numeric_bytes {
        return Err("Skin retained numeric budget exceeded before allocation".into());
    }
    Ok(())
}

fn empty(source: SkinEvidenceSource) -> SkinAudit {
    SkinAudit {
        status: SkinStatus::Missing,
        source,
        vertex_count: None,
        vertex_count_source: "missing",
        bind_pose_count: None,
        bind_poses: Vec::new(),
        skin_record_count: None,
        skin: None,
        channels: Vec::new(),
        packed: Vec::new(),
        resident_data_bytes: None,
        streamed_data_bytes: None,
        variable_weight_records: None,
        weight_sum_tolerance: SUM_TOLERANCE,
        statistics: SkinStatistics::default(),
        diagnostics: Vec::new(),
    }
}

fn influences(records: usize, encoding: SkinEncoding) -> Result<SkinInfluences, String> {
    let count = records
        .checked_mul(4)
        .ok_or("Skin influence component count overflow")?;
    let mut skin = SkinInfluences {
        encoding,
        record_count: records,
        weight_dimension: 4,
        index_dimension: 4,
        source_width_mask: 0,
        weights: Vec::new(),
        bone_indices: Vec::new(),
    };
    skin.weights
        .try_reserve_exact(count)
        .map_err(|error| error.to_string())?;
    skin.bone_indices
        .try_reserve_exact(count)
        .map_err(|error| error.to_string())?;
    Ok(skin)
}

fn field<'a>(value: &'a TypeValue, name: &str) -> Result<Option<&'a TypeValue>, String> {
    let TypeValue::Object(fields) = value else {
        return Err("Skin metadata object shape is required".into());
    };
    if fields.len() > MAX_FIELDS {
        return Err("Skin metadata object exceeds256fields".into());
    }
    let mut found = fields.iter().filter(|field| field.name == name);
    let value = found.next().map(|field| &field.value);
    if found.next().is_some() {
        return Err(format!("Duplicate skin metadata field {name}"));
    }
    Ok(value)
}
fn required<'a>(value: &'a TypeValue, name: &str) -> Result<&'a TypeValue, String> {
    field(value, name)?.ok_or_else(|| format!("Missing skin metadata field {name}"))
}
fn array(value: &TypeValue) -> Result<&[TypeValue], String> {
    if let TypeValue::Array(values) = value {
        Ok(values)
    } else {
        Err("Skin metadata array shape is required".into())
    }
}
fn unsigned(value: &TypeValue) -> Result<u64, String> {
    match value {
        TypeValue::Unsigned(value) => Ok(*value),
        TypeValue::Signed(value) => {
            u64::try_from(*value).map_err(|_| "Negative source skin count".into())
        }
        _ => Err("Skin count/index requires an integer".into()),
    }
}
fn index(value: &TypeValue) -> Result<i64, String> {
    match value {
        TypeValue::Signed(value) => Ok(*value),
        TypeValue::Unsigned(value) => {
            i64::try_from(*value).map_err(|_| "Raw bone index exceedsi64 audit domain".into())
        }
        _ => Err("Bone index requires an integer".into()),
    }
}
fn bounded_count(value: u64, maximum: usize, label: &str) -> Result<usize, String> {
    let count =
        usize::try_from(value).map_err(|_| format!("Skin {label} count does not fitusize"))?;
    if count > maximum {
        return Err(format!(
            "Skin {label} count exceeds{maximum} before allocation"
        ));
    }
    Ok(count)
}
fn number(value: &TypeValue) -> Result<(f64, u8), String> {
    let (value, width) = match value {
        TypeValue::Float32(value) => (f64::from(*value), 1),
        TypeValue::Float(value) => (*value, 2),
        _ => return Err("Skin weight/matrix component requires a typed float".into()),
    };
    if !value.is_finite() {
        return Err("Nonfinite source skin weight/matrix component".into());
    }
    Ok((value, width))
}
fn buffer_bytes(value: &TypeValue) -> Result<Option<u64>, String> {
    let bytes = match value {
        TypeValue::ByteArray { bytes, .. } => Some(bytes.len() as u64),
        TypeValue::TypelessData { size, .. } => Some(*size),
        TypeValue::Array(values) if values.len() as u64 <= MAX_SOURCE_BUFFER => None,
        _ => {
            return Err(
                "Unsupported/malformed skin source buffer shape or excessive element count".into(),
            );
        }
    };
    if bytes.is_some_and(|bytes| bytes > MAX_SOURCE_BUFFER) {
        return Err("Skin source buffer exceeds16MiB scope".into());
    }
    Ok(bytes)
}

fn bind_pose(values: [f64; 16], storage: BindPoseStorage, width: u8) -> Result<BindPose, String> {
    let mut rows = [[0.0; 4]; 4];
    let mut log_abs = 0.0;
    let mut sign = 1.0;
    for row in 0..4 {
        let source = &values[row * 4..row * 4 + 4];
        if source.iter().any(|value| !value.is_finite()) {
            return Err("Nonfinite bind pose component".into());
        }
        let scale = source
            .iter()
            .fold(0.0_f64, |scale, value| scale.max(value.abs()));
        if scale == 0.0 {
            return Err("Singular bind pose matrix".into());
        }
        log_abs += scale.ln();
        for column in 0..4 {
            rows[row][column] = source[column] / scale;
            if source[column] != 0.0 && rows[row][column] == 0.0 {
                return Err("Bind pose coefficient underflow prevents nonsingularity proof".into());
            }
        }
    }
    for column in 0..4 {
        let mut pivot_row = column;
        for row in column + 1..4 {
            if rows[row][column].abs() > rows[pivot_row][column].abs() {
                pivot_row = row;
            }
        }
        if rows[pivot_row][column] == 0.0 {
            return Err("Singular bind pose matrix".into());
        }
        if pivot_row != column {
            rows.swap(pivot_row, column);
            sign = -sign;
        }
        let pivot = rows[column][column];
        log_abs += pivot.abs().ln();
        if pivot < 0.0 {
            sign = -sign;
        }
        let pivot_values = rows[column];
        for row in rows.iter_mut().skip(column + 1) {
            let factor = row[column] / pivot;
            for (value, pivot_value) in row.iter_mut().zip(pivot_values).skip(column + 1) {
                *value -= factor * pivot_value;
            }
            row[column] = 0.0;
        }
    }
    let magnitude = log_abs.exp();
    let determinant = (magnitude.is_finite() && magnitude != 0.0).then_some(sign * magnitude);
    Ok(BindPose {
        values,
        storage,
        source_width_mask: width,
        nonsingular: true,
        determinant,
    })
}

fn finish(audit: &mut SkinAudit, unsupported: bool) {
    let mut invalid = false;
    if let Some(skin) = &audit.skin {
        for (weights, indices) in skin
            .weights
            .as_chunks::<4>()
            .0
            .iter()
            .zip(skin.bone_indices.as_chunks::<4>().0)
        {
            for weight in weights {
                if !(0.0..=1.0).contains(weight) {
                    audit.statistics.invalid_weight_values += 1;
                }
            }
            for index in indices {
                if *index < 0
                    || usize::try_from(*index).map_or(true, |index| index >= audit.bind_poses.len())
                {
                    audit.statistics.invalid_bone_indices += 1;
                }
            }
            let sum: f64 = weights.iter().sum();
            if !sum.is_finite() {
                audit.statistics.weight_sum_overflow_vertices += 1;
            } else {
                audit.statistics.min_weight_sum = Some(
                    audit
                        .statistics
                        .min_weight_sum
                        .map_or(sum, |old| old.min(sum)),
                );
                audit.statistics.max_weight_sum = Some(
                    audit
                        .statistics
                        .max_weight_sum
                        .map_or(sum, |old| old.max(sum)),
                );
                if sum == 0.0 {
                    audit.statistics.zero_sum_vertices += 1;
                }
                if (sum - 1.0).abs() > SUM_TOLERANCE {
                    audit.statistics.non_unit_sum_vertices += 1;
                }
            }
        }
        if audit
            .vertex_count
            .is_some_and(|vertices| vertices != skin.record_count)
        {
            invalid = true;
            audit.diagnostics.push("Skin record count differs from independently declared vertex count; no truncation/repetition applied");
        }
        invalid |= audit.statistics.invalid_weight_values != 0
            || audit.statistics.invalid_bone_indices != 0
            || audit.statistics.zero_sum_vertices != 0
            || audit.statistics.non_unit_sum_vertices != 0
            || audit.statistics.weight_sum_overflow_vertices != 0;
    }
    if invalid {
        audit.status = SkinStatus::Invalid;
        audit.diagnostics.push("Raw finite skin values retained with invalid weight/index/sum statistics; values were not repaired");
    } else if unsupported {
        audit.status = SkinStatus::Unsupported;
    } else if audit.vertex_count.is_none() || audit.bind_poses.is_empty() || audit.skin.is_none() {
        audit.status = SkinStatus::Missing;
        audit.diagnostics.push("Declared vertex count, nonempty bind poses, or four-influence skin records are missing");
    } else {
        audit.status = SkinStatus::Validated;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unity_rs_core::{mesh::MeshBoneWeight, type_tree::TypeField};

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
    fn identity() -> [f64; 16] {
        [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ]
    }
    fn matrix(values: [f64; 16]) -> TypeValue {
        TypeValue::Object(
            values
                .into_iter()
                .enumerate()
                .map(|(index, value)| TypeField {
                    name: format!("e{}{}", index / 4, index % 4),
                    value: TypeValue::Float(value),
                })
                .collect(),
        )
    }
    fn record(weights: [f64; 4], indices: [i64; 4]) -> TypeValue {
        TypeValue::Object(
            weights
                .into_iter()
                .enumerate()
                .map(|(index, value)| TypeField {
                    name: format!("weight[{index}]"),
                    value: TypeValue::Float(value),
                })
                .chain(
                    indices
                        .into_iter()
                        .enumerate()
                        .map(|(index, value)| TypeField {
                            name: format!("boneIndex[{index}]"),
                            value: TypeValue::Signed(value),
                        }),
                )
                .collect(),
        )
    }
    fn mesh(
        vertices: u64,
        bones: usize,
        records: Vec<TypeValue>,
        extra: Vec<(&str, TypeValue)>,
    ) -> TypeValue {
        let mut fields = vec![
            ("m_VertexCount", TypeValue::Unsigned(vertices)),
            (
                "m_BindPose",
                TypeValue::Array((0..bones).map(|_| matrix(identity())).collect()),
            ),
            ("m_Skin", TypeValue::Array(records)),
        ];
        fields.extend(extra);
        object(fields)
    }
    fn channel(dimension: u64, format: u64) -> TypeValue {
        object(vec![
            ("stream", TypeValue::Unsigned(0)),
            ("offset", TypeValue::Unsigned(0)),
            ("format", TypeValue::Unsigned(format)),
            ("dimension", TypeValue::Unsigned(dimension)),
        ])
    }

    #[test]
    fn legacy_skin_preserves_values_dimensions_counts_and_signed_zero() {
        let source = mesh(
            1,
            2,
            vec![record([0.25, 0.75, -0.0, 0.0], [0, 1, 0, 0])],
            vec![],
        );
        let audit = audit_skin(&source, SkinLimits::default()).unwrap();
        assert_eq!(audit.status, SkinStatus::Validated);
        assert_eq!(audit.vertex_count, Some(1));
        assert_eq!(audit.bind_pose_count, Some(2));
        assert_eq!(audit.skin_record_count, Some(1));
        let skin = audit.skin.unwrap();
        assert_eq!(
            (
                skin.weight_dimension,
                skin.index_dimension,
                skin.record_count
            ),
            (4, 4, 1)
        );
        assert_eq!(skin.weights, vec![0.25, 0.75, -0.0, 0.0]);
        assert_eq!(skin.weights[2].to_bits(), (-0.0_f64).to_bits());
        assert_eq!(skin.bone_indices, vec![0, 1, 0, 0]);
        assert_eq!(skin.source_width_mask, 2);
    }

    #[test]
    fn finite_invalid_weights_indices_and_count_mismatches_are_retained_without_repair() {
        let source = mesh(
            2,
            1,
            vec![record([-0.25, 1.25, 0.0, 0.0], [-1, 8, 0, 0])],
            vec![],
        );
        let audit = audit_skin(&source, SkinLimits::default()).unwrap();
        assert_eq!(audit.status, SkinStatus::Invalid);
        assert_eq!(audit.statistics.invalid_weight_values, 2);
        assert_eq!(audit.statistics.invalid_bone_indices, 2);
        assert_eq!(audit.skin_record_count, Some(1));
        assert_eq!(audit.vertex_count, Some(2));
        assert_eq!(audit.skin.as_ref().unwrap().weights[0], -0.25);
        assert_eq!(audit.skin.as_ref().unwrap().bone_indices[0], -1);
        let zero = mesh(1, 1, vec![record([0.0; 4], [0; 4])], vec![]);
        let audit = audit_skin(&zero, SkinLimits::default()).unwrap();
        assert_eq!(audit.statistics.zero_sum_vertices, 1);
        assert_eq!(audit.statistics.non_unit_sum_vertices, 1);
        assert_eq!(audit.status, SkinStatus::Invalid);
        let huge = mesh(
            1,
            1,
            vec![record([f64::MAX, f64::MAX, 0.0, 0.0], [0; 4])],
            vec![],
        );
        let audit = audit_skin(&huge, SkinLimits::default()).unwrap();
        assert_eq!(audit.statistics.weight_sum_overflow_vertices, 1);
        assert_eq!(audit.statistics.max_weight_sum, None);
        assert!(serde_json::to_string(&audit).unwrap().contains("invalid"));
    }

    #[test]
    fn matrices_are_nonsingular_without_world_epsilon_or_hidden_space_conversion() {
        let mut tiny = identity();
        for index in [0, 5, 10, 15] {
            tiny[index] = 1.0e-100;
        }
        let pose = bind_pose(tiny, BindPoseStorage::TypeTreeNamedE00RowMajor, 2).unwrap();
        assert!(pose.nonsingular);
        assert_eq!(pose.values, tiny);
        assert_eq!(pose.determinant, None);
        let mut reflection = identity();
        reflection[0] = -1.0;
        reflection[3] = 27.0;
        let pose = bind_pose(reflection, BindPoseStorage::TypeTreeNamedE00RowMajor, 1).unwrap();
        assert_eq!(pose.values[3], 27.0);
        assert!(pose.determinant.unwrap() < 0.0);
        // A row permutation of L*U with unit lower L and U diagonal 2,3,5,7.
        // The determinant is -210 independently of the elimination algorithm.
        let coupled = [
            0.0, 6.0, 1.0, 11.0, 4.0, 5.0, 6.0, 1.0, 6.0, 0.0, 19.0, 1.0, 2.0, 1.0, 4.0, 0.0,
        ];
        let pose = bind_pose(coupled, BindPoseStorage::TypeTreeNamedE00RowMajor, 2).unwrap();
        assert_eq!(pose.values, coupled);
        assert!((pose.determinant.unwrap() + 210.0).abs() < 1.0e-9);
        let mut singular = identity();
        singular[5] = 0.0;
        assert!(bind_pose(singular, BindPoseStorage::CoreFlatSerializedOrder, 1).is_err());
        for value in [f64::NAN, f64::INFINITY] {
            let mut bad = identity();
            bad[0] = value;
            assert!(bind_pose(bad, BindPoseStorage::CoreFlatSerializedOrder, 2).is_err());
        }
    }

    #[test]
    fn raw_absence_and_declared_empty_are_not_filled_from_skin_record_count() {
        let missing = audit_skin(&object(vec![]), SkinLimits::default()).unwrap();
        assert_eq!(missing.status, SkinStatus::Missing);
        assert_eq!(missing.vertex_count, None);
        assert_eq!(missing.bind_pose_count, None);
        assert_eq!(missing.skin_record_count, None);
        let empty = audit_skin(&mesh(0, 0, vec![], vec![]), SkinLimits::default()).unwrap();
        assert_eq!(empty.bind_pose_count, Some(0));
        assert_eq!(empty.skin_record_count, Some(0));
        assert_eq!(empty.status, SkinStatus::Missing);
    }

    #[test]
    fn modern_channels_keep_original_dimensions_but_do_not_create_defaulted_weights() {
        let mut channels: Vec<_> = (0..14).map(|_| channel(0, 0)).collect();
        channels[12] = channel(3, 0);
        channels[13] = channel(4, 6);
        let source = object(vec![
            ("m_BindPose", TypeValue::Array(vec![matrix(identity())])),
            (
                "m_VertexData",
                object(vec![
                    ("m_VertexCount", TypeValue::Unsigned(1)),
                    ("m_Channels", TypeValue::Array(channels)),
                    (
                        "m_DataSize",
                        TypeValue::TypelessData {
                            offset: 123,
                            size: 32,
                        },
                    ),
                ]),
            ),
        ]);
        let audit = audit_skin(&source, SkinLimits::default()).unwrap();
        assert_eq!(audit.status, SkinStatus::Unsupported);
        assert_eq!(audit.channels[12].components, 3);
        assert_eq!(audit.channels[13].components, 4);
        assert_eq!(audit.resident_data_bytes, Some(32));
        assert!(audit.skin.is_none());
        assert_eq!(audit.vertex_count_source, "m_VertexData.m_VertexCount");
    }

    #[test]
    fn packed_streamed_and_variable_layouts_remain_explicit_unsupported() {
        for extra in [
            vec![(
                "m_CompressedMesh",
                object(vec![(
                    "m_Weights",
                    object(vec![
                        ("m_NumItems", TypeValue::Unsigned(3)),
                        ("m_Data", TypeValue::TypelessData { offset: 1, size: 1 }),
                    ]),
                )]),
            )],
            vec![(
                "m_StreamData",
                object(vec![
                    ("size", TypeValue::Unsigned(32)),
                    ("path", TypeValue::String("mesh.resS".into())),
                ]),
            )],
            vec![(
                "m_VariableBoneCountWeights",
                TypeValue::Array(vec![TypeValue::Unsigned(1)]),
            )],
        ] {
            let source = mesh(1, 1, vec![record([1.0, 0.0, 0.0, 0.0], [0; 4])], extra);
            let audit = audit_skin(&source, SkinLimits::default()).unwrap();
            assert_eq!(audit.status, SkinStatus::Unsupported);
            assert!(audit.skin.is_some());
            assert!(!audit.diagnostics.is_empty());
        }
    }

    #[test]
    fn malformed_duplicates_nonfinite_and_limits_fail_before_numeric_expansion() {
        let source = mesh(1, 1, vec![record([1.0, 0.0, 0.0, 0.0], [0; 4])], vec![]);
        let limits = SkinLimits {
            retained_numeric_bytes: 1,
            ..SkinLimits::default()
        };
        assert!(
            audit_skin(&source, limits)
                .unwrap_err()
                .contains("before allocation")
        );
        assert!(audit_skin(&mesh(50_001, 0, vec![], vec![]), SkinLimits::default()).is_err());
        assert!(audit_skin(&mesh(0, 257, vec![], vec![]), SkinLimits::default()).is_err());
        assert!(
            audit_skin(
                &source,
                SkinLimits {
                    max_influences: 3,
                    ..SkinLimits::default()
                }
            )
            .is_err()
        );
        let duplicate = mesh(1, 1, vec![], vec![("m_Skin", TypeValue::Array(vec![]))]);
        assert!(audit_skin(&duplicate, SkinLimits::default()).is_err());
        let nonfinite = mesh(
            1,
            1,
            vec![record([f64::NAN, 0.0, 0.0, 0.0], [0; 4])],
            vec![],
        );
        assert!(audit_skin(&nonfinite, SkinLimits::default()).is_err());
        let mut overdim = record([1.0, 0.0, 0.0, 0.0], [0; 4]);
        if let TypeValue::Object(fields) = &mut overdim {
            fields.push(TypeField {
                name: "weight[4]".into(),
                value: TypeValue::Float32(0.0),
            });
        }
        assert!(audit_skin(&mesh(1, 1, vec![overdim], vec![]), SkinLimits::default()).is_err());
    }

    #[test]
    fn decoded_adapter_never_claims_raw_four_channel_presence() {
        let flat = identity().map(|value| value as f32);
        let mesh = Mesh {
            path_id: 1,
            name: "synthetic".into(),
            vertices: vec![[0.0; 3]],
            normals: None,
            uv0: None,
            bind_poses: vec![flat],
            bone_name_hashes: vec![],
            root_bone_name_hash: 0,
            skin: Some(vec![MeshBoneWeight {
                weights: [1.0, 0.0, -0.0, 0.0],
                bone_indices: [0; 4],
            }]),
            blend_shapes: None,
            sub_meshes: vec![],
        };
        let audit = audit_decoded_skin(&mesh, SkinLimits::default()).unwrap();
        assert_eq!(audit.status, SkinStatus::Unsupported);
        assert_eq!(
            audit.source,
            SkinEvidenceSource::DecodedLibraryUnverifiedPresence
        );
        assert_eq!(
            audit.bind_poses[0].storage,
            BindPoseStorage::CoreFlatSerializedOrder
        );
        assert_eq!(audit.bind_poses[0].values, identity());
        assert_eq!(
            audit.skin.unwrap().weights[2].to_bits(),
            (-0.0_f64).to_bits()
        );
    }
}
