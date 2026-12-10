//! Collider-owned physical materials. Identities are scoped by the caller's
//! verified container SHA; visual renderer materials never participate.
use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, mem::size_of};
pub mod query;
pub mod tags;

const MAX_OBJECT: u64 = 64 * 1024;
const MAX_RECORDS: usize = 16_384;
const MAX_METADATA: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct SurfaceObject {
    pub serialized_file: String,
    pub path_id: String,
    pub class_id: i32,
    pub object_bytes: u64,
    pub object_sha256: String,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct RawMaterialPointer {
    pub file_id: i32,
    pub path_id: String,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MaterialStatus {
    Resolved,
    AuthoredNull,
    MissingField,
    MalformedReference,
    Unresolved,
    WrongClass,
    NameUnavailable,
}
#[derive(Clone, Debug, Serialize)]
pub struct ColliderMaterial {
    pub raw: Option<RawMaterialPointer>,
    pub status: MaterialStatus,
    pub target: Option<SurfaceObject>,
    pub name: Option<String>,
    pub diagnostic: Option<String>,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CollisionRange {
    Box {
        ordinal: usize,
    },
    /// Half-open triangle ordinals in ImportedPrefab.triangles (not vertex IDs).
    Mesh {
        triangles: [usize; 2],
    },
}
#[derive(Clone, Debug, Serialize)]
pub struct ColliderSurface {
    pub collider: SurfaceObject,
    pub material: ColliderMaterial,
    pub collision: CollisionRange,
    pub query: query::ColliderQuery,
}

fn field_unique<'a>(tree: &'a TypeValue, name: &str) -> Result<Option<&'a TypeValue>, String> {
    let TypeValue::Object(fields) = tree else {
        return Err("Surface metadata must be an object".into());
    };
    let mut values = fields.iter().filter(|field| field.name == name);
    let first = values.next().map(|field| &field.value);
    if values.next().is_some() {
        return Err(format!("Duplicate surface metadata field {name}"));
    }
    Ok(first)
}
fn raw_pointer(value: &TypeValue) -> Result<ObjectReference, String> {
    let integer = |name| {
        field_unique(value, name)?
            .and_then(integer_value)
            .ok_or_else(|| format!("Missing/invalid surface PPtr {name}"))
    };
    Ok(ObjectReference {
        file_id: i32::try_from(integer("m_FileID")?).map_err(text_error)?,
        path_id: integer("m_PathID")?,
    })
}
fn logical_path(value: &str) -> Result<&str, String> {
    let value = value.strip_prefix("archive:/").unwrap_or(value);
    if value.is_empty()
        || value.len() > 1024
        || value.contains(['\\', ':'])
        || value.chars().any(char::is_control)
        || value
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == ".." || p.ends_with(['.', ' ']))
    {
        return Err("Unsafe/oversized logical serialized surface path".into());
    }
    Ok(value)
}
fn select_external<'a>(
    files: impl Iterator<Item = &'a str>,
    requested: &str,
) -> Result<usize, String> {
    let requested = logical_path(requested)?;
    let mut exact = None;
    let mut aliases = None;
    let mut duplicate_exact = false;
    let mut duplicate_alias = false;
    for (index, path) in files.enumerate() {
        let path = logical_path(path)?;
        if path.eq_ignore_ascii_case(requested) {
            duplicate_exact |= exact.replace(index).is_some();
        }
        if path
            .rsplit('/')
            .next()
            .unwrap_or("")
            .eq_ignore_ascii_case(requested.rsplit('/').next().unwrap_or(""))
        {
            duplicate_alias |= aliases.replace(index).is_some();
        }
    }
    if duplicate_exact || (exact.is_none() && duplicate_alias) {
        return Err("Ambiguous external serialized surface reference".into());
    }
    exact
        .or(aliases)
        .ok_or_else(|| format!("Missing external serialized surface file {requested}"))
}
pub(super) fn validate_file_catalog<'a>(
    files: impl ExactSizeIterator<Item = &'a str>,
) -> Result<(), String> {
    if files.len() > 4096 {
        return Err("Surface file catalog exceeds4096 logical files".into());
    }
    let mut names = BTreeSet::new();
    for path in files {
        let path = logical_path(path)?;
        if !names.insert(path.to_ascii_lowercase()) {
            return Err(
                "Duplicate logical serialized surface identity, including local fileID0".into(),
            );
        }
    }
    Ok(())
}
fn material_link(
    tree: &TypeValue,
    mut resolve: impl FnMut(
        ObjectReference,
    ) -> Result<(SurfaceObject, Option<String>, Option<String>), String>,
) -> ColliderMaterial {
    let mut result = ColliderMaterial {
        raw: None,
        status: MaterialStatus::MissingField,
        target: None,
        name: None,
        diagnostic: None,
    };
    let value = match field_unique(tree, "m_Material") {
        Ok(Some(value)) => value,
        Ok(None) => {
            result.diagnostic = Some("Collider.m_Material is absent; no default inferred".into());
            return result;
        }
        Err(error) => {
            result.status = MaterialStatus::MalformedReference;
            result.diagnostic = Some(error);
            return result;
        }
    };
    let pointer = match raw_pointer(value) {
        Ok(value) => value,
        Err(error) => {
            result.status = MaterialStatus::MalformedReference;
            result.diagnostic = Some(error);
            return result;
        }
    };
    result.raw = Some(RawMaterialPointer {
        file_id: pointer.file_id,
        path_id: pointer.path_id.to_string(),
    });
    if pointer.file_id < 0 {
        result.status = MaterialStatus::MalformedReference;
        result.diagnostic = Some("Negative Collider.m_Material fileID".into());
        return result;
    }
    if pointer.path_id == 0 {
        result.status = MaterialStatus::AuthoredNull;
        return result;
    }
    match resolve(pointer) {
        Err(error) => {
            result.status = MaterialStatus::Unresolved;
            result.diagnostic = Some(error);
        }
        Ok((identity, name, name_error)) => {
            let class = identity.class_id;
            result.target = Some(identity);
            if class != 134 {
                result.status = MaterialStatus::WrongClass;
                result.diagnostic = Some(format!(
                    "Collider material targets class{class}, expected PhysicMaterial134"
                ));
            } else if name.is_none() {
                result.status = MaterialStatus::NameUnavailable;
                result.diagnostic = Some(name_error.unwrap_or_else(|| {
                    "PhysicMaterial.m_Name is missing/invalid; no surface inferred".into()
                }));
            } else {
                result.status = MaterialStatus::Resolved;
                result.name = name;
            }
        }
    }
    result
}

#[derive(Default)]
pub(super) struct SurfaceBudget {
    records: usize,
    bytes: usize,
}
impl SurfaceBudget {
    pub(super) fn charge(&mut self, record: &ColliderSurface) -> Result<(), String> {
        let mut bytes = size_of::<ColliderSurface>();
        for object in [&record.collider]
            .into_iter()
            .chain(record.material.target.iter())
        {
            bytes = bytes
                .checked_add(
                    object.serialized_file.len()
                        + object.path_id.len()
                        + object.object_sha256.len(),
                )
                .ok_or("Surface byte count overflow")?;
        }
        if let Some(raw) = &record.material.raw {
            bytes = bytes
                .checked_add(raw.path_id.len())
                .ok_or("Surface byte count overflow")?;
        }
        for value in [
            record.material.name.as_deref(),
            record.material.diagnostic.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            bytes = bytes
                .checked_add(value.len())
                .ok_or("Surface byte count overflow")?;
        }
        // Counting writer, no JSON DOM/string allocation. Query graph itself
        // is capped at64 ancestors; the prefab budget applies before retention.
        struct Count(usize);
        impl std::io::Write for Count {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.0 = self
                    .0
                    .checked_add(data.len())
                    .filter(|v| *v <= MAX_METADATA)
                    .ok_or_else(|| std::io::Error::other("Surface query exceeds8MiB"))?;
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut count = Count(0);
        serde_json::to_writer(&mut count, &record.query).map_err(text_error)?;
        bytes = bytes
            .checked_add(count.0)
            .ok_or("Surface query bytes overflow")?;
        let total = self
            .bytes
            .checked_add(bytes)
            .ok_or("Surface metadata aggregate overflow")?;
        let records = self
            .records
            .checked_add(1)
            .ok_or("Surface record count overflow")?;
        if total > MAX_METADATA || records > MAX_RECORDS {
            return Err(
                "Prefab collider surface metadata exceeds8MiB/16384records before retention".into(),
            );
        }
        self.bytes = total;
        self.records = records;
        Ok(())
    }
}
/// Validate coverage of the existing prefab-local collision arrays. Empty mesh
/// ranges remain explicit; skipped triggers/disabled colliders have no record.
pub fn validate_ranges(
    records: &[ColliderSurface],
    box_count: usize,
    triangle_count: usize,
) -> Result<(), String> {
    if records.len() > MAX_RECORDS || box_count > 10_000 || triangle_count > 200_000 {
        return Err("Prefab surface range input exceeds collision limits".into());
    }
    let mut boxes = BTreeSet::new();
    let mut end = 0;
    let mut ids = BTreeSet::new();
    let mut budget = SurfaceBudget::default();
    for record in records {
        budget.charge(record)?;
        if !ids.insert((&record.collider.serialized_file, &record.collider.path_id)) {
            return Err("Duplicate source collider identity in surface ranges".into());
        }
        match record.collision {
            CollisionRange::Box { ordinal } => {
                if record.collider.class_id != 65
                    || ordinal != boxes.len()
                    || ordinal >= box_count
                    || !boxes.insert(ordinal)
                {
                    return Err("Invalid/duplicate/out-of-order BoxCollider surface ordinal".into());
                }
            }
            CollisionRange::Mesh {
                triangles: [begin, next],
            } => {
                if record.collider.class_id != 64
                    || begin != end
                    || next < begin
                    || next > triangle_count
                {
                    return Err("Invalid/noncontiguous MeshCollider surface triangle range".into());
                }
                end = next;
            }
        }
    }
    if boxes.len() != box_count || end != triangle_count {
        return Err("Surface records do not cover every accepted collider".into());
    }
    Ok(())
}
impl BundleReader {
    pub(super) fn surface_tree(&self, key: Key) -> ImportResult<TypeValue> {
        let (file, object) = self.locate(key)?;
        let file = &self.collection.serialized_files()[file].file;
        if file.objects[object].byte_size > MAX_OBJECT {
            return Err("Collider/PhysicMaterial exceeds64KiB surface object budget".into());
        }
        file.read_type_tree_value_with_limits(
            object,
            TypeTreeReadLimits {
                maximum_depth: 16,
                maximum_values: 4096,
                maximum_array_elements: 256,
                maximum_string_bytes: 1024,
                maximum_byte_array_bytes: 4096,
                maximum_typeless_bytes: 4096,
                maximum_materialized_bytes: 256 * 1024,
            },
        )
        .map_err(text_error)
    }
    fn surface_identity(&self, key: Key) -> ImportResult<SurfaceObject> {
        let (fi, oi) = self.locate(key)?;
        let loaded = &self.collection.serialized_files()[fi];
        let object = &loaded.file.objects[oi];
        if object.byte_size > MAX_OBJECT || loaded.path.len() > 1024 {
            return Err("Surface object/path budget exceeded".into());
        }
        let mut hash = Sha256::new();
        let mut cursor = loaded.file.object_region(oi).map_err(text_error)?.cursor();
        let mut buffer = [0; 65536];
        loop {
            let n = cursor.read(&mut buffer).map_err(text_error)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        Ok(SurfaceObject {
            serialized_file: loaded.path.clone(),
            path_id: object.path_id.to_string(),
            class_id: object.class_id,
            object_bytes: object.byte_size,
            object_sha256: format!("{:x}", hash.finalize()),
        })
    }
    fn surface_reference(&self, source: usize, pointer: ObjectReference) -> ImportResult<Key> {
        let fi = if pointer.file_id == 0 {
            source
        } else {
            let index = usize::try_from(
                pointer
                    .file_id
                    .checked_sub(1)
                    .ok_or("Invalid external surface fileID")?,
            )
            .map_err(text_error)?;
            let file = self
                .collection
                .serialized_files()
                .get(source)
                .ok_or("Missing source surface file")?;
            let external = file
                .file
                .externals
                .get(index)
                .ok_or("Missing external PhysicMaterial reference")?;
            select_external(
                self.collection
                    .serialized_files()
                    .iter()
                    .map(|file| file.path.as_str()),
                &external.path,
            )?
        };
        let key = (fi, pointer.path_id);
        self.locate(key)?;
        Ok(key)
    }
    pub(super) fn collider_surface(
        &self,
        key: Key,
        tree: &TypeValue,
        collision: CollisionRange,
        context: query::QueryContext,
        work: &mut query::QueryBudget,
    ) -> ImportResult<ColliderSurface> {
        let collider = self.surface_identity(key)?;
        let material = material_link(tree, |pointer| {
            let target = self.surface_reference(key.0, pointer)?;
            let identity = self.surface_identity(target)?;
            let name = if identity.class_id == 134 {
                self.surface_tree(target)
                    .and_then(|tree| match field_unique(&tree, "m_Name")? {
                        Some(TypeValue::String(value)) if value.len() <= 1024 => {
                            Ok(Some(value.clone()))
                        }
                        _ => Err("Missing/invalid PhysicMaterial.m_Name".into()),
                    })
            } else {
                Ok(None)
            };
            let (name, error) = match name {
                Ok(name) => (name, None),
                Err(error) => (None, Some(error)),
            };
            Ok((identity, name, error))
        });
        Ok(ColliderSurface {
            collider,
            material,
            collision,
            query: self.collider_query(key, tree, context, work)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unity_rs_core::type_tree::TypeField;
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
    fn pointer(id: i64) -> TypeValue {
        object(vec![
            ("m_FileID", TypeValue::Signed(0)),
            ("m_PathID", TypeValue::Signed(id)),
        ])
    }
    fn identity(id: i64, class_id: i32) -> SurfaceObject {
        SurfaceObject {
            serialized_file: "CAB-source".into(),
            path_id: id.to_string(),
            class_id,
            object_bytes: 64,
            object_sha256: "a".repeat(64),
        }
    }
    fn record(id: i64, class: i32, collision: CollisionRange) -> ColliderSurface {
        ColliderSurface {
            collider: identity(id, class),
            material: material_link(
                &object(vec![("m_Material", pointer(0))]),
                |_| unreachable!(),
            ),
            collision,
            query: query::synthetic_unavailable(),
        }
    }
    #[test]
    fn material_presence_null_wrong_class_and_missing_are_distinct() {
        let missing = material_link(&object(vec![]), |_| unreachable!());
        assert_eq!(missing.status, MaterialStatus::MissingField);
        let null = material_link(
            &object(vec![("m_Material", pointer(0))]),
            |_| unreachable!(),
        );
        assert_eq!(null.status, MaterialStatus::AuthoredNull);
        assert_eq!(null.raw.unwrap().path_id, "0");
        let tree = object(vec![("m_Material", pointer(i64::MIN + 1))]);
        let resolved = material_link(&tree, |ptr| {
            assert_eq!(ptr.path_id, i64::MIN + 1);
            Ok((
                identity(ptr.path_id, 134),
                Some("Metal_Static".into()),
                None,
            ))
        });
        assert_eq!(resolved.status, MaterialStatus::Resolved);
        assert_eq!(resolved.name.as_deref(), Some("Metal_Static"));
        assert_eq!(
            material_link(&tree, |_| Err("not found".into())).status,
            MaterialStatus::Unresolved
        );
        assert_eq!(
            material_link(&tree, |_| Ok((
                identity(2, 21),
                Some("visual".into()),
                None
            )))
            .status,
            MaterialStatus::WrongClass
        );
        let unavailable = material_link(&tree, |_| {
            Ok((identity(2, 134), None, Some("TypeTree unavailable".into())))
        });
        assert_eq!(unavailable.status, MaterialStatus::NameUnavailable);
        assert_eq!(unavailable.target.unwrap().path_id, "2");
        assert_eq!(
            unavailable.diagnostic.as_deref(),
            Some("TypeTree unavailable")
        );
    }
    #[test]
    fn duplicate_pointer_fields_and_external_aliases_never_select_first() {
        let duplicate = object(vec![("m_Material", pointer(1)), ("m_Material", pointer(2))]);
        assert_eq!(
            material_link(&duplicate, |_| unreachable!()).status,
            MaterialStatus::MalformedReference
        );
        let malformed = object(vec![(
            "m_Material",
            object(vec![("m_FileID", TypeValue::Signed(i64::MAX))]),
        )]);
        assert_eq!(
            material_link(&malformed, |_| unreachable!()).status,
            MaterialStatus::MalformedReference
        );
        for path in ["CAB", "archive:/../CAB", "C:/CAB"] {
            assert!(select_external(["a/CAB", "b/CAB"].into_iter(), path).is_err());
        }
        assert_eq!(
            select_external(["a/CAB", "b/CAB"].into_iter(), "archive:/b/CAB").unwrap(),
            1
        );
        assert!(select_external(["CAB", "cab"].into_iter(), "CAB").is_err());
        assert!(select_external(["CAB"].into_iter(), "missing").is_err());
        let negative = object(vec![(
            "m_Material",
            object(vec![
                ("m_FileID", TypeValue::Signed(-1)),
                ("m_PathID", TypeValue::Signed(123)),
            ]),
        )]);
        let link = material_link(&negative, |_| unreachable!());
        assert_eq!(link.status, MaterialStatus::MalformedReference);
        assert_eq!(link.raw.unwrap().file_id, -1);
        assert!(validate_file_catalog(["CAB", "archive:/cab"].into_iter()).is_err());
        assert!(validate_file_catalog(["../CAB"].into_iter()).is_err());
        validate_file_catalog(["a/CAB", "b/CAB"].into_iter()).unwrap();
    }
    #[test]
    fn ranges_cover_original_arrays_without_overlap_gap_or_duplicate_colliders() {
        let records = vec![
            record(1, 65, CollisionRange::Box { ordinal: 0 }),
            record(2, 64, CollisionRange::Mesh { triangles: [0, 12] }),
            record(
                3,
                64,
                CollisionRange::Mesh {
                    triangles: [12, 12],
                },
            ),
        ];
        validate_ranges(&records, 1, 12).unwrap();
        assert!(validate_ranges(&records, 2, 12).is_err());
        assert!(validate_ranges(&records, 1, 13).is_err());
        for range in [[1, 12], [0, 13], [12, 0], [usize::MAX, usize::MAX]] {
            let mut bad = records.clone();
            bad[1].collision = CollisionRange::Mesh { triangles: range };
            assert!(validate_ranges(&bad, 1, 12).is_err());
        }
        let mut bad = records.clone();
        bad.push(records[0].clone());
        assert!(validate_ranges(&bad, 1, 12).is_err());
        let swapped = [
            record(1, 65, CollisionRange::Box { ordinal: 1 }),
            record(2, 65, CollisionRange::Box { ordinal: 0 }),
        ];
        assert!(validate_ranges(&swapped, 2, 0).is_err());
    }
    #[test]
    fn metadata_budgets_are_checked_before_retention_and_remain_atomic() {
        let small = record(1, 65, CollisionRange::Box { ordinal: 0 });
        let mut budget = SurfaceBudget {
            records: MAX_RECORDS,
            bytes: 1,
        };
        assert!(budget.charge(&small).is_err());
        assert_eq!(budget.bytes, 1);
        budget = SurfaceBudget {
            records: 0,
            bytes: MAX_METADATA,
        };
        assert!(budget.charge(&small).is_err());
        assert_eq!(budget.records, 0);
        assert!(validate_ranges(&[], 10001, 0).is_err());
        assert!(validate_ranges(&[], 0, 200001).is_err());
    }
}
