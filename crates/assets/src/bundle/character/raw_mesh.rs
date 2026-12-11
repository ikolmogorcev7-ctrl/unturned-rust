//! CONTENT-009 fixed-layout guard, derived from unity-rs-core =0.6.3 mesh.rs.
//! This parser never calls a core decoder/unpacker or exports source payloads.
//! The caller must bind the SAME immutable bytes to its source identity/hash
//! and keep the existing exact-object pins before any later decoder call.
use serde::Serialize;
mod packed;
use packed::{PackedBudget, PackedError, PackedLimits, PackedMeta};

const MIB: u64 = 1024 * 1024;
const TYPE_HASH: [u8; 16] = [
    0xc1, 0x8f, 0xd5, 0x29, 0xf7, 0x1d, 0xbf, 0xc0, 0xf9, 0xb3, 0xcd, 0xbf, 0xb9, 0x8e, 0xa7, 0xcd,
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum PreflightError {
    Unsupported(String),
    Invalid(String),
    Budget(String),
}
impl std::fmt::Display for PreflightError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(message) | Self::Invalid(message) | Self::Budget(message) => {
                out.write_str(message)
            }
        }
    }
}
impl std::error::Error for PreflightError {}
impl From<PackedError> for PreflightError {
    fn from(error: PackedError) -> Self {
        match error {
            PackedError::Unsupported(e) => Self::Unsupported(e),
            PackedError::Invalid(e) => Self::Invalid(e),
            PackedError::Budget(e) => Self::Budget(e),
        }
    }
}
type Result<T> = std::result::Result<T, PreflightError>;

#[derive(Debug, Clone, Copy)]
pub struct RawMeshLayout<'a> {
    pub unity_version: &'a str,
    pub serialized_version: u32,
    pub endianness: u8,
    pub target_platform: i32,
    pub class_id: i32,
    pub serialized_type_class_id: i32,
    pub object_byte_start: u64,
    pub old_type_hash: Option<[u8; 16]>,
    pub is_stripped_type: bool,
    pub script_type_index: i16,
    pub script_id: Option<[u8; 16]>,
    pub type_tree_enabled: bool,
}

/// Callable before allocating/reading the raw object snapshot. This does not
/// authenticate object bytes or replace the caller's independent hash/pin gate.
pub fn validate_layout(layout: RawMeshLayout<'_>) -> Result<()> {
    if layout.unity_version != "2022.3.62f3"
        || layout.serialized_version != 22
        || layout.endianness != 0
        || layout.target_platform != 19
        || layout.class_id != 43
        || layout.serialized_type_class_id != 43
        || layout.is_stripped_type
        || layout.script_type_index != -1
        || layout.script_id.is_some()
        || layout.old_type_hash != Some(TYPE_HASH)
        || !layout.object_byte_start.is_multiple_of(4)
    {
        return Err(PreflightError::Unsupported("Unverified Mesh layout: requires Unity2022.3.62f3/serialized22/LE/platform19/nativeclass43/typehashc18fd529f71dbfc0f9b3cdbfb98ea7cd/unstripped/scriptindex-1/noScriptId/alignedobject".into()));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RawMeshLimits {
    pub maximum_object_bytes: u64,
    pub maximum_string_bytes: u64,
    pub maximum_total_string_bytes: u64,
    pub maximum_sub_meshes: u64,
    pub maximum_vertices: u64,
    pub maximum_indices: u64,
    pub maximum_bones: u64,
    pub maximum_channels: u64,
    pub maximum_array_elements: u64,
    pub maximum_auxiliary_bytes: u64,
    pub maximum_vertex_data_bytes: u64,
    pub maximum_decoded_bytes: u64,
    pub maximum_work_units: u64,
}
impl Default for RawMeshLimits {
    fn default() -> Self {
        Self {
            maximum_object_bytes: 4 * MIB,
            maximum_string_bytes: 1024,
            maximum_total_string_bytes: 64 * 1024,
            maximum_sub_meshes: 32,
            maximum_vertices: 50_000,
            maximum_indices: 150_000,
            maximum_bones: 256,
            maximum_channels: 16,
            maximum_array_elements: 200_000,
            maximum_auxiliary_bytes: 256 * 1024,
            maximum_vertex_data_bytes: 4 * MIB,
            maximum_decoded_bytes: 8 * MIB,
            maximum_work_units: 1_000_000,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LayoutEvidence {
    pub unity_version: &'static str,
    pub serialized_version: u32,
    pub endianness: u8,
    pub target_platform: i32,
    pub class_id: i32,
    pub old_type_hash_hex: &'static str,
    pub object_byte_start: u64,
    pub is_stripped_type: bool,
    pub script_type_index: i16,
    pub type_tree_enabled: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct RawSubMesh {
    pub first_byte: u32,
    pub index_count: u32,
    pub topology: i32,
    pub base_vertex: u32,
    pub first_vertex: u32,
    pub vertex_count: u32,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct BlendShapeCounts {
    pub vertices: u64,
    pub frames: u64,
    pub channels: u64,
    pub full_weights: u64,
}
#[derive(Debug, Clone, Serialize)]
pub struct RawChannel {
    pub ordinal: usize,
    pub stream: u8,
    pub offset: u8,
    pub format: u8,
    pub dimension_raw: u8,
    pub dimension: u8,
}
#[derive(Debug, Clone, Serialize)]
pub struct RawStream {
    pub ordinal: usize,
    pub offset: u64,
    pub stride: u64,
}
#[derive(Debug, Clone, Serialize)]
pub struct RawPacked {
    pub field: &'static str,
    pub item_count: u64,
    pub data_bytes: u64,
    pub data_offset: u64,
    pub bit_size: u8,
    pub required_data_bytes: u64,
    pub expanded_bytes: u64,
    pub work_units: u64,
    pub float_range_bits: Option<u32>,
    pub float_start_bits: Option<u32>,
}
#[derive(Debug, Clone, Serialize)]
pub struct RawSkinPresence {
    pub legacy_skin_serialized: bool,
    pub weights_present: bool,
    pub indices_present: bool,
    pub weight_dimension_raw: Option<u8>,
    pub index_dimension_raw: Option<u8>,
    pub weight_components: Option<u8>,
    pub index_components: Option<u8>,
    pub weight_value_count: u64,
    pub index_value_count: u64,
    pub projection_status: &'static str,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct RawMeshUsage {
    pub auxiliary_bytes: u64,
    pub string_bytes: u64,
    pub packed_items: u64,
    pub packed_source_bytes: u64,
    pub planned_decoded_bytes: u64,
    pub work_units: u64,
}
#[derive(Debug, Clone, Serialize)]
pub struct RawMeshEvidence {
    pub schema: u32,
    pub layout: LayoutEvidence,
    pub limits: RawMeshLimits,
    pub name: String,
    pub object_bytes: u64,
    pub consumed_bytes: u64,
    pub sub_meshes: Vec<RawSubMesh>,
    pub blend_shapes: BlendShapeCounts,
    pub bind_pose_count: u64,
    pub bone_hash_count: u64,
    pub root_bone_name_hash: u32,
    pub bone_aabb_count: u64,
    pub variable_bone_weight_count: u64,
    pub mesh_compression: u8,
    pub readability_raw: [u8; 3],
    pub index_format: i32,
    pub index_count: u64,
    pub index_bytes: u64,
    pub vertex_count: u32,
    pub channels: Vec<RawChannel>,
    pub streams: Vec<RawStream>,
    pub resident_vertex_bytes: u64,
    pub skin: RawSkinPresence,
    pub packed: Vec<RawPacked>,
    pub uv_info: u32,
    pub usage_flags: u32,
    pub cooking_options: u32,
    pub baked_convex_bytes: u64,
    pub baked_triangle_bytes: u64,
    pub stream_offset: i64,
    pub stream_size: u32,
    pub stream_path: String,
    pub usage: RawMeshUsage,
}

pub fn preflight_bytes(
    bytes: &[u8],
    layout: RawMeshLayout<'_>,
    limits: RawMeshLimits,
) -> Result<RawMeshEvidence> {
    validate_layout(layout)?;
    validate_limits(limits)?;
    if bytes.len() as u64 > limits.maximum_object_bytes {
        return Err(budget("Mesh object exceeds byte cap before parsing"));
    }
    layout
        .object_byte_start
        .checked_add(bytes.len() as u64)
        .ok_or_else(|| invalid("Absolute Mesh object end overflow"))?;
    let mut r = Cursor::new(bytes, limits);
    let name = r.string("Mesh name")?;
    let sub_count = r.count(limits.maximum_sub_meshes, 48, "submesh")?;
    r.work(sub_count, "submesh metadata")?;
    let mut sub_meshes = Vec::new();
    let mut referenced = 0_u64;
    let mut unsupported = false;
    for _ in 0..sub_count {
        let sub = RawSubMesh {
            first_byte: r.u32()?,
            index_count: r.u32()?,
            topology: r.i32()?,
            base_vertex: r.u32()?,
            first_vertex: r.u32()?,
            vertex_count: r.u32()?,
        };
        if sub.base_vertex != 0 || sub.topology != 0 {
            unsupported = true;
        }
        if sub.topology == 0 && !sub.index_count.is_multiple_of(3) {
            return Err(invalid("Triangle submesh index count is not divisible by3"));
        }
        referenced = cap_add(
            referenced,
            u64::from(sub.index_count),
            limits.maximum_indices,
            "referenced indices",
        )?;
        r.skip(24, "submesh AABB")?;
        sub_meshes.push(sub);
    }
    r.work(referenced, "aggregate aliased submesh index scan/copy work")?;
    let blend_shapes = read_blend_shapes(&mut r)?;
    unsupported |= blend_shapes.vertices != 0
        || blend_shapes.frames != 0
        || blend_shapes.channels != 0
        || blend_shapes.full_weights != 0;
    let bind_pose_count = r.count(limits.maximum_bones, 64, "bind poses")?;
    r.aux(mul(bind_pose_count, 64, "bind pose bytes")?)?;
    r.work(
        mul(bind_pose_count, 16, "bind pose scalar work")?,
        "bind pose work",
    )?;
    for _ in 0..bind_pose_count {
        for _ in 0..16 {
            r.finite("bind pose scalar")?;
        }
    }
    let bone_hash_count = r.count(limits.maximum_bones, 4, "bone name hashes")?;
    r.aux(mul(bone_hash_count, 4, "bone hash bytes")?)?;
    r.work(bone_hash_count, "bone hash work")?;
    r.skip(mul(bone_hash_count, 4, "bone hash span")?, "bone hashes")?;
    let root_bone_name_hash = r.u32()?;
    let bone_aabb_count = r.records(24, "bone AABBs")?;
    let variable_bone_weight_count = r.records(4, "variable bone-count weights")?;
    unsupported |= variable_bone_weight_count != 0;
    let mesh_compression = r.u8()?;
    let readability_raw = [r.u8()?, r.u8()?, r.u8()?];
    r.align4()?;
    let index_format = r.i32()?;
    let index_width = match index_format {
        0 => 2_u64,
        1 => 4,
        _ => {
            return Err(PreflightError::Unsupported(
                "Unknown Mesh index format".into(),
            ));
        }
    };
    let index_bytes = r.count(limits.maximum_object_bytes, 1, "index buffer bytes")?;
    if index_bytes % index_width != 0 {
        return Err(invalid(
            "Index byte count is not divisible by element width",
        ));
    }
    let index_count = index_bytes / index_width;
    if index_count > limits.maximum_indices {
        return Err(budget("Index count exceeds cap before scan"));
    }
    r.work(index_count, "index scan")?;
    let index_offset = r.position();
    r.skip(index_bytes, "index buffer")?;
    if index_width == 2 {
        r.align4()?;
    }
    let vertex_count = r.u32()?;
    if u64::from(vertex_count) > limits.maximum_vertices {
        return Err(budget(
            "Vertex count exceeds cap before vertex interpretation",
        ));
    }
    if vertex_count == 0 {
        unsupported = true;
    }
    let channel_count = r.count(limits.maximum_channels, 4, "vertex channels")?;
    unsupported |= channel_count == 0;
    let mut channels = Vec::new();
    for ordinal in 0..channel_count {
        let stream = r.u8()?;
        let offset = r.u8()?;
        let format = r.u8()?;
        let dimension_raw = r.u8()?;
        let dimension = dimension_raw & 15;
        channels.push(RawChannel {
            ordinal: ordinal as usize,
            stream,
            offset,
            format,
            dimension_raw,
            dimension,
        });
    }
    let resident_vertex_bytes =
        r.count(limits.maximum_vertex_data_bytes, 1, "resident vertex bytes")?;
    let vertex_offset = r.position();
    r.skip(resident_vertex_bytes, "resident vertex data")?;
    r.align4()?;
    let mut packed_budget = PackedBudget::new(PackedLimits {
        maximum_items: 200_000,
        maximum_source_bytes: limits.maximum_object_bytes,
        maximum_expanded_bytes: limits.maximum_decoded_bytes,
        maximum_work_units: limits.maximum_work_units,
    })?;
    let mut packed = Vec::new();
    for (field, float) in [
        ("vertices", true),
        ("uv", true),
        ("normals", true),
        ("tangents", true),
        ("weights", false),
        ("normal_signs", false),
        ("tangent_signs", false),
        ("float_colors", true),
        ("bone_indices", false),
        ("triangles", false),
    ] {
        let item_count = u64::from(r.u32()?);
        let range = if float {
            Some((r.f32()?, r.f32()?))
        } else {
            None
        };
        let data_bytes = r.length("packed payload length")?;
        let data_offset = r.position();
        let span = packed_budget.preflight_payload(
            item_count,
            data_bytes,
            data_offset,
            bytes.len() as u64,
        )?;
        cap_add(
            r.work_units,
            cap_add(
                packed_budget.usage().work_units,
                item_count.max(1),
                limits.maximum_work_units,
                "packed minimum work",
            )?,
            limits.maximum_work_units,
            "aggregate pre-skip work",
        )?;
        r.skip(data_bytes, "packed payload")?;
        r.align4()?;
        if r.position() != span.bit_size_offset {
            return Err(invalid("Packed BitSize span disagrees with cursor"));
        }
        let bit_size = r.u8()?;
        r.align4()?;
        if r.position() != span.end_offset {
            return Err(invalid("Packed packet end disagrees with checked span"));
        }
        let meta = PackedMeta {
            item_count,
            data_bytes,
            bit_size,
        };
        let plan = if let Some((range, start)) = range {
            packed_budget.validate_float(meta, range, start)?
        } else {
            packed_budget.validate_int(meta)?
        };
        cap_add(
            r.work_units,
            packed_budget.usage().work_units,
            limits.maximum_work_units,
            "aggregate packed work",
        )?;
        unsupported |= item_count != 0 || data_bytes != 0;
        packed.push(RawPacked {
            field,
            item_count,
            data_bytes,
            data_offset,
            bit_size,
            required_data_bytes: plan.required_data_bytes,
            expanded_bytes: plan.expanded_bytes,
            work_units: plan.work_units,
            float_range_bits: plan.float_range_bits,
            float_start_bits: plan.float_start_bits,
        });
    }
    let uv_info = r.u32()?;
    unsupported |= uv_info != 0;
    r.skip(24, "local AABB")?;
    let usage_flags = r.u32()?;
    let cooking_options = r.u32()?;
    let baked_convex_bytes = r.blob("baked convex collision bytes")?;
    r.align4()?;
    let baked_triangle_bytes = r.blob("baked triangle collision bytes")?;
    r.align4()?;
    r.skip(8, "mesh metrics")?;
    r.align4()?;
    let stream_offset = r.i64()?;
    let stream_size = r.u32()?;
    let stream_path = r.string("stream path")?;
    if stream_offset < 0 {
        return Err(invalid("Negative source Mesh stream offset"));
    }
    if stream_path.is_empty() && (stream_offset != 0 || stream_size != 0) {
        return Err(invalid("Empty Mesh stream path has nonzero offset/size"));
    }
    if !stream_path.is_empty() {
        unsupported = true;
    }
    if r.position() != bytes.len() as u64 {
        return Err(PreflightError::Unsupported(
            "Unknown Mesh trailing bytes/layout before core decoder".into(),
        ));
    }
    if mesh_compression != 0 || unsupported {
        return Err(PreflightError::Unsupported("Mesh uses nonzero compression/packed data, streamed data, blend shapes, variable skin, nontriangle/basevertex, or empty geometry outside the confirmed resident slice; bounds parsed before rejection".into()));
    }
    // The compressed packets and complete tail are bounded first, including
    // compressed meshes whose resident channels intentionally contain no data.
    // Only the confirmed resident slice proceeds to numeric scans. No unpack
    // or core decoder has run, and no resident scalar vector was allocated.
    if channels.iter().any(|channel| channel.dimension > 4) {
        return Err(PreflightError::Unsupported(
            "Raw vertex channel dimension exceeds4".into(),
        ));
    }
    if channels
        .iter()
        .skip(12)
        .take(2)
        .any(|channel| channel.dimension_raw & 0xf0 != 0)
    {
        return Err(PreflightError::Unsupported(
            "Raw skin channel dimension has unverified high bits; not silently masked".into(),
        ));
    }
    let skin = skin_presence(&channels, u64::from(vertex_count))?;
    let streams = derive_streams(&channels, u64::from(vertex_count), limits)?;
    validate_storage(
        &channels,
        &streams,
        u64::from(vertex_count),
        resident_vertex_bytes,
    )?;
    let components = decoded_components(&channels, skin.weights_present || skin.indices_present)?;
    let decoded_scalars = mul(u64::from(vertex_count), components, "decoded scalar count")?;
    let decoded_attributes = mul(decoded_scalars, 4, "decoded attribute bytes")?;
    r.work(decoded_scalars, "bounded projected vertex work")?;
    cap_add(
        r.work_units,
        packed_budget.usage().work_units,
        limits.maximum_work_units,
        "aggregate work before resident scalar scans",
    )?;
    let mut planned_decoded = cap_add(
        decoded_attributes,
        mul(index_count, 4, "raw index bytes")?,
        limits.maximum_decoded_bytes,
        "decoded allocation estimate",
    )?;
    planned_decoded = cap_add(
        planned_decoded,
        mul(referenced, 4, "submesh output index bytes")?,
        limits.maximum_decoded_bytes,
        "decoded allocation estimate",
    )?;
    planned_decoded = cap_add(
        planned_decoded,
        mul(bind_pose_count, 64, "bind pose result bytes")?,
        limits.maximum_decoded_bytes,
        "decoded allocation estimate",
    )?;
    planned_decoded = cap_add(
        planned_decoded,
        mul(bone_hash_count, 4, "bone hash result bytes")?,
        limits.maximum_decoded_bytes,
        "decoded allocation estimate",
    )?;
    // Raw counts/dimensions remain distinct from core padding and defaults.
    validate_indices(
        bytes,
        index_offset,
        index_count,
        index_width,
        u64::from(vertex_count),
    )?;
    validate_skin_values(
        bytes,
        vertex_offset,
        &channels,
        &streams,
        u64::from(vertex_count),
        bind_pose_count,
    )?;
    for sub in &sub_meshes {
        let first = u64::from(sub.first_byte);
        let end = (first / index_width)
            .checked_add(u64::from(sub.index_count))
            .ok_or_else(|| invalid("Submesh index range overflow"))?;
        if first % index_width != 0 || end > index_count {
            return Err(invalid(
                "Submesh index range exceeds/alignment disagrees with source index buffer",
            ));
        }
        let end = u64::from(sub.first_vertex)
            .checked_add(u64::from(sub.vertex_count))
            .ok_or_else(|| invalid("Submesh vertex range overflow"))?;
        if end > u64::from(vertex_count) {
            return Err(invalid(
                "Submesh vertex range exceeds declared vertex count",
            ));
        }
    }
    let packed_usage = packed_budget.usage();
    planned_decoded = cap_add(
        planned_decoded,
        packed_usage.expanded_bytes,
        limits.maximum_decoded_bytes,
        "final allocation estimate",
    )?;
    let usage = RawMeshUsage {
        auxiliary_bytes: r.auxiliary_bytes,
        string_bytes: r.string_bytes,
        packed_items: packed_usage.items,
        packed_source_bytes: packed_usage.source_bytes,
        planned_decoded_bytes: planned_decoded,
        work_units: cap_add(
            r.work_units,
            packed_usage.work_units,
            limits.maximum_work_units,
            "final aggregate work",
        )?,
    };
    Ok(RawMeshEvidence {
        schema: 1,
        layout: LayoutEvidence {
            unity_version: "2022.3.62f3",
            serialized_version: 22,
            endianness: 0,
            target_platform: 19,
            class_id: 43,
            old_type_hash_hex: "c18fd529f71dbfc0f9b3cdbfb98ea7cd",
            object_byte_start: layout.object_byte_start,
            is_stripped_type: layout.is_stripped_type,
            script_type_index: layout.script_type_index,
            type_tree_enabled: layout.type_tree_enabled,
        },
        limits,
        name,
        object_bytes: bytes.len() as u64,
        consumed_bytes: r.position(),
        sub_meshes,
        blend_shapes,
        bind_pose_count,
        bone_hash_count,
        root_bone_name_hash,
        bone_aabb_count,
        variable_bone_weight_count,
        mesh_compression,
        readability_raw,
        index_format,
        index_count,
        index_bytes,
        vertex_count,
        channels,
        streams,
        resident_vertex_bytes,
        skin,
        packed,
        uv_info,
        usage_flags,
        cooking_options,
        baked_convex_bytes,
        baked_triangle_bytes,
        stream_offset,
        stream_size,
        stream_path,
        usage,
    })
}

fn invalid(message: &str) -> PreflightError {
    PreflightError::Invalid(message.into())
}
fn budget(message: &str) -> PreflightError {
    PreflightError::Budget(message.into())
}
fn mul(left: u64, right: u64, label: &str) -> Result<u64> {
    left.checked_mul(right)
        .ok_or_else(|| invalid(&format!("{label} product overflow")))
}
fn cap_add(left: u64, right: u64, cap: u64, label: &str) -> Result<u64> {
    left.checked_add(right)
        .filter(|sum| *sum <= cap)
        .ok_or_else(|| budget(&format!("{label} cap/overflow before work")))
}
fn validate_limits(limits: RawMeshLimits) -> Result<()> {
    let hard = RawMeshLimits::default();
    for (limit, cap) in [
        (limits.maximum_object_bytes, hard.maximum_object_bytes),
        (limits.maximum_string_bytes, hard.maximum_string_bytes),
        (
            limits.maximum_total_string_bytes,
            hard.maximum_total_string_bytes,
        ),
        (limits.maximum_sub_meshes, hard.maximum_sub_meshes),
        (limits.maximum_vertices, hard.maximum_vertices),
        (limits.maximum_indices, hard.maximum_indices),
        (limits.maximum_bones, hard.maximum_bones),
        (limits.maximum_channels, hard.maximum_channels),
        (limits.maximum_array_elements, hard.maximum_array_elements),
        (limits.maximum_auxiliary_bytes, hard.maximum_auxiliary_bytes),
        (
            limits.maximum_vertex_data_bytes,
            hard.maximum_vertex_data_bytes,
        ),
        (limits.maximum_decoded_bytes, hard.maximum_decoded_bytes),
        (limits.maximum_work_units, hard.maximum_work_units),
    ] {
        if limit == 0 || limit > cap {
            return Err(budget("Invalid/excessive raw Mesh limits"));
        }
    }
    Ok(())
}

struct Cursor<'a> {
    bytes: &'a [u8],
    position: usize,
    limits: RawMeshLimits,
    auxiliary_bytes: u64,
    string_bytes: u64,
    work_units: u64,
}
impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8], limits: RawMeshLimits) -> Self {
        Self {
            bytes,
            position: 0,
            limits,
            auxiliary_bytes: 0,
            string_bytes: 0,
            work_units: 0,
        }
    }
    fn position(&self) -> u64 {
        self.position as u64
    }
    fn remaining(&self) -> u64 {
        (self.bytes.len() - self.position) as u64
    }
    fn require(&self, length: u64, label: &str) -> Result<()> {
        if length > self.remaining() {
            return Err(invalid(&format!(
                "Truncated {label} at{}: need{length}, remain{}",
                self.position,
                self.remaining()
            )));
        }
        Ok(())
    }
    fn take(&mut self, length: u64, label: &str) -> Result<&'a [u8]> {
        self.require(length, label)?;
        let start = self.position;
        let count = usize::try_from(length).map_err(|_| invalid("Read size does not fitusize"))?;
        self.position = self
            .position
            .checked_add(count)
            .ok_or_else(|| invalid("Cursor end overflow"))?;
        Ok(&self.bytes[start..self.position])
    }
    fn skip(&mut self, length: u64, label: &str) -> Result<()> {
        self.take(length, label).map(|_| ())
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1, "u8")?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(
            self.take(2, "u16")?
                .try_into()
                .map_err(|_| invalid("u16 width"))?,
        ))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4, "u32")?
                .try_into()
                .map_err(|_| invalid("u32 width"))?,
        ))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(
            self.take(4, "i32")?
                .try_into()
                .map_err(|_| invalid("i32 width"))?,
        ))
    }
    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(
            self.take(8, "i64")?
                .try_into()
                .map_err(|_| invalid("i64 width"))?,
        ))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn finite(&mut self, label: &str) -> Result<f32> {
        let value = self.f32()?;
        if !value.is_finite() {
            return Err(invalid(&format!("Nonfinite {label}")));
        }
        Ok(value)
    }
    fn align4(&mut self) -> Result<()> {
        let next = self
            .position()
            .checked_add(3)
            .map(|value| value & !3)
            .ok_or_else(|| invalid("Cursor alignment overflow"))?;
        self.skip(next - self.position(), "align4")
    }
    fn length(&mut self, label: &str) -> Result<u64> {
        u64::try_from(self.i32()?).map_err(|_| invalid(&format!("Negative {label}")))
    }
    fn count(&mut self, max: u64, size: u64, label: &str) -> Result<u64> {
        let count = self.length(label)?;
        if count > max {
            return Err(budget(&format!(
                "{label} count exceeds{max} before read/allocation"
            )));
        }
        self.require(mul(count, size, label)?, label)?;
        Ok(count)
    }
    fn work(&mut self, count: u64, label: &str) -> Result<()> {
        self.work_units = cap_add(
            self.work_units,
            count,
            self.limits.maximum_work_units,
            label,
        )?;
        Ok(())
    }
    fn aux(&mut self, bytes: u64) -> Result<()> {
        self.auxiliary_bytes = cap_add(
            self.auxiliary_bytes,
            bytes,
            self.limits.maximum_auxiliary_bytes,
            "auxiliary bytes",
        )?;
        Ok(())
    }
    fn records(&mut self, size: u64, label: &str) -> Result<u64> {
        let count = self.count(self.limits.maximum_array_elements, size, label)?;
        let bytes = mul(count, size, label)?;
        self.aux(bytes)?;
        self.work(count, label)?;
        self.skip(bytes, label)?;
        Ok(count)
    }
    fn blob(&mut self, label: &str) -> Result<u64> {
        let bytes = self.length(label)?;
        self.aux(bytes)?;
        self.skip(bytes, label)?;
        Ok(bytes)
    }
    fn string(&mut self, label: &str) -> Result<String> {
        let count = self.count(self.limits.maximum_string_bytes, 1, label)?;
        self.string_bytes = cap_add(
            self.string_bytes,
            count,
            self.limits.maximum_total_string_bytes,
            "total strings",
        )?;
        self.work(count, label)?;
        let bytes = self.take(count, label)?;
        let value = std::str::from_utf8(bytes)
            .map_err(|_| invalid("Invalid UTF8 Mesh string"))?
            .to_owned();
        if count != 0 {
            self.align4()?;
        }
        Ok(value)
    }
}

fn read_blend_shapes(r: &mut Cursor<'_>) -> Result<BlendShapeCounts> {
    let vertices = r.records(40, "blend-shape vertices")?;
    let frames = r.records(12, "blend-shape frames")?;
    let channels = r.count(r.limits.maximum_array_elements, 16, "blend-shape channels")?;
    r.work(channels, "blend channel work")?;
    for _ in 0..channels {
        let _name = r.string("blend channel name")?;
        r.aux(12)?;
        r.skip(4, "blend channel name hash")?;
        let first = r.length("blend frame first")?;
        let count = r.length("blend frame count")?;
        if first.checked_add(count).is_none_or(|end| end > frames) {
            return Err(invalid("Blend channel frame range exceeds declared frames"));
        }
    }
    let full_weights = r.count(r.limits.maximum_array_elements, 4, "blend full weights")?;
    r.aux(mul(full_weights, 4, "blend weight bytes")?)?;
    r.work(full_weights, "blend weight work")?;
    for _ in 0..full_weights {
        r.finite("blend full weight")?;
    }
    Ok(BlendShapeCounts {
        vertices,
        frames,
        channels,
        full_weights,
    })
}

fn format_size(format: u8) -> Result<u64> {
    match format {
        0 | 10 | 11 => Ok(4),
        1 | 4 | 5 | 8 | 9 => Ok(2),
        2 | 3 | 6 | 7 => Ok(1),
        _ => Err(PreflightError::Unsupported(
            "Unknown Unity2019+ vertex format".into(),
        )),
    }
}
fn derive_streams(
    channels: &[RawChannel],
    vertices: u64,
    limits: RawMeshLimits,
) -> Result<Vec<RawStream>> {
    let count = channels
        .iter()
        .map(|channel| u64::from(channel.stream))
        .max()
        .unwrap_or(0)
        + 1;
    if count > limits.maximum_channels {
        return Err(budget("Inferred stream count exceeds channel cap"));
    }
    let mut streams = Vec::new();
    let mut offset = 0_u64;
    for ordinal in 0..count {
        let mut stride = 0_u64;
        for channel in channels
            .iter()
            .filter(|channel| u64::from(channel.stream) == ordinal && channel.dimension != 0)
        {
            if u64::from(channel.offset) != stride {
                return Err(PreflightError::Unsupported(
                    "Non-packed vertex stream channel offsets are outside fixed decoder layout"
                        .into(),
                ));
            }
            stride = stride
                .checked_add(mul(
                    u64::from(channel.dimension),
                    format_size(channel.format)?,
                    "channel byte width",
                )?)
                .ok_or_else(|| invalid("Stream stride overflow"))?;
        }
        streams.push(RawStream {
            ordinal: ordinal as usize,
            offset,
            stride,
        });
        offset = offset
            .checked_add(mul(vertices, stride, "stream bytes")?)
            .and_then(|value| value.checked_add(15))
            .map(|value| value & !15)
            .ok_or_else(|| invalid("Inferred stream offset overflow"))?;
    }
    Ok(streams)
}
fn validate_storage(
    channels: &[RawChannel],
    streams: &[RawStream],
    vertices: u64,
    bytes: u64,
) -> Result<()> {
    for channel in channels.iter().filter(|channel| channel.dimension != 0) {
        let stream = streams
            .get(usize::from(channel.stream))
            .ok_or_else(|| invalid("Missing inferred vertex stream"))?;
        if vertices != 0 {
            let width = mul(
                u64::from(channel.dimension),
                format_size(channel.format)?,
                "channel width",
            )?;
            let end = stream
                .offset
                .checked_add(mul(vertices - 1, stream.stride, "channel final vertex")?)
                .and_then(|value| value.checked_add(u64::from(channel.offset)))
                .and_then(|value| value.checked_add(width))
                .ok_or_else(|| invalid("Channel endpoint overflow"))?;
            if end > bytes {
                return Err(invalid(
                    "Vertex channel endpoint exceeds declared resident bytes",
                ));
            }
        }
    }
    Ok(())
}
fn skin_presence(channels: &[RawChannel], vertices: u64) -> Result<RawSkinPresence> {
    let weights = channels.get(12);
    let indices = channels.get(13);
    let w = weights.map_or(0, |channel| channel.dimension);
    let i = indices.map_or(0, |channel| channel.dimension);
    if weights.is_some_and(|channel| w != 0 && channel.format >= 6)
        || indices.is_some_and(|channel| i != 0 && channel.format < 6)
    {
        return Err(PreflightError::Unsupported(
            "Skin weight/index channel numeric kinds disagree with native fixed reader".into(),
        ));
    }
    Ok(RawSkinPresence {
        legacy_skin_serialized: false,
        weights_present: w != 0,
        indices_present: i != 0,
        weight_dimension_raw: weights.map(|channel| channel.dimension_raw),
        index_dimension_raw: indices.map(|channel| channel.dimension_raw),
        weight_components: weights.map(|channel| channel.dimension),
        index_components: indices.map(|channel| channel.dimension),
        weight_value_count: mul(vertices, u64::from(w), "raw skin weights")?,
        index_value_count: mul(vertices, u64::from(i), "raw skin indices")?,
        projection_status: "unverified_no_padding_synthesis_or_palette_join_claimed",
    })
}
fn decoded_components(channels: &[RawChannel], skin: bool) -> Result<u64> {
    let position = channels
        .first()
        .ok_or_else(|| PreflightError::Unsupported("Missing position channel".into()))?;
    if !(3..=4).contains(&position.dimension) || position.format >= 6 {
        return Err(PreflightError::Unsupported(
            "Unsupported position dimension/numeric kind".into(),
        ));
    }
    let mut components = 3_u64;
    for (ordinal, minimum, projection) in [(1, 3, 3), (4, 2, 2)] {
        if let Some(channel) = channels
            .get(ordinal)
            .filter(|channel| channel.dimension != 0)
        {
            if channel.dimension < minimum || channel.format >= 6 {
                return Err(PreflightError::Unsupported(
                    "Unsupported normal/UV0 channel".into(),
                ));
            }
            components += projection;
        }
    }
    if skin {
        components += 8;
    }
    // Conservative extra-channel allowance, although the current character
    // caller requests core Mesh without geometry-channel projection.
    components += channels
        .iter()
        .enumerate()
        .filter(|(index, _)| (2..=11).contains(index))
        .map(|(_, channel)| u64::from(channel.dimension))
        .sum::<u64>();
    Ok(components)
}
fn validate_indices(
    bytes: &[u8],
    offset: u64,
    count: u64,
    width: u64,
    vertices: u64,
) -> Result<()> {
    let mut cursor = Cursor::new(bytes, RawMeshLimits::default());
    cursor.skip(offset, "index start")?;
    for _ in 0..count {
        let value = if width == 2 {
            u64::from(cursor.u16()?)
        } else {
            u64::from(cursor.u32()?)
        };
        if value >= vertices {
            return Err(invalid("Source index exceeds declared vertex count"));
        }
    }
    Ok(())
}
fn component<'a>(
    bytes: &'a [u8],
    base: u64,
    channel: &RawChannel,
    streams: &[RawStream],
    vertex: u64,
    index: u64,
) -> Result<&'a [u8]> {
    let stream = streams
        .get(usize::from(channel.stream))
        .ok_or_else(|| invalid("Missing skin stream"))?;
    let width = format_size(channel.format)?;
    let offset = base
        .checked_add(stream.offset)
        .and_then(|value| value.checked_add(stream.stride.checked_mul(vertex)?))
        .and_then(|value| value.checked_add(u64::from(channel.offset)))
        .and_then(|value| value.checked_add(width.checked_mul(index)?))
        .ok_or_else(|| invalid("Skin component offset overflow"))?;
    let end = offset
        .checked_add(width)
        .ok_or_else(|| invalid("Skin component end overflow"))?;
    let begin = usize::try_from(offset).map_err(|_| invalid("Skin offset does not fitusize"))?;
    let end = usize::try_from(end).map_err(|_| invalid("Skin end does not fitusize"))?;
    bytes
        .get(begin..end)
        .ok_or_else(|| invalid("Skin component outside source bytes"))
}
fn validate_skin_values(
    bytes: &[u8],
    base: u64,
    channels: &[RawChannel],
    streams: &[RawStream],
    vertices: u64,
    bones: u64,
) -> Result<()> {
    if let Some(weights) = channels.get(12).filter(|channel| channel.dimension != 0) {
        for vertex in 0..vertices {
            for index in 0..u64::from(weights.dimension) {
                let raw = component(bytes, base, weights, streams, vertex, index)?;
                match weights.format {
                    0 => {
                        let value = f32::from_le_bytes(
                            raw.try_into().map_err(|_| invalid("Weight f32 width"))?,
                        );
                        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                            return Err(invalid("Nonfinite/out-of-range raw source weight"));
                        }
                    }
                    1 => {
                        let bits = u16::from_le_bytes(
                            raw.try_into().map_err(|_| invalid("Weight f16 width"))?,
                        );
                        if bits & 0x7c00 == 0x7c00
                            || bits & 0x8000 != 0 && bits & 0x7fff != 0
                            || bits & 0x7fff > 0x3c00
                        {
                            return Err(invalid("Nonfinite/out-of-range raw half weight"));
                        }
                    }
                    2 | 4 => {}
                    3 => {
                        if (raw[0] as i8) < 0 {
                            return Err(invalid("Negative SNorm8 raw weight"));
                        }
                    }
                    5 => {
                        if i16::from_le_bytes(
                            raw.try_into()
                                .map_err(|_| invalid("Weight SNorm16 width"))?,
                        ) < 0
                        {
                            return Err(invalid("Negative SNorm16 raw weight"));
                        }
                    }
                    _ => {
                        return Err(PreflightError::Unsupported(
                            "Unsupported raw weight numeric format".into(),
                        ));
                    }
                }
            }
        }
    }
    if let Some(indices) = channels.get(13).filter(|channel| channel.dimension != 0) {
        for vertex in 0..vertices {
            for index in 0..u64::from(indices.dimension) {
                let raw = component(bytes, base, indices, streams, vertex, index)?;
                let value = match indices.format {
                    6 => u64::from(raw[0]),
                    7 => u64::try_from(raw[0] as i8)
                        .map_err(|_| invalid("Negative SInt8 raw bone index"))?,
                    8 => u64::from(u16::from_le_bytes(
                        raw.try_into().map_err(|_| invalid("Bone u16 width"))?,
                    )),
                    9 => u64::try_from(i16::from_le_bytes(
                        raw.try_into().map_err(|_| invalid("Bone i16 width"))?,
                    ))
                    .map_err(|_| invalid("Negative SInt16 raw bone index"))?,
                    10 => u64::from(u32::from_le_bytes(
                        raw.try_into().map_err(|_| invalid("Bone u32 width"))?,
                    )),
                    11 => u64::try_from(i32::from_le_bytes(
                        raw.try_into().map_err(|_| invalid("Bone i32 width"))?,
                    ))
                    .map_err(|_| invalid("Negative SInt32 raw bone index"))?,
                    _ => {
                        return Err(PreflightError::Unsupported(
                            "Unsupported raw bone index format".into(),
                        ));
                    }
                };
                if value >= bones {
                    return Err(invalid("Raw bone index exceeds bind-pose palette count"));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Generated bytes only: no installed Mesh or numeric asset fixture.
    pub(crate) fn minimal_fixture() -> (Vec<u8>, RawMeshLayout<'static>) {
        (fixture(SkinFixture::Absent, false, 1).0, layout())
    }

    pub(crate) fn fixture_offsets() -> FixtureOffsets {
        fixture(SkinFixture::Absent, false, 1).1
    }

    pub(crate) struct FixtureOffsets {
        pub(crate) submesh: usize,
        pub(crate) bind_poses: usize,
        pub(crate) compression: usize,
        pub(crate) index_bytes: usize,
        pub(crate) index_data: usize,
        pub(crate) vertex_count: usize,
        pub(crate) channel_count: usize,
        pub(crate) channels: usize,
        pub(crate) vertex_bytes: usize,
        pub(crate) vertex_data: usize,
        pub(crate) packed_num_items: [usize; 10],
        pub(crate) packed_payload_length: [usize; 10],
        pub(crate) packed_payload: [usize; 10],
        pub(crate) packed_bit_size: [usize; 10],
        pub(crate) uv_info: usize,
        pub(crate) stream_offset: usize,
        pub(crate) stream_size: usize,
        pub(crate) stream_path_length: usize,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SkinFixture {
        Absent,
        Full,
        IndexOnly,
    }

    fn layout() -> RawMeshLayout<'static> {
        RawMeshLayout {
            unity_version: "2022.3.62f3",
            serialized_version: 22,
            endianness: 0,
            target_platform: 19,
            class_id: 43,
            serialized_type_class_id: 43,
            object_byte_start: 1024,
            old_type_hash: Some(TYPE_HASH),
            is_stripped_type: false,
            script_type_index: -1,
            script_id: None,
            type_tree_enabled: false,
        }
    }
    fn push_u32(bytes: &mut Vec<u8>, value: u32) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    fn push_f32(bytes: &mut Vec<u8>, value: f32) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    fn align(bytes: &mut Vec<u8>) {
        while !bytes.len().is_multiple_of(4) {
            bytes.push(0);
        }
    }
    fn set_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn audit(bytes: &[u8]) -> Result<RawMeshEvidence> {
        preflight_bytes(bytes, layout(), RawMeshLimits::default())
    }

    fn fixture(skin: SkinFixture, split_stream: bool, submeshes: u32) -> (Vec<u8>, FixtureOffsets) {
        let mut bytes = Vec::new();
        push_u32(&mut bytes, 9);
        bytes.extend_from_slice(b"synthetic");
        align(&mut bytes);
        push_u32(&mut bytes, submeshes);
        let submesh = bytes.len();
        for _ in 0..submeshes {
            for value in [0, 3, 0, 0, 0, 3] {
                push_u32(&mut bytes, value);
            }
            bytes.extend_from_slice(&[0; 24]);
        }
        for _ in 0..4 {
            push_u32(&mut bytes, 0);
        }
        let has_skin = skin != SkinFixture::Absent;
        push_u32(&mut bytes, u32::from(has_skin));
        let bind_poses = bytes.len();
        if has_skin {
            for index in 0..16 {
                push_f32(&mut bytes, if index % 5 == 0 { 1.0 } else { 0.0 });
            }
        }
        push_u32(&mut bytes, u32::from(has_skin));
        if has_skin {
            push_u32(&mut bytes, 17);
        }
        for _ in 0..3 {
            push_u32(&mut bytes, 0);
        }
        let compression = bytes.len();
        bytes.extend_from_slice(&[0, 1, 1, 1]);
        push_u32(&mut bytes, 0);
        let index_bytes = bytes.len();
        push_u32(&mut bytes, 6);
        let index_data = bytes.len();
        for value in [0_u16, 1, 2] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        align(&mut bytes);
        let vertex_count = bytes.len();
        push_u32(&mut bytes, 3);
        let channel_count = bytes.len();
        push_u32(&mut bytes, if has_skin { 14 } else { 1 });
        let channels = bytes.len();
        bytes.extend_from_slice(&[0, 0, 0, 3]);
        if has_skin {
            for _ in 1..12 {
                bytes.extend_from_slice(&[0; 4]);
            }
            match skin {
                SkinFixture::Full => {
                    bytes.extend_from_slice(&[
                        u8::from(split_stream),
                        if split_stream { 0 } else { 12 },
                        0,
                        4,
                    ]);
                    bytes.extend_from_slice(&[
                        u8::from(split_stream),
                        if split_stream { 16 } else { 28 },
                        6,
                        4,
                    ]);
                }
                SkinFixture::IndexOnly => {
                    bytes.extend_from_slice(&[0; 4]);
                    bytes.extend_from_slice(&[0, 12, 6, 1]);
                }
                SkinFixture::Absent => unreachable!(),
            }
        }
        let mut data = Vec::new();
        let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        for position in positions {
            for value in position {
                push_f32(&mut data, value);
            }
            if !split_stream {
                append_skin(&mut data, skin);
            }
        }
        if split_stream {
            while !data.len().is_multiple_of(16) {
                data.push(0);
            }
            for _ in 0..3 {
                append_skin(&mut data, skin);
            }
        }
        let vertex_bytes = bytes.len();
        push_u32(&mut bytes, data.len() as u32);
        let vertex_data = bytes.len();
        bytes.extend_from_slice(&data);
        align(&mut bytes);
        let mut packed_num_items = [0; 10];
        let mut packed_payload_length = [0; 10];
        let mut packed_payload = [0; 10];
        let mut packed_bit_size = [0; 10];
        for index in 0..10 {
            packed_num_items[index] = bytes.len();
            push_u32(&mut bytes, 0);
            if [0, 1, 2, 3, 7].contains(&index) {
                push_f32(&mut bytes, 0.0);
                push_f32(&mut bytes, 0.0);
            }
            packed_payload_length[index] = bytes.len();
            push_u32(&mut bytes, 0);
            packed_payload[index] = bytes.len();
            packed_bit_size[index] = bytes.len();
            bytes.push(0);
            align(&mut bytes);
        }
        let uv_info = bytes.len();
        push_u32(&mut bytes, 0);
        bytes.extend_from_slice(&[0; 24]);
        for _ in 0..4 {
            push_u32(&mut bytes, 0);
        }
        bytes.extend_from_slice(&[0; 8]);
        align(&mut bytes);
        let stream_offset = bytes.len();
        bytes.extend_from_slice(&0_i64.to_le_bytes());
        let stream_size = bytes.len();
        push_u32(&mut bytes, 0);
        let stream_path_length = bytes.len();
        push_u32(&mut bytes, 0);
        (
            bytes,
            FixtureOffsets {
                submesh,
                bind_poses,
                compression,
                index_bytes,
                index_data,
                vertex_count,
                channel_count,
                channels,
                vertex_bytes,
                vertex_data,
                packed_num_items,
                packed_payload_length,
                packed_payload,
                packed_bit_size,
                uv_info,
                stream_offset,
                stream_size,
                stream_path_length,
            },
        )
    }
    fn append_skin(data: &mut Vec<u8>, skin: SkinFixture) {
        match skin {
            SkinFixture::Absent => {}
            SkinFixture::Full => {
                for value in [1.0, 0.0, 0.0, 0.0] {
                    push_f32(data, value);
                }
                data.extend_from_slice(&[0; 4]);
            }
            SkinFixture::IndexOnly => data.push(0),
        }
    }

    #[test]
    fn generated_resident_triangle_consumes_exact_layout_and_preserves_flags() {
        let (mut bytes, layout) = minimal_fixture();
        let offsets = fixture_offsets();
        bytes[offsets.compression + 3] = 234;
        let proof = preflight_bytes(&bytes, layout, RawMeshLimits::default()).unwrap();
        assert_eq!(proof.consumed_bytes, bytes.len() as u64);
        assert_eq!(proof.vertex_count, 3);
        assert_eq!(proof.index_count, 3);
        assert_eq!(proof.sub_meshes.len(), 1);
        assert_eq!(proof.packed.len(), 10);
        assert_eq!(proof.channels[0].dimension_raw, 3);
        assert_eq!(proof.readability_raw, [1, 1, 234]);
        assert!(!proof.skin.legacy_skin_serialized);
        assert!(!proof.skin.weights_present);
    }

    #[test]
    fn unknown_layout_metadata_is_rejected_before_object_access() {
        let base = layout();
        for layout in [
            RawMeshLayout {
                unity_version: "2022.3.63f1",
                ..base
            },
            RawMeshLayout {
                serialized_version: 21,
                ..base
            },
            RawMeshLayout {
                endianness: 1,
                ..base
            },
            RawMeshLayout {
                target_platform: 5,
                ..base
            },
            RawMeshLayout {
                class_id: 42,
                ..base
            },
            RawMeshLayout {
                serialized_type_class_id: 42,
                ..base
            },
            RawMeshLayout {
                old_type_hash: Some([0; 16]),
                ..base
            },
            RawMeshLayout {
                old_type_hash: None,
                ..base
            },
            RawMeshLayout {
                is_stripped_type: true,
                ..base
            },
            RawMeshLayout {
                script_type_index: 0,
                ..base
            },
            RawMeshLayout {
                script_id: Some([0; 16]),
                ..base
            },
            RawMeshLayout {
                object_byte_start: 1025,
                ..base
            },
        ] {
            assert!(matches!(
                preflight_bytes(&[], layout, RawMeshLimits::default()),
                Err(PreflightError::Unsupported(_))
            ));
        }
        validate_layout(RawMeshLayout {
            type_tree_enabled: true,
            ..base
        })
        .unwrap();
    }

    #[test]
    fn every_truncation_is_rejected_without_panicking() {
        let (bytes, _) = minimal_fixture();
        for end in 0..bytes.len() {
            assert!(audit(&bytes[..end]).is_err(), "accepted truncation at{end}");
        }
    }

    #[test]
    fn signed_counts_and_vertex_caps_are_checked_before_storage() {
        let (source, _) = minimal_fixture();
        let offsets = fixture_offsets();
        let mut bytes = source.clone();
        set_u32(&mut bytes, 0, u32::MAX);
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
        let mut bytes = source.clone();
        set_u32(&mut bytes, offsets.submesh - 4, i32::MAX as u32);
        assert!(matches!(audit(&bytes), Err(PreflightError::Budget(_))));
        let mut bytes = source.clone();
        set_u32(&mut bytes, offsets.vertex_count, 50_001);
        assert!(matches!(audit(&bytes), Err(PreflightError::Budget(_))));
        let mut bytes = source.clone();
        set_u32(&mut bytes, offsets.channel_count, 17);
        assert!(matches!(audit(&bytes), Err(PreflightError::Budget(_))));
        let mut bytes = source;
        set_u32(&mut bytes, 0, 1025);
        assert!(matches!(audit(&bytes), Err(PreflightError::Budget(_))));
    }

    #[test]
    fn object_limits_and_absolute_end_overflow_are_checked_first() {
        let (bytes, base) = minimal_fixture();
        let limits = RawMeshLimits {
            maximum_object_bytes: bytes.len() as u64 - 1,
            ..RawMeshLimits::default()
        };
        assert!(matches!(
            preflight_bytes(&bytes, base, limits),
            Err(PreflightError::Budget(_))
        ));
        let layout = RawMeshLayout {
            object_byte_start: u64::MAX - 3,
            ..base
        };
        assert!(matches!(
            preflight_bytes(&bytes, layout, RawMeshLimits::default()),
            Err(PreflightError::Invalid(_))
        ));
        let limits = RawMeshLimits {
            maximum_vertices: 50_001,
            ..RawMeshLimits::default()
        };
        assert!(matches!(
            preflight_bytes(&bytes, base, limits),
            Err(PreflightError::Budget(_))
        ));
    }

    #[test]
    fn bind_pose_finiteness_and_raw_index_values_are_validated() {
        let (mut bytes, offsets) = fixture(SkinFixture::Full, false, 1);
        set_u32(&mut bytes, offsets.bind_poses, f32::NAN.to_bits());
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
        let (mut bytes, _) = minimal_fixture();
        let offsets = fixture_offsets();
        bytes[offsets.index_data..offsets.index_data + 2].copy_from_slice(&3_u16.to_le_bytes());
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
        let (mut bytes, _) = minimal_fixture();
        set_u32(&mut bytes, offsets.index_bytes, 5);
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
    }

    #[test]
    fn submesh_aliases_are_aggregated_and_only_verified_triangles_proceed() {
        let (bytes, _) = fixture(SkinFixture::Absent, false, 2);
        let limits = RawMeshLimits {
            maximum_indices: 5,
            ..RawMeshLimits::default()
        };
        assert!(matches!(
            preflight_bytes(&bytes, layout(), limits),
            Err(PreflightError::Budget(_))
        ));
        let (source, _) = minimal_fixture();
        let offset = fixture_offsets().submesh;
        for (field, value) in [(offset + 8, 1), (offset + 12, 1)] {
            let mut bytes = source.clone();
            set_u32(&mut bytes, field, value);
            assert!(matches!(audit(&bytes), Err(PreflightError::Unsupported(_))));
        }
        for (field, value) in [(offset, 2), (offset + 16, 2)] {
            let mut bytes = source.clone();
            set_u32(&mut bytes, field, value);
            assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
        }
    }

    #[test]
    fn aliased_submesh_output_work_is_charged_independently_of_shared_index_buffer() {
        let (bytes, _) = fixture(SkinFixture::Absent, false, 32);
        let proof = audit(&bytes).unwrap();
        assert_eq!(proof.index_count, 3);
        assert_eq!(
            proof
                .sub_meshes
                .iter()
                .map(|sub| u64::from(sub.index_count))
                .sum::<u64>(),
            96
        );
        // Without charging aliases this fixture uses fewer than100 units.
        // Thirty-two valid slices of the same three indices still require
        // ninety-six output-index copies; one shared source scan is not enough.
        let limits = RawMeshLimits {
            maximum_work_units: 100,
            ..RawMeshLimits::default()
        };
        assert!(matches!(
            preflight_bytes(&bytes, layout(), limits),
            Err(PreflightError::Budget(_))
        ));
    }

    #[test]
    fn raw_skin_counts_do_not_claim_library_padding_or_synthesized_weights() {
        let (bytes, _) = fixture(SkinFixture::Full, false, 1);
        let proof = audit(&bytes).unwrap();
        assert_eq!(proof.bind_pose_count, 1);
        assert_eq!(proof.bone_hash_count, 1);
        assert_eq!(proof.skin.weight_components, Some(4));
        assert_eq!(proof.skin.index_components, Some(4));
        assert_eq!(proof.skin.weight_value_count, 12);
        assert_eq!(proof.skin.index_value_count, 12);
        let (bytes, _) = fixture(SkinFixture::IndexOnly, false, 1);
        let proof = audit(&bytes).unwrap();
        assert!(!proof.skin.weights_present);
        assert_eq!(proof.skin.weight_value_count, 0);
        assert!(proof.skin.indices_present);
        assert_eq!(proof.skin.index_value_count, 3);
        assert_eq!(proof.skin.index_dimension_raw, Some(1));
        assert!(proof.skin.projection_status.starts_with("unverified"));
    }

    #[test]
    fn nonfinite_weights_and_out_of_palette_bone_indices_are_not_repaired() {
        let (source, offsets) = fixture(SkinFixture::Full, false, 1);
        for value in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
            let mut bytes = source.clone();
            set_u32(&mut bytes, offsets.vertex_data + 12, value.to_bits());
            assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
        }
        let mut bytes = source;
        bytes[offsets.vertex_data + 28] = 1;
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
    }

    #[test]
    fn skin_dimensions_high_bits_and_numeric_kinds_are_explicitly_unsupported() {
        let (source, offsets) = fixture(SkinFixture::Full, false, 1);
        for (field, value) in [
            (offsets.channels + 12 * 4 + 3, 0x84),
            (offsets.channels + 13 * 4 + 3, 5),
            (offsets.channels + 12 * 4 + 2, 6),
            (offsets.channels + 13 * 4 + 2, 0),
        ] {
            let mut bytes = source.clone();
            bytes[field] = value;
            assert!(matches!(audit(&bytes), Err(PreflightError::Unsupported(_))));
        }
    }

    #[test]
    fn inferred_streams_align_sixteen_but_last_endpoint_needs_no_padding() {
        let (bytes, _) = fixture(SkinFixture::Full, true, 1);
        let proof = audit(&bytes).unwrap();
        assert_eq!(proof.streams.len(), 2);
        assert_eq!(proof.streams[0].stride, 12);
        assert_eq!(proof.streams[1].offset, 48);
        assert_eq!(proof.streams[1].stride, 20);
        assert_eq!(proof.resident_vertex_bytes, 108);
        let (mut bytes, offsets) = fixture(SkinFixture::Full, false, 1);
        set_u32(&mut bytes, offsets.vertex_bytes, 95);
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
    }

    #[test]
    fn huge_zero_bit_count_is_budgeted_even_when_compression_is_unknown() {
        let (mut bytes, _) = minimal_fixture();
        let offsets = fixture_offsets();
        bytes[offsets.compression] = 1;
        set_u32(&mut bytes, offsets.packed_num_items[0], u32::MAX);
        assert!(matches!(audit(&bytes), Err(PreflightError::Budget(_))));
    }

    #[test]
    fn malformed_packet_storage_lengths_and_nonfinite_ranges_fail_preflight() {
        let (source, _) = minimal_fixture();
        let offsets = fixture_offsets();
        let mut bytes = source.clone();
        set_u32(&mut bytes, offsets.packed_num_items[0], 1);
        bytes[offsets.packed_bit_size[0]] = 1;
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
        let mut bytes = source.clone();
        set_u32(
            &mut bytes,
            offsets.packed_payload_length[0],
            i32::MAX as u32,
        );
        assert!(matches!(audit(&bytes), Err(PreflightError::Budget(_))));
        let mut bytes = source;
        set_u32(
            &mut bytes,
            offsets.packed_num_items[0] + 4,
            f32::NAN.to_bits(),
        );
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
    }

    #[test]
    fn bounded_nonempty_or_orphan_packed_storage_and_uv_descriptor_are_unsupported() {
        let (source, _) = minimal_fixture();
        let offsets = fixture_offsets();
        for items in [0, 1] {
            let mut bytes = source.clone();
            set_u32(&mut bytes, offsets.packed_num_items[0], items);
            set_u32(&mut bytes, offsets.packed_payload_length[0], 1);
            bytes.splice(offsets.packed_payload[0]..offsets.packed_payload[0], [0; 4]);
            bytes[offsets.packed_bit_size[0] + 4] = 8;
            assert!(matches!(audit(&bytes), Err(PreflightError::Unsupported(_))));
        }
        let mut bytes = source;
        set_u32(&mut bytes, offsets.uv_info, 1);
        assert!(matches!(audit(&bytes), Err(PreflightError::Unsupported(_))));
    }

    #[test]
    fn compressed_and_external_streams_are_not_decoded_or_resolved() {
        let (source, _) = minimal_fixture();
        let offsets = fixture_offsets();
        let mut bytes = source.clone();
        bytes[offsets.compression] = 1;
        assert!(matches!(audit(&bytes), Err(PreflightError::Unsupported(_))));
        let mut bytes = source.clone();
        bytes[offsets.stream_offset..offsets.stream_offset + 8]
            .copy_from_slice(&(-1_i64).to_le_bytes());
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
        let mut bytes = source.clone();
        set_u32(&mut bytes, offsets.stream_size, 1);
        assert!(matches!(audit(&bytes), Err(PreflightError::Invalid(_))));
        let mut bytes = source;
        set_u32(&mut bytes, offsets.stream_path_length, 4);
        bytes.extend_from_slice(b"mesh");
        assert!(matches!(audit(&bytes), Err(PreflightError::Unsupported(_))));
    }

    #[test]
    fn planned_output_and_aggregate_work_limits_precede_numeric_expansion() {
        let (bytes, layout) = minimal_fixture();
        let limits = RawMeshLimits {
            maximum_decoded_bytes: 59,
            ..RawMeshLimits::default()
        };
        assert!(matches!(
            preflight_bytes(&bytes, layout, limits),
            Err(PreflightError::Budget(_))
        ));
        let limits = RawMeshLimits {
            maximum_work_units: 25,
            ..RawMeshLimits::default()
        };
        assert!(matches!(
            preflight_bytes(&bytes, layout, limits),
            Err(PreflightError::Budget(_))
        ));
    }
}
