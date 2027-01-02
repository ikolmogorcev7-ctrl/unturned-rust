//! Exact-byte-bound effective query metadata for one frozen native context.
//!
//! This companion does not promote authored C1 facts into runtime truth. Its
//! producer must supply each effective query explicitly, based on a validated
//! witness and the declared context. The first context means settled ordinary
//! Object initialization, all selected objects active and conditions satisfied,
//! intact rubble (255 and positive health), no editor/holiday/external Rigidbody
//! or later mutations. These are native scene assumptions, not a general Unity
//! runtime or PhysX equivalence proof. Terrain evidence is supplied by the source
//! auditor; this codec validates its shape and binding, not its authenticity.

use super::{
    BindingWire, ColliderKind, ColliderRecord, CollisionSurfaces, GeometryRange, MAX_COLLIDERS,
    SceneBinding, compact_id, hex, require, text, text_error,
};
use crate::cache::materials::SourceObjectId;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{Error, SeqAccess, Visitor},
};
use sha2::{Digest, Sha256};
use std::{fmt, io};

pub const FORMAT: &str = "native-effective-surfaces";
pub const SCHEMA: u32 = 1;
pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
pub const BLOCK_MASK: u32 = 0x1c39_c000;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeContext {
    SettledStaticIntact,
}

/// Supported only when the producer proved no attached Rigidbody in this context.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HitTransform {
    ColliderOwner,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MaterialRoute {
    SharedCollider,
    TerrainAtQueryFeet,
}

/// Assets remain independent of engine types. The adapter translates this enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrianglePolicy {
    Ignore,
    TwoSided,
    FrontFaceOnly,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveQuery {
    pub layer: u8,
    #[serde(deserialize_with = "bounded_text::<_, 128>")]
    pub tag: String,
    pub enabled: bool,
    pub active: bool,
    pub trigger: bool,
    pub hit_transform: HitTransform,
}
impl EffectiveQuery {
    pub fn included(&self) -> bool {
        self.layer < 32
            && self.enabled
            && self.active
            && !self.trigger
            && BLOCK_MASK & (1_u32 << self.layer) != 0
    }
    pub fn material_route(&self) -> MaterialRoute {
        if self.tag == "Ground" {
            MaterialRoute::TerrainAtQueryFeet
        } else {
            MaterialRoute::SharedCollider
        }
    }
    fn validate(&self) -> Result<()> {
        require(self.layer < 32, "effective layer must be in0..32")?;
        text(&self.tag, 128)
    }
}

/// The identity is copied from C1; effective flags are always an explicit input.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveRecord {
    #[serde(deserialize_with = "bounded_text::<_, 1024>")]
    instance_id: String,
    source_collider: SourceObjectId,
    #[serde(deserialize_with = "bounded_text::<_, 64>")]
    collider_object_sha256: String,
    source_kind: ColliderKind,
    geometry: GeometryRange,
    query: EffectiveQuery,
}
impl EffectiveRecord {
    pub fn from_collision(source: &ColliderRecord, query: EffectiveQuery) -> Result<Self> {
        // Check before cloning public ColliderRecord strings or source IDs.
        text(&source.instance_id, 1024)?;
        hex(&source.collider_object_sha256, 64)?;
        query.validate()?;
        Ok(Self {
            instance_id: source.instance_id.clone(),
            source_collider: compact_id(&source.source_collider)?,
            collider_object_sha256: source.collider_object_sha256.clone(),
            source_kind: source.source_kind,
            geometry: source.geometry.clone(),
            query,
        })
    }
    pub fn instance_id(&self) -> &str {
        &self.instance_id
    }
    pub fn source_collider(&self) -> &SourceObjectId {
        &self.source_collider
    }
    pub fn collider_object_sha256(&self) -> &str {
        &self.collider_object_sha256
    }
    pub fn source_kind(&self) -> ColliderKind {
        self.source_kind
    }
    pub fn geometry(&self) -> &GeometryRange {
        &self.geometry
    }
    pub fn query(&self) -> &EffectiveQuery {
        &self.query
    }
    pub fn included(&self) -> bool {
        self.query.included()
    }
    pub fn material_route(&self) -> MaterialRoute {
        self.query.material_route()
    }
    fn validate_against(&self, source: &ColliderRecord) -> Result<()> {
        self.query.validate()?;
        require(
            self.instance_id == source.instance_id
                && self.source_collider == source.source_collider
                && self.collider_object_sha256 == source.collider_object_sha256
                && self.source_kind == source.source_kind
                && self.geometry == source.geometry,
            "effective record does not exactly match ordered C1 identity/geometry",
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainEvidence {
    #[serde(deserialize_with = "bounded_text::<_, 1024>")]
    pub sdk_path: String,
    #[serde(deserialize_with = "bounded_text::<_, 64>")]
    pub sdk_sha256: String,
    pub query: EffectiveQuery,
}
impl TerrainEvidence {
    fn validate(&self) -> Result<()> {
        text(&self.sdk_path, 1024)?;
        require(
            !self.sdk_path.contains('\\')
                && !self.sdk_path.contains(':')
                && self
                    .sdk_path
                    .split('/')
                    .all(|part| !part.is_empty() && part != "." && part != ".."),
            "terrain SDK path must be canonical and relative",
        )?;
        hex(&self.sdk_sha256, 64)?;
        self.query.validate()?;
        require(self.query.tag == "Ground", "terrain hit tag must be Ground")
    }
    pub fn included(&self) -> bool {
        self.query.included()
    }
}

/// All geometry mappings are borrowed from the owned, validated C1 companion.
/// Construction/load completes every join before any indexed query is exposed.
#[derive(Clone, Debug, Serialize)]
pub struct EffectiveSurfaces {
    format: &'static str,
    schema: u32,
    binding: SceneBinding,
    collision_sha256: String,
    witness_sha256: String,
    context: RuntimeContext,
    records: Vec<EffectiveRecord>,
    terrain: TerrainEvidence,
    #[serde(skip)]
    collision: CollisionSurfaces,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    #[serde(deserialize_with = "bounded_text::<_, 64>")]
    format: String,
    schema: u32,
    binding: BindingWire,
    #[serde(deserialize_with = "bounded_text::<_, 64>")]
    collision_sha256: String,
    #[serde(deserialize_with = "bounded_text::<_, 64>")]
    witness_sha256: String,
    context: RuntimeContext,
    #[serde(deserialize_with = "bounded_records")]
    records: Vec<EffectiveRecord>,
    terrain: TerrainEvidence,
}

impl EffectiveSurfaces {
    pub fn new(
        collision_bytes: &[u8],
        witness_sha256: String,
        context: RuntimeContext,
        records: Vec<EffectiveRecord>,
        terrain: TerrainEvidence,
    ) -> Result<Self> {
        require(
            records.len() <= MAX_COLLIDERS,
            "effective record budget exceeded",
        )?;
        hex(&witness_sha256, 64)?;
        terrain.validate()?;
        // The parsed C1 and fingerprint come from precisely the same input slice.
        let collision = CollisionSurfaces::from_json(collision_bytes)?;
        require(
            records.len() == collision.colliders().len(),
            "effective record count does not match C1",
        )?;
        for (effective, source) in records.iter().zip(collision.colliders()) {
            effective.validate_against(source)?;
        }
        let result = Self {
            format: FORMAT,
            schema: SCHEMA,
            binding: collision.binding().clone(),
            collision_sha256: format!("{:x}", Sha256::digest(collision_bytes)),
            witness_sha256,
            context,
            records,
            terrain,
            collision,
        };
        serde_json::to_writer(BudgetWriter::default(), &result).map_err(text_error)?;
        Ok(result)
    }
    pub fn from_json(
        bytes: &[u8],
        collision_bytes: &[u8],
        expected_context: RuntimeContext,
    ) -> Result<Self> {
        require(bytes.len() <= MAX_JSON_BYTES, "effective JSON exceeds8MiB")?;
        let wire: Wire = serde_json::from_slice(bytes).map_err(text_error)?;
        require(
            wire.format == FORMAT && wire.schema == SCHEMA,
            "unsupported effective format/schema",
        )?;
        require(
            wire.context == expected_context,
            "effective context mismatch",
        )?;
        hex(&wire.collision_sha256, 64)?;
        require(
            collision_bytes.len() <= super::MAX_JSON_BYTES,
            "collision surface JSON exceeds8MiB",
        )?;
        require(
            wire.collision_sha256 == format!("{:x}", Sha256::digest(collision_bytes)),
            "effective companion belongs to different collision bytes",
        )?;
        let expected_binding: SceneBinding = wire.binding.try_into()?;
        let result = Self::new(
            collision_bytes,
            wire.witness_sha256,
            wire.context,
            wire.records,
            wire.terrain,
        )?;
        result.collision.validate_binding(&expected_binding)?;
        Ok(result)
    }
    pub fn to_json(&self) -> Result<Vec<u8>> {
        let mut writer = VecWriter(Vec::new());
        serde_json::to_writer(&mut writer, self).map_err(text_error)?;
        Ok(writer.0)
    }
    pub fn binding(&self) -> &SceneBinding {
        &self.binding
    }
    pub fn context(&self) -> RuntimeContext {
        self.context
    }
    pub fn collision(&self) -> &CollisionSurfaces {
        &self.collision
    }
    pub fn collision_sha256(&self) -> &str {
        &self.collision_sha256
    }
    pub fn witness_sha256(&self) -> &str {
        &self.witness_sha256
    }
    pub fn records(&self) -> &[EffectiveRecord] {
        &self.records
    }
    pub fn terrain(&self) -> &TerrainEvidence {
        &self.terrain
    }
    pub fn for_box(&self, index: usize) -> Option<&EffectiveRecord> {
        self.collision
            .box_records
            .get(index)
            .map(|&id| &self.records[id])
    }
    pub fn for_triangle(&self, index: usize) -> Option<&EffectiveRecord> {
        self.collision
            .triangle_records
            .get(index)
            .map(|&id| &self.records[id])
    }
    pub fn box_included(&self, index: usize) -> Option<bool> {
        self.for_box(index).map(EffectiveRecord::included)
    }
    pub fn triangle_policy(&self, index: usize) -> Option<TrianglePolicy> {
        self.for_triangle(index).map(|record| {
            if !record.included() {
                TrianglePolicy::Ignore
            } else {
                match record.source_kind {
                    ColliderKind::Box => TrianglePolicy::TwoSided,
                    ColliderKind::Mesh => TrianglePolicy::FrontFaceOnly,
                }
            }
        })
    }
}

fn bounded_text<'de, D: Deserializer<'de>, const MAX: usize>(
    deserializer: D,
) -> std::result::Result<String, D::Error> {
    struct Text<const MAX: usize>;
    impl<const MAX: usize> Visitor<'_> for Text<MAX> {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "text of at most{MAX}bytes")
        }
        fn visit_str<E: Error>(self, value: &str) -> std::result::Result<String, E> {
            if value.len() > MAX {
                return Err(E::custom("effective text budget exceeded"));
            }
            Ok(value.to_string())
        }
    }
    deserializer.deserialize_str(Text::<MAX>)
}

fn bounded_records<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Vec<EffectiveRecord>, D::Error> {
    struct Records;
    impl<'de> Visitor<'de> for Records {
        type Value = Vec<EffectiveRecord>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most{MAX_COLLIDERS}effective records")
        }
        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            if seq.size_hint().is_some_and(|size| size > MAX_COLLIDERS) {
                return Err(A::Error::custom("effective record budget exceeded"));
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
                return Err(A::Error::custom("effective record budget exceeded"));
            }
            Ok(records)
        }
    }
    deserializer.deserialize_seq(Records)
}

#[derive(Default)]
struct BudgetWriter {
    written: usize,
}
impl io::Write for BudgetWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_JSON_BYTES - self.written {
            return Err(io::Error::other("effective JSON exceeds8MiB"));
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
            return Err(io::Error::other("effective JSON exceeds8MiB"));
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

#[cfg(test)]
mod tests;
