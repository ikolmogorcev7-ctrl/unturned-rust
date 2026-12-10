//! Validated physical collider metadata beside an exact native scene snapshot.
//!
//! This collision-only companion does not select terrain materials or claim that
//! source query facts are already available. Pending information stays explicit.
//! The snapshot hash binds exact bytes, not ownership or authenticity of content.

/// Cooked terrain field has its own format; collision companion schema stays1.
pub mod terrain;

/// Effective query facts for an explicit frozen native context, separate from authored C1.
pub mod runtime;

use super::{
    MAX_CACHE_BYTES, SCHEMA as SCENE_SCHEMA, SceneCache,
    materials::{SourceObjectId, SourceOrigin},
};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{Error, SeqAccess, Visitor},
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fmt, io, marker::PhantomData};

pub const FORMAT: &str = "native-collision-surfaces";
pub const SCHEMA: u32 = 1;
pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_BOXES: usize = 10_000;
pub const MAX_TRIANGLES: usize = 100_000;
pub const MAX_COLLIDERS: usize = 16_384;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SceneBinding {
    scene_sha256: String,
    scene_schema: u32,
    map: String,
    sdk_revision: String,
    box_count: usize,
    triangle_count: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BindingWire {
    scene_sha256: String,
    scene_schema: u32,
    map: String,
    sdk_revision: String,
    box_count: usize,
    triangle_count: usize,
}

impl SceneBinding {
    /// Validate and hash the same bounded input buffer. Callers must also use
    /// these same bytes for scene loading; reopening a path would introduce a race.
    pub fn from_cache_bytes(bytes: &[u8]) -> Result<Self> {
        require(
            bytes.len() as u64 <= MAX_CACHE_BYTES,
            "scene bytes exceed128MiB",
        )?;
        let scene: SceneCache = serde_json::from_slice(bytes).map_err(text_error)?;
        scene.validate().map_err(text_error)?;
        let binding = Self {
            scene_sha256: format!("{:x}", Sha256::digest(bytes)),
            scene_schema: scene.schema,
            map: scene.map,
            sdk_revision: scene.sdk_revision,
            box_count: scene.box_colliders.len(),
            triangle_count: scene.triangle_colliders.len(),
        };
        binding.validate()?;
        Ok(binding)
    }
    pub fn scene_sha256(&self) -> &str {
        &self.scene_sha256
    }
    pub fn map(&self) -> &str {
        &self.map
    }
    pub fn sdk_revision(&self) -> &str {
        &self.sdk_revision
    }
    pub fn box_count(&self) -> usize {
        self.box_count
    }
    pub fn triangle_count(&self) -> usize {
        self.triangle_count
    }
    fn validate(&self) -> Result<()> {
        require(
            self.scene_schema == SCENE_SCHEMA,
            "unsupported bound scene schema",
        )?;
        hex(&self.scene_sha256, 64)?;
        hex(&self.sdk_revision, 40)?;
        text(&self.map, 1024)?;
        require(
            self.box_count <= MAX_BOXES && self.triangle_count <= MAX_TRIANGLES,
            "collision binding geometry budget exceeded",
        )
    }
}
impl TryFrom<BindingWire> for SceneBinding {
    type Error = String;
    fn try_from(wire: BindingWire) -> Result<Self> {
        let binding = Self {
            scene_sha256: wire.scene_sha256,
            scene_schema: wire.scene_schema,
            map: wire.map,
            sdk_revision: wire.sdk_revision,
            box_count: wire.box_count,
            triangle_count: wire.triangle_count,
        };
        binding.validate()?;
        Ok(binding)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColliderKind {
    Box,
    Mesh,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GeometryRange {
    Box {
        index: usize,
    },
    /// Half-open final SceneCache triangle indices, including degenerates.
    Triangles {
        range: [usize; 2],
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum PhysicalMaterial {
    Pending {
        reason: String,
    },
    /// A source PhysicMaterial name, not a visual texture or selected sound.
    Resolved {
        name: String,
        source_material: SourceObjectId,
        material_object_sha256: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum QueryFacts {
    Pending {
        reason: String,
    },
    /// Authored facts, with layer/tag taken from the owning Collider GameObject.
    Resolved {
        layer: u8,
        tag: String,
        enabled: bool,
        active: bool,
        trigger: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColliderRecord {
    pub instance_id: String,
    pub source_collider: SourceObjectId,
    pub collider_object_sha256: String,
    pub source_kind: ColliderKind,
    pub geometry: GeometryRange,
    pub material: PhysicalMaterial,
    pub query: QueryFacts,
}

/// Immutable records and dense native-index lookups, built once on loading.
/// No query allocates, sorts, hashes or reads source files.
#[derive(Clone, Debug, Serialize)]
pub struct CollisionSurfaces {
    format: &'static str,
    schema: u32,
    binding: SceneBinding,
    colliders: Vec<ColliderRecord>,
    #[serde(skip)]
    box_records: Vec<usize>,
    #[serde(skip)]
    triangle_records: Vec<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    format: String,
    schema: u32,
    binding: BindingWire,
    #[serde(deserialize_with = "bounded_records")]
    colliders: Vec<ColliderRecord>,
}

impl CollisionSurfaces {
    pub fn new(mut binding: SceneBinding, mut colliders: Vec<ColliderRecord>) -> Result<Self> {
        binding.validate()?;
        require(
            colliders.len() <= MAX_COLLIDERS,
            "collider record budget exceeded",
        )?;
        let mut box_records = vec![usize::MAX; binding.box_count];
        let mut triangle_records = vec![usize::MAX; binding.triangle_count];
        let mut identities = BTreeSet::new();
        for (ordinal, record) in colliders.iter().enumerate() {
            text(&record.instance_id, 1024)?;
            hex(&record.collider_object_sha256, 64)?;
            require(
                identities.insert((&record.instance_id, &record.source_collider)),
                "duplicate source collider within an instance",
            )?;
            match &record.material {
                PhysicalMaterial::Pending { reason } => text(reason, 1024)?,
                PhysicalMaterial::Resolved {
                    name,
                    material_object_sha256,
                    ..
                } => {
                    text(name, 128)?;
                    hex(material_object_sha256, 64)?;
                }
            }
            match &record.query {
                QueryFacts::Pending { reason } => text(reason, 1024)?,
                QueryFacts::Resolved { layer, tag, .. } => {
                    require(*layer < 32, "source layer must be in0..32")?;
                    text(tag, 128)?;
                }
            }
            match record.geometry {
                GeometryRange::Box { index } => {
                    require(
                        record.source_kind == ColliderKind::Box,
                        "MeshCollider cannot bind a native box",
                    )?;
                    let slot = box_records
                        .get_mut(index)
                        .ok_or("native box index out of bounds")?;
                    require(*slot == usize::MAX, "overlapping native box binding")?;
                    *slot = ordinal;
                }
                GeometryRange::Triangles {
                    range: [start, end],
                } => {
                    require(
                        start < end && end <= triangle_records.len(),
                        "invalid native triangle range",
                    )?;
                    require(
                        record.source_kind != ColliderKind::Box || end - start == 12,
                        "a triangulated BoxCollider must bind exactly12triangles",
                    )?;
                    for slot in &mut triangle_records[start..end] {
                        require(*slot == usize::MAX, "overlapping native triangle binding")?;
                        *slot = ordinal;
                    }
                }
            }
        }
        require(
            !box_records.contains(&usize::MAX) && !triangle_records.contains(&usize::MAX),
            "incomplete native collider coverage",
        )?;
        drop(identities);
        binding.map.shrink_to_fit();
        binding.sdk_revision.shrink_to_fit();
        binding.scene_sha256.shrink_to_fit();
        for record in &mut colliders {
            record.instance_id.shrink_to_fit();
            record.collider_object_sha256.shrink_to_fit();
            record.source_collider = compact_id(&record.source_collider)?;
            match &mut record.material {
                PhysicalMaterial::Pending { reason } => reason.shrink_to_fit(),
                PhysicalMaterial::Resolved {
                    name,
                    source_material,
                    material_object_sha256,
                } => {
                    name.shrink_to_fit();
                    *source_material = compact_id(source_material)?;
                    material_object_sha256.shrink_to_fit();
                }
            }
            match &mut record.query {
                QueryFacts::Pending { reason } => reason.shrink_to_fit(),
                QueryFacts::Resolved { tag, .. } => tag.shrink_to_fit(),
            }
        }
        colliders.shrink_to_fit();
        let result = Self {
            format: FORMAT,
            schema: SCHEMA,
            binding,
            colliders,
            box_records,
            triangle_records,
        };
        serde_json::to_writer(BudgetWriter::default(), &result).map_err(text_error)?;
        Ok(result)
    }
    pub fn binding(&self) -> &SceneBinding {
        &self.binding
    }
    pub fn colliders(&self) -> &[ColliderRecord] {
        &self.colliders
    }
    pub fn box_record(&self, index: usize) -> Option<&ColliderRecord> {
        self.box_records.get(index).map(|&id| &self.colliders[id])
    }
    pub fn triangle_record(&self, index: usize) -> Option<&ColliderRecord> {
        self.triangle_records
            .get(index)
            .map(|&id| &self.colliders[id])
    }
    pub fn validate_binding(&self, expected: &SceneBinding) -> Result<()> {
        require(
            self.binding == *expected,
            "physical surfaces belong to different scene bytes",
        )
    }
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        require(
            bytes.len() <= MAX_JSON_BYTES,
            "collision surface JSON exceeds8MiB",
        )?;
        let wire: Wire = serde_json::from_slice(bytes).map_err(text_error)?;
        require(
            wire.format == FORMAT && wire.schema == SCHEMA,
            "unsupported collision surface format/schema",
        )?;
        Self::new(wire.binding.try_into()?, wire.colliders)
    }
    pub fn to_json(&self) -> Result<Vec<u8>> {
        // new() already bounded this immutable serialization; retain the guard
        // here too so future format changes cannot bypass the byte budget.
        let mut writer = VecWriter(Vec::new());
        serde_json::to_writer(&mut writer, self).map_err(text_error)?;
        Ok(writer.0)
    }
}

fn bounded_records<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Vec<ColliderRecord>, D::Error> {
    struct Records(PhantomData<ColliderRecord>);
    impl<'de> Visitor<'de> for Records {
        type Value = Vec<ColliderRecord>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most{MAX_COLLIDERS}colliders")
        }
        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            if seq.size_hint().is_some_and(|size| size > MAX_COLLIDERS) {
                return Err(A::Error::custom("collider record budget exceeded"));
            }
            let mut records = Vec::new();
            while records.len() < MAX_COLLIDERS {
                let Some(record) = seq.next_element()? else {
                    return Ok(records);
                };
                if records.len() == records.capacity() {
                    records
                        .try_reserve_exact(
                            records.capacity().max(4).min(MAX_COLLIDERS - records.len()),
                        )
                        .map_err(A::Error::custom)?;
                }
                records.push(record);
            }
            if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(A::Error::custom("collider record budget exceeded"));
            }
            Ok(records)
        }
    }
    deserializer.deserialize_seq(Records(PhantomData))
}

#[derive(Default)]
struct BudgetWriter {
    written: usize,
}
impl io::Write for BudgetWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_JSON_BYTES - self.written {
            return Err(io::Error::other("collision surface JSON exceeds8MiB"));
        }
        self.written += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
struct VecWriter(Vec<u8>);
impl io::Write for VecWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_JSON_BYTES - self.0.len() {
            return Err(io::Error::other("collision surface JSON exceeds8MiB"));
        }
        if bytes.len() > self.0.capacity() - self.0.len() {
            let extra = bytes
                .len()
                .max(self.0.capacity().max(4096))
                .min(MAX_JSON_BYTES - self.0.len());
            self.0.try_reserve_exact(extra).map_err(io::Error::other)?;
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn require(valid: bool, message: &str) -> Result<()> {
    valid.then_some(()).ok_or_else(|| message.into())
}
fn text(value: &str, max: usize) -> Result<()> {
    require(
        !value.is_empty() && value.len() <= max && !value.chars().any(char::is_control),
        "invalid physical surface text",
    )
}
fn hex(value: &str, length: usize) -> Result<()> {
    require(
        value.len() == length
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "invalid lowercase source hash",
    )
}
fn text_error(error: impl fmt::Display) -> String {
    error.to_string()
}

fn compact_id(id: &SourceObjectId) -> Result<SourceObjectId> {
    let origin = match id.origin() {
        SourceOrigin::Original => SourceOrigin::Original,
        SourceOrigin::Workshop { published_file_id } => SourceOrigin::Workshop {
            published_file_id: published_file_id.to_string(),
        },
        SourceOrigin::EditorProject { guid } => SourceOrigin::EditorProject {
            guid: guid.to_string(),
        },
    };
    SourceObjectId::new(
        origin,
        id.source_sha256().to_string(),
        id.serialized_file().to_string(),
        id.path_id(),
    )
    .map_err(text_error)
}

#[cfg(test)]
mod tests;
