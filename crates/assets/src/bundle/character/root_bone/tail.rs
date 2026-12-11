//! CONTENT-010: source-bound SkinnedMeshRenderer tail, never a skeleton guess.
//! The 78-node class137 layout is independently present in the pinned original
//! core TypeTree. Its opaque old_type_hash also matches both selected stripped-
//! tree resource objects. LayoutProof can only be obtained by checking that full
//! logical map. Source/container identities and graph resolution belong to the
//! caller; these exact immutable object bytes are hashed again before parsing.
use serde::Serialize;
use sha2::{Digest, Sha256};
use unity_rs_core::serialized::TypeTree;

const TYPE_HASH: [u8; 16] = [
    0x3b, 0x77, 0xc1, 0x8a, 0xc0, 0xa8, 0xbc, 0xe8, 0xb6, 0x98, 0x03, 0xdb, 0x72, 0xf9, 0x6b, 0x7f,
];
const HASH_DOMAIN: &[u8] = b"unturned-skinned-renderer-root-bone-layout-v1\0unity-rs-core=0.6.3\0Unity=2022.3.62f3\0serialized=22\0LE\0platform=19\0class=137\0";
const TAIL_BYTES: u64 = 12 + 24 + 1 + 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum TailError {
    Unsupported(String),
    Invalid(String),
    Budget(String),
}
impl std::fmt::Display for TailError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(e) | Self::Invalid(e) | Self::Budget(e) => out.write_str(e),
        }
    }
}
impl std::error::Error for TailError {}
type Result<T> = std::result::Result<T, TailError>;

/// No public constructor or Deserialize: a caller cannot supply an arbitrary
/// fingerprint string in place of verifying the complete reference TypeTree.
#[derive(Debug, Clone, Serialize)]
pub struct LayoutProof {
    fingerprint: String,
    nodes: u64,
}
impl LayoutProof {
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub fn node_count(&self) -> u64 {
        self.nodes
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct TailLimits {
    pub maximum_object_bytes: u64,
    pub maximum_materials: u64,
    pub maximum_bones: u64,
    pub maximum_blend_shape_weights: u64,
    pub maximum_reference_bytes: u64,
    pub maximum_work_units: u64,
}
impl Default for TailLimits {
    fn default() -> Self {
        Self {
            maximum_object_bytes: 64 * 1024,
            maximum_materials: 32,
            maximum_bones: 256,
            maximum_blend_shape_weights: 256,
            maximum_reference_bytes: 16 * 1024,
            maximum_work_units: 4096,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TailContext<'a> {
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
    pub type_tree_enabled: bool,
    pub layout_proof: &'a LayoutProof,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct PrefixFacts {
    pub materials: u64,
    pub bones: u64,
    pub blend_shape_weights: u64,
    pub core_trailing_bytes: u64,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct RawPPtr {
    pub file_id: i32,
    pub path_id: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RawAabb {
    pub center_bits: [u32; 3],
    pub extent_bits: [u32; 3],
    pub finite: bool,
    pub extent_nonnegative: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TailEvidence {
    pub schema: u32,
    pub layout_fingerprint: String,
    pub old_type_hash_hex: &'static str,
    pub object_sha256: String,
    pub object_byte_start: u64,
    pub object_bytes: u64,
    pub prefix_bytes: u64,
    pub tail_bytes: u64,
    pub consumed_bytes: u64,
    pub prefix: PrefixFacts,
    pub root_bone: RawPPtr,
    pub aabb: RawAabb,
    pub dirty_aabb_raw: u8,
    pub padding: [u8; 3],
    pub work_units: u64,
}

// Every logical node and relevant layout flag is pinned below. String-table
// offsets/packing are not logical field layout; resolved strings are framed in
// the fingerprint instead. Nonzero reference_type_hash is outside this map.
struct CanonicalNode {
    level: u32,
    kind: &'static str,
    name: &'static str,
    bytes: i32,
    flags: i32,
    version: i32,
    index: i32,
    type_flags: i32,
}

/// Verify all resolved logical nodes, not just a suffix or a total byte count.
/// The caller binds the reference container identity/hash and matching metadata
/// to the target context; target objects may legitimately have no TypeTree.
pub fn verify_layout_tree(tree: &TypeTree) -> Result<LayoutProof> {
    if tree.nodes.len() != 78 {
        return Err(unsupported(
            "RootBone reference requires the complete audited78-node class137 TypeTree",
        ));
    }
    if tree.string_buffer.len() > 16 * 1024 {
        return Err(budget("RootBone TypeTree string table exceeds16KiB"));
    }
    let mut hash = Sha256::new();
    hash.update(HASH_DOMAIN);
    hash.update(TYPE_HASH);
    hash.update((tree.nodes.len() as u64).to_le_bytes());
    let mut matches = true;
    for (node, expected) in tree.nodes.iter().zip(CANONICAL) {
        if node.type_name.len() > 128 || node.field_name.len() > 128 {
            return Err(budget("RootBone TypeTree node string exceeds128bytes"));
        }
        framed(&mut hash, node.type_name.as_bytes());
        framed(&mut hash, node.field_name.as_bytes());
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
        matches &= node.level == expected.level
            && node.type_name == expected.kind
            && node.field_name == expected.name
            && node.byte_size == expected.bytes
            && node.meta_flags == expected.flags
            && node.version == expected.version
            && node.index == expected.index
            && node.type_flags == expected.type_flags
            && node.reference_type_hash == 0;
    }
    let fingerprint = format!("{:x}", hash.finalize());
    if !matches {
        return Err(unsupported(&format!(
            "Unverified class137 full logical TypeTree fingerprint={fingerprint}"
        )));
    }
    Ok(LayoutProof {
        fingerprint,
        nodes: 78,
    })
}
fn framed(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}
fn unsupported(message: &str) -> TailError {
    TailError::Unsupported(message.into())
}
fn invalid(message: &str) -> TailError {
    TailError::Invalid(message.into())
}
fn budget(message: &str) -> TailError {
    TailError::Budget(message.into())
}

/// Can run before the caller reads/allocates the object snapshot.
pub fn validate_context(context: TailContext<'_>, limits: TailLimits) -> Result<()> {
    let hard = TailLimits::default();
    for (limit, cap) in [
        (limits.maximum_object_bytes, hard.maximum_object_bytes),
        (limits.maximum_materials, hard.maximum_materials),
        (limits.maximum_bones, hard.maximum_bones),
        (
            limits.maximum_blend_shape_weights,
            hard.maximum_blend_shape_weights,
        ),
        (limits.maximum_reference_bytes, hard.maximum_reference_bytes),
        (limits.maximum_work_units, hard.maximum_work_units),
    ] {
        if limit == 0 || limit > cap {
            return Err(budget("Invalid/excessive RootBone tail limits"));
        }
    }
    if context.unity_version != "2022.3.62f3"
        || context.serialized_version != 22
        || context.endianness != 0
        || context.target_platform != 19
        || context.class_id != 137
        || context.serialized_type_class_id != 137
        || context.old_type_hash != Some(TYPE_HASH)
        || context.is_stripped_type
        || context.script_type_index != -1
        || context.script_id.is_some()
        || !context.object_byte_start.is_multiple_of(4)
        || context.layout_proof.nodes != 78
    {
        return Err(unsupported(
            "Unverified RootBone context: requires audited class137/full TypeTree proof/Unity2022.3.62f3/serialized22/LE/platform19/old_type_hash3b77c18ac0a8bce8b69803db72f96b7f/unstripped/scriptindex-1/noScriptId/alignedobject",
        ));
    }
    if context.object_bytes > limits.maximum_object_bytes {
        return Err(budget(
            "RootBone renderer object exceeds byte cap before reading",
        ));
    }
    context
        .object_byte_start
        .checked_add(context.object_bytes)
        .ok_or_else(|| invalid("RootBone absolute object end overflow"))?;
    if context.expected_sha256.len() != 64
        || !context
            .expected_sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(invalid(
            "RootBone expected object SHA256 must be64 lowercase hex characters",
        ));
    }
    Ok(())
}

pub fn read_tail(
    bytes: &[u8],
    context: TailContext<'_>,
    prefix: PrefixFacts,
    limits: TailLimits,
) -> Result<TailEvidence> {
    validate_span(context, prefix, limits)?;
    if bytes.len() as u64 != context.object_bytes {
        return Err(invalid(
            "RootBone immutable snapshot length differs from source object identity",
        ));
    }
    for (count, maximum) in [
        (prefix.materials, limits.maximum_materials),
        (prefix.bones, limits.maximum_bones),
        (
            prefix.blend_shape_weights,
            limits.maximum_blend_shape_weights,
        ),
    ] {
        if count > maximum {
            return Err(budget(
                "RootBone core-prefix fact exceeds count cap before parsing",
            ));
        }
    }
    if prefix.core_trailing_bytes > context.object_bytes {
        return Err(invalid(
            "RootBone core trailing-byte fact exceeds complete object",
        ));
    }
    let object_sha256 = format!("{:x}", Sha256::digest(bytes));
    if object_sha256 != context.expected_sha256 {
        return Err(invalid(
            "RootBone immutable object SHA256 mismatch before prefix/tail parsing",
        ));
    }

    let mut r = Cursor::new(bytes, limits);
    // A conservative logical-field budget, separate from the64KiB hash/input
    // cap:78 fixed TypeTree visits plus three per variable PPtr and one per
    // blend weight. Array bytes are skipped only after count/product/remaining
    // and reference/work checks. No array or core decoder is materialized.
    r.work(78)?;
    r.references(12)?;
    r.skip(12, "renderer GameObject PPtr")?;
    r.skip(10, "renderer2022 flags")?;
    r.align4()?;
    r.skip(44, "rendering layer/priority/lightmap fields")?;
    let materials = r.count(limits.maximum_materials, 12, 3, "materials")?;
    let material_bytes = product(materials, 12, "material PPtrs")?;
    r.references(material_bytes)?;
    r.skip(material_bytes, "material PPtrs")?;
    r.align4()?;
    r.skip(4, "static batch information")?;
    r.references(36)?;
    r.skip(36, "static batch root/probe/volume PPtrs")?;
    r.align4()?;
    r.skip(8, "sorting fields")?;
    r.align4()?;
    r.skip(4, "skinning quality")?;
    r.skip(2, "offscreen/skinned motion-vector flags")?;
    r.align4()?;
    r.references(12)?;
    r.skip(12, "renderer mesh PPtr")?;
    let bones = r.count(limits.maximum_bones, 12, 3, "bones")?;
    let bone_bytes = product(bones, 12, "bone PPtrs")?;
    r.references(bone_bytes)?;
    r.skip(bone_bytes, "bone PPtrs")?;
    r.align4()?;
    let blend_shape_weights = r.count(
        limits.maximum_blend_shape_weights,
        4,
        1,
        "blend-shape weights",
    )?;
    r.skip(
        product(blend_shape_weights, 4, "blend-shape weight bytes")?,
        "blend-shape weight bytes",
    )?;
    r.align4()?;
    let prefix_bytes = r.position();
    if materials != prefix.materials
        || bones != prefix.bones
        || blend_shape_weights != prefix.blend_shape_weights
    {
        return Err(invalid(
            "RootBone independent prefix counts disagree with bounded core-prefix facts",
        ));
    }
    let remaining = r.remaining();
    if remaining != prefix.core_trailing_bytes {
        return Err(invalid(
            "RootBone independent prefix end disagrees with core trailing-byte fact",
        ));
    }
    if remaining < TAIL_BYTES {
        return Err(invalid("Truncated RootBone/AABB/DirtyAABB/alignment tail"));
    }
    if remaining > TAIL_BYTES {
        return Err(unsupported(
            "Unknown fields beyond audited RootBone/AABB/DirtyAABB tail",
        ));
    }

    r.references(12)?;
    let root_bone = RawPPtr {
        file_id: r.i32()?,
        path_id: r.i64()?,
    };
    // Keep source f32 bit patterns, including signed zero, rather than a JSON
    // float conversion or any inferred AABB repair. NaN/Inf are invalid.
    let center_bits = [r.u32()?, r.u32()?, r.u32()?];
    let extent_bits = [r.u32()?, r.u32()?, r.u32()?];
    let finite = center_bits
        .iter()
        .chain(&extent_bits)
        .all(|bits| f32::from_bits(*bits).is_finite());
    if !finite {
        return Err(invalid(
            "Nonfinite source RootBone renderer AABB; no values repaired",
        ));
    }
    let extent_nonnegative = extent_bits.iter().all(|bits| f32::from_bits(*bits) >= 0.0);
    let dirty_aabb_raw = r.u8()?;
    let padding = [r.u8()?, r.u8()?, r.u8()?];
    if r.remaining() != 0 || !r.position().is_multiple_of(4) {
        return Err(invalid(
            "RootBone tail did not consume the exact bounded object/alignment",
        ));
    }
    Ok(TailEvidence {
        schema: 1,
        layout_fingerprint: context.layout_proof.fingerprint.clone(),
        old_type_hash_hex: "3b77c18ac0a8bce8b69803db72f96b7f",
        object_sha256,
        object_byte_start: context.object_byte_start,
        object_bytes: context.object_bytes,
        prefix_bytes,
        tail_bytes: r.position() - prefix_bytes,
        consumed_bytes: r.position(),
        prefix,
        root_bone,
        aabb: RawAabb {
            center_bits,
            extent_bits,
            finite,
            extent_nonnegative,
        },
        dirty_aabb_raw,
        padding,
        work_units: r.work_units,
    })
}

/// Production callback gate: context/count/span budgets precede capture, and
/// exact source hash plus independently parsed prefix/tail precede `after`.
/// The caller captures from its private immutable source and resolves the raw
/// PPtr only in `after`; this gate never resolves by names or repairs a rig.
pub fn read_bound_tail<T>(
    context: TailContext<'_>,
    prefix: PrefixFacts,
    limits: TailLimits,
    capture: impl FnOnce() -> Result<Vec<u8>>,
    after: impl FnOnce(&TailEvidence) -> Result<T>,
) -> Result<(TailEvidence, T)> {
    validate_span(context, prefix, limits)?;
    let bytes = capture()?;
    let evidence = read_tail(&bytes, context, prefix, limits)?;
    let result = after(&evidence)?;
    Ok((evidence, result))
}

fn validate_span(context: TailContext<'_>, prefix: PrefixFacts, limits: TailLimits) -> Result<()> {
    validate_context(context, limits)?;
    for (count, maximum) in [
        (prefix.materials, limits.maximum_materials),
        (prefix.bones, limits.maximum_bones),
        (
            prefix.blend_shape_weights,
            limits.maximum_blend_shape_weights,
        ),
    ] {
        if count > maximum {
            return Err(budget(
                "RootBone core-prefix fact exceeds count cap before capture",
            ));
        }
    }
    // This complete prefix map comes from the same78-node reference, never
    // from subtracting40 from a guessed object size. Independent byte parsing
    // below must agree with these core-prefix facts before any callback.
    let mut prefix_bytes = 148_u64;
    for (count, width) in [
        (prefix.materials, 12),
        (prefix.bones, 12),
        (prefix.blend_shape_weights, 4),
    ] {
        prefix_bytes = prefix_bytes
            .checked_add(product(count, width, "prefix span")?)
            .ok_or_else(|| invalid("RootBone prefix span overflow"))?;
    }
    let end = prefix_bytes
        .checked_add(TAIL_BYTES)
        .ok_or_else(|| invalid("RootBone complete object span overflow"))?;
    if end > context.object_bytes {
        return Err(invalid(
            "RootBone object is shorter than verified prefix+tail span before capture",
        ));
    }
    if end < context.object_bytes {
        return Err(unsupported(
            "RootBone object contains fields beyond verified prefix+tail span before capture",
        ));
    }
    if prefix.core_trailing_bytes < TAIL_BYTES {
        return Err(invalid(
            "Truncated core RootBone trailing-byte fact before capture",
        ));
    }
    if prefix.core_trailing_bytes > TAIL_BYTES {
        return Err(unsupported(
            "Unknown core RootBone trailing fields before capture",
        ));
    }
    let references = 6_u64
        .checked_add(prefix.materials)
        .and_then(|value| value.checked_add(prefix.bones))
        .ok_or_else(|| invalid("RootBone reference count overflow"))?;
    charged(
        0,
        product(references, 12, "reference bytes")?,
        limits.maximum_reference_bytes,
        "reference bytes",
    )?;
    let mut work = 78_u64;
    for (count, cost) in [
        (prefix.materials, 3),
        (prefix.bones, 3),
        (prefix.blend_shape_weights, 1),
    ] {
        work = charged(
            work,
            product(count, cost, "prefix work")?,
            limits.maximum_work_units,
            "logical work",
        )?;
    }
    charged(0, work, limits.maximum_work_units, "logical work")?;
    Ok(())
}

fn product(left: u64, right: u64, label: &str) -> Result<u64> {
    left.checked_mul(right)
        .ok_or_else(|| invalid(&format!("RootBone {label} product overflow")))
}
fn charged(used: u64, next: u64, cap: u64, label: &str) -> Result<u64> {
    used.checked_add(next)
        .filter(|total| *total <= cap)
        .ok_or_else(|| budget(&format!("RootBone {label} cap/overflow before read")))
}
struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
    limits: TailLimits,
    reference_bytes: u64,
    work_units: u64,
}
impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8], limits: TailLimits) -> Self {
        Self {
            bytes,
            offset: 0,
            limits,
            reference_bytes: 0,
            work_units: 0,
        }
    }
    fn position(&self) -> u64 {
        self.offset as u64
    }
    fn remaining(&self) -> u64 {
        (self.bytes.len() - self.offset) as u64
    }
    fn require(&self, count: u64, field: &str) -> Result<()> {
        if count > self.remaining() {
            return Err(invalid(&format!(
                "Truncated RootBone {field} at{}: need{count}/remaining{}",
                self.offset,
                self.remaining()
            )));
        }
        Ok(())
    }
    fn take(&mut self, count: u64, field: &str) -> Result<&'a [u8]> {
        self.require(count, field)?;
        let length = usize::try_from(count)
            .map_err(|_| invalid("RootBone read length does not fitusize"))?;
        let start = self.offset;
        self.offset = start
            .checked_add(length)
            .ok_or_else(|| invalid("RootBone cursor offset overflow"))?;
        Ok(&self.bytes[start..self.offset])
    }
    fn skip(&mut self, count: u64, field: &str) -> Result<()> {
        self.take(count, field).map(|_| ())
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1, "u8")?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4, "u32")?
                .try_into()
                .map_err(|_| invalid("RootBone u32 width"))?,
        ))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(
            self.take(4, "i32")?
                .try_into()
                .map_err(|_| invalid("RootBone i32 width"))?,
        ))
    }
    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(
            self.take(8, "i64")?
                .try_into()
                .map_err(|_| invalid("RootBone i64 width"))?,
        ))
    }
    fn align4(&mut self) -> Result<()> {
        // Context requires absolute object alignment4; relative alignment is
        // consequently identical to the public core absolute-offset rule.
        let next = self
            .position()
            .checked_add(3)
            .map(|value| value & !3)
            .ok_or_else(|| invalid("RootBone alignment overflow"))?;
        self.skip(next - self.position(), "align4")
    }
    fn count(
        &mut self,
        maximum: u64,
        element_bytes: u64,
        work_per_element: u64,
        field: &str,
    ) -> Result<u64> {
        let count = u64::try_from(self.i32()?)
            .map_err(|_| invalid(&format!("Negative RootBone {field} count")))?;
        if count > maximum {
            return Err(budget(&format!(
                "RootBone {field} count exceeds{maximum} before skip"
            )));
        }
        self.require(product(count, element_bytes, field)?, field)?;
        self.work(product(count, work_per_element, "array work")?)?;
        Ok(count)
    }
    fn references(&mut self, bytes: u64) -> Result<()> {
        self.reference_bytes = charged(
            self.reference_bytes,
            bytes,
            self.limits.maximum_reference_bytes,
            "reference bytes",
        )?;
        Ok(())
    }
    fn work(&mut self, units: u64) -> Result<()> {
        self.work_units = charged(
            self.work_units,
            units,
            self.limits.maximum_work_units,
            "logical work",
        )?;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;
    use unity_rs_core::serialized::TypeTreeNode;

    fn canonical_tree() -> TypeTree {
        TypeTree {
            string_buffer: Vec::new(),
            nodes: CANONICAL
                .iter()
                .map(|n| TypeTreeNode {
                    type_name: n.kind.into(),
                    field_name: n.name.into(),
                    byte_size: n.bytes,
                    index: n.index,
                    type_flags: n.type_flags,
                    version: n.version,
                    meta_flags: n.flags,
                    level: n.level,
                    type_string_offset: None,
                    name_string_offset: None,
                    reference_type_hash: 0,
                })
                .collect(),
        }
    }
    pub(crate) fn layout_proof() -> LayoutProof {
        verify_layout_tree(&canonical_tree()).unwrap()
    }
    pub(crate) fn context<'a>(
        bytes: &[u8],
        sha: &'a str,
        proof: &'a LayoutProof,
    ) -> TailContext<'a> {
        TailContext {
            unity_version: "2022.3.62f3",
            serialized_version: 22,
            endianness: 0,
            target_platform: 19,
            class_id: 137,
            serialized_type_class_id: 137,
            object_byte_start: 1024,
            object_bytes: bytes.len() as u64,
            expected_sha256: sha,
            old_type_hash: Some(TYPE_HASH),
            is_stripped_type: false,
            script_type_index: -1,
            script_id: None,
            type_tree_enabled: false,
            layout_proof: proof,
        }
    }
    fn hash(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }
    fn push_u32(bytes: &mut Vec<u8>, value: u32) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    fn push_pptr(bytes: &mut Vec<u8>, file_id: i32, path_id: i64) {
        bytes.extend_from_slice(&file_id.to_le_bytes());
        bytes.extend_from_slice(&path_id.to_le_bytes());
    }
    fn align(bytes: &mut Vec<u8>) {
        while !bytes.len().is_multiple_of(4) {
            bytes.push(0);
        }
    }
    fn set_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    struct Offsets {
        materials: usize,
        bones: usize,
        weights: usize,
        root: usize,
        center: usize,
        extent: usize,
        dirty: usize,
        padding: usize,
    }
    pub(crate) fn minimal_fixture() -> (Vec<u8>, PrefixFacts) {
        let (bytes, facts, _) = fixture();
        (bytes, facts)
    }
    fn fixture() -> (Vec<u8>, PrefixFacts, Offsets) {
        let facts = PrefixFacts {
            materials: 1,
            bones: 2,
            blend_shape_weights: 1,
            core_trailing_bytes: TAIL_BYTES,
        };
        let mut bytes = Vec::new();
        push_pptr(&mut bytes, 0, 100);
        bytes.extend_from_slice(&[1, 1, 1, 0, 0, 0, 0, 0, 0, 0]);
        align(&mut bytes);
        bytes.extend_from_slice(&[0; 44]);
        let materials = bytes.len();
        push_u32(&mut bytes, 1);
        push_pptr(&mut bytes, 0, 200);
        bytes.extend_from_slice(&[0; 4]);
        for _ in 0..3 {
            push_pptr(&mut bytes, 0, 0);
        }
        bytes.extend_from_slice(&[0; 8]);
        push_u32(&mut bytes, 2);
        bytes.extend_from_slice(&[1, 1]);
        align(&mut bytes);
        push_pptr(&mut bytes, 0, 300);
        let bones = bytes.len();
        push_u32(&mut bytes, 2);
        push_pptr(&mut bytes, 0, 71);
        push_pptr(&mut bytes, 0, 72);
        let weights = bytes.len();
        push_u32(&mut bytes, 1);
        push_u32(&mut bytes, 0.5_f32.to_bits());
        let root = bytes.len();
        push_pptr(&mut bytes, 0, 73);
        let center = bytes.len();
        for value in [-0.0_f32, 2.0, 3.0] {
            push_u32(&mut bytes, value.to_bits());
        }
        let extent = bytes.len();
        for value in [4.0_f32, 5.0, 6.0] {
            push_u32(&mut bytes, value.to_bits());
        }
        let dirty = bytes.len();
        bytes.push(0x7f);
        let padding = bytes.len();
        bytes.extend_from_slice(&[0xa5, 0x5a, 0xff]);
        (
            bytes,
            facts,
            Offsets {
                materials,
                bones,
                weights,
                root,
                center,
                extent,
                dirty,
                padding,
            },
        )
    }
    fn audit(bytes: &[u8], facts: PrefixFacts) -> Result<TailEvidence> {
        let proof = layout_proof();
        let sha = hash(bytes);
        read_tail(
            bytes,
            context(bytes, &sha, &proof),
            facts,
            TailLimits::default(),
        )
    }

    #[test]
    fn full_logical_map_proof_has_a_separate_class137_domain() {
        let proof = layout_proof();
        assert_eq!(proof.node_count(), 78);
        assert_eq!(proof.fingerprint().len(), 64);
        assert_eq!(proof.fingerprint(), layout_proof().fingerprint());
        assert_ne!(
            proof.fingerprint(),
            "b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4"
        );
    }

    #[test]
    fn complete_map_checks_prefix_nodes_flags_order_and_reference_hashes() {
        for field in 0..9 {
            let mut tree = canonical_tree();
            match field {
                0 => tree.nodes[13].meta_flags ^= 0x4000,
                1 => tree.nodes[65].type_name = "PPtr<GameObject>".into(),
                2 => tree.nodes[68].byte_size = 12,
                3 => tree.nodes[77].version += 1,
                4 => tree.nodes[31].type_flags = 1,
                5 => tree.nodes[66].level = 1,
                6 => tree.nodes[67].index = 66,
                7 => tree.nodes[65].reference_type_hash = 1,
                _ => tree.nodes.swap(65, 68),
            }
            assert!(
                matches!(verify_layout_tree(&tree), Err(TailError::Unsupported(_))),
                "unchecked canonical field{field}"
            );
        }
        let mut tree = canonical_tree();
        tree.nodes.pop();
        assert!(matches!(
            verify_layout_tree(&tree),
            Err(TailError::Unsupported(_))
        ));
    }

    #[test]
    fn type_tree_node_and_string_budgets_are_checked_before_hashing() {
        let mut tree = canonical_tree();
        tree.nodes[0].field_name = "x".repeat(129);
        assert!(matches!(
            verify_layout_tree(&tree),
            Err(TailError::Budget(_))
        ));
        let mut tree = canonical_tree();
        tree.string_buffer.resize(16 * 1024 + 1, 0);
        assert!(matches!(
            verify_layout_tree(&tree),
            Err(TailError::Budget(_))
        ));
    }

    #[test]
    fn verified_tail_consumes_all_bytes_and_preserves_aabb_flag_padding_bits() {
        let (bytes, facts, offsets) = fixture();
        let evidence = audit(&bytes, facts).unwrap();
        assert_eq!(evidence.prefix_bytes, 188);
        assert_eq!(evidence.tail_bytes, 40);
        assert_eq!(evidence.consumed_bytes, bytes.len() as u64);
        assert_eq!(evidence.object_byte_start, 1024);
        assert_eq!(
            evidence.root_bone,
            RawPPtr {
                file_id: 0,
                path_id: 73
            }
        );
        assert_eq!(evidence.aabb.center_bits[0], (-0.0_f32).to_bits());
        assert!(evidence.aabb.finite);
        assert!(evidence.aabb.extent_nonnegative);
        assert_eq!(evidence.dirty_aabb_raw, bytes[offsets.dirty]);
        assert_eq!(
            evidence.padding,
            bytes[offsets.padding..offsets.padding + 3]
        );
    }

    #[test]
    fn source_signed_and_null_pptrs_are_retained_without_resolution_or_fallback() {
        let (source, facts, offsets) = fixture();
        for pptr in [
            RawPPtr {
                file_id: 0,
                path_id: 0,
            },
            RawPPtr {
                file_id: -2,
                path_id: i64::MIN,
            },
            RawPPtr {
                file_id: 7,
                path_id: -123,
            },
        ] {
            let mut bytes = source.clone();
            bytes[offsets.root..offsets.root + 4].copy_from_slice(&pptr.file_id.to_le_bytes());
            bytes[offsets.root + 4..offsets.root + 12].copy_from_slice(&pptr.path_id.to_le_bytes());
            assert_eq!(audit(&bytes, facts).unwrap().root_bone, pptr);
        }
    }

    #[test]
    fn metadata_gates_refuse_before_capture() {
        let (bytes, facts) = minimal_fixture();
        let proof = layout_proof();
        let sha = hash(&bytes);
        let base = context(&bytes, &sha, &proof);
        for context in [
            TailContext {
                unity_version: "2022.3.63f1",
                ..base
            },
            TailContext {
                serialized_version: 21,
                ..base
            },
            TailContext {
                endianness: 1,
                ..base
            },
            TailContext {
                target_platform: 5,
                ..base
            },
            TailContext {
                class_id: 43,
                ..base
            },
            TailContext {
                serialized_type_class_id: 43,
                ..base
            },
            TailContext {
                old_type_hash: None,
                ..base
            },
            TailContext {
                old_type_hash: Some([0; 16]),
                ..base
            },
            TailContext {
                is_stripped_type: true,
                ..base
            },
            TailContext {
                script_type_index: 0,
                ..base
            },
            TailContext {
                script_id: Some([0; 16]),
                ..base
            },
            TailContext {
                object_byte_start: 1025,
                ..base
            },
        ] {
            let captures = Cell::new(0);
            let callbacks = Cell::new(0);
            let result = read_bound_tail(
                context,
                facts,
                TailLimits::default(),
                || {
                    captures.set(captures.get() + 1);
                    Ok(bytes.clone())
                },
                |_| {
                    callbacks.set(callbacks.get() + 1);
                    Ok(())
                },
            );
            assert!(matches!(result, Err(TailError::Unsupported(_))));
            assert_eq!(captures.get(), 0);
            assert_eq!(callbacks.get(), 0);
        }
        validate_context(
            TailContext {
                type_tree_enabled: true,
                ..base
            },
            TailLimits::default(),
        )
        .unwrap();
    }

    #[test]
    fn every_rehashed_truncation_is_rejected_before_capture_and_callback() {
        let (bytes, facts) = minimal_fixture();
        let proof = layout_proof();
        for end in 0..bytes.len() {
            let truncated = &bytes[..end];
            let sha = hash(truncated);
            let captures = Cell::new(0);
            let callbacks = Cell::new(0);
            let result = read_bound_tail(
                context(truncated, &sha, &proof),
                facts,
                TailLimits::default(),
                || {
                    captures.set(captures.get() + 1);
                    Ok(truncated.to_vec())
                },
                |_| {
                    callbacks.set(callbacks.get() + 1);
                    Ok(())
                },
            );
            assert!(result.is_err(), "accepted truncation at{end}");
            assert_eq!(captures.get(), 0);
            assert_eq!(callbacks.get(), 0);
        }
    }

    #[test]
    fn source_counts_are_independently_checked_with_correct_object_sha() {
        let (source, facts, offsets) = fixture();
        let proof = layout_proof();
        for (offset, value, expected_budget) in [
            (offsets.materials, 33, true),
            (offsets.bones, 257, true),
            (offsets.weights, 257, true),
            (offsets.materials, u32::MAX, false),
        ] {
            let mut bytes = source.clone();
            set_u32(&mut bytes, offset, value);
            let sha = hash(&bytes);
            let captures = Cell::new(0);
            let callbacks = Cell::new(0);
            let result = read_bound_tail(
                context(&bytes, &sha, &proof),
                facts,
                TailLimits::default(),
                || {
                    captures.set(captures.get() + 1);
                    Ok(bytes.clone())
                },
                |_| {
                    callbacks.set(callbacks.get() + 1);
                    Ok(())
                },
            );
            if expected_budget {
                assert!(matches!(result, Err(TailError::Budget(_))));
            } else {
                assert!(matches!(result, Err(TailError::Invalid(_))));
            }
            assert_eq!(captures.get(), 1);
            assert_eq!(callbacks.get(), 0);
        }
    }

    #[test]
    fn prefix_facts_span_work_and_reference_caps_precede_capture() {
        let (bytes, facts) = minimal_fixture();
        let proof = layout_proof();
        let sha = hash(&bytes);
        for (facts, limits) in [
            (
                PrefixFacts {
                    materials: u64::MAX,
                    ..facts
                },
                TailLimits::default(),
            ),
            (
                facts,
                TailLimits {
                    maximum_work_units: 87,
                    ..TailLimits::default()
                },
            ),
            (
                facts,
                TailLimits {
                    maximum_reference_bytes: 107,
                    ..TailLimits::default()
                },
            ),
            (
                facts,
                TailLimits {
                    maximum_bones: 1,
                    ..TailLimits::default()
                },
            ),
        ] {
            let captures = Cell::new(0);
            let result = read_bound_tail(
                context(&bytes, &sha, &proof),
                facts,
                limits,
                || {
                    captures.set(1);
                    Ok(bytes.clone())
                },
                |_| Ok(()),
            );
            assert!(matches!(result, Err(TailError::Budget(_))));
            assert_eq!(captures.get(), 0);
        }
        assert_eq!(audit(&bytes, facts).unwrap().work_units, 88);
    }

    #[test]
    fn absolute_object_overflow_and_excessive_limits_are_rejected_before_capture() {
        let (bytes, facts) = minimal_fixture();
        let proof = layout_proof();
        let sha = hash(&bytes);
        let base = context(&bytes, &sha, &proof);
        let captures = Cell::new(0);
        let result = read_bound_tail(
            TailContext {
                object_byte_start: u64::MAX - 3,
                ..base
            },
            facts,
            TailLimits::default(),
            || {
                captures.set(1);
                Ok(bytes.clone())
            },
            |_| Ok(()),
        );
        assert!(matches!(result, Err(TailError::Invalid(_))));
        assert_eq!(captures.get(), 0);
        let limits = TailLimits {
            maximum_object_bytes: 64 * 1024 + 1,
            ..TailLimits::default()
        };
        assert!(matches!(
            validate_context(base, limits),
            Err(TailError::Budget(_))
        ));
    }

    #[test]
    fn hash_and_snapshot_identity_fail_before_callback() {
        let (bytes, facts) = minimal_fixture();
        let proof = layout_proof();
        let sha = "00".repeat(32);
        let callbacks = Cell::new(0);
        let result = read_bound_tail(
            context(&bytes, &sha, &proof),
            facts,
            TailLimits::default(),
            || Ok(bytes.clone()),
            |_| {
                callbacks.set(1);
                Ok(())
            },
        );
        assert!(matches!(result, Err(TailError::Invalid(_))));
        assert_eq!(callbacks.get(), 0);
        let correct_sha = hash(&bytes);
        let context = context(&bytes, &correct_sha, &proof);
        let result = read_bound_tail(
            context,
            facts,
            TailLimits::default(),
            || Ok(bytes[..bytes.len() - 1].to_vec()),
            |_| {
                callbacks.set(1);
                Ok(())
            },
        );
        assert!(matches!(result, Err(TailError::Invalid(_))));
        assert_eq!(callbacks.get(), 0);
        assert!(matches!(
            validate_context(
                TailContext {
                    expected_sha256: "not-a-sha",
                    ..context
                },
                TailLimits::default()
            ),
            Err(TailError::Invalid(_))
        ));
    }

    #[test]
    fn rehashed_nonfinite_aabb_does_not_reach_callback() {
        let (source, facts, offsets) = fixture();
        let proof = layout_proof();
        for (offset, value) in [(offsets.center, f32::NAN), (offsets.extent, f32::INFINITY)] {
            let mut bytes = source.clone();
            set_u32(&mut bytes, offset, value.to_bits());
            let sha = hash(&bytes);
            let callbacks = Cell::new(0);
            let result = read_bound_tail(
                context(&bytes, &sha, &proof),
                facts,
                TailLimits::default(),
                || Ok(bytes.clone()),
                |_| {
                    callbacks.set(1);
                    Ok(())
                },
            );
            assert!(matches!(result, Err(TailError::Invalid(_))));
            assert_eq!(callbacks.get(), 0);
        }
    }

    #[test]
    fn finite_negative_extents_remain_explicit_source_facts() {
        let (mut bytes, facts, offsets) = fixture();
        set_u32(&mut bytes, offsets.extent, (-1.0_f32).to_bits());
        let evidence = audit(&bytes, facts).unwrap();
        assert!(evidence.aabb.finite);
        assert!(!evidence.aabb.extent_nonnegative);
        assert_eq!(evidence.aabb.extent_bits[0], (-1.0_f32).to_bits());
    }

    #[test]
    fn unknown_tail_extensions_and_false_core_trailing_facts_are_refused() {
        let (source, facts) = minimal_fixture();
        let proof = layout_proof();
        let mut bytes = source.clone();
        bytes.extend_from_slice(&[0; 4]);
        let sha = hash(&bytes);
        let captures = Cell::new(0);
        let result = read_bound_tail(
            context(&bytes, &sha, &proof),
            PrefixFacts {
                core_trailing_bytes: 44,
                ..facts
            },
            TailLimits::default(),
            || {
                captures.set(1);
                Ok(bytes.clone())
            },
            |_| Ok(()),
        );
        assert!(matches!(result, Err(TailError::Unsupported(_))));
        assert_eq!(captures.get(), 0);
        assert!(matches!(
            audit(
                &source,
                PrefixFacts {
                    core_trailing_bytes: 39,
                    ..facts
                }
            ),
            Err(TailError::Invalid(_))
        ));
    }

    #[test]
    fn successful_bound_read_invokes_each_stage_once_after_complete_source_proof() {
        let (bytes, facts) = minimal_fixture();
        let proof = layout_proof();
        let sha = hash(&bytes);
        let captures = Cell::new(0);
        let callbacks = Cell::new(0);
        let (evidence, result) = read_bound_tail(
            context(&bytes, &sha, &proof),
            facts,
            TailLimits::default(),
            || {
                captures.set(captures.get() + 1);
                Ok(bytes.clone())
            },
            |evidence| {
                callbacks.set(callbacks.get() + 1);
                Ok(evidence.root_bone.path_id)
            },
        )
        .unwrap();
        assert_eq!(result, 73);
        assert_eq!(evidence.object_sha256, sha);
        assert_eq!(captures.get(), 1);
        assert_eq!(callbacks.get(), 1);
    }
}

const CANONICAL: &[CanonicalNode] = &[
    CanonicalNode {
        level: 0,
        kind: "SkinnedMeshRenderer",
        name: "Base",
        bytes: -1,
        flags: 32768,
        version: 2,
        index: 0,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "PPtr<GameObject>",
        name: "m_GameObject",
        bytes: 12,
        flags: 65,
        version: 1,
        index: 1,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "int",
        name: "m_FileID",
        bytes: 4,
        flags: 65,
        version: 1,
        index: 2,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "SInt64",
        name: "m_PathID",
        bytes: 8,
        flags: 65,
        version: 1,
        index: 3,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "bool",
        name: "m_Enabled",
        bytes: 1,
        flags: 1,
        version: 1,
        index: 4,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt8",
        name: "m_CastShadows",
        bytes: 1,
        flags: 0,
        version: 1,
        index: 5,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt8",
        name: "m_ReceiveShadows",
        bytes: 1,
        flags: 256,
        version: 1,
        index: 6,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt8",
        name: "m_DynamicOccludee",
        bytes: 1,
        flags: 256,
        version: 1,
        index: 7,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt8",
        name: "m_StaticShadowCaster",
        bytes: 1,
        flags: 8388864,
        version: 1,
        index: 8,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt8",
        name: "m_MotionVectors",
        bytes: 1,
        flags: 0,
        version: 1,
        index: 9,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt8",
        name: "m_LightProbeUsage",
        bytes: 1,
        flags: 0,
        version: 1,
        index: 10,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt8",
        name: "m_ReflectionProbeUsage",
        bytes: 1,
        flags: 0,
        version: 1,
        index: 11,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt8",
        name: "m_RayTracingMode",
        bytes: 1,
        flags: 0,
        version: 1,
        index: 12,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt8",
        name: "m_RayTraceProcedural",
        bytes: 1,
        flags: 16640,
        version: 1,
        index: 13,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "unsigned int",
        name: "m_RenderingLayerMask",
        bytes: 4,
        flags: 0,
        version: 1,
        index: 14,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "int",
        name: "m_RendererPriority",
        bytes: 4,
        flags: 0,
        version: 1,
        index: 15,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt16",
        name: "m_LightmapIndex",
        bytes: 2,
        flags: 8388609,
        version: 1,
        index: 16,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "UInt16",
        name: "m_LightmapIndexDynamic",
        bytes: 2,
        flags: 8388609,
        version: 1,
        index: 17,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "Vector4f",
        name: "m_LightmapTilingOffset",
        bytes: 16,
        flags: 10485761,
        version: 1,
        index: 18,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "float",
        name: "x",
        bytes: 4,
        flags: 10485761,
        version: 1,
        index: 19,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "float",
        name: "y",
        bytes: 4,
        flags: 10485761,
        version: 1,
        index: 20,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "float",
        name: "z",
        bytes: 4,
        flags: 10485761,
        version: 1,
        index: 21,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "float",
        name: "w",
        bytes: 4,
        flags: 10485761,
        version: 1,
        index: 22,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "Vector4f",
        name: "m_LightmapTilingOffsetDynamic",
        bytes: 16,
        flags: 10485761,
        version: 1,
        index: 23,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "float",
        name: "x",
        bytes: 4,
        flags: 10485761,
        version: 1,
        index: 24,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "float",
        name: "y",
        bytes: 4,
        flags: 10485761,
        version: 1,
        index: 25,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "float",
        name: "z",
        bytes: 4,
        flags: 10485761,
        version: 1,
        index: 26,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "float",
        name: "w",
        bytes: 4,
        flags: 10485761,
        version: 1,
        index: 27,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "vector",
        name: "m_Materials",
        bytes: -1,
        flags: 32800,
        version: 1,
        index: 28,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "Array",
        name: "Array",
        bytes: -1,
        flags: 16416,
        version: 1,
        index: 29,
        type_flags: 1,
    },
    CanonicalNode {
        level: 3,
        kind: "int",
        name: "size",
        bytes: 4,
        flags: 32,
        version: 1,
        index: 30,
        type_flags: 0,
    },
    CanonicalNode {
        level: 3,
        kind: "PPtr<Material>",
        name: "data",
        bytes: 12,
        flags: 32,
        version: 1,
        index: 31,
        type_flags: 0,
    },
    CanonicalNode {
        level: 4,
        kind: "int",
        name: "m_FileID",
        bytes: 4,
        flags: 8388641,
        version: 1,
        index: 32,
        type_flags: 0,
    },
    CanonicalNode {
        level: 4,
        kind: "SInt64",
        name: "m_PathID",
        bytes: 8,
        flags: 8388641,
        version: 1,
        index: 33,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "StaticBatchInfo",
        name: "m_StaticBatchInfo",
        bytes: 4,
        flags: 1,
        version: 1,
        index: 34,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "UInt16",
        name: "firstSubMesh",
        bytes: 2,
        flags: 1,
        version: 1,
        index: 35,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "UInt16",
        name: "subMeshCount",
        bytes: 2,
        flags: 1,
        version: 1,
        index: 36,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "PPtr<Transform>",
        name: "m_StaticBatchRoot",
        bytes: 12,
        flags: 1,
        version: 1,
        index: 37,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "int",
        name: "m_FileID",
        bytes: 4,
        flags: 8388609,
        version: 1,
        index: 38,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "SInt64",
        name: "m_PathID",
        bytes: 8,
        flags: 8388609,
        version: 1,
        index: 39,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "PPtr<Transform>",
        name: "m_ProbeAnchor",
        bytes: 12,
        flags: 0,
        version: 1,
        index: 40,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "int",
        name: "m_FileID",
        bytes: 4,
        flags: 8388609,
        version: 1,
        index: 41,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "SInt64",
        name: "m_PathID",
        bytes: 8,
        flags: 8388609,
        version: 1,
        index: 42,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "PPtr<GameObject>",
        name: "m_LightProbeVolumeOverride",
        bytes: 12,
        flags: 16384,
        version: 1,
        index: 43,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "int",
        name: "m_FileID",
        bytes: 4,
        flags: 8388609,
        version: 1,
        index: 44,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "SInt64",
        name: "m_PathID",
        bytes: 8,
        flags: 8388609,
        version: 1,
        index: 45,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "int",
        name: "m_SortingLayerID",
        bytes: 4,
        flags: 8388609,
        version: 1,
        index: 46,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "SInt16",
        name: "m_SortingLayer",
        bytes: 2,
        flags: 1,
        version: 1,
        index: 47,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "SInt16",
        name: "m_SortingOrder",
        bytes: 2,
        flags: 16385,
        version: 1,
        index: 48,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "int",
        name: "m_Quality",
        bytes: 4,
        flags: 8388608,
        version: 1,
        index: 49,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "bool",
        name: "m_UpdateWhenOffscreen",
        bytes: 1,
        flags: 0,
        version: 1,
        index: 50,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "bool",
        name: "m_SkinnedMotionVectors",
        bytes: 1,
        flags: 16384,
        version: 1,
        index: 51,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "PPtr<Mesh>",
        name: "m_Mesh",
        bytes: 12,
        flags: 0,
        version: 1,
        index: 52,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "int",
        name: "m_FileID",
        bytes: 4,
        flags: 8388609,
        version: 1,
        index: 53,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "SInt64",
        name: "m_PathID",
        bytes: 8,
        flags: 8388609,
        version: 1,
        index: 54,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "vector",
        name: "m_Bones",
        bytes: -1,
        flags: 49153,
        version: 1,
        index: 55,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "Array",
        name: "Array",
        bytes: -1,
        flags: 16385,
        version: 1,
        index: 56,
        type_flags: 1,
    },
    CanonicalNode {
        level: 3,
        kind: "int",
        name: "size",
        bytes: 4,
        flags: 1,
        version: 1,
        index: 57,
        type_flags: 0,
    },
    CanonicalNode {
        level: 3,
        kind: "PPtr<Transform>",
        name: "data",
        bytes: 12,
        flags: 1,
        version: 1,
        index: 58,
        type_flags: 0,
    },
    CanonicalNode {
        level: 4,
        kind: "int",
        name: "m_FileID",
        bytes: 4,
        flags: 8388609,
        version: 1,
        index: 59,
        type_flags: 0,
    },
    CanonicalNode {
        level: 4,
        kind: "SInt64",
        name: "m_PathID",
        bytes: 8,
        flags: 8388609,
        version: 1,
        index: 60,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "vector",
        name: "m_BlendShapeWeights",
        bytes: -1,
        flags: 32768,
        version: 1,
        index: 61,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "Array",
        name: "Array",
        bytes: -1,
        flags: 16384,
        version: 1,
        index: 62,
        type_flags: 1,
    },
    CanonicalNode {
        level: 3,
        kind: "int",
        name: "size",
        bytes: 4,
        flags: 0,
        version: 1,
        index: 63,
        type_flags: 0,
    },
    CanonicalNode {
        level: 3,
        kind: "float",
        name: "data",
        bytes: 4,
        flags: 0,
        version: 1,
        index: 64,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "PPtr<Transform>",
        name: "m_RootBone",
        bytes: 12,
        flags: 0,
        version: 1,
        index: 65,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "int",
        name: "m_FileID",
        bytes: 4,
        flags: 8388609,
        version: 1,
        index: 66,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "SInt64",
        name: "m_PathID",
        bytes: 8,
        flags: 8388609,
        version: 1,
        index: 67,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "AABB",
        name: "m_AABB",
        bytes: 24,
        flags: 0,
        version: 1,
        index: 68,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "Vector3f",
        name: "m_Center",
        bytes: 12,
        flags: 2097152,
        version: 1,
        index: 69,
        type_flags: 0,
    },
    CanonicalNode {
        level: 3,
        kind: "float",
        name: "x",
        bytes: 4,
        flags: 2097152,
        version: 1,
        index: 70,
        type_flags: 0,
    },
    CanonicalNode {
        level: 3,
        kind: "float",
        name: "y",
        bytes: 4,
        flags: 2097152,
        version: 1,
        index: 71,
        type_flags: 0,
    },
    CanonicalNode {
        level: 3,
        kind: "float",
        name: "z",
        bytes: 4,
        flags: 2097152,
        version: 1,
        index: 72,
        type_flags: 0,
    },
    CanonicalNode {
        level: 2,
        kind: "Vector3f",
        name: "m_Extent",
        bytes: 12,
        flags: 2097152,
        version: 1,
        index: 73,
        type_flags: 0,
    },
    CanonicalNode {
        level: 3,
        kind: "float",
        name: "x",
        bytes: 4,
        flags: 2097152,
        version: 1,
        index: 74,
        type_flags: 0,
    },
    CanonicalNode {
        level: 3,
        kind: "float",
        name: "y",
        bytes: 4,
        flags: 2097152,
        version: 1,
        index: 75,
        type_flags: 0,
    },
    CanonicalNode {
        level: 3,
        kind: "float",
        name: "z",
        bytes: 4,
        flags: 2097152,
        version: 1,
        index: 76,
        type_flags: 0,
    },
    CanonicalNode {
        level: 1,
        kind: "bool",
        name: "m_DirtyAABB",
        bytes: 1,
        flags: 16385,
        version: 1,
        index: 77,
        type_flags: 0,
    },
];
