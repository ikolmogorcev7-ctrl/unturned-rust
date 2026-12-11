//! CONTENT-008: read-only, bounded source character evidence; no runtime skinning.
use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
pub mod animation;
pub mod hierarchy;
mod import;
pub mod skin;
pub use import::{CharacterAudit, audit_original_character, write_original_character_audit};

const MAX_TREE_OBJECT: u64 = 4 * 1024 * 1024;
const MAX_TREE_TOTAL: u64 = 16 * 1024 * 1024;
const MAX_HASH_TOTAL: u64 = 32 * 1024 * 1024;

fn charge_before_read<T>(
    used: &mut u64,
    size: u64,
    single: u64,
    total: u64,
    read: impl FnOnce() -> ImportResult<T>,
) -> ImportResult<T> {
    let next = used
        .checked_add(size)
        .filter(|n| size <= single && *n <= total)
        .ok_or("Character source budget exceeded before I/O")?;
    *used = next;
    read()
}
fn has_tree(r: &Reader<'_>, k: Key) -> ImportResult<bool> {
    let (f, o) = r.bundle.locate(k)?;
    Ok(r.bundle.collection.serialized_files()[f]
        .file
        .object_type_tree(o)
        .is_ok())
}
fn read_skin(r: &mut Reader<'_>, k: Key) -> ImportResult<skin::SkinAudit> {
    if has_tree(r, k)? {
        return skin::audit_skin(&r.tree(k)?, skin::SkinLimits::default());
    }
    // Core0.6.3 packed vectors reserve m_NumItems before validating data bits.
    // Only immutable snapshots of the TWO independently inspected originals
    // may use this fixed-layout path. Unknown payloads never enter that decoder.
    require_pinned_skin(&r.identity(k)?)?;
    let (f, o) = r.bundle.locate(k)?;
    let file = &r.bundle.collection.serialized_files()[f].file;
    charge_before_read(
        &mut r.tree_bytes,
        file.objects[o].byte_size,
        MAX_TREE_OBJECT,
        MAX_TREE_TOTAL,
        || {
            let limits = MeshReadLimits {
                maximum_object_bytes: MAX_TREE_OBJECT,
                maximum_string_bytes: 1024,
                maximum_total_string_bytes: 64 * 1024,
                maximum_sub_meshes: 32,
                maximum_vertices: 50_000,
                maximum_indices: 150_000,
                maximum_bones: 256,
                maximum_skin_weights: 50_000,
                maximum_blend_shape_vertices: 0,
                maximum_blend_shape_frames: 0,
                maximum_blend_shape_channels: 0,
                maximum_channels: 16,
                maximum_array_elements: 200_000,
                maximum_vertex_data_bytes: 4 * 1024 * 1024,
                maximum_compressed_data_bytes: 0,
                maximum_auxiliary_bytes: 256 * 1024,
                maximum_decoded_bytes: 8 * 1024 * 1024,
                maximum_output_bytes: 8 * 1024 * 1024,
            };
            let mesh = unity_rs_core::mesh::read_mesh(file, o, limits).map_err(text_error)?;
            skin::audit_decoded_skin(&mesh, skin::SkinLimits::default())
        },
    )
}
fn read_clip(r: &mut Reader<'_>, k: Key) -> ImportResult<animation::AnimationAudit> {
    if has_tree(r, k)? {
        return animation::audit_animation(&r.tree(k)?, animation::AnimationAuditLimits::default());
    }
    let (f, o) = r.bundle.locate(k)?;
    let file = &r.bundle.collection.serialized_files()[f].file;
    charge_before_read(
        &mut r.tree_bytes,
        file.objects[o].byte_size,
        MAX_TREE_OBJECT,
        MAX_TREE_TOTAL,
        || {
            use unity_rs_core::animation_clip::{AnimationClipReadLimits, read_animation_clip};
            let limits = AnimationClipReadLimits {
                maximum_object_bytes: MAX_TREE_OBJECT,
                maximum_string_bytes: 1024,
                maximum_total_string_bytes: 256 * 1024,
                maximum_curves: 512,
                maximum_keyframes_per_curve: 16384,
                maximum_total_keyframes: 16384,
                maximum_array_elements: 16384,
                maximum_total_array_elements: 32768,
                maximum_packed_bytes: MAX_TREE_OBJECT,
                maximum_total_packed_bytes: MAX_TREE_OBJECT,
                maximum_streamed_words: 32768,
                maximum_sample_values: 65536,
                maximum_total_sample_values: 65536,
                maximum_reference_bytes: 64 * 1024,
                maximum_total_allocation_bytes: 8 * 1024 * 1024,
            };
            let clip = read_animation_clip(file, o, limits).map_err(text_error)?;
            animation::audit_parsed_animation(&clip, animation::AnimationAuditLimits::default())
        },
    )
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct CharacterIdentity {
    pub serialized_file: String,
    pub path_id: String,
    pub class_id: i32,
    pub object_bytes: u64,
    pub object_sha256: String,
}

struct Reader<'a> {
    bundle: &'a BundleReader,
    tree_bytes: u64,
    hashed_bytes: u64,
    identities: BTreeMap<Key, CharacterIdentity>,
}
impl<'a> Reader<'a> {
    fn new(bundle: &'a BundleReader) -> Self {
        Self {
            bundle,
            tree_bytes: 0,
            hashed_bytes: 0,
            identities: BTreeMap::new(),
        }
    }
    fn tree(&mut self, key: Key) -> ImportResult<TypeValue> {
        let (f, o) = self.bundle.locate(key)?;
        let file = &self.bundle.collection.serialized_files()[f].file;
        let size = file.objects[o].byte_size;
        charge_before_read(
            &mut self.tree_bytes,
            size,
            MAX_TREE_OBJECT,
            MAX_TREE_TOTAL,
            || Ok(()),
        )?;
        file.read_type_tree_value_with_limits(
            o,
            TypeTreeReadLimits {
                maximum_depth: 32,
                maximum_values: 1_000_000,
                maximum_array_elements: 200_000,
                maximum_string_bytes: 1024,
                maximum_byte_array_bytes: 2 * 1024 * 1024,
                maximum_typeless_bytes: 2 * 1024 * 1024,
                maximum_materialized_bytes: 32 * 1024 * 1024,
            },
        )
        .map_err(text_error)
    }
    fn identity(&mut self, key: Key) -> ImportResult<CharacterIdentity> {
        if let Some(v) = self.identities.get(&key) {
            return Ok(v.clone());
        }
        if self.identities.len() >= 1024 {
            return Err("Character identity budget".into());
        }
        let (f, o) = self.bundle.locate(key)?;
        let loaded = &self.bundle.collection.serialized_files()[f];
        let object = &loaded.file.objects[o];
        charge_before_read(
            &mut self.hashed_bytes,
            object.byte_size,
            MAX_TREE_OBJECT,
            MAX_HASH_TOTAL,
            || Ok(()),
        )?;
        let mut hash = Sha256::new();
        let mut input = loaded.file.object_region(o).map_err(text_error)?.cursor();
        let mut remaining = object.byte_size;
        let mut bytes = [0; 65536];
        while remaining > 0 {
            let count = remaining.min(bytes.len() as u64) as usize;
            input.read_exact(&mut bytes[..count]).map_err(text_error)?;
            hash.update(&bytes[..count]);
            remaining -= count as u64;
        }
        let id = CharacterIdentity {
            serialized_file: loaded.path.clone(),
            path_id: object.path_id.to_string(),
            class_id: object.class_id,
            object_bytes: object.byte_size,
            object_sha256: format!("{:x}", hash.finalize()),
        };
        self.identities.insert(key, id.clone());
        Ok(id)
    }
}
struct CharacterSource {
    bundle: BundleReader,
    _snapshots: Vec<tempfile::NamedTempFile>,
}
fn require_pinned_skin(id: &CharacterIdentity) -> ImportResult<()> {
    let allowed = id.class_id == 43
        && match id.object_sha256.as_str() {
            "50498aa46cb0405891c3d509cb990057e27011801d13a449e7a2e2b21b465af4" => {
                id.object_bytes == 36360
            }
            "95be07548f01a4725bc9fe44f9fd0c415668b9056802bb95f6ec72793ac78872" => {
                id.object_bytes == 18404
            }
            _ => false,
        };
    if allowed {
        Ok(())
    } else {
        Err("Unsupported stripped Mesh: exact original payload pin required before core0.6.3 packed-vector decoder; general packed-count preflight is unavailable".into())
    }
}
fn snapshot(
    root: &Path,
    scratch: &Path,
    expected: &crate::cache::SourceFile,
) -> ImportResult<tempfile::NamedTempFile> {
    let path = crate::source_io::checked_input(root, &expected.path)?;
    let mut source = fs::File::open(path).map_err(text_error)?;
    if expected.bytes > 128 * 1024 * 1024
        || source.metadata().map_err(text_error)?.len() != expected.bytes
    {
        return Err("Snapshot input size differs or exceeds128MiB".into());
    }
    let mut target = tempfile::NamedTempFile::new_in(scratch).map_err(text_error)?;
    let mut hash = Sha256::new();
    let mut remaining = expected.bytes;
    let mut buffer = [0; 65536];
    while remaining > 0 {
        let n = remaining.min(buffer.len() as u64) as usize;
        source.read_exact(&mut buffer[..n]).map_err(text_error)?;
        hash.update(&buffer[..n]);
        target.write_all(&buffer[..n]).map_err(text_error)?;
        remaining -= n as u64;
    }
    let mut extra = [0];
    if source.read(&mut extra).map_err(text_error)? != 0
        || format!("{:x}", hash.finalize()) != expected.sha256
    {
        return Err("Source snapshot differs from original fingerprint".into());
    }
    target.flush().map_err(text_error)?;
    Ok(target)
}
fn open_resources(
    root: &Path,
    scratch: &Path,
    fingerprints: &[crate::cache::SourceFile],
) -> ImportResult<CharacterSource> {
    let mut files = Vec::new();
    let mut snapshots = Vec::new();
    let names = [
        "resources.assets",
        "globalgamemanagers.assets",
        "globalgamemanagers",
    ];
    if fingerprints.len() != names.len() {
        return Err("Source fingerprint catalog count mismatch".into());
    }
    for (name, expected) in names.into_iter().zip(fingerprints) {
        if expected.path != format!("Unturned_Data/{name}") {
            return Err("Source fingerprint catalog order mismatch".into());
        }
        let copied = snapshot(root, scratch, expected)?;
        let file = SerializedFile::open_with_limits(
            Region::from_file(copied.path()).map_err(text_error)?,
            SerializedParseLimits {
                maximum_metadata_bytes: 32 * 1024 * 1024,
                maximum_objects: 100_000,
                maximum_types: 4096,
                maximum_total_type_tree_nodes: 500_000,
                maximum_total_string_buffer_bytes: 16 * 1024 * 1024,
                ..Default::default()
            },
        )
        .map_err(text_error)?;
        if file.unity_version.full_version != "2022.3.62f3"
            || file.header.version.0 != 22
            || file.header.endianness != 0
            || file.target_platform != 19
        {
            return Err("Character source layout requires audited Unity2022.3.62f3 format22 little-endian Windows19".into());
        }
        files.push(LoadedSerializedFile {
            path: name.into(),
            file,
        });
        snapshots.push(copied);
    }
    let mut collection = AssetCollection::from_loaded_parts(files, Vec::new());
    collection
        .rebuild_reference_index(AssetLoadLimits {
            maximum_reference_index_entries: 300_000,
            ..Default::default()
        })
        .map_err(text_error)?;
    let mut containers: HashMap<String, Vec<Key>> = HashMap::new();
    let mut managers = 0;
    for (fi, loaded) in collection.serialized_files().iter().enumerate() {
        for (oi, _) in loaded
            .file
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.class_id == 147)
        {
            managers += 1;
            if managers > 4 || loaded.file.objects[oi].byte_size > 2 * 1024 * 1024 {
                return Err("ResourceManager count/object budget before read".into());
            }
            let metadata = loaded
                .file
                .read_resource_manager_metadata(
                    oi,
                    ContainerMetadataReadLimits {
                        maximum_container_entries: 16384,
                        maximum_string_bytes: 1024,
                        maximum_total_string_bytes: 1024 * 1024,
                        ..Default::default()
                    },
                )
                .map_err(text_error)?;
            for entry in metadata.container {
                if normalize_container(&entry.key)? != "characters/player_client" {
                    continue;
                }
                let target = resolve_object_reference(&collection, fi, entry.asset)
                    .map_err(text_error)?
                    .ok_or("Null resource manager target")?;
                let entries = containers
                    .entry(normalize_container(&entry.key)?)
                    .or_default();
                if entries.len() >= 4 {
                    return Err("Character resource selection reference budget".into());
                }
                entries.push((target.file_index, target.object.path_id));
            }
        }
    }
    Ok(CharacterSource {
        bundle: BundleReader {
            collection,
            containers,
            textures: HashMap::new(),
            decoded_texture_bytes: 0,
            _scratch: tempfile::NamedTempFile::new_in(scratch).map_err(text_error)?,
            unity_version: "2022.3.62f3".into(),
            object_count: 0,
            expanded_bytes: 0,
        },
        _snapshots: snapshots,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_is_bound_to_fingerprint_and_survives_original_changes() {
        let original_root = tempfile::tempdir().unwrap();
        let root = crate::source_io::plain_directory(original_root.path()).unwrap();
        let scratch = tempfile::tempdir().unwrap();
        fs::write(root.as_path().join("sample"), b"original").unwrap();
        let expected = crate::source_io::fingerprint(root.as_path(), "sample", 1024).unwrap();
        let copy = snapshot(root.as_path(), scratch.path(), &expected).unwrap();
        fs::write(root.as_path().join("sample"), b"modified").unwrap();
        assert_eq!(fs::read(copy.path()).unwrap(), b"original");
        assert!(snapshot(root.as_path(), scratch.path(), &expected).is_err());
    }
    #[test]
    fn snapshot_size_and_hash_must_match_before_parse() {
        let original_root = tempfile::tempdir().unwrap();
        let root = crate::source_io::plain_directory(original_root.path()).unwrap();
        let scratch = tempfile::tempdir().unwrap();
        fs::write(root.as_path().join("sample"), b"input").unwrap();
        let mut expected = crate::source_io::fingerprint(root.as_path(), "sample", 1024).unwrap();
        expected.bytes = 128 * 1024 * 1024 + 1;
        assert!(snapshot(root.as_path(), scratch.path(), &expected).is_err());
        expected.bytes = 5;
        expected.sha256 = "0".repeat(64);
        assert!(snapshot(root.as_path(), scratch.path(), &expected).is_err());
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
    }
    #[test]
    fn unknown_packed_mesh_never_enters_fixed_layout_decoder() {
        let mut id = CharacterIdentity {
            serialized_file: "resources.assets".into(),
            path_id: "1815".into(),
            class_id: 43,
            object_bytes: 36360,
            object_sha256: "50498aa46cb0405891c3d509cb990057e27011801d13a449e7a2e2b21b465af4"
                .into(),
        };
        assert!(require_pinned_skin(&id).is_ok());
        id.object_sha256 = "unknown-packed-count".into();
        assert!(require_pinned_skin(&id).is_err());
        id.object_sha256 =
            "95be07548f01a4725bc9fe44f9fd0c415668b9056802bb95f6ec72793ac78872".into();
        assert!(require_pinned_skin(&id).is_err());
        id.object_bytes = 18404;
        assert!(require_pinned_skin(&id).is_ok());
        id.class_id = 74;
        assert!(require_pinned_skin(&id).is_err());
    }
    #[test]
    fn oversized_and_aggregate_caps_precede_source_callback() {
        let mut used = 0;
        assert!(
            charge_before_read(&mut used, 5, 4, 8, || -> ImportResult<()> {
                panic!("Source read happened")
            })
            .is_err()
        );
        assert_eq!(used, 0);
        used = 7;
        assert!(
            charge_before_read(&mut used, 2, 4, 8, || -> ImportResult<()> {
                panic!("Source read happened")
            })
            .is_err()
        );
        assert_eq!(used, 7);
        used = u64::MAX;
        assert!(
            charge_before_read(&mut used, 1, u64::MAX, u64::MAX, || -> ImportResult<()> {
                panic!("Source read happened")
            })
            .is_err()
        );
    }
    #[test]
    fn failed_source_read_still_consumes_work_budget() {
        let mut used = 0;
        assert!(
            charge_before_read(&mut used, 4, 4, 8, || -> ImportResult<()> {
                Err("source truncated".into())
            })
            .is_err()
        );
        assert_eq!(used, 4);
        assert_eq!(
            charge_before_read(&mut used, 4, 4, 8, || Ok(42)).unwrap(),
            42
        );
        assert_eq!(used, 8);
        assert!(
            charge_before_read(&mut used, 1, 4, 8, || -> ImportResult<()> {
                panic!("Source read happened")
            })
            .is_err()
        );
    }
}
