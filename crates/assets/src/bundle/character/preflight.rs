//! CONTENT-009 source-byte binding and the existing independent decoder pin gate.
use super::*;
use raw_mesh::{PreflightError, RawMeshEvidence, RawMeshLayout, RawMeshLimits};
use unity_rs_core::serialized::SerializedFile;

#[derive(Clone, Debug, Serialize)]
pub struct BoundMeshPreflight {
    pub object: CharacterIdentity,
    pub raw: RawMeshEvidence,
}
#[derive(Clone, Debug, Serialize)]
pub struct DecodedMeshPreflight {
    pub preflight: BoundMeshPreflight,
    pub exact_pin_guard_retained: bool,
    pub decoder_calls: u32,
    pub geometry_sha256: String,
    pub decoded_vertices: usize,
    pub decoded_indices: usize,
}

/// Pure callable raw audit. Success does NOT authorize a decoder or remove pins.
pub fn preflight_bound_object(
    bytes: &[u8],
    object: &CharacterIdentity,
    layout: RawMeshLayout<'_>,
    limits: RawMeshLimits,
) -> Result<BoundMeshPreflight, PreflightError> {
    raw_mesh::validate_layout(layout)?;
    if object.serialized_file.is_empty()
        || object.serialized_file.len() > 1024
        || object.path_id.len() > 20
        || object.path_id.parse::<i64>().ok().is_none_or(|id| id == 0)
        || object.object_sha256.len() != 64
        || !object
            .object_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(PreflightError::Invalid(
            "Invalid/oversized source identity before copying".into(),
        ));
    }
    layout
        .object_byte_start
        .checked_add(bytes.len() as u64)
        .ok_or_else(|| PreflightError::Invalid("Absolute source object end overflows".into()))?;
    if bytes.len() as u64 > MAX_TREE_OBJECT || bytes.len() as u64 > limits.maximum_object_bytes {
        return Err(PreflightError::Budget(
            "Raw object bytes exceed cap before hash/parser".into(),
        ));
    }
    if object.object_bytes != bytes.len() as u64
        || object.class_id != 43
        || object.object_sha256 != format!("{:x}", Sha256::digest(bytes))
    {
        return Err(PreflightError::Invalid(
            "Raw bytes differ from source identity/object SHA".into(),
        ));
    }
    let raw = raw_mesh::preflight_bytes(bytes, layout, limits)?;
    Ok(BoundMeshPreflight {
        object: object.clone(),
        raw,
    })
}

/// The callback is reached only after raw validation AND the independent C008 pins.
pub(super) fn before_decoder<T>(
    bytes: &[u8],
    object: &CharacterIdentity,
    layout: RawMeshLayout<'_>,
    limits: RawMeshLimits,
    decode: impl FnOnce() -> Result<T, String>,
) -> Result<(BoundMeshPreflight, T), PreflightError> {
    let evidence = preflight_bound_object(bytes, object, layout, limits)?;
    require_pinned_skin(object).map_err(PreflightError::Unsupported)?;
    let value = decode().map_err(PreflightError::Invalid)?;
    Ok((evidence, value))
}
fn layout(file: &SerializedFile, o: usize) -> Result<RawMeshLayout<'_>, PreflightError> {
    let h = file
        .objects
        .get(o)
        .ok_or_else(|| PreflightError::Invalid("Missing Mesh object header".into()))?;
    let t = h
        .serialized_type_index
        .and_then(|i| file.types.get(i))
        .ok_or_else(|| {
            PreflightError::Unsupported("Missing Mesh serialized type evidence".into())
        })?;
    Ok(RawMeshLayout {
        unity_version: &file.unity_version.full_version,
        serialized_version: file.header.version.0,
        endianness: file.header.endianness,
        target_platform: file.target_platform,
        class_id: h.class_id,
        serialized_type_class_id: t.class_id,
        object_byte_start: h.byte_start,
        old_type_hash: t.old_type_hash,
        is_stripped_type: t.is_stripped_type,
        script_type_index: t.script_type_index,
        script_id: t.script_id,
        type_tree_enabled: file.type_tree_enabled,
    })
}
pub(super) fn read_guarded_skin(r: &mut Reader<'_>, key: Key) -> ImportResult<skin::SkinAudit> {
    if r.raw_preflights.contains_key(&key) {
        return Err("Unsupported duplicate selected Mesh: decoder authorization is unique per source object".into());
    }
    if r.raw_preflights.len() >= 2 && !r.raw_preflights.contains_key(&key) {
        return Err("Raw preflight selection exceeds two meshes".into());
    }
    let (f, o) = r.bundle.locate(key)?;
    {
        let file = &r.bundle.collection.serialized_files()[f].file;
        raw_mesh::validate_layout(layout(file, o).map_err(text_error)?).map_err(text_error)?;
    }
    let object = r.identity(key)?;
    // Keep C008 early exact pins as well as the dispatch gate's independent pins.
    require_pinned_skin(&object)?;
    let file = &r.bundle.collection.serialized_files()[f].file;
    let bytes = charge_before_read(
        &mut r.raw_source_bytes,
        object.object_bytes,
        MAX_TREE_OBJECT,
        2 * MAX_TREE_OBJECT,
        || {
            let length = usize::try_from(object.object_bytes).map_err(text_error)?;
            let mut bytes = vec![0; length];
            file.object_region(o)
                .map_err(text_error)?
                .cursor()
                .read_exact(&mut bytes)
                .map_err(text_error)?;
            Ok(bytes)
        },
    )?;
    let (preflight, mesh) = before_decoder(
        &bytes,
        &object,
        layout(file, o).map_err(text_error)?,
        RawMeshLimits::default(),
        || {
            charge_before_read(
                &mut r.tree_bytes,
                object.object_bytes,
                MAX_TREE_OBJECT,
                MAX_TREE_TOTAL,
                || unity_rs_core::mesh::read_mesh(file, o, skin_read_limits()).map_err(text_error),
            )
        },
    )
    .map_err(|error| format!("Raw Mesh preflight: {error:?}"))?;
    let audit = skin::audit_decoded_skin(&mesh, skin::SkinLimits::default())?;
    let result = DecodedMeshPreflight {
        preflight,
        exact_pin_guard_retained: true,
        decoder_calls: 1,
        geometry_sha256: projection::geometry_sha256(&mesh),
        decoded_vertices: mesh.vertices.len(),
        decoded_indices: mesh.sub_meshes.iter().map(|s| s.indices.len()).sum(),
    };
    r.raw_preflights.insert(key, result);
    Ok(audit)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    fn identity(bytes: &[u8]) -> CharacterIdentity {
        CharacterIdentity {
            serialized_file: "resources.assets".into(),
            path_id: "1815".into(),
            class_id: 43,
            object_bytes: bytes.len() as u64,
            object_sha256: format!("{:x}", Sha256::digest(bytes)),
        }
    }
    fn rejected(bytes: &[u8], layout: RawMeshLayout<'_>, limits: RawMeshLimits) -> PreflightError {
        let called = Cell::new(0);
        let result = before_decoder(bytes, &identity(bytes), layout, limits, || {
            called.set(called.get() + 1);
            Ok(())
        });
        assert_eq!(called.get(), 0, "Unsafe decoder callback was reached");
        result.unwrap_err()
    }
    #[test]
    fn raw_count_and_zero_bit_bombs_block_before_decoder_not_at_hash_gate() {
        let (mut bytes, layout) = raw_mesh::tests::minimal_fixture();
        let offsets = raw_mesh::tests::fixture_offsets();
        bytes[offsets.packed_num_items[0]..offsets.packed_num_items[0] + 4]
            .copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            rejected(&bytes, layout, RawMeshLimits::default()),
            PreflightError::Budget(_)
        ));
        let (mut bytes, layout) = raw_mesh::tests::minimal_fixture();
        bytes[offsets.vertex_count..offsets.vertex_count + 4]
            .copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            rejected(&bytes, layout, RawMeshLimits::default()),
            PreflightError::Budget(_)
        ));
    }
    #[test]
    fn raw_index_and_packet_boundaries_block_before_decoder() {
        let (mut bytes, layout) = raw_mesh::tests::minimal_fixture();
        let offsets = raw_mesh::tests::fixture_offsets();
        bytes[offsets.index_data..offsets.index_data + 2].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(matches!(
            rejected(&bytes, layout, RawMeshLimits::default()),
            PreflightError::Invalid(_)
        ));
        let (mut bytes, layout) = raw_mesh::tests::minimal_fixture();
        bytes.pop();
        assert!(matches!(
            rejected(&bytes, layout, RawMeshLimits::default()),
            PreflightError::Invalid(_)
        ));
    }
    #[test]
    fn layout_and_work_budget_precede_decoder() {
        let (bytes, mut layout) = raw_mesh::tests::minimal_fixture();
        layout.unity_version = "2022.3.99f1";
        assert!(matches!(
            rejected(&bytes, layout, RawMeshLimits::default()),
            PreflightError::Unsupported(_)
        ));
        let (bytes, layout) = raw_mesh::tests::minimal_fixture();
        let limits = RawMeshLimits {
            maximum_work_units: 1,
            ..Default::default()
        };
        assert!(matches!(
            rejected(&bytes, layout, limits),
            PreflightError::Budget(_)
        ));
    }
    #[test]
    fn successful_raw_audit_does_not_remove_existing_pin_guard() {
        let (bytes, layout) = raw_mesh::tests::minimal_fixture();
        assert!(
            preflight_bound_object(&bytes, &identity(&bytes), layout, RawMeshLimits::default())
                .is_ok()
        );
        let error = rejected(&bytes, layout, RawMeshLimits::default());
        assert!(
            matches!(error,PreflightError::Unsupported(ref reason) if reason.contains("exact original payload pin"))
        );
    }
    #[test]
    fn source_hash_and_identity_size_are_independent_preconditions() {
        let (bytes, layout) = raw_mesh::tests::minimal_fixture();
        let mut id = identity(&bytes);
        id.object_sha256 = "0".repeat(64);
        assert!(matches!(
            preflight_bound_object(&bytes, &id, layout, RawMeshLimits::default()),
            Err(PreflightError::Invalid(_))
        ));
        id = identity(&bytes);
        id.serialized_file = "x".repeat(1025);
        assert!(matches!(
            preflight_bound_object(&bytes, &id, layout, RawMeshLimits::default()),
            Err(PreflightError::Invalid(_))
        ));
    }
}
