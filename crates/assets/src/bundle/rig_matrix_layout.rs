//! Bounded metadata-only proof of the serialized bind-matrix field order.
//! No Mesh/TypeValue numeric decoder is invoked and no original matrix is exported.
use super::BundleReader;
use crate::cache::SourceFile;
#[cfg(test)]
use serde::Serialize;
use std::{collections::BTreeSet, path::Path};
use unity_rs_core::serialized::{TypeTree, TypeTreeNode};

const SOURCE: &str = "Bundles/core.masterbundle";
const SOURCE_BYTES: u64 = 117_317_144;
const SOURCE_SHA: &str = "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf";
const TREE_SHA: &str = "b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4";
const TYPE_HASH: [u8; 16] = [
    0xc1, 0x8f, 0xd5, 0x29, 0xf7, 0x1d, 0xbf, 0xc0, 0xf9, 0xb3, 0xcd, 0xbf, 0xb9, 0x8e, 0xa7, 0xcd,
];

/// Source-bound permission to interpret the pinned class43 bind fields as rows.
/// Construction is private: caller strings or report JSON cannot mint a proof.
/// The proof retains no source Regions, BundleReader, or expanded scratch file.
#[derive(Debug, Clone)]
pub(crate) struct BindMatrixLayoutProof {
    source: SourceFile,
    fingerprint: String,
}

impl BindMatrixLayoutProof {
    pub(crate) fn source(&self) -> &SourceFile {
        &self.source
    }

    pub(crate) fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

/// Verify the pinned reference layout before any original numeric Mesh decode.
/// The existing bounded bundle reader expands only into a plain caller scratch
/// directory outside the selected source. Its expanded file is dropped before
/// the final source hash and before returning to the subsequent source audit.
pub(crate) fn read_original_layout(
    root: &Path,
    scratch: &Path,
) -> Result<BindMatrixLayoutProof, String> {
    let root = crate::source_io::plain_directory(root)?;
    let scratch = crate::source_io::plain_directory(scratch)?;
    if crate::source_io::within(&scratch, &root) {
        return Err("Bind-matrix layout scratch must be outside the source root".into());
    }
    let before = crate::source_io::fingerprint(&root, SOURCE, SOURCE_BYTES)?;
    validate_source(&before)?;
    let path = crate::source_io::checked_input(&root, SOURCE)?;
    // Keep an error as a value so the reader is gone and the source is checked
    // again even when reference metadata fails validation.
    let inspected = (|| {
        let bundle = BundleReader::open(&path, &scratch)?;
        let result = verify_reference_layout(&bundle);
        drop(bundle);
        result
    })();
    let after = crate::source_io::fingerprint(&root, SOURCE, SOURCE_BYTES)?;
    if before.path != after.path || before.bytes != after.bytes || before.sha256 != after.sha256 {
        return Err("Bind-matrix layout source changed during metadata verification".into());
    }
    inspected?;
    Ok(BindMatrixLayoutProof {
        source: before,
        fingerprint: TREE_SHA.into(),
    })
}

fn validate_source(source: &SourceFile) -> Result<(), String> {
    if source.path != SOURCE || source.bytes != SOURCE_BYTES || source.sha256 != SOURCE_SHA {
        return Err(
            "Unsupported bind-matrix layout reference: exact source path/SHA/size differs".into(),
        );
    }
    Ok(())
}

fn verify_reference_layout(bundle: &BundleReader) -> Result<(), String> {
    let files = bundle.collection.serialized_files();
    if files.is_empty() || files.len() > 64 {
        return Err("Bind-matrix layout reference exceeds the serialized-file budget".into());
    }
    let mut objects = 0usize;
    let mut seen = BTreeSet::new();
    for loaded in files {
        if loaded.path.len() > 1024 || loaded.file.types.len() > 4096 {
            return Err(
                "Bind-matrix layout reference exceeds the file/type metadata budget".into(),
            );
        }
        objects = objects
            .checked_add(loaded.file.objects.len())
            .ok_or("Bind-matrix layout object count overflow")?;
        if objects > 1_000_000 {
            return Err("Bind-matrix layout reference exceeds the object budget".into());
        }
        for (index, object) in loaded.file.objects.iter().enumerate() {
            if object.class_id != 43 {
                continue;
            }
            let type_index = object
                .serialized_type_index
                .ok_or("Bind-matrix reference Mesh has no serialized type")?;
            let kind = loaded
                .file
                .types
                .get(type_index)
                .ok_or("Bind-matrix reference Mesh serialized type is out of range")?;
            if kind.old_type_hash != Some(TYPE_HASH)
                || !seen.insert((loaded.path.clone(), type_index))
            {
                continue;
            }
            if seen.len() > 16 {
                return Err("Bind-matrix layout reference exceeds the matching-type budget".into());
            }
            if loaded.file.unity_version.full_version != "2022.3.62f3"
                || loaded.file.header.version.0 != 22
                || loaded.file.header.endianness != 0
                || loaded.file.target_platform != 19
                || !loaded.file.type_tree_enabled
                || kind.class_id != 43
                || kind.is_stripped_type
                || kind.script_type_index != -1
                || kind.script_id.is_some()
            {
                return Err(
                    "Unsupported bind-matrix reference class/version/script context".into(),
                );
            }
            let tree = loaded
                .file
                .object_type_tree(index)
                .map_err(|error| error.to_string())?;
            if tree.nodes.len() != 239 {
                return Err("Unsupported bind-matrix reference TypeTree node count".into());
            }
            verify_row_major_fields(tree)?;
            // Hash the full existing class43 context and TypeTree, not only
            // the sixteen bind fields or a caller-provided digest.
            if super::mesh_preflight::fingerprint(&loaded.file, index)? != TREE_SHA {
                return Err("Unsupported bind-matrix reference full layout fingerprint".into());
            }
        }
    }
    if seen.is_empty() {
        return Err("Unsupported: no pinned class43 bind-matrix reference TypeTree".into());
    }
    Ok(())
}

fn verify_row_major_fields(tree: &TypeTree) -> Result<(), String> {
    let fields = bind_matrix_fields(tree)?;
    if fields
        .iter()
        .enumerate()
        .any(|(index, field)| field.row * 4 + field.column != index)
    {
        return Err("Unsupported bind-matrix order: expected exact e00,e01,...,e33 rows".into());
    }
    Ok(())
}

/// Test-only stand-in for root adapter fixtures; never original-source evidence.
#[cfg(test)]
pub(crate) fn synthetic_proof() -> BindMatrixLayoutProof {
    BindMatrixLayoutProof {
        source: SourceFile {
            path: SOURCE.into(),
            bytes: SOURCE_BYTES,
            sha256: SOURCE_SHA.into(),
        },
        fingerprint: TREE_SHA.into(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Serialize))]
struct MatrixField {
    name: String,
    row: usize,
    column: usize,
    serialized_f32_index: usize,
    byte_offset_in_matrix: usize,
    byte_size: i32,
    meta_flags: i32,
}

fn children(nodes: &[TypeTreeNode], parent: usize) -> Result<Vec<usize>, String> {
    let node = nodes.get(parent).ok_or("Missing TypeTree parent")?;
    let level = node.level.checked_add(1).ok_or("TypeTree level overflow")?;
    Ok(nodes
        .iter()
        .enumerate()
        .skip(parent + 1)
        .take_while(|(_, next)| next.level > node.level)
        .filter_map(|(index, next)| (next.level == level).then_some(index))
        .collect())
}

fn is_leaf(nodes: &[TypeTreeNode], index: usize) -> bool {
    nodes
        .get(index + 1)
        .is_none_or(|next| next.level <= nodes[index].level)
}

/// Infer only a permutation of sixteen explicitly named float32 fields. This
/// does not infer a storage order from determinant, Unity API memory, or values.
fn bind_matrix_fields(tree: &TypeTree) -> Result<Vec<MatrixField>, String> {
    let nodes = &tree.nodes;
    if nodes.is_empty() || nodes.len() > 1024 || tree.string_buffer.len() > 64 * 1024 {
        return Err("TypeTree metadata exceeds the matrix-audit budget".into());
    }
    if nodes
        .iter()
        .any(|node| node.type_name.len() > 128 || node.field_name.len() > 128 || node.level > 16)
    {
        return Err("TypeTree node metadata exceeds the matrix-audit budget".into());
    }
    let bind: Vec<_> = children(nodes, 0)?
        .into_iter()
        .filter(|&index| nodes[index].field_name == "m_BindPose")
        .collect();
    let [bind] = bind.as_slice() else {
        return Err("Expected one direct m_BindPose field".into());
    };
    if nodes[*bind].type_name != "vector" {
        return Err("Unknown bind-pose vector wrapper".into());
    }
    let arrays = children(nodes, *bind)?;
    let [array] = arrays.as_slice() else {
        return Err("Bind poses must have one Array wrapper".into());
    };
    if nodes[*array].field_name != "Array" || nodes[*array].type_name != "Array" {
        return Err("Unknown bind-pose Array wrapper".into());
    }
    let array_children = children(nodes, *array)?;
    let [size, data] = array_children.as_slice() else {
        return Err("Bind-pose Array must contain size and data".into());
    };
    if nodes[*size].field_name != "size"
        || nodes[*size].type_name != "int"
        || nodes[*size].byte_size != 4
        || !is_leaf(nodes, *size)
        || nodes[*data].field_name != "data"
        || nodes[*data].type_name != "Matrix4x4f"
        || nodes[*data].byte_size != 64
    {
        return Err("Unknown bind-pose count or Matrix4x4f representation".into());
    }
    let fields = children(nodes, *data)?;
    if fields.len() != 16 {
        return Err("Matrix4x4f must have sixteen named scalar fields".into());
    }
    let mut seen = [false; 16];
    let mut result = Vec::with_capacity(16);
    for (serialized_f32_index, index) in fields.into_iter().enumerate() {
        let field = &nodes[index];
        let name = field.field_name.as_bytes();
        if field.type_name != "float"
            || field.byte_size != 4
            || name.len() != 3
            || name[0] != b'e'
            || !(b'0'..=b'3').contains(&name[1])
            || !(b'0'..=b'3').contains(&name[2])
            || !is_leaf(nodes, index)
        {
            return Err("Matrix contains an unknown/non-f32/nested scalar field".into());
        }
        let row = usize::from(name[1] - b'0');
        let column = usize::from(name[2] - b'0');
        let named_index = row * 4 + column;
        if std::mem::replace(&mut seen[named_index], true) {
            return Err("Matrix contains duplicate named coordinates".into());
        }
        // All primitive fields are four bytes. ALIGN_BYTES, when present,
        // aligns to four and adds no padding at these already-aligned offsets.
        result.push(MatrixField {
            name: field.field_name.clone(),
            row,
            column,
            serialized_f32_index,
            byte_offset_in_matrix: serialized_f32_index * 4,
            byte_size: field.byte_size,
            meta_flags: field.meta_flags,
        });
    }
    if !seen.into_iter().all(|value| value) {
        return Err("Matrix does not cover all sixteen coordinates".into());
    }
    Ok(result)
}

#[cfg(test)]
#[test]
#[ignore = "Explicit original core bundle: read-only matrix layout evidence, no numeric Mesh decoder"]
fn original_bind_matrix_field_order_is_source_bound() {
    let root = crate::source_io::plain_directory(Path::new(
        &std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Explicit original root"),
    ))
    .unwrap();
    let scratch = crate::source_io::plain_directory(Path::new(
        &std::env::var_os("TEMP").expect("Use tools/dev.ps1 -Agent1"),
    ))
    .unwrap();
    let outputs = crate::source_io::plain_directory(Path::new(
        &std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("Explicit Agent1 outputs"),
    ))
    .unwrap();
    let prefix = std::env::var("UNTURNED_RIG_LAYOUT_PREFIX")
        .unwrap_or_else(|_| "rig001-matrix-layout".into());
    assert!(
        !prefix.is_empty()
            && prefix.len() <= 64
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    );
    let before = crate::source_io::fingerprint(&root, SOURCE, 128 * 1024 * 1024).unwrap();
    assert_eq!(before.bytes, SOURCE_BYTES);
    assert_eq!(before.sha256, SOURCE_SHA);
    let bundle = BundleReader::open(&root.join(SOURCE), &scratch).unwrap();
    let files = bundle.collection.serialized_files();
    assert!(!files.is_empty() && files.len() <= 64);
    let mut seen = BTreeSet::new();
    let mut layouts = Vec::new();
    for loaded in files {
        assert!(loaded.file.objects.len() <= 1_000_000);
        for (object_index, object) in loaded.file.objects.iter().enumerate() {
            if object.class_id != 43 {
                continue;
            }
            let type_index = object.serialized_type_index.expect("Mesh serialized type");
            let kind = loaded.file.types.get(type_index).unwrap();
            if kind.old_type_hash != Some(TYPE_HASH)
                || !seen.insert((loaded.path.clone(), type_index))
            {
                continue;
            }
            assert!(layouts.len() < 16);
            assert_eq!(loaded.file.unity_version.full_version, "2022.3.62f3");
            assert_eq!(loaded.file.header.version.0, 22);
            assert_eq!(loaded.file.header.endianness, 0);
            assert_eq!(loaded.file.target_platform, 19);
            assert_eq!(kind.class_id, 43);
            assert!(!kind.is_stripped_type);
            assert_eq!(kind.script_type_index, -1);
            assert!(kind.script_id.is_none());
            let fingerprint =
                super::mesh_preflight::fingerprint(&loaded.file, object_index).unwrap();
            assert_eq!(fingerprint, TREE_SHA);
            let tree = loaded.file.object_type_tree(object_index).unwrap();
            assert_eq!(tree.nodes.len(), 239);
            let fields = bind_matrix_fields(tree).expect("Named source matrix layout");
            let flat_to_rows: Vec<_> = fields.iter().map(|f| f.row * 4 + f.column).collect();
            let flat_to_columns: Vec<_> = fields.iter().map(|f| f.column * 4 + f.row).collect();
            let named_row_major = flat_to_rows.iter().enumerate().all(|(i, &v)| i == v);
            let named_column_major = flat_to_columns.iter().enumerate().all(|(i, &v)| i == v);
            layouts.push(serde_json::json!({
                "file": loaded.path,
                "class_id": kind.class_id,
                "unity": loaded.file.unity_version.full_version,
                "serialized_version": loaded.file.header.version.0,
                "endianness": loaded.file.header.endianness,
                "platform": loaded.file.target_platform,
                "old_type_hash": "c18fd529f71dbfc0f9b3cdbfb98ea7cd",
                "full_tree_fingerprint": fingerprint,
                "tree_nodes": tree.nodes.len(),
                "path": "m_BindPose/Array/data",
                "matrix_bytes": 64,
                "fields_in_serialized_order": fields,
                "flat_read_index_to_row_major_index": flat_to_rows,
                "flat_read_index_to_column_major_index": flat_to_columns,
                "matches_named_row_major": named_row_major,
                "matches_named_column_major": named_column_major,
            }));
        }
    }
    assert!(!layouts.is_empty());
    let after = crate::source_io::fingerprint(&root, SOURCE, 128 * 1024 * 1024).unwrap();
    assert_eq!(after.bytes, before.bytes);
    assert_eq!(after.sha256, before.sha256);
    let receipt = serde_json::json!({
        "task": "CHAR-RIG-001",
        "proof": "source-bound serialized bind-matrix named-field sequence; metadata only",
        "source": before,
        "source_unchanged": true,
        "layouts": layouts,
        "decoder_contract": "unity-rs-core0.6.3 read_bind_poses: sixteen sequential f32 per64-byte record",
        "decoder_source_audit_sha256": "987db172af25fcfefdcbe6aee49e539e088993372552447a8b50a60a087c3922",
        "decoder_source_hash_scope": "separately reviewed pinned reader; not recalculated by this opt-in",
        "installed_mesh_layout_bridge": "same class43 old_type_hash/context independently verified by accepted CONTENT009; this opt-in reads only the reference bundle",
        "numeric_mesh_decoder_invoked": false,
        "original_matrix_values_exported": false,
        "not_proven": "installed renderer rootBone/runtime renderer frame/animation/Unity visual parity",
    });
    let output = outputs.join(format!("{prefix}.json"));
    crate::source_io::save_json_new(&receipt, &root, &output, 64 * 1024).unwrap();
    eprintln!(
        "RIG001 matrix layout PASS: named fields/64-byte records; source unchanged; no numeric decode"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(kind: &str, name: &str, bytes: i32, level: u32) -> TypeTreeNode {
        TypeTreeNode {
            type_name: kind.into(),
            field_name: name.into(),
            byte_size: bytes,
            index: 0,
            type_flags: 0,
            version: 1,
            meta_flags: 0,
            level,
            type_string_offset: None,
            name_string_offset: None,
            reference_type_hash: 0,
        }
    }
    fn fixture(column_first: bool) -> TypeTree {
        let mut nodes = vec![
            node("Mesh", "Base", -1, 0),
            node("vector", "m_BindPose", -1, 1),
            node("Array", "Array", -1, 2),
            node("int", "size", 4, 3),
            node("Matrix4x4f", "data", 64, 3),
        ];
        for i in 0..16 {
            let (row, column) = if column_first {
                (i % 4, i / 4)
            } else {
                (i / 4, i % 4)
            };
            nodes.push(node("float", &format!("e{row}{column}"), 4, 4));
        }
        TypeTree {
            nodes,
            string_buffer: Vec::new(),
        }
    }
    #[test]
    fn named_field_order_is_observed_not_assumed() {
        let rows = bind_matrix_fields(&fixture(false)).unwrap();
        let columns = bind_matrix_fields(&fixture(true)).unwrap();
        assert_eq!(rows[1].name, "e01");
        assert_eq!(columns[1].name, "e10");
        assert_eq!(rows[1].byte_offset_in_matrix, 4);
        assert_eq!(columns[1].byte_offset_in_matrix, 4);
        assert_eq!(rows[15].byte_offset_in_matrix + 4, 64);
        assert_ne!(rows, columns);
    }
    #[test]
    fn malformed_matrix_trees_fail_before_any_numeric_read() {
        let baseline = fixture(false);
        let mut cases = Vec::new();
        let mut bad = baseline.clone();
        bad.nodes[6].field_name = "e00".into();
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes[5].type_name = "double".into();
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes[5].byte_size = 8;
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes[4].byte_size = 68;
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes[5].level = 5;
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes[3].field_name = "count".into();
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes[2].type_name = "UnknownArray".into();
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes[1].type_name = "UnknownVector".into();
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes.pop();
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes.push(node("float", "e00", 4, 4));
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes.push(node("int", "child", 4, 5));
        cases.push(bad);
        let mut bad = baseline.clone();
        bad.nodes.push(node("int", "skipped_level_child", 4, 6));
        cases.push(bad);
        cases.push(TypeTree {
            nodes: Vec::new(),
            string_buffer: Vec::new(),
        });
        for bad in cases {
            assert!(bind_matrix_fields(&bad).is_err());
        }
    }

    #[test]
    fn production_order_gate_rejects_columns_and_other_named_permutations() {
        verify_row_major_fields(&fixture(false)).unwrap();
        let columns = fixture(true);
        assert!(bind_matrix_fields(&columns).is_ok());
        assert!(verify_row_major_fields(&columns).is_err());
        let mut permuted = fixture(false);
        permuted.nodes.swap(6, 7);
        assert!(bind_matrix_fields(&permuted).is_ok());
        assert!(verify_row_major_fields(&permuted).is_err());
    }

    #[test]
    fn proof_source_requires_the_exact_reference_identity() {
        let proof = synthetic_proof();
        validate_source(proof.source()).unwrap();
        assert_eq!(proof.fingerprint(), TREE_SHA);
        let mut bad = proof.source().clone();
        bad.path = "Bundles/other.masterbundle".into();
        assert!(validate_source(&bad).is_err());
        let mut bad = proof.source().clone();
        bad.bytes -= 1;
        assert!(validate_source(&bad).is_err());
        let mut bad = proof.source().clone();
        bad.sha256 = "0".repeat(64);
        assert!(validate_source(&bad).is_err());
    }

    #[test]
    fn scratch_inside_source_is_rejected_before_source_io() {
        let source = tempfile::tempdir().unwrap();
        let nested = source.path().join("scratch");
        std::fs::create_dir(&nested).unwrap();
        for scratch in [source.path(), nested.as_path()] {
            let error = read_original_layout(source.path(), scratch).unwrap_err();
            assert!(error.contains("scratch must be outside"), "{error}");
        }
        assert_eq!(std::fs::read_dir(&nested).unwrap().count(), 0);
    }

    #[test]
    fn unpinned_source_is_rejected_before_bundle_expansion() {
        let source = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        std::fs::create_dir(source.path().join("Bundles")).unwrap();
        let path = source.path().join(SOURCE);
        let bytes = b"synthetic wrong source, not a UnityFS bundle";
        std::fs::write(&path, bytes).unwrap();
        let error = read_original_layout(source.path(), scratch.path()).unwrap_err();
        assert!(
            error.contains("exact source path/SHA/size differs"),
            "{error}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(std::fs::read_dir(scratch.path()).unwrap().count(), 0);
    }
}
