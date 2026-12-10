//! Neutral source identities and authored texture bindings, independent of rendering.
//! Registry membership records an identity, not decoded data or GPU readiness.

mod codec;
pub mod resources;
pub mod scene;
pub mod semantics;
pub mod vertices;

use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, error::Error, fmt, io::Write};

pub const SCHEMA: u32 = 1;
pub const MAX_BINDINGS: usize = 256;
pub const MAX_REGISTERED_TEXTURES: usize = 4096;
pub const MAX_JSON_BYTES: usize = 1024 * 1024;

#[derive(Debug)]
pub struct MaterialError(String);

impl fmt::Display for MaterialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl Error for MaterialError {}
impl From<serde_json::Error> for MaterialError {
    fn from(error: serde_json::Error) -> Self {
        Self(error.to_string())
    }
}
pub type MaterialResult<T> = Result<T, MaterialError>;

fn require(valid: bool, message: &str) -> MaterialResult<()> {
    valid
        .then_some(())
        .ok_or_else(|| MaterialError(message.into()))
}
fn lowercase_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn no_controls(value: &str) -> bool {
    !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", try_from = "SourceOriginWire")]
pub enum SourceOrigin {
    Original,
    Workshop { published_file_id: String },
    EditorProject { guid: String },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum SourceOriginWire {
    Original {},
    Workshop { published_file_id: String },
    EditorProject { guid: String },
}
impl SourceOrigin {
    fn validate(&self) -> MaterialResult<()> {
        match self {
            Self::Original => Ok(()),
            Self::Workshop { published_file_id } => require(
                published_file_id
                    .parse::<u64>()
                    .is_ok_and(|id| id != 0 && id.to_string() == *published_file_id),
                "published_file_id must be a nonzero canonical u64 decimal string",
            ),
            Self::EditorProject { guid } => require(
                lowercase_hex(guid, 32),
                "project GUID must be 32 lowercase hex digits",
            ),
        }
    }
}
impl TryFrom<SourceOriginWire> for SourceOrigin {
    type Error = MaterialError;
    fn try_from(wire: SourceOriginWire) -> MaterialResult<Self> {
        let origin = match wire {
            SourceOriginWire::Original {} => Self::Original,
            SourceOriginWire::Workshop { published_file_id } => {
                Self::Workshop { published_file_id }
            }
            SourceOriginWire::EditorProject { guid } => Self::EditorProject { guid },
        };
        origin.validate()?;
        Ok(origin)
    }
}

/// Hash identifies the exact owning-container bytes, never a guessed dependency.
/// `serialized_file` is a case-preserving logical path within that container.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "SourceObjectIdWire")]
pub struct SourceObjectId {
    origin: SourceOrigin,
    source_sha256: String,
    serialized_file: String,
    #[serde(serialize_with = "serialize_path_id")]
    path_id: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceObjectIdWire {
    origin: SourceOrigin,
    source_sha256: String,
    serialized_file: String,
    path_id: String,
}
fn serialize_path_id<S: serde::Serializer>(id: &i64, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&id.to_string())
}
impl TryFrom<SourceObjectIdWire> for SourceObjectId {
    type Error = MaterialError;
    fn try_from(wire: SourceObjectIdWire) -> MaterialResult<Self> {
        let path_id = wire
            .path_id
            .parse::<i64>()
            .map_err(|_| MaterialError("invalid i64 path_id string".into()))?;
        require(
            path_id.to_string() == wire.path_id,
            "path_id must be a canonical decimal string",
        )?;
        Self::new(
            wire.origin,
            wire.source_sha256,
            wire.serialized_file,
            path_id,
        )
    }
}
impl SourceObjectId {
    pub fn new(
        origin: SourceOrigin,
        source_sha256: String,
        serialized_file: String,
        path_id: i64,
    ) -> MaterialResult<Self> {
        origin.validate()?;
        require(
            lowercase_hex(&source_sha256, 64),
            "source_sha256 must be 64 lowercase hex digits",
        )?;
        require(
            serialized_file.len() <= 1024
                && no_controls(&serialized_file)
                && !serialized_file.contains(['\\', ':'])
                && serialized_file
                    .split('/')
                    .all(|part| !matches!(part, "" | "." | "..")),
            "serialized_file must be a logical relative path of at most 1024 bytes",
        )?;
        require(path_id != 0, "path_id must be nonzero")?;
        Ok(Self {
            origin,
            source_sha256,
            serialized_file,
            path_id,
        })
    }
    pub fn origin(&self) -> &SourceOrigin {
        &self.origin
    }
    pub fn source_sha256(&self) -> &str {
        &self.source_sha256
    }
    pub fn serialized_file(&self) -> &str {
        &self.serialized_file
    }
    pub fn path_id(&self) -> i64 {
        self.path_id
    }

    /// Versioned tuple of five byte-length-prefixed fields; independent of cwd.
    pub fn canonical_key(&self) -> String {
        let (kind, origin_id) = match &self.origin {
            SourceOrigin::Original => ("original", ""),
            SourceOrigin::Workshop { published_file_id } => {
                ("workshop", published_file_id.as_str())
            }
            SourceOrigin::EditorProject { guid } => ("editor_project", guid.as_str()),
        };
        let mut key = String::from("source-object:1:");
        for field in [
            kind,
            origin_id,
            &self.source_sha256,
            &self.serialized_file,
            &self.path_id.to_string(),
        ] {
            key.push_str(&format!("{}:{field}", field.len()));
        }
        key
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "UvTransformWire")]
pub struct UvTransform {
    scale: [f32; 2],
    offset: [f32; 2],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UvTransformWire {
    scale: [f32; 2],
    offset: [f32; 2],
}
impl TryFrom<UvTransformWire> for UvTransform {
    type Error = MaterialError;
    fn try_from(wire: UvTransformWire) -> MaterialResult<Self> {
        Self::new(wire.scale, wire.offset)
    }
}
impl UvTransform {
    pub fn new(scale: [f32; 2], offset: [f32; 2]) -> MaterialResult<Self> {
        require(
            scale.iter().chain(offset.iter()).all(|v| v.is_finite()),
            "UV scale and offset must be finite",
        )?;
        // Signed zero has identical UV meaning; normalize it for canonical bytes.
        let normalize = |v| if v == 0.0 { 0.0 } else { v };
        Ok(Self {
            scale: scale.map(normalize),
            offset: offset.map(normalize),
        })
    }
    pub fn scale(&self) -> [f32; 2] {
        self.scale
    }
    pub fn offset(&self) -> [f32; 2] {
        self.offset
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", try_from = "TextureRefWire")]
pub enum TextureRef {
    Null,
    Resolved {
        key: SourceObjectId,
    },
    /// `None` means the owning external container is not known yet.
    Pending {
        requested: Option<SourceObjectId>,
        reason: String,
    },
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum TextureRefWire {
    Null {},
    Resolved {
        key: SourceObjectId,
    },
    Pending {
        requested: Option<SourceObjectId>,
        reason: String,
    },
}
impl TextureRef {
    fn validate(&self) -> MaterialResult<()> {
        if let Self::Pending { reason, .. } = self {
            require(
                !reason.trim().is_empty() && reason.len() <= 1024,
                "pending reason must be nonblank and at most 1024 bytes",
            )?;
        }
        Ok(())
    }
}
impl TryFrom<TextureRefWire> for TextureRef {
    type Error = MaterialError;
    fn try_from(wire: TextureRefWire) -> MaterialResult<Self> {
        let reference = match wire {
            TextureRefWire::Null {} => Self::Null,
            TextureRefWire::Resolved { key } => Self::Resolved { key },
            TextureRefWire::Pending { requested, reason } => Self::Pending { requested, reason },
        };
        reference.validate()?;
        Ok(reference)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "TextureBindingWire")]
pub struct TextureBinding {
    source_slot: u32,
    property: String,
    texture: TextureRef,
    uv: UvTransform,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextureBindingWire {
    source_slot: u32,
    property: String,
    texture: TextureRef,
    uv: UvTransform,
}
impl TryFrom<TextureBindingWire> for TextureBinding {
    type Error = MaterialError;
    fn try_from(wire: TextureBindingWire) -> MaterialResult<Self> {
        Self::new(wire.source_slot, wire.property, wire.texture, wire.uv)
    }
}
impl TextureBinding {
    pub fn new(
        source_slot: u32,
        property: String,
        texture: TextureRef,
        uv: UvTransform,
    ) -> MaterialResult<Self> {
        require(source_slot <= 65535, "source_slot exceeds 65535")?;
        require(
            !property.is_empty() && property.len() <= 256 && no_controls(&property),
            "property must be 1..256 bytes without controls",
        )?;
        texture.validate()?;
        Ok(Self {
            source_slot,
            property,
            texture,
            uv,
        })
    }
    pub fn source_slot(&self) -> u32 {
        self.source_slot
    }
    pub fn property(&self) -> &str {
        &self.property
    }
    pub fn texture(&self) -> &TextureRef {
        &self.texture
    }
    pub fn uv(&self) -> UvTransform {
        self.uv
    }
}

/// Construction and parsing require a bounded identity registry. No public
/// Deserialize implementation can bypass cross-reference or schema validation.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MaterialBindings {
    schema: u32,
    source_material: SourceObjectId,
    bindings: Vec<TextureBinding>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MaterialBindingsWire {
    schema: u32,
    source_material: SourceObjectId,
    bindings: Vec<TextureBinding>,
}
impl MaterialBindings {
    pub fn new(
        source_material: SourceObjectId,
        bindings: Vec<TextureBinding>,
        registry: &BTreeSet<SourceObjectId>,
    ) -> MaterialResult<Self> {
        let material = Self {
            schema: SCHEMA,
            source_material,
            bindings,
        };
        material.validate(registry)?;
        Ok(material)
    }
    pub fn schema(&self) -> u32 {
        self.schema
    }
    pub fn source_material(&self) -> &SourceObjectId {
        &self.source_material
    }
    pub fn bindings(&self) -> &[TextureBinding] {
        &self.bindings
    }

    pub fn validate(&self, registry: &BTreeSet<SourceObjectId>) -> MaterialResult<()> {
        require(
            self.schema == SCHEMA,
            "unsupported material bindings schema",
        )?;
        require(
            registry.len() <= MAX_REGISTERED_TEXTURES,
            "texture registry exceeds 4096 entries",
        )?;
        require(
            self.bindings.len() <= MAX_BINDINGS,
            "material exceeds 256 bindings",
        )?;
        let mut slots = BTreeSet::new();
        for binding in &self.bindings {
            require(slots.insert(binding.source_slot), "duplicate source_slot")?;
            binding.texture.validate()?;
            if let TextureRef::Resolved { key } = &binding.texture {
                require(
                    registry.contains(key),
                    "resolved texture identity is absent from registry",
                )?;
            }
        }
        Ok(())
    }
    pub fn from_json(bytes: &[u8], registry: &BTreeSet<SourceObjectId>) -> MaterialResult<Self> {
        require(bytes.len() <= MAX_JSON_BYTES, "material JSON exceeds 1 MiB")?;
        let wire: MaterialBindingsWire = serde_json::from_slice(bytes)?;
        require(
            wire.schema == SCHEMA,
            "unsupported material bindings schema",
        )?;
        Self::new(wire.source_material, wire.bindings, registry)
    }
    pub fn to_canonical_json(
        &self,
        registry: &BTreeSet<SourceObjectId>,
    ) -> MaterialResult<Vec<u8>> {
        self.validate(registry)?;
        #[derive(Serialize)]
        struct Canonical<'a> {
            schema: u32,
            source_material: &'a SourceObjectId,
            bindings: Vec<&'a TextureBinding>,
        }
        let mut bindings: Vec<_> = self.bindings.iter().collect();
        bindings.sort_unstable_by_key(|binding| binding.source_slot);
        let mut output = BoundedJson(Vec::new());
        serde_json::to_writer(
            &mut output,
            &Canonical {
                schema: self.schema,
                source_material: &self.source_material,
                bindings,
            },
        )?;
        Ok(output.0)
    }
}
struct BoundedJson(Vec<u8>);
impl Write for BoundedJson {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_JSON_BYTES - self.0.len() {
            return Err(std::io::Error::other(
                "canonical material JSON exceeds 1 MiB",
            ));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn id(path_id: i64) -> SourceObjectId {
        SourceObjectId::new(
            SourceOrigin::Original,
            "ab".repeat(32),
            "Scene/Shared.assets".into(),
            path_id,
        )
        .unwrap()
    }
    fn uv() -> UvTransform {
        UvTransform::new([1.0, 1.0], [0.0, 0.0]).unwrap()
    }
    fn binding(slot: u32, texture: TextureRef) -> TextureBinding {
        TextureBinding::new(slot, "_MainTex".into(), texture, uv()).unwrap()
    }
    fn material(
        bindings: Vec<TextureBinding>,
        registry: &BTreeSet<SourceObjectId>,
    ) -> MaterialBindings {
        MaterialBindings::new(id(1), bindings, registry).unwrap()
    }
    fn identity_value() -> Value {
        serde_json::to_value(id(1)).unwrap()
    }
    fn assert_bad_identity(field: &str, value: Value) {
        let mut wire = identity_value();
        wire[field] = value;
        assert!(serde_json::from_value::<SourceObjectId>(wire).is_err());
    }

    #[test]
    fn decimal_identity_preserves_all_i64_and_u64_bits() {
        for path_id in [
            i64::MIN,
            -9_007_199_254_740_993,
            -1,
            1,
            9_007_199_254_740_993,
            i64::MAX,
        ] {
            let source = id(path_id);
            let bytes = serde_json::to_vec(&source).unwrap();
            let wire: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(wire["path_id"], path_id.to_string());
            assert_eq!(
                serde_json::from_slice::<SourceObjectId>(&bytes).unwrap(),
                source
            );
            assert_eq!(source.path_id(), path_id);
        }
        for published_file_id in ["1", "9007199254740993", "18446744073709551615"] {
            let origin = SourceOrigin::Workshop {
                published_file_id: published_file_id.into(),
            };
            let source =
                SourceObjectId::new(origin, "01".repeat(32), "Shared.assets".into(), i64::MIN)
                    .unwrap();
            let wire = serde_json::to_vec(&source).unwrap();
            assert_eq!(
                serde_json::from_slice::<SourceObjectId>(&wire).unwrap(),
                source
            );
        }
    }

    #[test]
    fn malformed_decimal_strings_and_json_numbers_are_rejected() {
        for value in [
            "",
            "0",
            "-0",
            "+1",
            "01",
            "-01",
            "1.0",
            "1e2",
            " 1",
            "1 ",
            "9223372036854775808",
            "-9223372036854775809",
        ] {
            assert_bad_identity("path_id", json!(value));
        }
        assert_bad_identity("path_id", json!(i64::MAX));
        assert_bad_identity("path_id", json!(null));
        assert!(
            SourceObjectId::new(
                SourceOrigin::Original,
                "ab".repeat(32),
                "Shared.assets".into(),
                0
            )
            .is_err()
        );
        for value in [
            "",
            "0",
            "-1",
            "+1",
            "01",
            "1.0",
            "1e2",
            " 1",
            "18446744073709551616",
        ] {
            assert_bad_identity(
                "origin",
                json!({"kind":"workshop", "published_file_id":value}),
            );
        }
        assert_bad_identity(
            "origin",
            json!({"kind":"workshop", "published_file_id":u64::MAX}),
        );
    }

    #[test]
    fn origins_hashes_and_logical_paths_validate_without_filesystem() {
        let origin = SourceOrigin::EditorProject {
            guid: "0123456789abcdef".repeat(2),
        };
        assert!(
            SourceObjectId::new(origin, "ab".repeat(32), "Scene/CaSe.assets".into(), 1).is_ok()
        );
        for guid in ["A".repeat(32), "a".repeat(31), "g".repeat(32), "".into()] {
            assert_bad_identity("origin", json!({"kind":"editor_project", "guid":guid}));
        }
        assert_bad_identity("origin", json!({"kind":"unknown"}));
        for hash in ["AB".repeat(32), "ab".repeat(31), "gg".repeat(32), "".into()] {
            assert_bad_identity("source_sha256", json!(hash));
        }
        for path in [
            "", "/root", "a/", "a//b", ".", "..", "./a", "a/../b", "a/./b", "C:/a", "a\\b", "a:b",
            "a\nb", "a\u{7f}b",
        ] {
            assert_bad_identity("serialized_file", json!(path));
        }
        assert_bad_identity("serialized_file", json!("a".repeat(1025)));
        let source =
            SourceObjectId::new(SourceOrigin::Original, "ab".repeat(32), "a".repeat(1024), 1)
                .unwrap();
        assert_eq!(source.serialized_file().len(), 1024);
        assert_eq!(source.source_sha256(), "ab".repeat(32));
        assert_eq!(source.origin(), &SourceOrigin::Original);
    }

    #[test]
    fn source_keys_separate_origin_hash_path_case_and_path_id() {
        let mut variants = vec![id(1), id(-1)];
        for (origin, hash, path) in [
            (
                SourceOrigin::Workshop {
                    published_file_id: "1".into(),
                },
                "ab".repeat(32),
                "Scene/Shared.assets",
            ),
            (
                SourceOrigin::EditorProject {
                    guid: "ab".repeat(16),
                },
                "ab".repeat(32),
                "Scene/Shared.assets",
            ),
            (
                SourceOrigin::Original,
                "cd".repeat(32),
                "Scene/Shared.assets",
            ),
            (
                SourceOrigin::Original,
                "ab".repeat(32),
                "scene/shared.assets",
            ),
            (
                SourceOrigin::Original,
                "ab".repeat(32),
                "Scene/Shared.assets2",
            ),
        ] {
            variants.push(SourceObjectId::new(origin, hash, path.into(), 1).unwrap());
        }
        let keys: BTreeSet<_> = variants.iter().map(SourceObjectId::canonical_key).collect();
        assert_eq!(keys.len(), variants.len());
        assert!(
            id(1)
                .canonical_key()
                .starts_with("source-object:1:8:original0:64:")
        );
        assert_eq!(id(1).canonical_key(), id(1).clone().canonical_key());
    }

    #[test]
    fn null_pending_and_resolved_keep_authored_information() {
        let registry = BTreeSet::from([id(2)]);
        let references = [
            TextureRef::Null,
            TextureRef::Pending {
                requested: None,
                reason: "external owning container unknown".into(),
            },
            TextureRef::Pending {
                requested: Some(id(3)),
                reason: "texture metadata unavailable".into(),
            },
            TextureRef::Resolved { key: id(2) },
        ];
        let material = material(
            references
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, r)| binding(i as u32, r))
                .collect(),
            &registry,
        );
        let bytes = material.to_canonical_json(&registry).unwrap();
        let parsed = MaterialBindings::from_json(&bytes, &registry).unwrap();
        assert_eq!(parsed, material);
        assert_eq!(parsed.source_material(), &id(1));
        assert_eq!(parsed.schema(), SCHEMA);
        assert_eq!(parsed.bindings()[1].texture(), &references[1]);
        let unknown: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(unknown["bindings"][1]["texture"]["requested"], Value::Null);
        assert!(MaterialBindings::from_json(&bytes, &BTreeSet::new()).is_err());
        assert!(
            MaterialBindings::new(
                id(1),
                vec![binding(0, TextureRef::Resolved { key: id(3) })],
                &registry
            )
            .is_err()
        );
        assert!(parsed.validate(&BTreeSet::new()).is_err());
    }

    #[test]
    fn only_source_slot_is_unique_and_bindings_are_sorted_canonically() {
        let registry = BTreeSet::new();
        let a = material(
            vec![
                binding(65535, TextureRef::Null),
                binding(0, TextureRef::Null),
            ],
            &registry,
        );
        let b = material(
            vec![
                binding(0, TextureRef::Null),
                binding(65535, TextureRef::Null),
            ],
            &registry,
        );
        assert_eq!(a.bindings()[0].property(), a.bindings()[1].property());
        let bytes = a.to_canonical_json(&registry).unwrap();
        assert_eq!(bytes, b.to_canonical_json(&registry).unwrap());
        let parsed = MaterialBindings::from_json(&bytes, &registry).unwrap();
        assert_eq!(parsed.bindings()[0].source_slot(), 0);
        assert_eq!(parsed.bindings()[1].source_slot(), 65535);
        assert_eq!(bytes, parsed.to_canonical_json(&registry).unwrap());
        assert!(
            MaterialBindings::new(
                id(1),
                vec![binding(7, TextureRef::Null), binding(7, TextureRef::Null)],
                &registry
            )
            .is_err()
        );
        assert!(TextureBinding::new(65536, "_Tex".into(), TextureRef::Null, uv()).is_err());
    }

    #[test]
    fn property_and_pending_reason_limits_are_byte_based() {
        for property in [
            "".into(),
            "a\nb".into(),
            "a\0b".into(),
            "a".repeat(257),
            "я".repeat(129),
        ] {
            assert!(TextureBinding::new(0, property, TextureRef::Null, uv()).is_err());
        }
        assert!(TextureBinding::new(0, "я".repeat(128), TextureRef::Null, uv()).is_ok());
        for reason in ["".into(), " \n\t".into(), "a".repeat(1025), "я".repeat(513)] {
            let pending = TextureRef::Pending {
                requested: None,
                reason,
            };
            assert!(TextureBinding::new(0, "_Tex".into(), pending, uv()).is_err());
        }
        let pending = TextureRef::Pending {
            requested: None,
            reason: "я".repeat(512),
        };
        assert!(TextureBinding::new(0, "_Tex".into(), pending, uv()).is_ok());
        assert!(
            serde_json::from_value::<TextureRef>(
                json!({"kind":"pending", "requested":null, "reason":" "})
            )
            .is_err()
        );
    }

    #[test]
    fn uv_accepts_negative_zero_and_tiling_but_rejects_nonfinite_components() {
        let value = UvTransform::new([-2.0, 0.0], [17.5, -12.0]).unwrap();
        assert_eq!(value.scale(), [-2.0, 0.0]);
        assert_eq!(value.offset(), [17.5, -12.0]);
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for component in 0..4 {
                let mut values = [1.0; 4];
                values[component] = invalid;
                assert!(UvTransform::new([values[0], values[1]], [values[2], values[3]]).is_err());
            }
        }
        assert!(
            serde_json::from_str::<UvTransform>(r#"{"scale":[1e100,1],"offset":[0,0]}"#).is_err()
        );
        assert!(
            serde_json::from_str::<UvTransform>(r#"{"scale":[null,1],"offset":[0,0]}"#).is_err()
        );
    }

    #[test]
    fn signed_zero_normalizes_on_construction_and_json_parse() {
        let negative = UvTransform::new([-0.0, -0.0], [-0.0, -0.0]).unwrap();
        let positive = UvTransform::new([0.0, 0.0], [0.0, 0.0]).unwrap();
        for value in negative.scale().into_iter().chain(negative.offset()) {
            assert_eq!(value.to_bits(), 0.0f32.to_bits());
        }
        let parsed: UvTransform =
            serde_json::from_str(r#"{"scale":[-0.0,0],"offset":[0,-0.0]}"#).unwrap();
        assert_eq!(
            serde_json::to_vec(&negative).unwrap(),
            serde_json::to_vec(&positive).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&parsed).unwrap(),
            serde_json::to_vec(&positive).unwrap()
        );
        let registry = BTreeSet::new();
        let with_uv = |uv| {
            material(
                vec![TextureBinding::new(0, "_Tex".into(), TextureRef::Null, uv).unwrap()],
                &registry,
            )
        };
        assert_eq!(
            with_uv(negative).to_canonical_json(&registry).unwrap(),
            with_uv(positive).to_canonical_json(&registry).unwrap()
        );
    }

    #[test]
    fn binding_and_registry_counts_enforce_inclusive_limits() {
        let registry: BTreeSet<_> = (1..=MAX_REGISTERED_TEXTURES as i64).map(id).collect();
        let bindings: Vec<_> = (0..MAX_BINDINGS as u32)
            .map(|i| binding(i, TextureRef::Resolved { key: id(1) }))
            .collect();
        let good = material(bindings.clone(), &registry);
        let bytes = good.to_canonical_json(&registry).unwrap();
        assert!(MaterialBindings::from_json(&bytes, &registry).is_ok());
        let mut too_many = bindings;
        too_many.push(binding(MAX_BINDINGS as u32, TextureRef::Null));
        assert!(MaterialBindings::new(id(1), too_many.clone(), &registry).is_err());
        let wire = json!({"schema":SCHEMA, "source_material":id(1), "bindings":too_many});
        assert!(
            MaterialBindings::from_json(&serde_json::to_vec(&wire).unwrap(), &registry).is_err()
        );
        let mut oversized_registry = registry;
        oversized_registry.insert(id(4097));
        assert!(good.validate(&oversized_registry).is_err());
        assert!(good.to_canonical_json(&oversized_registry).is_err());
        assert!(MaterialBindings::from_json(&bytes, &oversized_registry).is_err());
    }

    #[test]
    fn raw_limit_applies_before_parse_and_canonical_writer_caps_escaped_bytes() {
        let registry = BTreeSet::new();
        let bytes = material(vec![], &registry)
            .to_canonical_json(&registry)
            .unwrap();
        let mut at_limit = bytes.clone();
        at_limit.resize(MAX_JSON_BYTES, b' ');
        assert!(MaterialBindings::from_json(&at_limit, &registry).is_ok());
        at_limit.push(b' ');
        assert!(
            MaterialBindings::from_json(&at_limit, &registry)
                .unwrap_err()
                .to_string()
                .contains("exceeds 1 MiB")
        );
        let invalid = vec![b'x'; MAX_JSON_BYTES + 1];
        assert!(
            MaterialBindings::from_json(&invalid, &registry)
                .unwrap_err()
                .to_string()
                .contains("exceeds 1 MiB")
        );
        let bindings = (0..MAX_BINDINGS as u32)
            .map(|i| {
                binding(
                    i,
                    TextureRef::Pending {
                        requested: None,
                        reason: "\0".repeat(1024),
                    },
                )
            })
            .collect();
        let oversized = material(bindings, &registry);
        assert!(
            oversized
                .to_canonical_json(&registry)
                .unwrap_err()
                .to_string()
                .contains("exceeds 1 MiB")
        );
        let mut writer = BoundedJson(Vec::new());
        assert_eq!(
            writer.write(&vec![0; MAX_JSON_BYTES]).unwrap(),
            MAX_JSON_BYTES
        );
        assert!(writer.write(&[1]).is_err());
        assert_eq!(writer.0.len(), MAX_JSON_BYTES);
    }

    #[test]
    fn schema_unknown_and_duplicate_json_fields_are_errors_at_every_layer() {
        let registry = BTreeSet::new();
        let original = material(vec![binding(0, TextureRef::Null)], &registry);
        let value = serde_json::to_value(original).unwrap();
        for schema in [json!(0), json!(2), json!(-1), json!("1")] {
            let mut wire = value.clone();
            wire["schema"] = schema;
            assert!(
                MaterialBindings::from_json(&serde_json::to_vec(&wire).unwrap(), &registry)
                    .is_err()
            );
        }
        for pointer in [
            "",
            "/source_material",
            "/source_material/origin",
            "/bindings/0",
            "/bindings/0/texture",
            "/bindings/0/uv",
        ] {
            let mut wire = value.clone();
            wire.pointer_mut(pointer)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert("unknown".into(), json!(true));
            assert!(
                MaterialBindings::from_json(&serde_json::to_vec(&wire).unwrap(), &registry)
                    .is_err(),
                "unknown field at {pointer}"
            );
        }
        let source = serde_json::to_string(&id(1)).unwrap();
        let duplicate_schema =
            format!("{{\"schema\":1,\"schema\":1,\"source_material\":{source},\"bindings\":[]}}");
        assert!(MaterialBindings::from_json(duplicate_schema.as_bytes(), &registry).is_err());
        assert!(MaterialBindings::from_json(b"{}", &registry).is_err());
    }
}
