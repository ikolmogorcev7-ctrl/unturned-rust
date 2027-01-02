//! CONTENT-013 metadata/context and source-object identity gates. All regions
//! belong to the caller's existing immutable three-file CharacterSource. No
//! source/resource open, texture reader/decoder or shader-program reader occurs.
use super::{AppearanceError, AppearanceResult};
pub use crate::bundle::character::root_bone::tail::RawPPtr;
use crate::bundle::{BundleReader, Key, character::CharacterIdentity};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
};
use unity_rs_core::{
    serialized::{ObjectReference, SerializedFile},
    source::Region,
};

const MIB: u64 = 1024 * 1024;
const MAX_HASH: u64 = 64 * MIB;
const MAX_MATERIAL_HASH: u64 = 2 * MIB;
const MAX_STRING: usize = 1024;
const MAX_METADATA: usize = 2 * 1024 * 1024;
const SOURCE_FILES: [&str; 3] = [
    "resources.assets",
    "globalgamemanagers.assets",
    "globalgamemanagers",
];

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ObjectContext {
    pub unity_version: String,
    pub serialized_version: u32,
    pub endianness: u8,
    pub target_platform: i32,
    pub class_id: i32,
    pub serialized_type_class_id: i32,
    pub old_type_hash: Option<String>,
    pub is_stripped_type: bool,
    pub script_type_index: i16,
    pub script_id: Option<String>,
    pub type_tree_enabled: bool,
    pub type_tree_present: bool,
    pub object_byte_start: u64,
    pub object_bytes: u64,
}
#[derive(Clone, Debug, Serialize)]
pub struct ObjectEvidence {
    identity: CharacterIdentity,
    context: ObjectContext,
    #[serde(skip)]
    key: Key,
}
impl PartialEq for ObjectEvidence {
    fn eq(&self, other: &Self) -> bool {
        self.identity == other.identity && self.context == other.context
    }
}
impl Eq for ObjectEvidence {}
impl ObjectEvidence {
    pub fn identity(&self) -> &CharacterIdentity {
        &self.identity
    }
    pub fn context(&self) -> &ObjectContext {
        &self.context
    }
    pub fn key(&self) -> Key {
        self.key
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceStatus {
    Resolved,
    AuthoredNull,
    UnresolvedReference,
    UnresolvedExternal,
    InvalidReference,
    AmbiguousReference,
    WrongClass,
    UnsupportedContext,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ReferenceEvidence {
    pub raw: RawPPtr,
    pub status: ReferenceStatus,
    pub target: Option<ObjectEvidence>,
    pub observed_class: Option<i32>,
    pub observed_bytes: Option<u64>,
    pub diagnostic: Option<String>,
}
impl ReferenceEvidence {
    pub fn identity(&self) -> Option<&CharacterIdentity> {
        self.target.as_ref().map(ObjectEvidence::identity)
    }
    pub fn key(&self) -> Option<Key> {
        self.target.as_ref().map(ObjectEvidence::key)
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub struct IdentityCounters {
    pub hashed_object_bytes: u64,
    pub material_hashed_object_bytes: u64,
    pub unique_materials: u64,
    pub unique_textures: u64,
    pub unique_shaders: u64,
    pub unique_renderers: u64,
    pub unique_other_objects: u64,
    pub alias_hits: u64,
    pub reference_calls: u64,
    pub texture_reference_calls: u64,
    pub reader_calls: u64,
    pub material_reader_calls: u64,
    pub renderer_reader_calls: u64,
    pub scene_reader_calls: u64,
}

pub(super) struct IdentityReader<'a> {
    bundle: &'a BundleReader,
    objects: BTreeMap<Key, ObjectEvidence>,
    counters: IdentityCounters,
    reserved_hash: u64,
    reserved_material_hash: u64,
    retained_metadata: usize,
}
impl<'a> IdentityReader<'a> {
    pub fn new(bundle: &'a BundleReader) -> AppearanceResult<Self> {
        let files = bundle.collection.serialized_files();
        if files.is_empty() || files.len() > 3 {
            return Err(AppearanceError::Budget(
                "C013 requires1..3 existing authorized serialized sources".into(),
            ));
        }
        let mut names = BTreeSet::new();
        for loaded in files {
            if loaded.path.len() > MAX_STRING || loaded.file.objects.len() > 100_000 {
                return Err(AppearanceError::Budget(
                    "C013 source metadata/name/object cap before resolution".into(),
                ));
            }
            if !SOURCE_FILES.contains(&loaded.path.as_str()) {
                return Err(AppearanceError::Unsupported("C013 source collection contains a file outside the existing authorized FrozenSource set".into()));
            }
            if !names.insert(&loaded.path) {
                return Err(AppearanceError::Invalid(
                    "C013 duplicate scoped serialized filename is ambiguous".into(),
                ));
            }
        }
        Ok(Self {
            bundle,
            objects: BTreeMap::new(),
            counters: IdentityCounters::default(),
            reserved_hash: 0,
            reserved_material_hash: 0,
            retained_metadata: 0,
        })
    }
    pub fn counters(&self) -> IdentityCounters {
        self.counters
    }

    /// Full expected identity gate for existing renderer/owner/Mesh associations.
    /// A matching cached key still MUST match the entire new expected identity.
    pub fn bind(&mut self, expected: &CharacterIdentity) -> AppearanceResult<ObjectEvidence> {
        validate_identity(expected)?;
        let matches = self
            .bundle
            .collection
            .serialized_files()
            .iter()
            .enumerate()
            .filter(|(_, file)| file.path == expected.serialized_file)
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let [file] = matches.as_slice() else {
            return Err(AppearanceError::Invalid(
                "C013 expected identity has missing/duplicate exact serialized source".into(),
            ));
        };
        let path = expected
            .path_id
            .parse::<i64>()
            .map_err(|_| AppearanceError::Invalid("C013 invalid expected signed pathID".into()))?;
        self.object((*file, path), expected.class_id, Some(expected))
    }

    pub fn object(
        &mut self,
        key: Key,
        expected_class: i32,
        expected: Option<&CharacterIdentity>,
    ) -> AppearanceResult<ObjectEvidence> {
        let (file_index, index) = self.unique_location(key)?;
        let loaded = &self.bundle.collection.serialized_files()[file_index];
        let header = &loaded.file.objects[index];
        let single = class_limit(expected_class)?;
        if header.class_id != expected_class {
            return Err(AppearanceError::Invalid(
                "C013 target object has wrong class before hashing/reader callback".into(),
            ));
        }
        if header.byte_size == 0 || header.byte_size > single {
            return Err(AppearanceError::Budget(
                "C013 class-specific object byte cap before hashing/reader callback".into(),
            ));
        }
        let context = object_context(&loaded.file, index, expected_class)?;
        if let Some(expected) = expected {
            validate_identity(expected)?;
            if expected.serialized_file != loaded.path
                || expected.path_id != header.path_id.to_string()
                || expected.class_id != header.class_id
                || expected.object_bytes != header.byte_size
            {
                return Err(AppearanceError::Invalid("C013 full expected identity/header size/class differs before hashing/reader callback".into()));
            }
        }
        if let Some(previous) = self.objects.get(&key) {
            if previous.context != context || expected.is_some_and(|id| id != &previous.identity) {
                return Err(AppearanceError::Invalid(
                    "C013 cached scoped identity has conflicting context/hash/size expectation"
                        .into(),
                ));
            }
            self.counters.alias_hits = add(self.counters.alias_hits, 1, u64::MAX, "alias count")?;
            return Ok(previous.clone());
        }
        self.unique_cap(expected_class)?;
        let reserved = add(
            self.reserved_hash,
            header.byte_size,
            MAX_HASH,
            "new-pass object hash bytes before I/O",
        )?;
        let material_reserved = if expected_class == 21 {
            add(
                self.reserved_material_hash,
                header.byte_size,
                MAX_MATERIAL_HASH,
                "material object bytes before I/O",
            )?
        } else {
            self.reserved_material_hash
        };
        let retained = metadata_size(&loaded.path, &context)?;
        let total = self
            .retained_metadata
            .checked_add(retained)
            .filter(|n| *n <= MAX_METADATA)
            .ok_or_else(|| {
                AppearanceError::Budget("C013 identity metadata cap before cache retention".into())
            })?;
        // All counters/size limits are checked before object_region/hash reads.
        let region = loaded
            .file
            .object_region(index)
            .map_err(|error| AppearanceError::Invalid(error.to_string()))?;
        if region.len() != header.byte_size {
            return Err(AppearanceError::Invalid(
                "C013 object Region differs from source byte-size header".into(),
            ));
        }
        self.reserved_hash = reserved;
        self.reserved_material_hash = material_reserved;
        let sha = hash_region(&region, expected_class, &mut self.counters)?;
        let identity = CharacterIdentity {
            serialized_file: loaded.path.clone(),
            path_id: header.path_id.to_string(),
            class_id: header.class_id,
            object_bytes: header.byte_size,
            object_sha256: sha,
        };
        if expected.is_some_and(|expected| expected != &identity) {
            return Err(AppearanceError::Invalid(
                "C013 expected object SHA differs before reader callback".into(),
            ));
        }
        let evidence = ObjectEvidence {
            identity,
            context,
            key,
        };
        self.increment_unique(expected_class)?;
        self.retained_metadata = total;
        self.objects.insert(key, evidence.clone());
        Ok(evidence)
    }

    /// The callback may only read source scene/renderer or Material saved prefix.
    /// Texture/Shader/Mesh numeric readers are deliberately unavailable here.
    pub fn read<T>(
        &mut self,
        key: Key,
        class: i32,
        expected: Option<&CharacterIdentity>,
        reader: impl FnOnce(&SerializedFile, usize) -> AppearanceResult<T>,
    ) -> AppearanceResult<(ObjectEvidence, T)> {
        if !matches!(class, 1 | 4 | 21 | 137) {
            return Err(AppearanceError::Unsupported("C013 typed read restricted to scene/renderer/Material saved prefix; Texture/Shader/Mesh payload not admitted".into()));
        }
        let evidence = self.object(key, class, expected)?;
        let (file, index) = self.unique_location(key)?;
        self.counters.reader_calls =
            add(self.counters.reader_calls, 1, 128, "reader callback count")?;
        match class {
            21 => {
                self.counters.material_reader_calls = add(
                    self.counters.material_reader_calls,
                    1,
                    8,
                    "unique material reader calls",
                )?
            }
            137 => {
                self.counters.renderer_reader_calls = add(
                    self.counters.renderer_reader_calls,
                    1,
                    2,
                    "renderer reader calls",
                )?
            }
            _ => {
                self.counters.scene_reader_calls = add(
                    self.counters.scene_reader_calls,
                    1,
                    64,
                    "scene reader calls",
                )?
            }
        }
        let value = reader(&self.bundle.collection.serialized_files()[file].file, index)?;
        Ok((evidence, value))
    }

    /// Call texture resolution ONLY after the decoded Material semantic/total
    /// reference admission gate. Nulls/aliases count as occurrences, not uniques.
    pub fn resolve(
        &mut self,
        source_file: usize,
        ptr: ObjectReference,
        class: i32,
    ) -> AppearanceResult<ReferenceEvidence> {
        class_limit(class)?;
        self.counters.reference_calls = add(
            self.counters.reference_calls,
            1,
            4096,
            "reference occurrence count",
        )?;
        if class == 28 {
            self.counters.texture_reference_calls = add(
                self.counters.texture_reference_calls,
                1,
                64,
                "post-admission texture reference occurrence count",
            )?;
        }
        let mut result = ReferenceEvidence {
            raw: RawPPtr {
                file_id: ptr.file_id,
                path_id: ptr.path_id,
            },
            status: ReferenceStatus::UnresolvedReference,
            target: None,
            observed_class: None,
            observed_bytes: None,
            diagnostic: None,
        };
        let Some(source) = self.bundle.collection.serialized_files().get(source_file) else {
            return status(
                result,
                ReferenceStatus::InvalidReference,
                "Source serialized file index is out of current immutable collection",
            );
        };
        if ptr.path_id == 0 {
            return status(
                result,
                ReferenceStatus::AuthoredNull,
                "Authored null pathID0; no object or fallback texture invented",
            );
        }
        if ptr.file_id < 0 {
            return status(
                result,
                ReferenceStatus::InvalidReference,
                "Negative PPtr external-file table index",
            );
        }
        if ptr.file_id > 0 {
            let external_index = usize::try_from(ptr.file_id - 1)
                .map_err(|_| AppearanceError::Invalid("C013 external index overflow".into()))?;
            let Some(external) = source.file.externals.get(external_index) else {
                return status(
                    result,
                    ReferenceStatus::UnresolvedExternal,
                    "External file-table entry is missing; no source opened",
                );
            };
            if external.path.len() > MAX_STRING {
                return Err(AppearanceError::Budget(
                    "C013 external metadata filename exceeds1KiB before resolver".into(),
                ));
            }
            if external.path.contains('\u{fffd}') {
                return status(
                    result,
                    ReferenceStatus::UnsupportedContext,
                    "External metadata filename contains U+FFFD; no exact UTF8 name claim",
                );
            }
            // Ambiguity precheck ONLY. Actual mapping stays in the existing
            // BundleReader resolver. Its public scene.rs portable-name rule is
            // basename after the optional archive:: prefix, ASCII insensitive.
            let name = portable_name(&external.path);
            let matches = self
                .bundle
                .collection
                .serialized_files()
                .iter()
                .filter(|file| portable_name(&file.path).eq_ignore_ascii_case(name))
                .count();
            if matches > 1 {
                return status(
                    result,
                    ReferenceStatus::AmbiguousReference,
                    "External portable filename has multiple current serialized candidates",
                );
            }
            if matches == 0 {
                return status(
                    result,
                    ReferenceStatus::UnresolvedExternal,
                    "External source object file is not in the authorized collection; no file opened",
                );
            }
        }
        let key = match self.bundle.reference(source_file, ptr) {
            Ok(key) => key,
            Err(error) => return status(result, ReferenceStatus::UnresolvedReference, &error),
        };
        let objects = &self.bundle.collection.serialized_files()[key.0]
            .file
            .objects;
        if objects
            .iter()
            .filter(|object| object.path_id == key.1)
            .take(2)
            .count()
            != 1
        {
            return status(
                result,
                ReferenceStatus::AmbiguousReference,
                "Multiple scoped object headers share the resolved pathID",
            );
        }
        let (file, index) = self.bundle.locate(key).map_err(AppearanceError::Invalid)?;
        let header = &self.bundle.collection.serialized_files()[file].file.objects[index];
        result.observed_class = Some(header.class_id);
        result.observed_bytes = Some(header.byte_size);
        if header.class_id != class {
            return status(
                result,
                ReferenceStatus::WrongClass,
                "Resolved source object has a different class; unexpected payload not hashed/read",
            );
        }
        match self.object(key, class, None) {
            Ok(evidence) => {
                result.status = ReferenceStatus::Resolved;
                result.target = Some(evidence);
                Ok(result)
            }
            Err(AppearanceError::Unsupported(message)) => {
                status(result, ReferenceStatus::UnsupportedContext, &message)
            }
            Err(error) => Err(error),
        }
    }

    fn unique_location(&self, key: Key) -> AppearanceResult<(usize, usize)> {
        let source = self
            .bundle
            .collection
            .serialized_files()
            .get(key.0)
            .ok_or_else(|| AppearanceError::Invalid("C013 missing source file index".into()))?;
        if source
            .file
            .objects
            .iter()
            .filter(|object| object.path_id == key.1)
            .take(2)
            .count()
            != 1
        {
            return Err(AppearanceError::Invalid(
                "C013 missing/ambiguous scoped object candidate before hash/read".into(),
            ));
        }
        self.bundle.locate(key).map_err(AppearanceError::Invalid)
    }
    fn unique_cap(&self, class: i32) -> AppearanceResult<()> {
        let (count, cap) = match class {
            21 => (self.counters.unique_materials, 8),
            28 => (self.counters.unique_textures, 32),
            48 => (self.counters.unique_shaders, 8),
            137 => (self.counters.unique_renderers, 2),
            _ => (self.counters.unique_other_objects, 64),
        };
        add(count, 1, cap, "unique identity count before hashing")?;
        Ok(())
    }
    fn increment_unique(&mut self, class: i32) -> AppearanceResult<()> {
        let count = match class {
            21 => &mut self.counters.unique_materials,
            28 => &mut self.counters.unique_textures,
            48 => &mut self.counters.unique_shaders,
            137 => &mut self.counters.unique_renderers,
            _ => &mut self.counters.unique_other_objects,
        };
        *count = count
            .checked_add(1)
            .ok_or_else(|| AppearanceError::Budget("C013 unique identity count overflow".into()))?;
        Ok(())
    }
}

fn object_context(
    file: &SerializedFile,
    index: usize,
    class: i32,
) -> AppearanceResult<ObjectContext> {
    let header = file
        .objects
        .get(index)
        .ok_or_else(|| AppearanceError::Invalid("C013 missing object header".into()))?;
    let kind = header
        .serialized_type_index
        .and_then(|index| file.types.get(index))
        .ok_or_else(|| {
            AppearanceError::Unsupported("C013 missing public serialized-type context".into())
        })?;
    if file.unity_version.full_version != "2022.3.62f3"
        || file.header.version.0 != 22
        || file.header.endianness != 0
        || file.target_platform != 19
        || header.class_id != class
        || kind.class_id != class
        || kind.script_type_index != -1
        || kind.script_id.is_some()
        || kind.old_type_hash.is_none()
        || file.type_tree_enabled != kind.type_tree.is_some()
        || header.destroyed != 0
        || header.stripped != 0
        || header.script_type_index.is_some()
    {
        return Err(AppearanceError::Unsupported("C013 unverified object context: requires Unity2022.3.62f3/serialized22/LE/platform19/native matching class/type/no script and explicit type hash".into()));
    }
    header
        .byte_start
        .checked_add(header.byte_size)
        .ok_or_else(|| {
            AppearanceError::Invalid("C013 source object end overflows before Region/read".into())
        })?;
    Ok(ObjectContext {
        unity_version: file.unity_version.full_version.clone(),
        serialized_version: file.header.version.0,
        endianness: file.header.endianness,
        target_platform: file.target_platform,
        class_id: header.class_id,
        serialized_type_class_id: kind.class_id,
        old_type_hash: kind.old_type_hash.map(hex),
        is_stripped_type: kind.is_stripped_type,
        script_type_index: kind.script_type_index,
        script_id: kind.script_id.map(hex),
        type_tree_enabled: file.type_tree_enabled,
        type_tree_present: kind.type_tree.is_some(),
        object_byte_start: header.byte_start,
        object_bytes: header.byte_size,
    })
}
fn class_limit(class: i32) -> AppearanceResult<u64> {
    match class {1|4|137=>Ok(64*1024),21=>Ok(256*1024),43|48=>Ok(4*MIB),28=>Ok(16*MIB),
        _=>Err(AppearanceError::Unsupported("C013 identity class outside admitted scene/renderer/Mesh/Material/Shader/Texture2D set".into()))}
}
fn validate_identity(id: &CharacterIdentity) -> AppearanceResult<()> {
    if id.serialized_file.is_empty()
        || id.serialized_file.len() > MAX_STRING
        || id.path_id.len() > 20
        || id.object_sha256.len() != 64
    {
        return Err(AppearanceError::Budget(
            "C013 expected identity string cap before lookup/hash".into(),
        ));
    }
    if id.serialized_file.chars().any(char::is_control)
        || id.serialized_file.contains('\u{fffd}')
        || id
            .path_id
            .parse::<i64>()
            .ok()
            .filter(|id| *id != 0)
            .is_none_or(|value| value.to_string() != id.path_id)
        || !id
            .object_sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(AppearanceError::Invalid(
            "C013 invalid canonical scoped source identity".into(),
        ));
    }
    Ok(())
}
fn metadata_size(file: &str, context: &ObjectContext) -> AppearanceResult<usize> {
    // Conservative small fixed metadata allowance plus every variable string;
    // no payload bytes or TypeTree clone participate in cache retention.
    1024usize
        .checked_add(file.len())
        .and_then(|n| n.checked_add(context.unity_version.len()))
        .ok_or_else(|| AppearanceError::Budget("C013 identity metadata accounting overflow".into()))
}
fn hash_region(
    region: &Region,
    class: i32,
    counters: &mut IdentityCounters,
) -> AppearanceResult<String> {
    let mut input = region.cursor();
    let mut remaining = region.len();
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    while remaining != 0 {
        let take = usize::try_from(remaining.min(buffer.len() as u64))
            .map_err(|_| AppearanceError::Budget("C013 hash chunk size overflow".into()))?;
        let read = input
            .read(&mut buffer[..take])
            .map_err(|error| AppearanceError::Invalid(error.to_string()))?;
        if read == 0 {
            return Err(AppearanceError::Invalid(
                "C013 source object ended before declared hash length".into(),
            ));
        }
        counters.hashed_object_bytes = add(
            counters.hashed_object_bytes,
            read as u64,
            MAX_HASH,
            "actual hash bytes",
        )?;
        if class == 21 {
            counters.material_hashed_object_bytes = add(
                counters.material_hashed_object_bytes,
                read as u64,
                MAX_MATERIAL_HASH,
                "actual material hash bytes",
            )?;
        }
        hash.update(&buffer[..read]);
        remaining -= read as u64;
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn add(value: u64, delta: u64, cap: u64, label: &str) -> AppearanceResult<u64> {
    value
        .checked_add(delta)
        .filter(|n| *n <= cap)
        .ok_or_else(|| AppearanceError::Budget(format!("C013 {label} cap/overflow")))
}
fn status(
    mut result: ReferenceEvidence,
    state: ReferenceStatus,
    diagnostic: &str,
) -> AppearanceResult<ReferenceEvidence> {
    if diagnostic.len() > MAX_STRING {
        return Err(AppearanceError::Budget(
            "C013 reference diagnostic exceeds1KiB before retention".into(),
        ));
    }
    result.status = state;
    result.diagnostic = Some(diagnostic.into());
    Ok(result)
}
fn hex(value: [u8; 16]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn portable_name(path: &str) -> &str {
    let suffix = path.rsplit_once("::").map_or(path, |(_, name)| name);
    suffix.rsplit(['/', '\\']).next().unwrap_or(suffix)
}

#[cfg(test)]
mod tests;
