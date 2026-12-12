//! Preallocation guard for the pinned mesh reader. An audited TypeTree layout
//! is required because a forged tree must not describe different byte offsets
//! from unity-rs-core's fixed-layout decoder. Unknown layouts fail before decode.
use super::field;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use unity_rs_core::{
    mesh::MeshReadLimits,
    serialized::{SerializedFile, TypeTree},
    type_tree::{TypeTreeReadLimits, TypeValue},
};

// Audited against unity-rs-core0.6.3's fixed Mesh reader and the installed
// Unity2022.3.62f3/platform19 core.masterbundle (SHA256
// a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf).
// Never populate this from an arbitrary input automatically.
const AUDITED_LAYOUTS: &[&str] =
    &["b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4"];
const MIB: usize = 1024 * 1024;
const FLOAT_PACKED: &[&str] = &[
    "m_Vertices",
    "m_UV",
    "m_Normals",
    "m_Tangents",
    "m_FloatColors",
];
const INT_PACKED: &[&str] = &[
    "m_Weights",
    "m_NormalSigns",
    "m_TangentSigns",
    "m_BoneIndices",
    "m_Triangles",
];

type Result<T> = std::result::Result<T, String>;

pub(super) fn check(file: &SerializedFile, oi: usize, limits: MeshReadLimits) -> Result<()> {
    let object = file.objects.get(oi).ok_or("Mesh object index is absent")?;
    if object.class_id != 43 || object.byte_size > limits.maximum_object_bytes {
        return Err("Mesh preflight class/object-byte budget mismatch".into());
    }
    let identity = fingerprint(file, oi)?;
    if !AUDITED_LAYOUTS.contains(&identity.as_str()) {
        return Err(format!(
            "Unverified Mesh TypeTree layout fingerprint={identity}; Unity={} platform={} endian={} serialized_version={}; audit required for unity-rs-core=0.6.3 before decode",
            file.unity_version.full_version,
            file.target_platform,
            file.header.endianness,
            file.header.version.0,
        ));
    }
    let tree = file
        .read_type_tree_value_with_limits(
            oi,
            TypeTreeReadLimits {
                maximum_depth: 64,
                maximum_values: 100_000,
                maximum_array_elements: 200_000,
                maximum_string_bytes: 4096,
                maximum_byte_array_bytes: 32 * MIB,
                maximum_typeless_bytes: 32 * MIB,
                maximum_materialized_bytes: 64 * MIB,
            },
        )
        .map_err(|error| format!("Mesh bounded preflight metadata unavailable: {error}"))?;
    check_value(&tree, limits)
}

/// Hash exact layout metadata, not asset values or object-location indexes.
/// The byte framing and dependency version are part of this fingerprint format.
pub(super) fn fingerprint(file: &SerializedFile, oi: usize) -> Result<String> {
    let object = file.objects.get(oi).ok_or("Mesh object index is absent")?;
    if object.class_id != 43 {
        return Err("Layout fingerprint requires Mesh class43".into());
    }
    let tree = file.object_type_tree(oi).map_err(|e| e.to_string())?;
    let kind = object
        .serialized_type_index
        .and_then(|i| file.types.get(i))
        .ok_or("Mesh serialized type metadata is absent")?;
    let mut hash = Sha256::new();
    hash.update(b"unturned-mesh-preflight-layout-v1\0unity-rs-core=0.6.3\0");
    hash.update(file.header.version.0.to_le_bytes());
    hash.update([file.header.endianness]);
    hash.update(file.header.reserved);
    hash.update(file.target_platform.to_le_bytes());
    framed(&mut hash, file.unity_version.full_version.as_bytes())?;
    framed(&mut hash, file.unity_version_string.as_bytes())?;
    for value in [
        file.unity_version.major,
        file.unity_version.minor,
        file.unity_version.patch,
        file.unity_version.build,
    ] {
        hash.update(value.to_le_bytes());
    }
    optional_text(&mut hash, file.unity_version.build_type.as_deref())?;
    hash.update(kind.class_id.to_le_bytes());
    hash.update([u8::from(kind.is_stripped_type)]);
    hash.update(kind.script_type_index.to_le_bytes());
    for value in [kind.script_id, kind.old_type_hash] {
        hash.update([u8::from(value.is_some())]);
        if let Some(value) = value {
            hash.update(value);
        }
    }
    hash.update(as_u64(kind.type_dependencies.len())?.to_le_bytes());
    for dependency in &kind.type_dependencies {
        hash.update(dependency.to_le_bytes());
    }
    for value in [
        kind.class_name.as_deref(),
        kind.namespace.as_deref(),
        kind.assembly_name.as_deref(),
    ] {
        optional_text(&mut hash, value)?;
    }
    hash_tree(&mut hash, tree)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn framed(hash: &mut Sha256, bytes: &[u8]) -> Result<()> {
    hash.update(as_u64(bytes.len())?.to_le_bytes());
    hash.update(bytes);
    Ok(())
}
fn optional_text(hash: &mut Sha256, value: Option<&str>) -> Result<()> {
    hash.update([u8::from(value.is_some())]);
    if let Some(value) = value {
        framed(hash, value.as_bytes())?;
    }
    Ok(())
}
fn hash_tree(hash: &mut Sha256, tree: &TypeTree) -> Result<()> {
    if tree.nodes.len() > 100_000 || tree.string_buffer.len() > 4 * MIB {
        return Err("Mesh layout node/string-buffer budget exceeded".into());
    }
    hash.update(as_u64(tree.nodes.len())?.to_le_bytes());
    let mut string_bytes = 0usize;
    for node in &tree.nodes {
        if node.type_name.len() > 4096 || node.field_name.len() > 4096 {
            return Err("Mesh layout node string exceeds 4096 bytes".into());
        }
        string_bytes = string_bytes
            .checked_add(node.type_name.len())
            .and_then(|n| n.checked_add(node.field_name.len()))
            .ok_or("Mesh layout string size overflow")?;
        if string_bytes > 8 * MIB {
            return Err("Mesh layout node string budget exceeded".into());
        }
        framed(hash, node.type_name.as_bytes())?;
        framed(hash, node.field_name.as_bytes())?;
        for value in [
            node.byte_size,
            node.index,
            node.type_flags,
            node.version,
            node.meta_flags,
        ] {
            hash.update(value.to_le_bytes());
        }
        hash.update(node.level.to_le_bytes());
        for value in [node.type_string_offset, node.name_string_offset] {
            hash.update([u8::from(value.is_some())]);
            if let Some(value) = value {
                hash.update(value.to_le_bytes());
            }
        }
        hash.update(node.reference_type_hash.to_le_bytes());
    }
    framed(hash, &tree.string_buffer)
}

#[derive(Clone, Copy, Default)]
struct Packed {
    items: u64,
    bytes: u64,
}

struct NumericBudget {
    used: u64,
    limit: u64,
}
impl NumericBudget {
    fn charge(&mut self, values: u64) -> Result<()> {
        self.used = values
            .checked_mul(4)
            .and_then(|b| self.used.checked_add(b))
            .ok_or("Mesh preflight numeric byte estimate overflow")?;
        if self.used > self.limit {
            return Err(format!(
                "Mesh preflight conservative decoded estimate {} exceeds {} bytes",
                self.used, self.limit
            ));
        }
        Ok(())
    }
}

/// A metadata-only validator, separately testable without any library unpack.
/// The estimate includes packed temporary arrays as well as reconstructed
/// arrays. It is conservative accounting, not an exact process RSS guarantee.
fn check_value(tree: &TypeValue, limits: MeshReadLimits) -> Result<()> {
    let mut budget = NumericBudget {
        used: 0,
        limit: limits.maximum_decoded_bytes,
    };
    let vertex_data = required(tree, "m_VertexData")?;
    let resident_vertices = number(vertex_data, "m_VertexCount")?;
    bound(
        resident_vertices,
        as_u64(limits.maximum_vertices)?,
        "resident vertices",
    )?;
    let vertex_bytes = buffer_len(required(vertex_data, "m_DataSize")?)?;
    bound(
        vertex_bytes,
        as_u64(limits.maximum_vertex_data_bytes)?,
        "vertex data bytes",
    )?;
    let channels = array(required(vertex_data, "m_Channels")?)?;
    if channels.is_empty() || channels.len() > limits.maximum_channels {
        return Err("Mesh channel descriptor count is absent/outside budget".into());
    }
    let mut dimensions = Vec::new();
    let mut components = 0u64;
    for channel in channels {
        let dimension = number(channel, "dimension")?;
        bound(dimension, 4, "channel dimension")?;
        components = components
            .checked_add(dimension)
            .ok_or("Mesh channel estimate overflow")?;
        dimensions.push(dimension);
    }
    if resident_vertices > 0 {
        if !matches!(dimensions.first(), Some(3 | 4)) {
            return Err("Resident Mesh has no supported position dimension".into());
        }
        // The audited 2022 layout stores full UV0 at channel4 and the base
        // reader also allocates its two-component legacy projection.
        if dimensions.get(4).is_some_and(|dimension| *dimension > 0) {
            components = components
                .checked_add(2)
                .ok_or("Mesh UV0 estimate overflow")?;
        }
        // Either skin descriptor causes the fixed decoder to allocate a full
        // MeshBoneWeight (four weights + four indices), even for dimension1.
        let weights = dimensions.get(12).copied().unwrap_or(0);
        let bones = dimensions.get(13).copied().unwrap_or(0);
        if weights != 0 || bones != 0 {
            components = components
                .checked_sub(weights + bones)
                .and_then(|n| n.checked_add(8))
                .ok_or("Mesh skin estimate overflow")?;
        }
        budget.charge(product(resident_vertices, components)?)?;
    }
    let index_width = match number(tree, "m_IndexFormat")? {
        0 => 2,
        1 => 4,
        _ => return Err("Unsupported Mesh index format in preflight".into()),
    };
    let index_bytes = buffer_len(required(tree, "m_IndexBuffer")?)?;
    if index_bytes % index_width != 0 {
        return Err("Mesh index buffer byte alignment mismatch".into());
    }
    let resident_indices = index_bytes / index_width;
    bound(
        resident_indices,
        as_u64(limits.maximum_indices)?,
        "resident indices",
    )?;
    budget.charge(resident_indices)?;
    if let Some(stream) = unique_field(tree, "m_StreamData")? {
        let size = number(stream, "size")?;
        let offset = number(stream, "offset")?;
        bound(
            size,
            as_u64(limits.maximum_vertex_data_bytes)?,
            "external vertex data bytes",
        )?;
        offset
            .checked_add(size)
            .ok_or("Mesh external stream range overflow")?;
        match required(stream, "path")? {
            TypeValue::String(path) if path.len() <= 4096 => {
                if path.is_empty() && (size != 0 || offset != 0) {
                    return Err("Mesh empty external path has a nonempty range".into());
                }
            }
            _ => return Err("Mesh external stream path is unavailable/unbounded".into()),
        }
    }
    let compressed = required(tree, "m_CompressedMesh")?;
    let TypeValue::Object(fields) = compressed else {
        return Err("Mesh compressed metadata is not an object".into());
    };
    let mut seen = BTreeSet::new();
    for field in fields {
        if !seen.insert(field.name.as_str()) {
            return Err("Duplicate Mesh compressed metadata field".into());
        }
        if !FLOAT_PACKED.contains(&field.name.as_str())
            && !INT_PACKED.contains(&field.name.as_str())
            && !matches!(field.name.as_str(), "m_UVInfo" | "m_Colors")
        {
            return Err(format!(
                "Unknown Mesh compressed metadata field {:?}",
                field.name
            ));
        }
    }
    let mut packed = BTreeMap::new();
    let mut compressed_bytes = 0u64;
    for (names, is_float) in [(FLOAT_PACKED, true), (INT_PACKED, false)] {
        for &name in names {
            let value = read_packed(required(compressed, name)?, is_float)?;
            let multiplier = match name {
                "m_Vertices" => 3,
                "m_UV" => 32,
                "m_Normals" | "m_Tangents" | "m_TangentSigns" => 2,
                "m_FloatColors" | "m_Weights" | "m_BoneIndices" => 4,
                "m_NormalSigns" => 1,
                "m_Triangles" => 0,
                _ => return Err("Unknown packed channel estimate".into()),
            };
            let maximum = if multiplier == 0 {
                as_u64(limits.maximum_indices)?
            } else {
                product(as_u64(limits.maximum_vertices)?, multiplier)?
            };
            bound(value.items, maximum, name)?;
            budget.charge(value.items)?;
            compressed_bytes = compressed_bytes
                .checked_add(value.bytes)
                .ok_or("Compressed Mesh payload sum overflow")?;
            bound(
                compressed_bytes,
                limits.maximum_compressed_data_bytes,
                "compressed data bytes",
            )?;
            packed.insert(name, value);
        }
    }
    if let Some(legacy) = unique_field(compressed, "m_Colors")?
        && number(legacy, "m_NumItems")? != 0
    {
        return Err("Nonempty legacy packed m_Colors is unsupported by the pinned reader".into());
    }
    let count = |name| packed.get(name).map_or(0, |p: &Packed| p.items);
    let vertices = if count("m_Vertices") == 0 {
        resident_vertices
    } else {
        divisible(count("m_Vertices"), 3, "packed vertices")?
    };
    if vertices == 0 {
        return Err("Mesh preflight has no vertex source".into());
    }
    let pairs = product(vertices, 2)?;
    if count("m_Normals") != 0 {
        equal(count("m_Normals"), pairs, "packed normal pairs")?;
        equal(count("m_NormalSigns"), vertices, "packed normal signs")?;
        budget.charge(product(vertices, 3)?)?;
    } else if count("m_NormalSigns") != 0 {
        return Err("Packed normal signs have no normal vectors".into());
    }
    if count("m_Tangents") != 0 {
        equal(count("m_Tangents"), pairs, "packed tangent pairs")?;
        equal(count("m_TangentSigns"), pairs, "packed tangent signs")?;
        budget.charge(product(vertices, 4)?)?;
    } else if count("m_TangentSigns") != 0 {
        return Err("Packed tangent signs have no tangent vectors".into());
    }
    if count("m_FloatColors") != 0 {
        equal(
            count("m_FloatColors"),
            product(vertices, 4)?,
            "packed RGBA colours",
        )?;
    }
    if count("m_Vertices") != 0 {
        budget.charge(product(vertices, 3)?)?;
    }
    if count("m_Weights") != 0 {
        if count("m_BoneIndices") == 0 {
            return Err("Packed weights have no bone indices".into());
        }
        // The pinned decoder checks excess skin records after push: a malformed
        // V+1 record can grow Vec capacity from V to2V before returning Err.
        budget.charge(product(vertices, 16)?)?;
    } else if count("m_BoneIndices") != 0 {
        return Err("Packed bone indices have no weights".into());
    }
    if count("m_UV") != 0 {
        let info = number(compressed, "m_UVInfo")?;
        let first_dimension = check_uv(info, count("m_UV"), vertices)?;
        if let Some(dimension) = first_dimension {
            // Temporary full-width UV0 plus the legacy Vec<[f32;2]>.
            budget.charge(product(vertices, dimension + 2)?)?;
        }
    }
    let compression = number(tree, "m_MeshCompression")?;
    if compression > 3 {
        return Err("Unknown Mesh compression mode".into());
    }
    if compression != 0 && !packed.values().any(|value| value.items != 0) {
        return Err("Mesh declares compression but has no packed geometry".into());
    }
    let indices = if count("m_Triangles") != 0 {
        count("m_Triangles")
    } else {
        resident_indices
    };
    let subs = array(required(tree, "m_SubMeshes")?)?;
    if subs.len() > limits.maximum_sub_meshes {
        return Err("Mesh submesh count budget exceeded".into());
    }
    let mut total_indices = 0u64;
    for sub in subs {
        let first = number(sub, "firstByte")?;
        let count = number(sub, "indexCount")?;
        if first % index_width != 0 {
            return Err("Mesh submesh index offset alignment mismatch".into());
        }
        let end = (first / index_width)
            .checked_add(count)
            .ok_or("Mesh submesh index range overflow")?;
        bound(end, indices, "submesh index end")?;
        let vertex_end = number(sub, "firstVertex")?
            .checked_add(number(sub, "vertexCount")?)
            .ok_or("Mesh submesh vertex range overflow")?;
        bound(vertex_end, vertices, "submesh vertex end")?;
        let expanded = match number(sub, "topology")? {
            0 => count,
            1 => product(count.saturating_sub(2), 3)?,
            2 => product(divisible(count, 4, "quad indices")?, 6)?,
            _ => return Err("Unsupported Mesh submesh topology".into()),
        };
        total_indices = total_indices
            .checked_add(expanded)
            .ok_or("Mesh output index sum overflow")?;
        bound(
            total_indices,
            as_u64(limits.maximum_indices)?,
            "expanded submesh indices",
        )?;
        budget.charge(expanded)?;
    }
    if budget.used > limits.maximum_output_bytes {
        return Err(
            "Mesh preflight conservative numeric estimate exceeds output byte budget".into(),
        );
    }
    Ok(())
}

fn read_packed(value: &TypeValue, float: bool) -> Result<Packed> {
    let items = number(value, "m_NumItems")?;
    bound(items, u64::from(u32::MAX), "packed item count")?;
    // Built-in source meshes have empty packed structs whose payload shape is
    // irrelevant: the pinned decoder never calls unpack on an empty vector.
    if items == 0 {
        return Ok(Packed::default());
    }
    let bits = number(value, "m_BitSize")?;
    if !(1..=32).contains(&bits) {
        return Err("Packed Mesh bit width must be 1..32".into());
    }
    let bytes = buffer_len(required(value, "m_Data")?)?;
    let required = product(items, bits)?
        .checked_add(7)
        .ok_or("Packed Mesh bit length overflow")?
        / 8;
    if bytes < required {
        return Err("Packed Mesh payload is truncated before unpack".into());
    }
    if float {
        for key in ["m_Range", "m_Start"] {
            let number = required_float(value, key)?;
            if !number.is_finite() || number.abs() > f64::from(f32::MAX) {
                return Err(format!("Packed Mesh {key} is non-finite/outside f32 range"));
            }
        }
    }
    Ok(Packed { items, bytes })
}

fn check_uv(info: u64, items: u64, vertices: u64) -> Result<Option<u64>> {
    bound(info, u64::from(u32::MAX), "packed UV descriptor")?;
    if info == 0 {
        let uv0 = product(vertices, 2)?;
        if items != uv0 && items != product(uv0, 2)? {
            return Err("Legacy packed UV holds neither complete UV0 nor complete UV0/UV1".into());
        }
        return Ok(Some(2));
    }
    let mut required_items = 0u64;
    let mut first = None;
    for channel in 0..8 {
        let descriptor = (info >> (channel * 4)) & 15;
        if descriptor & 8 != 0 {
            return Err("Packed UV descriptor uses an unknown flag".into());
        }
        if descriptor & 4 == 0 {
            continue;
        }
        let dimension = 1 + (descriptor & 3);
        required_items = required_items
            .checked_add(product(vertices, dimension)?)
            .ok_or("Packed UV value count overflow")?;
        if channel == 0 {
            first = Some(dimension);
        }
    }
    equal(items, required_items, "packed UV descriptor coverage")?;
    Ok(first)
}

fn unique_field<'a>(value: &'a TypeValue, name: &str) -> Result<Option<&'a TypeValue>> {
    let TypeValue::Object(fields) = value else {
        return Err("Mesh metadata record is not an object".into());
    };
    if fields.iter().filter(|field| field.name == name).count() > 1 {
        return Err(format!("Duplicate Mesh metadata field {name}"));
    }
    Ok(field(value, name))
}
fn required<'a>(value: &'a TypeValue, name: &str) -> Result<&'a TypeValue> {
    unique_field(value, name)?
        .ok_or_else(|| format!("Mesh preflight metadata field {name} is unavailable"))
}
fn number(value: &TypeValue, name: &str) -> Result<u64> {
    match required(value, name)? {
        TypeValue::Unsigned(value) => Ok(*value),
        TypeValue::Signed(value) if *value >= 0 => Ok(*value as u64),
        _ => Err(format!(
            "Mesh metadata field {name} is not a nonnegative integer"
        )),
    }
}
fn required_float(value: &TypeValue, name: &str) -> Result<f64> {
    required(value, name)?
        .as_f64()
        .ok_or_else(|| format!("Mesh metadata field {name} is not floating point"))
}
fn array(value: &TypeValue) -> Result<&[TypeValue]> {
    if let TypeValue::Array(values) = value {
        Ok(values)
    } else {
        Err("Mesh metadata array shape is unavailable".into())
    }
}
fn buffer_len(value: &TypeValue) -> Result<u64> {
    match value {
        TypeValue::ByteArray { bytes, .. } => as_u64(bytes.len()),
        TypeValue::TypelessData { offset, size } => {
            offset
                .checked_add(*size)
                .ok_or("Mesh typeless buffer range overflow")?;
            Ok(*size)
        }
        TypeValue::Array(values)
            if values
                .iter()
                .all(|value| matches!(value, TypeValue::Unsigned(0..=255))) =>
        {
            as_u64(values.len())
        }
        _ => Err("Unsupported Mesh byte-buffer metadata shape".into()),
    }
}
fn product(a: u64, b: u64) -> Result<u64> {
    a.checked_mul(b)
        .ok_or_else(|| "Mesh preflight count overflow".into())
}
fn as_u64(value: usize) -> Result<u64> {
    u64::try_from(value).map_err(|_| "Mesh count does not fit u64".into())
}
fn bound(value: u64, maximum: u64, label: &str) -> Result<()> {
    if value > maximum {
        Err(format!("Mesh preflight {label} {value} exceeds {maximum}"))
    } else {
        Ok(())
    }
}
fn equal(value: u64, expected: u64, label: &str) -> Result<()> {
    if value != expected {
        Err(format!(
            "Mesh preflight {label} {value} differs from {expected}"
        ))
    } else {
        Ok(())
    }
}
fn divisible(value: u64, divisor: u64, label: &str) -> Result<u64> {
    if !value.is_multiple_of(divisor) {
        Err(format!(
            "Mesh preflight {label} is not divisible by {divisor}"
        ))
    } else {
        Ok(value / divisor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unity_rs_core::{
        serialized::TypeTreeNode,
        type_tree::{ByteElement, TypeField},
    };

    /// Opt-in source-layout evidence only. Never enabled by ordinary CI.
    #[test]
    #[ignore = "Requires explicit UNTURNED_ORIGINAL_ROOT and isolated Agent2 runtime"]
    fn original_mesh_layout_fingerprints() {
        use crate::{bundle::BundleReader, source_io};
        let root = std::env::var_os("UNTURNED_ORIGINAL_ROOT")
            .expect("Set UNTURNED_ORIGINAL_ROOT explicitly to the read-only installation");
        let runtime = std::env::var_os("UNTURNED_AGENT_CACHE")
            .expect("Run with tools/dev.ps1 -Agent 2; isolated cache environment is required");
        let scratch = std::env::var_os("TEMP")
            .expect("The agent wrapper must provide its own TEMP directory");
        let root = source_io::plain_directory(std::path::Path::new(&root)).unwrap();
        let scratch = source_io::plain_directory(std::path::Path::new(&scratch)).unwrap();
        let runtime = source_io::plain_directory(std::path::Path::new(&runtime)).unwrap();
        assert!(!source_io::within(&scratch, &root));
        assert!(!source_io::within(&runtime, &root));
        let core = source_io::checked_input(&root, "Bundles/core.masterbundle").unwrap();
        let bundle = BundleReader::open(&core, &scratch).unwrap();
        let mut representatives = BTreeMap::<(usize, usize), (usize, usize)>::new();
        for (fi, loaded) in bundle.collection.serialized_files().iter().enumerate() {
            for (oi, object) in loaded.file.objects.iter().enumerate() {
                if object.class_id != 43 {
                    continue;
                }
                let type_index = object
                    .serialized_type_index
                    .expect("Mesh type metadata is required");
                let entry = representatives.entry((fi, type_index)).or_insert((oi, 0));
                entry.1 += 1;
            }
        }
        assert!(!representatives.is_empty(), "No source Mesh objects found");
        let mut layouts = BTreeMap::<String, (String, i32, usize)>::new();
        for ((fi, _), (oi, count)) in representatives {
            let file = &bundle.collection.serialized_files()[fi].file;
            let identity = fingerprint(file, oi).unwrap();
            let entry = layouts.entry(identity).or_insert((
                file.unity_version.full_version.clone(),
                file.target_platform,
                0,
            ));
            entry.2 += count;
        }
        for (identity, (version, platform, count)) in layouts {
            eprintln!(
                "fingerprint={identity} unity={version} platform={platform} mesh_objects={count}"
            );
        }
    }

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
    fn n(value: u64) -> TypeValue {
        TypeValue::Unsigned(value)
    }
    fn bytes(length: usize) -> TypeValue {
        TypeValue::ByteArray {
            element: ByteElement::Unsigned8,
            bytes: vec![0; length],
        }
    }
    fn set(value: &mut TypeValue, name: &str, replacement: TypeValue) {
        let TypeValue::Object(fields) = value else {
            panic!("fixture object")
        };
        fields.iter_mut().find(|f| f.name == name).unwrap().value = replacement;
    }
    fn packed(items: u64, bits: u64, float: bool) -> TypeValue {
        let mut fields = vec![
            ("m_NumItems", n(items)),
            ("m_BitSize", n(bits)),
            (
                "m_Data",
                bytes(usize::try_from((items * bits).div_ceil(8)).unwrap()),
            ),
        ];
        if float {
            fields.extend([
                ("m_Range", TypeValue::Float32(1.)),
                ("m_Start", TypeValue::Float32(0.)),
            ]);
        }
        object(fields)
    }
    fn fixture(compressed: bool) -> TypeValue {
        let mut packed_fields: Vec<_> = FLOAT_PACKED
            .iter()
            .map(|name| (*name, object(vec![("m_NumItems", n(0))])))
            .collect();
        packed_fields.extend(
            INT_PACKED
                .iter()
                .map(|name| (*name, object(vec![("m_NumItems", n(0))]))),
        );
        packed_fields.push(("m_UVInfo", n(0)));
        let mut compressed_tree = object(packed_fields);
        if compressed {
            for (name, count) in [
                ("m_Vertices", 9),
                ("m_UV", 15),
                ("m_Normals", 6),
                ("m_Tangents", 6),
                ("m_FloatColors", 12),
            ] {
                set(&mut compressed_tree, name, packed(count, 8, true));
            }
            for (name, count) in [
                ("m_NormalSigns", 3),
                ("m_TangentSigns", 6),
                ("m_Triangles", 3),
            ] {
                set(&mut compressed_tree, name, packed(count, 8, false));
            }
            set(&mut compressed_tree, "m_UVInfo", n(0x65));
        }
        let dimensions = if compressed {
            [0, 0, 0, 0, 0]
        } else {
            [3, 3, 0, 0, 2]
        };
        object(vec![
            (
                "m_VertexData",
                object(vec![
                    ("m_VertexCount", n(if compressed { 0 } else { 3 })),
                    ("m_DataSize", bytes(if compressed { 0 } else { 96 })),
                    (
                        "m_Channels",
                        TypeValue::Array(
                            dimensions
                                .into_iter()
                                .map(|d| object(vec![("dimension", n(d))]))
                                .collect(),
                        ),
                    ),
                ]),
            ),
            ("m_IndexFormat", n(0)),
            ("m_IndexBuffer", bytes(if compressed { 0 } else { 6 })),
            ("m_MeshCompression", n(u64::from(compressed))),
            ("m_CompressedMesh", compressed_tree),
            (
                "m_SubMeshes",
                TypeValue::Array(vec![object(vec![
                    ("firstByte", n(0)),
                    ("indexCount", n(3)),
                    ("topology", n(0)),
                    ("firstVertex", n(0)),
                    ("vertexCount", n(3)),
                ])]),
            ),
            (
                "m_StreamData",
                object(vec![
                    ("size", n(0)),
                    ("offset", n(0)),
                    ("path", TypeValue::String(String::new())),
                ]),
            ),
        ])
    }

    #[test]
    fn resident_and_packed_metadata_pass_without_unpacking() {
        for compressed in [false, true] {
            check_value(&fixture(compressed), MeshReadLimits::default()).unwrap();
        }
    }
    #[test]
    fn either_skin_descriptor_reserves_full_bone_weight_before_decode() {
        for skin_channel in [12, 13] {
            let mut tree = fixture(false);
            let mut data = required(&tree, "m_VertexData").unwrap().clone();
            let mut channels = vec![object(vec![("dimension", n(0))]); 14];
            channels[0] = object(vec![("dimension", n(3))]);
            channels[skin_channel] = object(vec![("dimension", n(1))]);
            set(&mut data, "m_Channels", TypeValue::Array(channels));
            set(&mut tree, "m_VertexData", data);
            // Three vertices * (position3 + full skin8) * four bytes,
            // plus source/output indices. Dimension1 must not undercount skin as4B.
            let mut limits = MeshReadLimits {
                maximum_decoded_bytes: 155,
                ..Default::default()
            };
            assert!(check_value(&tree, limits).is_err());
            limits.maximum_decoded_bytes = 156;
            check_value(&tree, limits).unwrap();
        }
    }
    #[test]
    fn packed_skin_reserves_growth_before_post_push_count_error() {
        let mut tree = fixture(false);
        let mut compressed = required(&tree, "m_CompressedMesh").unwrap().clone();
        set(&mut compressed, "m_Weights", packed(3, 8, false));
        set(&mut compressed, "m_BoneIndices", packed(3, 8, false));
        set(&mut tree, "m_CompressedMesh", compressed);
        // Resident position/normal/full+legacyUV, index input/output, packed
        // temporaries and capacity for2V full skin records:144+24+192=360B.
        let mut limits = MeshReadLimits {
            maximum_decoded_bytes: 359,
            ..Default::default()
        };
        assert!(check_value(&tree, limits).is_err());
        limits.maximum_decoded_bytes = 360;
        check_value(&tree, limits).unwrap();
    }
    #[test]
    fn rejects_counts_bits_short_payload_and_nonfinite_range_before_unpack() {
        let cases = [
            packed(9, 0, true),
            {
                let mut p = packed(9, 8, true);
                set(&mut p, "m_Data", bytes(1));
                p
            },
            {
                let mut p = packed(9, 8, true);
                set(&mut p, "m_Range", TypeValue::Float32(f32::NAN));
                p
            },
            object(vec![("m_NumItems", n(u64::MAX))]),
        ];
        for value in cases {
            let mut tree = fixture(true);
            let mut compressed = required(&tree, "m_CompressedMesh").unwrap().clone();
            set(&mut compressed, "m_Vertices", value);
            set(&mut tree, "m_CompressedMesh", compressed);
            assert!(check_value(&tree, MeshReadLimits::default()).is_err());
        }
    }
    #[test]
    fn preserves_extended_uv_descriptor_and_rejects_mismatch_or_unknown_flags() {
        assert_eq!(check_uv(0x65, 15, 3).unwrap(), Some(2));
        assert_eq!(check_uv(0x77, 24, 3).unwrap(), Some(4));
        assert!(check_uv(0x65, 14, 3).is_err());
        assert!(check_uv(0x85, 6, 3).is_err());
        assert!(check_uv(0, 13, 3).is_err());
    }
    #[test]
    fn refuses_oversized_numeric_and_source_buffer_work() {
        let limits = MeshReadLimits {
            maximum_decoded_bytes: 16,
            ..Default::default()
        };
        assert!(check_value(&fixture(true), limits).is_err());
        let limits = MeshReadLimits {
            maximum_vertices: 2,
            ..Default::default()
        };
        assert!(check_value(&fixture(false), limits).is_err());
        let limits = MeshReadLimits {
            maximum_vertex_data_bytes: 95,
            ..Default::default()
        };
        assert!(check_value(&fixture(false), limits).is_err());
        let limits = MeshReadLimits {
            maximum_compressed_data_bytes: 1,
            ..Default::default()
        };
        assert!(check_value(&fixture(true), limits).is_err());
    }
    #[test]
    fn empty_packed_vectors_skip_irrelevant_payload_shape_but_unknown_nonempty_is_refused() {
        read_packed(
            &object(vec![
                ("m_NumItems", n(0)),
                ("m_Data", TypeValue::String("irrelevant".into())),
            ]),
            true,
        )
        .unwrap();
        let mut tree = fixture(false);
        let TypeValue::Object(fields) = &mut tree else {
            unreachable!()
        };
        let compressed = fields
            .iter_mut()
            .find(|f| f.name == "m_CompressedMesh")
            .unwrap();
        let TypeValue::Object(fields) = &mut compressed.value else {
            unreachable!()
        };
        fields.push(TypeField {
            name: "unknownPacked".into(),
            value: packed(1, 8, false),
        });
        assert!(check_value(&tree, MeshReadLimits::default()).is_err());
    }
    #[test]
    fn missing_fields_duplicate_fields_sign_counts_and_typeless_overflow_are_refused() {
        assert!(check_value(&object(vec![]), MeshReadLimits::default()).is_err());
        let duplicate = object(vec![("a", n(0)), ("a", n(1))]);
        assert!(required(&duplicate, "a").is_err());
        assert!(
            buffer_len(&TypeValue::TypelessData {
                offset: u64::MAX,
                size: 2
            })
            .is_err()
        );
        let mut tree = fixture(true);
        let mut compressed = required(&tree, "m_CompressedMesh").unwrap().clone();
        set(&mut compressed, "m_TangentSigns", packed(5, 8, false));
        set(&mut tree, "m_CompressedMesh", compressed);
        assert!(check_value(&tree, MeshReadLimits::default()).is_err());
    }
    #[test]
    fn layout_hash_preserves_every_node_field_and_length_prefixes() {
        let node = TypeTreeNode {
            type_name: "ab".into(),
            field_name: "c".into(),
            byte_size: 4,
            index: 0,
            type_flags: 0,
            version: 1,
            meta_flags: 0,
            level: 0,
            type_string_offset: Some(0),
            name_string_offset: Some(3),
            reference_type_hash: 0,
        };
        let hash = |tree: &TypeTree| {
            let mut hash = Sha256::new();
            hash_tree(&mut hash, tree).unwrap();
            format!("{:x}", hash.finalize())
        };
        let tree = TypeTree {
            nodes: vec![node],
            string_buffer: b"ab\0c\0".to_vec(),
        };
        let original = hash(&tree);
        let mut changed = tree.clone();
        changed.nodes[0].reference_type_hash = 1;
        assert_ne!(original, hash(&changed));
        let mut changed = tree.clone();
        changed.nodes[0].type_name = "a".into();
        changed.nodes[0].field_name = "bc".into();
        assert_ne!(original, hash(&changed));
        let mut changed = tree;
        changed.string_buffer.push(0);
        assert_ne!(original, hash(&changed));
    }
}
