//! Bounded embedded-tree evidence. No guessed tree, texture decoder or payload retention.
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use unity_rs_core::{
    serialized::{SerializedFile, TypeTree, TypeTreeNode},
    source::Region,
    type_tree::{TypeTreeReadLimits, TypeValue},
};

const OBJECT: u64 = 16 * 1024;
const RETAINED: usize = 32 * 1024;
#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "value")]
pub(super) enum Scalar {
    Signed(i64),
    Unsigned(u64),
    Float32Bits(u32),
    LogicalBoolean(bool),
    DisplayString(String),
}
#[derive(Debug, Serialize)]
pub(super) struct FieldRecord {
    pub(super) path: String,
    pub(super) present: bool,
    pub(super) schema_type: Option<String>,
    pub(super) schema_bytes: Option<i32>,
    pub(super) value: Option<Scalar>,
}
#[derive(Debug, Serialize)]
pub(super) struct BlobEvidence {
    pub(super) kind: String,
    pub(super) offset: Option<u64>,
    pub(super) size: u64,
    pub(super) sha256: String,
}
#[derive(Debug, Serialize)]
pub(super) struct StreamDescriptor {
    pub(super) offset: u64,
    pub(super) size: u64,
    pub(super) path: String,
}
#[derive(Debug, Serialize)]
pub(super) struct RawMetadata {
    pub(super) tree_evidence: TreeEvidence,
    pub(super) sampler_color_code_semantics: &'static str,
    pub(super) fields: Vec<FieldRecord>,
    pub(super) image: BlobEvidence,
    pub(super) stream: Option<StreamDescriptor>,
    pub(super) platform_blob: Option<BlobEvidence>,
    pub(super) target_platform: i32,
    pub(super) layout_sha256: String,
}
#[derive(Debug, Serialize)]
pub(super) struct TreeEvidence {
    nodes: usize,
    maximum_source_level: u32,
    raw_and_resolved_name_bytes: usize,
    dynamic_reader_calls: usize,
    full_value_dropped_before_return: bool,
    retained_metadata_accounted_bytes: usize,
    maximum_object_bytes: u64,
    maximum_embedded_nodes: usize,
    maximum_embedded_depth: usize,
    maximum_embedded_name_bytes: usize,
    maximum_depth: usize,
    maximum_values: usize,
    maximum_array_elements: usize,
    maximum_string_bytes: usize,
    maximum_typeless_bytes: usize,
    maximum_byte_array_bytes: usize,
    maximum_materialized_bytes: usize,
}
impl RawMetadata {
    pub(super) fn integer(&self, path: &str) -> Result<i64, String> {
        match self
            .fields
            .iter()
            .find(|f| f.path == path)
            .and_then(|f| f.value.as_ref())
        {
            Some(Scalar::Signed(n)) => Ok(*n),
            _ => Err(format!(
                "Texture metadata {path} is not a present signed scalar"
            )),
        }
    }
    pub(super) fn unsigned(&self, path: &str) -> Result<u64, String> {
        match self
            .fields
            .iter()
            .find(|f| f.path == path)
            .and_then(|f| f.value.as_ref())
        {
            Some(Scalar::Unsigned(n)) => Ok(*n),
            _ => Err(format!(
                "Texture metadata {path} is not a present unsigned scalar"
            )),
        }
    }
    pub(super) fn has(&self, path: &str) -> bool {
        self.fields.iter().any(|f| f.path == path && f.present)
    }
}
#[derive(Clone, Copy)]
enum Kind {
    I32,
    U32,
    U64,
    Bool,
    F32,
    Text,
    Blob,
    Record(&'static str, i32),
}
struct Spec {
    path: &'static str,
    kind: Kind,
    required: bool,
}
const SPECS: &[Spec] = &[
    Spec {
        path: "m_Name",
        kind: Kind::Text,
        required: true,
    },
    Spec {
        path: "m_ForcedFallbackFormat",
        kind: Kind::I32,
        required: false,
    },
    Spec {
        path: "m_DownscaleFallback",
        kind: Kind::Bool,
        required: false,
    },
    Spec {
        path: "m_IsAlphaChannelOptional",
        kind: Kind::Bool,
        required: false,
    },
    Spec {
        path: "m_Width",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_Height",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_CompleteImageSize",
        kind: Kind::U32,
        required: true,
    },
    Spec {
        path: "m_MipsStripped",
        kind: Kind::I32,
        required: false,
    },
    Spec {
        path: "m_TextureFormat",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_MipCount",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_IsReadable",
        kind: Kind::Bool,
        required: false,
    },
    Spec {
        path: "m_IsPreProcessed",
        kind: Kind::Bool,
        required: false,
    },
    Spec {
        path: "m_IgnoreMasterTextureLimit",
        kind: Kind::Bool,
        required: false,
    },
    Spec {
        path: "m_IgnoreMipmapLimit",
        kind: Kind::Bool,
        required: false,
    },
    Spec {
        path: "m_StreamingMipmaps",
        kind: Kind::Bool,
        required: false,
    },
    Spec {
        path: "m_StreamingMipmapsPriority",
        kind: Kind::I32,
        required: false,
    },
    Spec {
        path: "m_MipmapLimitGroupName",
        kind: Kind::Text,
        required: false,
    },
    Spec {
        path: "m_AlphaIsTransparency",
        kind: Kind::Bool,
        required: false,
    },
    Spec {
        path: "m_ImageCount",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_TextureDimension",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_TextureSettings",
        kind: Kind::Record("GLTextureSettings", 24),
        required: true,
    },
    Spec {
        path: "m_TextureSettings/m_FilterMode",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_TextureSettings/m_Aniso",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_TextureSettings/m_MipBias",
        kind: Kind::F32,
        required: true,
    },
    Spec {
        path: "m_TextureSettings/m_WrapU",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_TextureSettings/m_WrapV",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_TextureSettings/m_WrapW",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_LightmapFormat",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_ColorSpace",
        kind: Kind::I32,
        required: true,
    },
    Spec {
        path: "m_PlatformBlob",
        kind: Kind::Blob,
        required: false,
    },
    Spec {
        path: "image data",
        kind: Kind::Blob,
        required: true,
    },
    Spec {
        path: "m_StreamData",
        kind: Kind::Record("StreamingInfo", -1),
        required: false,
    },
    Spec {
        path: "m_StreamData/offset",
        kind: Kind::U64,
        required: false,
    },
    Spec {
        path: "m_StreamData/size",
        kind: Kind::U32,
        required: false,
    },
    Spec {
        path: "m_StreamData/path",
        kind: Kind::Text,
        required: false,
    },
];

pub(super) fn read(file: &SerializedFile, oi: usize) -> Result<RawMetadata, String> {
    read_bound(file, oi, || {})
}
#[cfg(test)]
pub(super) fn read_with_hook(
    file: &SerializedFile,
    oi: usize,
    before: impl FnMut(),
) -> Result<RawMetadata, String> {
    read_bound(file, oi, before)
}
fn read_bound(
    file: &SerializedFile,
    oi: usize,
    mut before: impl FnMut(),
) -> Result<RawMetadata, String> {
    let object = file
        .objects
        .get(oi)
        .ok_or("Texture metadata object index out of bounds")?;
    if object.class_id != 28 || object.byte_size > OBJECT || object.byte_size == 0 {
        return Err("Texture metadata requires class28/object1..16KiB before TypeTree read".into());
    }
    if file.header.version.0 != 22
        || file.header.endianness != 0
        || file.target_platform != 19
        || file.unity_version.full_version != "2022.3.62f3"
    {
        return Err("Texture metadata requires Unity2022.3.62f3/22/LE/platform19".into());
    }
    let tree = file.object_type_tree(oi).map_err(|e| e.to_string())?;
    let plan = preflight(tree)?;
    let region = file.object_region(oi).map_err(|e| e.to_string())?;
    if region.len() != object.byte_size {
        return Err("Texture metadata object Region size mismatch".into());
    }
    before();
    let value = file
        .read_type_tree_value_with_limits(
            oi,
            TypeTreeReadLimits {
                maximum_depth: 32,
                maximum_values: 4096,
                maximum_array_elements: 4096,
                maximum_string_bytes: 1024,
                maximum_typeless_bytes: 16 * 1024,
                maximum_byte_array_bytes: 16 * 1024,
                maximum_materialized_bytes: 1024 * 1024,
            },
        )
        .map_err(|e| e.to_string())?;
    let mut result = extract(tree, &plan, &value, &region, file.target_platform);
    drop(value); // Full dynamic metadata/payload byte arrays never escape.
    if let Ok(raw) = &mut result {
        raw.tree_evidence.full_value_dropped_before_return = true;
    }
    result
}

fn node_at(tree: &TypeTree, path: &str) -> Result<Option<usize>, String> {
    let mut parent = 0;
    for component in path.split('/') {
        let level = tree.nodes[parent].level;
        let mut found = None;
        for (i, node) in tree
            .nodes
            .iter()
            .enumerate()
            .skip(parent + 1)
            .take_while(|(_, n)| n.level > level)
        {
            if node.level == level + 1 && node.field_name == component && found.replace(i).is_some()
            {
                return Err(format!("Duplicate embedded texture path {path}"));
            }
        }
        match found {
            Some(i) => parent = i,
            None => return Ok(None),
        }
    }
    Ok(Some(parent))
}
fn preflight(tree: &TypeTree) -> Result<Vec<Option<usize>>, String> {
    if tree.nodes.is_empty() || tree.nodes.len() > 512 {
        return Err("Texture embedded tree node cap512 before dynamic read".into());
    }
    let mut names = tree.string_buffer.len();
    for (i, n) in tree.nodes.iter().enumerate() {
        if n.level > 32
            || (i == 0 && n.level != 0)
            || (i > 0 && (n.level == 0 || n.level > tree.nodes[i - 1].level + 1))
        {
            return Err("Texture embedded tree depth/shape cap32 before dynamic read".into());
        }
        names = names
            .checked_add(n.type_name.len())
            .and_then(|v| v.checked_add(n.field_name.len()))
            .filter(|v| *v <= RETAINED)
            .ok_or("Texture embedded raw/resolved names exceed32KiB before dynamic read")?;
    }
    if tree.nodes[0].type_name != "Texture2D" {
        return Err("Texture embedded root class is not Texture2D".into());
    }
    let stream = node_at(tree, "m_StreamData")?.is_some();
    let mut plan = Vec::new();
    plan.try_reserve_exact(SPECS.len())
        .map_err(|e| e.to_string())?;
    for spec in SPECS {
        let found = node_at(tree, spec.path)?;
        if found.is_none() && (spec.required || (stream && spec.path.starts_with("m_StreamData/")))
        {
            return Err(format!(
                "Required texture embedded path {} missing",
                spec.path
            ));
        }
        if let Some(i) = found {
            validate_kind(&tree.nodes[i], spec)?;
        }
        plan.push(found);
    }
    Ok(plan)
}
fn validate_kind(node: &TypeTreeNode, spec: &Spec) -> Result<(), String> {
    let kind = node.type_name.as_str();
    let width = node.byte_size;
    let okay = match spec.kind {
        Kind::I32 => matches!(kind, "int" | "SInt32") && width == 4,
        Kind::U32 => matches!(kind, "UInt32" | "unsigned int") && width == 4,
        Kind::U64 => matches!(kind, "UInt64" | "unsigned long long" | "FileSize") && width == 8,
        Kind::Bool => kind == "bool" && width == 1,
        Kind::F32 => kind == "float" && width == 4,
        Kind::Text => kind == "string" && width == -1,
        Kind::Blob => matches!(kind, "TypelessData" | "vector") && width == -1,
        Kind::Record(expected, bytes) => kind == expected && width == bytes,
    };
    if !okay {
        return Err(format!(
            "Texture schema {} expected exact scalar kind/width; actual {kind}/{width}",
            spec.path
        ));
    }
    Ok(())
}
fn value_at<'a>(value: &'a TypeValue, path: &str) -> Result<Option<&'a TypeValue>, String> {
    let mut value = value;
    for component in path.split('/') {
        let TypeValue::Object(fields) = value else {
            return Err(format!("Texture value parent of {path} is not Object"));
        };
        let mut values = fields.iter().filter(|f| f.name == component);
        let first = values.next();
        if values.next().is_some() {
            return Err(format!("Duplicate dynamic texture path {path}"));
        }
        match first {
            Some(f) => value = &f.value,
            None => return Ok(None),
        }
    }
    Ok(Some(value))
}
fn charge(used: &mut usize, bytes: usize) -> Result<(), String> {
    *used = used
        .checked_add(bytes)
        .filter(|n| *n <= RETAINED)
        .ok_or("Retained texture metadata exceeds32KiB before copy/format")?;
    Ok(())
}
fn extract(
    tree: &TypeTree,
    plan: &[Option<usize>],
    value: &TypeValue,
    region: &Region,
    target_platform: i32,
) -> Result<RawMetadata, String> {
    let mut used = std::mem::size_of::<RawMetadata>() + 4096; // blobs/stream/hashes/fixed metadata allowance.
    let mut order = Vec::new();
    order
        .try_reserve_exact(SPECS.len())
        .map_err(|e| e.to_string())?;
    // Admission pass borrows values. No source name/string copy or hash format yet.
    for (ordinal, (spec, node)) in SPECS.iter().zip(plan).enumerate() {
        let source = value_at(value, spec.path)?;
        if source.is_some() != node.is_some() {
            return Err(format!(
                "Texture schema/value presence differs for {}",
                spec.path
            ));
        }
        let mut size = std::mem::size_of::<FieldRecord>() + spec.path.len();
        if let Some(i) = node {
            size = size
                .checked_add(tree.nodes[*i].type_name.len())
                .ok_or("Metadata type name overflow")?;
        }
        if let Some(TypeValue::String(text)) = source {
            if text.len() > 1024 {
                return Err("Selected texture display/path string exceeds1024B".into());
            }
            size = size
                .checked_add(text.len())
                .ok_or("Metadata display string overflow")?;
            if spec.path == "m_StreamData/path" {
                size = size.checked_add(text.len()).ok_or("Stream path overflow")?;
            }
        }
        charge(&mut used, size)?;
        order.push((node.unwrap_or(usize::MAX), ordinal));
    }
    order.sort_unstable(); // Source schema order; explicit missing optionals follow in spec order.
    let mut fields = Vec::new();
    fields
        .try_reserve_exact(SPECS.len())
        .map_err(|e| e.to_string())?;
    for (_, ordinal) in order {
        let spec = &SPECS[ordinal];
        let node = plan[ordinal].map(|i| &tree.nodes[i]);
        let source = value_at(value, spec.path)?;
        let scalar = match (spec.kind, source) {
            (_, None) | (Kind::Blob, Some(_)) => None,
            (Kind::Record(_, _), Some(TypeValue::Object(_))) => None,
            (Kind::I32, Some(TypeValue::Signed(n))) if i32::try_from(*n).is_ok() => {
                Some(Scalar::Signed(*n))
            }
            (Kind::U32, Some(TypeValue::Unsigned(n))) if u32::try_from(*n).is_ok() => {
                Some(Scalar::Unsigned(*n))
            }
            (Kind::U64, Some(TypeValue::Unsigned(n))) => Some(Scalar::Unsigned(*n)),
            (Kind::Bool, Some(TypeValue::Boolean(b))) => Some(Scalar::LogicalBoolean(*b)),
            (Kind::F32, Some(TypeValue::Float32(n))) => Some(Scalar::Float32Bits(n.to_bits())),
            (Kind::Text, Some(TypeValue::String(s))) => Some(Scalar::DisplayString(s.clone())),
            _ => {
                return Err(format!(
                    "Texture dynamic type/range differs from exact schema {}",
                    spec.path
                ));
            }
        };
        fields.push(FieldRecord {
            path: spec.path.into(),
            present: node.is_some(),
            schema_type: node.map(|n| n.type_name.clone()),
            schema_bytes: node.map(|n| n.byte_size),
            value: scalar,
        });
    }
    let image = blob(
        value_at(value, "image data")?.ok_or("Missing image data value")?,
        region,
    )?;
    let platform_blob = value_at(value, "m_PlatformBlob")?
        .map(|v| blob(v, region))
        .transpose()?;
    let mut result = RawMetadata {
        tree_evidence: TreeEvidence {
            nodes: tree.nodes.len(),
            maximum_source_level: tree.nodes.iter().map(|n| n.level).max().unwrap_or(0),
            raw_and_resolved_name_bytes: tree.string_buffer.len()
                + tree
                    .nodes
                    .iter()
                    .map(|n| n.type_name.len() + n.field_name.len())
                    .sum::<usize>(),
            dynamic_reader_calls: 1,
            full_value_dropped_before_return: false,
            retained_metadata_accounted_bytes: used,
            maximum_object_bytes: OBJECT,
            maximum_embedded_nodes: 512,
            maximum_embedded_depth: 32,
            maximum_embedded_name_bytes: RETAINED,
            maximum_depth: 32,
            maximum_values: 4096,
            maximum_array_elements: 4096,
            maximum_string_bytes: 1024,
            maximum_typeless_bytes: 16 * 1024,
            maximum_byte_array_bytes: 16 * 1024,
            maximum_materialized_bytes: 1024 * 1024,
        },
        sampler_color_code_semantics: "Unknown native sampler/encoding interpretation; source integer codes and float32 bits only",
        fields,
        image,
        platform_blob,
        stream: None,
        target_platform,
        layout_sha256: layout_digest(tree),
    };
    if result.has("m_StreamData") {
        let path = match value_at(value, "m_StreamData/path")? {
            Some(TypeValue::String(s)) => s.clone(),
            _ => return Err("Stream path is not a string".into()),
        };
        result.stream = Some(StreamDescriptor {
            offset: result.unsigned("m_StreamData/offset")?,
            size: result.unsigned("m_StreamData/size")?,
            path,
        });
    }
    Ok(result)
}
fn blob(value: &TypeValue, region: &Region) -> Result<BlobEvidence, String> {
    let (kind, offset, size, sha256) = match value {
        TypeValue::TypelessData { offset, size } => {
            if *size > OBJECT {
                return Err("Texture typeless data exceeds16KiB".into());
            }
            let bytes = region
                .subregion(*offset, *size)
                .map_err(|e| e.to_string())?;
            let mut reader = bytes.cursor();
            let mut remaining = *size;
            let mut hash = Sha256::new();
            let mut buffer = [0; 4096];
            while remaining != 0 {
                let count = remaining.min(buffer.len() as u64) as usize;
                reader
                    .read_exact(&mut buffer[..count])
                    .map_err(|e| e.to_string())?;
                hash.update(&buffer[..count]);
                remaining -= count as u64;
            }
            (
                "TypelessData",
                Some(*offset),
                *size,
                format!("{:x}", hash.finalize()),
            )
        }
        TypeValue::ByteArray { bytes, .. } => {
            if bytes.len() > OBJECT as usize {
                return Err("Texture byte array exceeds16KiB".into());
            }
            (
                "ByteArray",
                None,
                bytes.len() as u64,
                format!("{:x}", Sha256::digest(bytes)),
            )
        }
        _ => return Err("Texture blob is neither public TypelessData nor ByteArray".into()),
    };
    Ok(BlobEvidence {
        kind: kind.into(),
        offset,
        size,
        sha256,
    })
}
fn layout_digest(tree: &TypeTree) -> String {
    let mut h = Sha256::new();
    h.update(b"unturned-content016-embedded-texture-tree-v1\0");
    h.update((tree.nodes.len() as u64).to_le_bytes());
    for n in &tree.nodes {
        for s in [&n.type_name, &n.field_name] {
            h.update((s.len() as u64).to_le_bytes());
            h.update(s.as_bytes());
        }
        h.update(n.level.to_le_bytes());
        h.update(n.byte_size.to_le_bytes());
        h.update(n.index.to_le_bytes());
        h.update(n.type_flags.to_le_bytes());
        h.update(n.version.to_le_bytes());
        h.update(n.meta_flags.to_le_bytes());
        h.update(n.reference_type_hash.to_le_bytes());
    }
    h.update((tree.string_buffer.len() as u64).to_le_bytes());
    h.update(&tree.string_buffer);
    format!("{:x}", h.finalize())
}

#[cfg(test)]
#[path = "metadata_tests.rs"]
mod tests;
