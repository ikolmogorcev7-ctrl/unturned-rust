//! CONTENT-011 full logical AnimationClip layout evidence. No clip parser.
use crate::bundle::{BundleReader, character::snapshot};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};
use unity_rs_core::{
    serialized::{SerializedFile, TypeTree},
    source::Region,
};

const TYPE_HASH: [u8; 16] = [
    0xb4, 0x37, 0x7c, 0x9e, 0xcd, 0xec, 0x90, 0x3d, 0x98, 0x5c, 0xe3, 0xc6, 0x69, 0x30, 0x8f, 0xaa,
];
const DOMAIN: &[u8] = b"unturned-content011-animation-layout-v1\0unity-rs-core=0.6.3\0Unity=2022.3.62f3\0serialized=22\0LE\0platform=19\0class=74\0";
const FINGERPRINT: &str = "749db6e21a4305c0b93b840b6484539f4ef9d3fbf2af4defd0e588781e2ccdf3";
const MAX_OBJECT: u64 = 64 * 1024;
const MAX_CLIPS: u64 = 2;
const MAX_SOURCE_BYTES: u64 = MAX_CLIPS * MAX_OBJECT;
const REFERENCE_PATH: &str = "Bundles/core.masterbundle";
const REFERENCE_SIZE: u64 = 117_317_144;
const REFERENCE_SHA: &str = "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum LayoutError {
    Unsupported(String),
    Invalid(String),
    Budget(String),
}
impl std::fmt::Display for LayoutError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(e) | Self::Invalid(e) | Self::Budget(e) => out.write_str(e),
        }
    }
}
impl std::error::Error for LayoutError {}
type Result<T> = std::result::Result<T, LayoutError>;

/// No public constructor or Deserialize. A fingerprint string alone is not proof.
#[derive(Clone, Debug, Serialize)]
pub struct LayoutProof {
    fingerprint: String,
    node_count: usize,
}
impl LayoutProof {
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub fn node_count(&self) -> usize {
        self.node_count
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LayoutReference {
    pub source: crate::cache::SourceFile,
    pub sources_verified_unchanged: bool,
    pub serialized_file: String,
    pub witness_path_id: String,
    pub unity_version: String,
    pub serialized_version: u32,
    pub endianness: u8,
    pub target_platform: i32,
    pub old_type_hash: String,
    pub node_count: usize,
    pub fingerprint: String,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct GateLimits {
    pub maximum_object_bytes: u64,
}
impl Default for GateLimits {
    fn default() -> Self {
        Self {
            maximum_object_bytes: MAX_OBJECT,
        }
    }
}

/// Per-pass budget. Selection preflight and numeric capture use distinct passes;
/// neither changes the accepted legacy reader's counters. Failed reads count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GateBudget {
    pub hashed_objects: u64,
    pub hashed_bytes: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct ClipContext<'a> {
    pub unity_version: &'a str,
    pub serialized_version: u32,
    pub endianness: u8,
    pub target_platform: i32,
    pub class_id: i32,
    pub serialized_type_class_id: i32,
    pub object_byte_start: u64,
    pub object_bytes: u64,
    pub expected_sha256: &'a str,
    pub old_type_hash: Option<[u8; 16]>,
    pub is_stripped_type: bool,
    pub script_type_index: i16,
    pub script_id: Option<[u8; 16]>,
    /// Observed metadata, not interchangeable with is_stripped_type. If true,
    /// the adapter must verify the target's complete TypeTree before this gate.
    pub type_tree_enabled: bool,
    pub layout_proof: &'a LayoutProof,
}

struct TypeContext<'a> {
    unity_version: &'a str,
    serialized_version: u32,
    endianness: u8,
    target_platform: i32,
    class_id: i32,
    type_class_id: i32,
    old_type_hash: Option<[u8; 16]>,
    is_stripped_type: bool,
    script_type_index: i16,
    script_id: Option<[u8; 16]>,
}
fn validate_type(context: TypeContext<'_>) -> Result<()> {
    if context.unity_version != "2022.3.62f3"
        || context.serialized_version != 22
        || context.endianness != 0
        || context.target_platform != 19
        || context.class_id != 74
        || context.type_class_id != 74
        || context.old_type_hash != Some(TYPE_HASH)
        || context.is_stripped_type
        || context.script_type_index != -1
        || context.script_id.is_some()
    {
        return Err(LayoutError::Unsupported("Unverified AnimationClip class/script/layout context: requires Unity2022.3.62f3/format22/LE/platform19/class74/typehashb4377c9ecdec903d985ce3c669308faa/unstripped/scriptindex-1/noScriptId".into()));
    }
    Ok(())
}

/// Full logical field map, independently matched to the original core TypeTree
/// and exact-version external dump. No huge duplicate map or clip walker.
pub fn verify_layout_tree(tree: &TypeTree) -> Result<LayoutProof> {
    let fingerprint = fingerprint_tree(tree)?;
    if fingerprint != FINGERPRINT {
        return Err(LayoutError::Unsupported(format!(
            "Unverified complete AnimationClip logical layout fingerprint={fingerprint}"
        )));
    }
    Ok(LayoutProof {
        fingerprint,
        node_count: 529,
    })
}

fn fingerprint_tree(tree: &TypeTree) -> Result<String> {
    if tree.nodes.len() != 529 {
        return Err(LayoutError::Unsupported(
            "AnimationClip layout requires exactly529logical nodes".into(),
        ));
    }
    if tree.string_buffer.len() > 64 * 1024 {
        return Err(LayoutError::Budget(
            "AnimationClip layout string table exceeds64KiB".into(),
        ));
    }
    let mut hash = Sha256::new();
    hash.update(DOMAIN);
    hash.update(TYPE_HASH);
    hash.update((tree.nodes.len() as u64).to_le_bytes());
    for node in &tree.nodes {
        if node.type_name.len() > 128 || node.field_name.len() > 128 || node.level > 64 {
            return Err(LayoutError::Budget(
                "AnimationClip layout node string/depth cap".into(),
            ));
        }
        for value in [&node.type_name, &node.field_name] {
            hash.update((value.len() as u64).to_le_bytes());
            hash.update(value.as_bytes());
        }
        for value in [
            node.byte_size,
            node.meta_flags,
            node.version,
            node.index,
            node.type_flags,
        ] {
            hash.update(value.to_le_bytes());
        }
        hash.update(node.level.to_le_bytes());
        hash.update(node.reference_type_hash.to_le_bytes());
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Metadata checks precede object I/O. The reference witness has its own
/// metadata-only path; its object size is deliberately not a numeric clip cap.
pub fn validate_context(context: ClipContext<'_>, limits: GateLimits) -> Result<()> {
    if limits.maximum_object_bytes == 0 || limits.maximum_object_bytes > MAX_OBJECT {
        return Err(LayoutError::Budget(
            "Invalid/excessive AnimationClip gate limits".into(),
        ));
    }
    if context.layout_proof.node_count != 529 || context.layout_proof.fingerprint != FINGERPRINT {
        return Err(LayoutError::Unsupported(
            "Missing verified AnimationClip complete-layout proof".into(),
        ));
    }
    validate_type(TypeContext {
        unity_version: context.unity_version,
        serialized_version: context.serialized_version,
        endianness: context.endianness,
        target_platform: context.target_platform,
        class_id: context.class_id,
        type_class_id: context.serialized_type_class_id,
        old_type_hash: context.old_type_hash,
        is_stripped_type: context.is_stripped_type,
        script_type_index: context.script_type_index,
        script_id: context.script_id,
    })?;
    if !context.object_byte_start.is_multiple_of(4) || context.object_bytes == 0 {
        return Err(LayoutError::Invalid(
            "AnimationClip object requires nonempty/aligned source span".into(),
        ));
    }
    context
        .object_byte_start
        .checked_add(context.object_bytes)
        .ok_or_else(|| LayoutError::Invalid("AnimationClip absolute object end overflow".into()))?;
    if context.object_bytes > limits.maximum_object_bytes {
        return Err(LayoutError::Budget(
            "AnimationClip source object exceeds64KiB/caller cap before I/O".into(),
        ));
    }
    if context.expected_sha256.len() != 64
        || !context
            .expected_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(LayoutError::Invalid(
            "AnimationClip source SHA256 requires64lowercase hex digits".into(),
        ));
    }
    Ok(())
}

/// The adapter owns the private immutable Region and must use that SAME source
/// for the existing public typed parser. No whole-clip Vec or packet materialize.
/// Context/length/aggregate caps precede reads; SHA failure means parser0.
pub fn read_bound_clip<T>(
    context: ClipContext<'_>,
    region: &Region,
    limits: GateLimits,
    budget: &mut GateBudget,
    parse: impl FnOnce() -> std::result::Result<T, String>,
) -> Result<T> {
    validate_context(context, limits)?;
    if region.len() != context.object_bytes {
        return Err(LayoutError::Invalid(
            "AnimationClip Region length differs from source object identity".into(),
        ));
    }
    let next_objects = budget
        .hashed_objects
        .checked_add(1)
        .filter(|n| *n <= MAX_CLIPS)
        .ok_or_else(|| {
            LayoutError::Budget("AnimationClip gate pass exceeds2objects before I/O".into())
        })?;
    let next_bytes = budget
        .hashed_bytes
        .checked_add(context.object_bytes)
        .filter(|n| *n <= MAX_SOURCE_BYTES)
        .ok_or_else(|| {
            LayoutError::Budget("AnimationClip gate pass exceeds128KiB before I/O".into())
        })?;
    budget.hashed_objects = next_objects;
    budget.hashed_bytes = next_bytes;
    let mut hash = Sha256::new();
    let mut cursor = region.cursor();
    let mut remaining = context.object_bytes;
    let mut buffer = [0; 16 * 1024];
    while remaining != 0 {
        let length = remaining.min(buffer.len() as u64) as usize;
        cursor
            .read_exact(&mut buffer[..length])
            .map_err(|e| LayoutError::Invalid(e.to_string()))?;
        hash.update(&buffer[..length]);
        remaining -= length as u64;
    }
    if format!("{:x}", hash.finalize()) != context.expected_sha256 {
        return Err(LayoutError::Invalid(
            "AnimationClip immutable source SHA256 mismatch before numeric parser".into(),
        ));
    }
    parse().map_err(LayoutError::Invalid)
}

/// Bounded metadata-only reference loader. The117MiB private copied source and
/// expanded bundle are dropped before returning the small proof/reference DTO.
pub fn load_original_layout(root: &Path, scratch: &Path) -> Result<(LayoutProof, LayoutReference)> {
    let invalid = LayoutError::Invalid;
    let root = crate::source_io::plain_directory(root).map_err(invalid)?;
    let scratch = crate::source_io::plain_directory(scratch).map_err(invalid)?;
    if crate::source_io::within(&scratch, &root) {
        return Err(LayoutError::Invalid(
            "AnimationClip layout scratch must be outside source installation".into(),
        ));
    }
    let source =
        crate::source_io::fingerprint(&root, REFERENCE_PATH, REFERENCE_SIZE).map_err(invalid)?;
    if source.bytes != REFERENCE_SIZE || source.sha256 != REFERENCE_SHA {
        return Err(LayoutError::Unsupported(
            "AnimationClip layout reference requires exact core.masterbundle SHA256/size".into(),
        ));
    }
    let (proof, serialized_file, witness_path_id, version, format, endian, platform) = {
        let copied = snapshot(&root, &scratch, &source).map_err(invalid)?;
        let reference = BundleReader::open(copied.path(), &scratch).map_err(invalid)?;
        let mut found = None;
        let mut scanned = 0_u64;
        'files: for loaded in reference.collection.serialized_files() {
            for (index, object) in loaded.file.objects.iter().enumerate() {
                scanned = scanned
                    .checked_add(1)
                    .filter(|n| *n <= 300_000)
                    .ok_or_else(|| {
                        LayoutError::Budget("AnimationClip layout object-scan cap".into())
                    })?;
                if object.class_id != 74 {
                    continue;
                }
                validate_reference_type(&loaded.file, index)?;
                if loaded.path.len() > 1024 || loaded.path.chars().any(char::is_control) {
                    return Err(LayoutError::Budget(
                        "AnimationClip reference serialized-file path cap".into(),
                    ));
                }
                let tree = loaded
                    .file
                    .object_type_tree(index)
                    .map_err(|e| LayoutError::Unsupported(e.to_string()))?;
                let proof = verify_layout_tree(tree)?;
                found = Some((
                    proof,
                    loaded.path.clone(),
                    object.path_id.to_string(),
                    loaded.file.unity_version.full_version.clone(),
                    loaded.file.header.version.0,
                    loaded.file.header.endianness,
                    loaded.file.target_platform,
                ));
                break 'files;
            }
        }
        found.ok_or_else(|| {
            LayoutError::Unsupported("No complete verified AnimationClip reference TypeTree".into())
        })?
    };
    let after =
        crate::source_io::fingerprint(&root, REFERENCE_PATH, REFERENCE_SIZE).map_err(invalid)?;
    if after.bytes != source.bytes || after.sha256 != source.sha256 {
        return Err(LayoutError::Invalid(
            "AnimationClip layout reference changed during audit".into(),
        ));
    }
    let evidence = LayoutReference {
        source,
        sources_verified_unchanged: true,
        serialized_file,
        witness_path_id,
        unity_version: version,
        serialized_version: format,
        endianness: endian,
        target_platform: platform,
        old_type_hash: "b4377c9ecdec903d985ce3c669308faa".into(),
        node_count: proof.node_count,
        fingerprint: proof.fingerprint.clone(),
    };
    Ok((proof, evidence))
}

fn validate_reference_type(file: &SerializedFile, index: usize) -> Result<()> {
    let object = file
        .objects
        .get(index)
        .ok_or_else(|| LayoutError::Invalid("Missing reference object".into()))?;
    let kind = object
        .serialized_type_index
        .and_then(|i| file.types.get(i))
        .ok_or_else(|| {
            LayoutError::Unsupported("Missing reference serialized type context".into())
        })?;
    validate_type(TypeContext {
        unity_version: &file.unity_version.full_version,
        serialized_version: file.header.version.0,
        endianness: file.header.endianness,
        target_platform: file.target_platform,
        class_id: object.class_id,
        type_class_id: kind.class_id,
        old_type_hash: kind.old_type_hash,
        is_stripped_type: kind.is_stripped_type,
        script_type_index: kind.script_type_index,
        script_id: kind.script_id,
    })?;
    object
        .byte_start
        .checked_add(object.byte_size)
        .ok_or_else(|| LayoutError::Invalid("Reference object span overflow".into()))?;
    if !file.type_tree_enabled || !object.byte_start.is_multiple_of(4) {
        return Err(LayoutError::Unsupported(
            "Reference requires complete TypeTree/aligned native object".into(),
        ));
    }
    Ok(())
}

/// Test-only admission for handwritten parser fixtures. Never built in production.
#[cfg(test)]
pub(crate) fn known_layout_proof() -> LayoutProof {
    LayoutProof {
        fingerprint: FINGERPRINT.into(),
        node_count: 529,
    }
}

#[cfg(test)]
mod probe;
#[cfg(test)]
mod tests;
