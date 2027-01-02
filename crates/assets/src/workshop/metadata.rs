//! Narrow, source-backed Workshop metadata. No arbitrary GUID-value scanning.
//! SDK c8f74c4: LevelInfo.cs, AssetReference.cs, MasterBundleConfig.cs,
//! LandscapeMaterialAsset.cs and FoliageObjectInfoAsset.cs. No Unity/CLR execution.
use super::resolve::{GuidReference, ItemReference};
use crate::source::{canonical_guid, safe_relative_reference};
use native_dat::{Dictionary, Value as DatValue};
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

const MAX_INPUT_BYTES: usize = 1024 * 1024;
const MAX_NAME_BYTES: usize = 4096;
const MAX_REFERENCES: usize = 4096;
const MAX_JSON_NODES: usize = 32_768;

#[derive(Debug)]
pub(super) struct Metadata {
    pub kind: &'static str,
    pub guid: Option<String>,
    pub legacy_id: Option<u16>,
    pub asset_type: Option<String>,
    pub required_items: Vec<ItemReference>,
    pub guid_references: Vec<GuidReference>,
    pub file_references: Vec<FileReference>,
    pub version: Option<String>,
    pub diagnostics: Vec<String>,
    pub unresolved: bool,
    pub pending: bool,
    pub facts: BTreeMap<String, Value>,
}

#[derive(Debug)]
pub(super) struct FileReference {
    pub field: String,
    /// Relative to the selected package root, including the config directory.
    pub path: String,
}

impl Metadata {
    fn new(kind: &'static str) -> Self {
        Self {
            kind,
            guid: None,
            legacy_id: None,
            asset_type: None,
            required_items: vec![],
            guid_references: vec![],
            file_references: vec![],
            version: None,
            diagnostics: vec![],
            unresolved: false,
            pending: false,
            facts: BTreeMap::new(),
        }
    }

    fn fail(&mut self, message: impl Into<String>) {
        self.unresolved = true;
        self.diagnostics.push(message.into());
    }
}

pub(super) fn parse_definition(path: &str, bytes: &[u8]) -> Result<Metadata, String> {
    check_input(bytes)?;
    if path.len() > MAX_NAME_BYTES {
        return Err("Metadata path exceeds 4096-byte budget".into());
    }
    let basename = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let is_master = basename.eq_ignore_ascii_case("MasterBundle.dat");
    let text = match std::str::from_utf8(bytes) {
        Ok(text)
            if !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n')) =>
        {
            text.trim_start_matches('\u{feff}')
        }
        _ => {
            let mut metadata = Metadata::new("binary_metadata");
            metadata.pending = true;
            metadata.diagnostics.push(
                "Binary/non-UTF8 metadata is a distinct format; no text/GUID parsing attempted"
                    .into(),
            );
            return Ok(metadata);
        }
    };
    if ["%YAML", "%TAG !u!", "--- !u!"]
        .iter()
        .any(|prefix| text.trim_start().starts_with(prefix))
    {
        let mut metadata = Metadata::new("unity_yaml");
        metadata.pending = true;
        metadata.diagnostics.push(
            "Unity YAML is not SDK DAT metadata; its GUID-looking values are not asset references"
                .into(),
        );
        return Ok(metadata);
    }
    let report = native_dat::parse_report_with_options(
        text,
        native_dat::ParseOptions {
            max_input_bytes: MAX_INPUT_BYTES,
            max_depth: 64,
            max_tokens: 65_536,
            max_nodes: MAX_JSON_NODES,
            max_diagnostics: 64,
        },
    )
    .map_err(|error| error.to_string())?;
    if !report.diagnostics.is_empty() {
        let mut metadata = Metadata::new(if is_master {
            "master_bundle_config"
        } else {
            "definition"
        });
        metadata.unresolved = true;
        metadata.diagnostics = report.diagnostics.iter().map(ToString::to_string).collect();
        metadata.diagnostics.push(
            "Recovered DAT values are not registered as identities/dependencies after parser diagnostics"
                .into(),
        );
        return Ok(metadata);
    }
    let root = &report.document.root;
    if is_master {
        return parse_master_bundle(path, root);
    }
    let mut metadata = Metadata::new("definition");
    let header = match root.get("Metadata") {
        Some(DatValue::Object(header)) => Some(header),
        Some(_) => {
            metadata.fail("Metadata must be an SDK dictionary");
            return Ok(metadata);
        }
        None => None,
    };
    let body = match root.get("Asset") {
        Some(DatValue::Object(body)) => body,
        Some(_) => {
            metadata.fail("Asset must be an SDK dictionary");
            return Ok(metadata);
        }
        None => root,
    };
    if header.is_none() && root.get("GUID").is_none() && body.get("Type").is_none() {
        metadata.kind = "unrecognized_sdk_text";
        metadata.pending = true;
        metadata.diagnostics.push(
            "SDK text has no declared asset GUID/Type; localization or other config is not assigned an asset identity"
                .into(),
        );
        return Ok(metadata);
    }
    let identity = header.unwrap_or(root);
    metadata.guid = match identity.get_str("GUID") {
        Some(raw) => match canonical_guid(raw) {
            Some(guid) => Some(guid),
            None => {
                metadata.fail("Definition GUID is malformed or zero; no identity registered");
                None
            }
        },
        None => {
            metadata
                .fail("Definition has no scalar GUID; read-only inventory does not generate one");
            None
        }
    };
    let type_owner = header.unwrap_or(body);
    match bounded_dat_string(type_owner, "Type")? {
        Some(kind) if !kind.is_empty() => metadata.asset_type = Some(kind.to_owned()),
        _ => metadata.fail("Definition has no scalar Type"),
    }
    if let Some(value) = body.get("ID") {
        metadata.legacy_id = match value.as_str().and_then(|raw| raw.parse::<u16>().ok()) {
            Some(id) => Some(id),
            None => {
                metadata.fail("Definition ID is not a u16 scalar");
                None
            }
        };
    }
    metadata.facts.insert(
        "sdk_layout".into(),
        json!(if header.is_some() {
            "Metadata_and_Asset"
        } else {
            "legacy_root"
        }),
    );
    // These are claims used by other readers, not filesystem targets inferred here.
    for key in [
        "Asset_Bundle_Name",
        "Master_Bundle_Override",
        "Bundle_Override_Path",
        "Bundle_Path_Include_Filename",
        "Exclude_From_Master_Bundle",
    ] {
        if let Some(value) = body.get(key) {
            let value = match value {
                DatValue::Flag => json!(true),
                DatValue::String(value) if value.len() <= MAX_NAME_BYTES => json!(value),
                _ => {
                    metadata.fail(format!("Unsupported/budgeted scalar field {key}"));
                    continue;
                }
            };
            metadata.facts.insert(key.into(), value);
        }
    }
    let type_name = metadata
        .asset_type
        .as_deref()
        .and_then(|kind| kind.split(',').next())
        .unwrap_or_default()
        .trim();
    let fields: &[&str] = match type_name {
        "SDG.Unturned.LandscapeMaterialAsset" => &[
            "Foliage",
            "Christmas_Redirect",
            "Halloween_Redirect",
            "AprilFools_Redirect",
        ],
        "SDG.Framework.Foliage.FoliageObjectInfoAsset" => &["Object"],
        _ => &[],
    };
    for key in fields {
        if let Some(value) = body.get(key) {
            let raw = match value {
                DatValue::String(raw) => Some(raw.as_str()),
                DatValue::Object(dictionary) => dictionary.get_str("GUID"),
                _ => None,
            };
            match raw {
                Some(raw) => add_guid_reference(&mut metadata, key, raw)?,
                None => metadata.fail(format!("Invalid typed GUID reference {key}")),
            }
        }
    }
    metadata.pending = true;
    metadata
        .facts
        .insert("asset_body_field_count".into(), json!(body.len()));
    metadata
        .facts
        .insert("recognized_guid_reference_fields".into(), json!(fields));
    metadata.diagnostics.push(
        "Only listed, source-backed typed GUID references are resolved; other asset fields, bundle/path semantics and runtime support remain pending"
            .into(),
    );
    Ok(metadata)
}

fn parse_master_bundle(path: &str, root: &Dictionary) -> Result<Metadata, String> {
    let mut metadata = Metadata::new("master_bundle_config");
    let normalized = path.replace('\\', "/");
    if let Some(name) = bounded_dat_string(root, "Asset_Bundle_Name")? {
        metadata
            .facts
            .insert("Asset_Bundle_Name".into(), json!(name));
        if safe_relative_reference(name) {
            let name = name.replace('\\', "/");
            let relative = match normalized.rsplit_once('/') {
                Some((directory, _)) => format!("{directory}/{name}"),
                None => name,
            };
            metadata.file_references.push(FileReference {
                field: "Asset_Bundle_Name".into(),
                path: relative,
            });
        } else {
            metadata.fail("Asset_Bundle_Name is rooted/empty or contains parent traversal");
        }
    } else {
        metadata.fail("MasterBundle.dat has no scalar Asset_Bundle_Name");
    }
    match bounded_dat_string(root, "Asset_Prefix")? {
        Some(prefix) if !prefix.is_empty() => {
            metadata.facts.insert("Asset_Prefix".into(), json!(prefix));
        }
        _ => metadata.fail("MasterBundle.dat has no nonempty Asset_Prefix"),
    }
    let (version_key, version) = if root.get("Master_Bundle_Version").is_some() {
        (
            "Master_Bundle_Version",
            root.get_str("Master_Bundle_Version")
                .and_then(|value| value.parse::<i32>().ok()),
        )
    } else if root.get("Asset_Bundle_Version").is_some() {
        (
            "Asset_Bundle_Version",
            root.get_str("Asset_Bundle_Version")
                .and_then(|value| value.parse::<i32>().ok()),
        )
    } else {
        ("sdk_default", Some(2))
    };
    metadata
        .facts
        .insert("version_evidence".into(), json!(version_key));
    match version {
        Some(version @ 2..=6) => {
            metadata.version = Some(version.to_string());
            metadata
                .facts
                .insert("bundle_generation".into(), json!(version));
        }
        _ => metadata.fail("Master bundle generation is invalid; pinned SDK supports 2..6"),
    }
    metadata.pending = true;
    metadata
        .facts
        .insert("config_field_count".into(), json!(root.len()));
    metadata.diagnostics.push(
        "Bundle generation is a format claim, not package version or ownership; unrecognized config fields are not inferred dependency lists"
            .into(),
    );
    Ok(metadata)
}

pub(super) fn parse_map_config(bytes: &[u8]) -> Result<Metadata, String> {
    check_input(bytes)?;
    let mut budget = JsonBudget::default();
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let value = JsonSeed {
        budget: &mut budget,
        depth: 0,
    }
    .deserialize(&mut deserializer)
    .map_err(|error| error.to_string())?;
    deserializer.end().map_err(|error| error.to_string())?;
    let root = value
        .as_object()
        .ok_or("Map Config.json must be an object")?;
    let mut metadata = Metadata::new("map_config");
    if !budget.diagnostics.is_empty() {
        metadata.unresolved = true;
        metadata.diagnostics = budget.diagnostics;
        metadata.diagnostics.push(
            "Duplicate JSON fields are ambiguous; no recovered dependency values are registered"
                .into(),
        );
        return Ok(metadata);
    }
    if let Some(value) = json_field(root, "RequiredWorkshopFileIds") {
        match value {
            Value::Null => {}
            Value::Array(values) => {
                for (index, value) in values.iter().enumerate() {
                    let field = format!("RequiredWorkshopFileIds[{index}]");
                    match value.as_u64().filter(|id| *id != 0) {
                        Some(id) => metadata.required_items.push(ItemReference {
                            field,
                            item_id: id.to_string(),
                        }),
                        None => {
                            metadata.fail(format!("{field} must be a nonzero u64 JSON integer"))
                        }
                    }
                }
            }
            _ => metadata.fail("RequiredWorkshopFileIds must be an array of u64 item IDs"),
        }
    }
    if let Some(value) = json_field(root, "Asset") {
        match value {
            Value::Object(reference) => match json_field(reference, "GUID") {
                Some(Value::String(raw)) => {
                    add_guid_reference(&mut metadata, "Asset.GUID", raw)?;
                }
                None => {
                    metadata.facts.insert(
                        "asset_reference_state".into(),
                        json!("unassigned_default_guid"),
                    );
                }
                _ => metadata.fail("Asset.GUID must be a GUID string"),
            },
            Value::Null => {
                metadata.pending = true;
                metadata
                    .facts
                    .insert("asset_reference_state".into(), json!("explicit_null"));
                metadata.diagnostics.push(
                    "Asset is null: no GUID dependency inferred; nullable conversion of SDK value-type AssetReference is unverified"
                        .into(),
                );
            }
            _ => metadata.fail("Map Asset must be an object containing GUID"),
        }
    }
    match json_field(root, "Version") {
        Some(Value::String(version)) if version.len() <= 256 => {
            metadata.version = Some(version.clone());
        }
        None | Some(Value::Null) => {}
        _ => metadata.fail("Map Version must be an optional string no longer than 256 bytes"),
    }
    metadata.pending = true;
    metadata
        .facts
        .insert("map_config_field_count".into(), json!(root.len()));
    metadata.facts.insert(
        "recognized_fields".into(),
        json!(["RequiredWorkshopFileIds", "Asset.GUID", "Version"]),
    );
    metadata.diagnostics.push(
        "Only declared map dependencies are inventoried; other Config fields, Steam children, map format and runtime loading remain pending"
            .into(),
    );
    Ok(metadata)
}

fn check_input(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err("Metadata exceeds 1MiB input budget".into());
    }
    Ok(())
}

fn json_field<'a>(map: &'a serde_json::Map<String, Value>, name: &str) -> Option<&'a Value> {
    map.iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value)
}

fn bounded_dat_string<'a>(root: &'a Dictionary, key: &str) -> Result<Option<&'a str>, String> {
    let value = root.get_str(key);
    if value.is_some_and(|value| value.len() > MAX_NAME_BYTES) {
        return Err(format!("{key} exceeds 4096-byte string budget"));
    }
    Ok(value)
}

fn add_guid_reference(metadata: &mut Metadata, field: &str, raw: &str) -> Result<(), String> {
    if raw.len() > MAX_NAME_BYTES {
        return Err("GUID reference exceeds 4096-byte string budget".into());
    }
    // A parsed Guid.Empty is an unassigned reference, not a missing asset identity.
    let trimmed = raw.trim();
    let compact = trimmed.replace('-', "");
    let valid_zero_shape = trimmed.len() == 32
        || (trimmed.len() == 36
            && [8, 13, 18, 23]
                .iter()
                .all(|index| trimmed.as_bytes()[*index] == b'-'));
    if valid_zero_shape && compact.len() == 32 && compact.bytes().all(|byte| byte == b'0') {
        metadata
            .facts
            .insert(format!("null_guid_reference/{field}"), json!(true));
    } else if let Some(guid) = canonical_guid(raw) {
        metadata.guid_references.push(GuidReference {
            field: field.into(),
            guid,
        });
    } else {
        metadata.fail(format!("Invalid typed GUID reference {field}"));
    }
    Ok(())
}

#[derive(Default)]
struct JsonBudget {
    nodes: usize,
    diagnostics: Vec<String>,
}

/// Bound the complete JSON tree and detect duplicates before serde_json::Value
/// could silently choose one field. Numeric u64 identity remains exact.
struct JsonSeed<'a> {
    budget: &'a mut JsonBudget,
    depth: usize,
}

impl<'de> DeserializeSeed<'de> for JsonSeed<'_> {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        if self.depth > 64 || self.budget.nodes >= MAX_JSON_NODES {
            return Err(serde::de::Error::custom(
                "Map JSON depth64/node32768 budget exceeded",
            ));
        }
        self.budget.nodes += 1;
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for JsonSeed<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("bounded JSON metadata")
    }

    fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(json!(value))
    }
    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(json!(value))
    }
    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(json!(value))
    }
    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Value, E> {
        Ok(json!(value))
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Value, E> {
        if value.len() > MAX_NAME_BYTES {
            return Err(E::custom("Map JSON string exceeds 4096 bytes"));
        }
        Ok(Value::String(value.into()))
    }
    fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Value, E> {
        if value.len() > MAX_NAME_BYTES {
            return Err(E::custom("Map JSON string exceeds 4096 bytes"));
        }
        Ok(Value::String(value))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = sequence.next_element_seed(JsonSeed {
            budget: &mut *self.budget,
            depth: self.depth + 1,
        })? {
            if values.len() >= MAX_REFERENCES {
                return Err(serde::de::Error::custom(
                    "Map JSON array exceeds 4096 entries",
                ));
            }
            values.push(value);
        }
        Ok(Value::Array(values))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut values = serde_json::Map::new();
        let mut names = BTreeSet::new();
        let mut entries = 0;
        while let Some(key) = map.next_key::<String>()? {
            if entries >= MAX_REFERENCES || key.len() > MAX_NAME_BYTES {
                return Err(serde::de::Error::custom(
                    "Map JSON object exceeds entry/string budget",
                ));
            }
            entries += 1;
            let value = map.next_value_seed(JsonSeed {
                budget: &mut *self.budget,
                depth: self.depth + 1,
            })?;
            if !names.insert(key.to_ascii_lowercase()) {
                if self.budget.diagnostics.len() >= 64 {
                    return Err(serde::de::Error::custom(
                        "Map JSON duplicate diagnostic budget exceeded",
                    ));
                }
                self.budget
                    .diagnostics
                    .push(format!("Duplicate JSON field {key:?}"));
            }
            values.insert(key, value);
        }
        Ok(Value::Object(values))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: &str = "0123456789abcdef1032547698badcfe";
    const OTHER: &str = "11111111111111111111111111111111";

    #[test]
    fn recognizes_legacy_and_v2_identity_without_generating_missing_guids() {
        let legacy = parse_definition(
            "Items/A.dat",
            format!("GUID {GUID}\nType Food\nID 42\n").as_bytes(),
        )
        .unwrap();
        assert_eq!(legacy.guid.as_deref(), Some(GUID));
        assert_eq!(legacy.legacy_id, Some(42));
        let v2 = parse_definition(
            "A.asset",
            format!("Metadata\n{{\nGUID {GUID}\nType \"SDG.Unturned.LevelAsset, Assembly-CSharp\"\n}}\nAsset\n{{\nID 8\n}}\n").as_bytes(),
        ).unwrap();
        assert_eq!(v2.guid.as_deref(), Some(GUID));
        assert_eq!(v2.legacy_id, Some(8));
        for text in [
            "Type Food\nID 1\n",
            "GUID 00000000000000000000000000000000\nType Food\n",
            "GUID nope\nType Food\n",
        ] {
            let invalid = parse_definition("A.dat", text.as_bytes()).unwrap();
            assert!(invalid.unresolved);
            assert!(invalid.guid.is_none());
        }
    }

    #[test]
    fn duplicate_or_binary_or_yaml_metadata_never_supplies_guessed_identity() {
        let duplicate = parse_definition(
            "A.dat",
            format!("GUID {GUID}\nGUID {OTHER}\nType Food\n").as_bytes(),
        )
        .unwrap();
        assert!(duplicate.unresolved);
        assert!(duplicate.guid.is_none());
        assert!(!duplicate.diagnostics.is_empty());
        let binary = parse_definition("A.dat", &[0, 0xff, 1]).unwrap();
        assert_eq!(binary.kind, "binary_metadata");
        assert!(binary.pending);
        let yaml = parse_definition("A.asset", b"%YAML 1.1\n--- !u!21 &1\n").unwrap();
        assert_eq!(yaml.kind, "unity_yaml");
        assert!(yaml.guid_references.is_empty());
        let localization =
            parse_definition("English.dat", b"Name Example\nDescription Text\n").unwrap();
        assert_eq!(localization.kind, "unrecognized_sdk_text");
        assert!(localization.pending);
    }

    #[test]
    fn map_dependencies_preserve_full_u64_and_only_recognized_asset_guid() {
        let map = parse_map_config(
            format!(r#"{{"RequiredWorkshopFileIds":[9007199254740993,18446744073709551615],"Asset":{{"GUID":"{GUID}"}},"Version":"1.2.3.4","Unrelated":"{OTHER}"}}"#).as_bytes(),
        ).unwrap();
        assert_eq!(map.required_items[0].item_id, "9007199254740993");
        assert_eq!(map.required_items[1].item_id, "18446744073709551615");
        assert_eq!(map.guid_references.len(), 1);
        assert_eq!(map.guid_references[0].field, "Asset.GUID");
        assert_eq!(map.guid_references[0].guid, GUID);
        assert_eq!(map.version.as_deref(), Some("1.2.3.4"));
        assert!(!map.unresolved);
        let invalid = parse_map_config(
            br#"{"RequiredWorkshopFileIds":[0,-1,1.5,"123"],"Asset":{"GUID":"bad"}}"#,
        )
        .unwrap();
        assert!(invalid.unresolved);
        assert!(invalid.required_items.is_empty());
        assert!(invalid.guid_references.is_empty());
        assert!(parse_map_config(b"{broken").is_err());
        let folded = parse_map_config(
            format!(
                r#"{{"requiredworkshopfileids":[42],"asset":{{"guid":"{GUID}"}},"version":"v1"}}"#
            )
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(folded.required_items[0].item_id, "42");
        assert_eq!(folded.guid_references[0].guid, GUID);
        assert_eq!(folded.version.as_deref(), Some("v1"));
    }

    #[test]
    fn null_empty_and_duplicate_map_references_are_explicit() {
        let absent = parse_map_config(br#"{}"#).unwrap();
        assert!(!absent.unresolved);
        let zero =
            parse_map_config(br#"{"Asset":{"GUID":"00000000-0000-0000-0000-000000000000"}}"#)
                .unwrap();
        assert!(!zero.unresolved);
        assert!(zero.guid_references.is_empty());
        let null = parse_map_config(br#"{"Asset":null,"RequiredWorkshopFileIds":null}"#).unwrap();
        assert!(null.pending);
        assert!(null.guid_references.is_empty());
        assert!(
            null.diagnostics
                .iter()
                .any(|message| message.contains("unverified"))
        );
        let duplicate =
            parse_map_config(br#"{"RequiredWorkshopFileIds":[1],"RequiredWorkshopFileIds":[2]}"#)
                .unwrap();
        assert!(duplicate.unresolved);
        assert!(duplicate.required_items.is_empty());
    }

    #[test]
    fn parses_only_source_backed_typed_fields_in_scalar_and_dictionary_forms() {
        let text = format!(
            "Metadata\n{{\nGUID {GUID}\nType \"SDG.Unturned.LandscapeMaterialAsset, Assembly-CSharp\"\n}}\nAsset\n{{\nFoliage {OTHER}\nChristmas_Redirect\n{{\nGUID {GUID}\n}}\nUnrelated_GUID {OTHER}\n}}\n"
        );
        let metadata = parse_definition("A.asset", text.as_bytes()).unwrap();
        assert_eq!(metadata.guid_references.len(), 2);
        assert_eq!(metadata.guid_references[0].field, "Foliage");
        assert_eq!(metadata.guid_references[1].field, "Christmas_Redirect");
        let unknown = parse_definition(
            "A.dat",
            format!("GUID {GUID}\nType Food\nUnrelated_GUID {OTHER}\n").as_bytes(),
        )
        .unwrap();
        assert!(unknown.guid_references.is_empty());
        assert!(unknown.pending);
    }

    #[test]
    fn master_bundle_uses_config_directory_and_version_precedence_not_dependencies() {
        let metadata = parse_definition(
            "Nested/MasterBundle.dat",
            b"Asset_Bundle_Name local.masterbundle\nAsset_Prefix Assets/Local\nMaster_Bundle_Version 6\nAsset_Bundle_Version 99\nDependencies\n[\n123\n]\n",
        ).unwrap();
        assert_eq!(metadata.kind, "master_bundle_config");
        assert_eq!(metadata.version.as_deref(), Some("6"));
        assert_eq!(
            metadata.file_references[0].path,
            "Nested/local.masterbundle"
        );
        assert!(metadata.required_items.is_empty());
        let default = parse_definition(
            "MasterBundle.dat",
            b"Asset_Bundle_Name x.masterbundle\nAsset_Prefix Assets/X\n",
        )
        .unwrap();
        assert_eq!(default.version.as_deref(), Some("2"));
        for version in ["1", "7", "wrong"] {
            let invalid = parse_definition(
                "MasterBundle.dat",
                format!("Asset_Bundle_Name x.masterbundle\nAsset_Prefix Assets/X\nMaster_Bundle_Version {version}\n").as_bytes(),
            ).unwrap();
            assert!(invalid.unresolved);
        }
        let traversal = parse_definition(
            "MasterBundle.dat",
            b"Asset_Bundle_Name ../outside.masterbundle\nAsset_Prefix Assets/X\n",
        )
        .unwrap();
        assert!(traversal.unresolved);
        assert!(traversal.file_references.is_empty());
    }

    #[test]
    fn rejects_metadata_budgets_without_truncating_dependencies() {
        assert!(parse_map_config(&vec![b' '; MAX_INPUT_BYTES + 1]).is_err());
        let items = std::iter::repeat_n("1", MAX_REFERENCES + 1)
            .collect::<Vec<_>>()
            .join(",");
        assert!(
            parse_map_config(format!("{{\"RequiredWorkshopFileIds\":[{items}]}}").as_bytes())
                .is_err()
        );
        let version = "x".repeat(257);
        assert!(
            parse_map_config(format!("{{\"Version\":\"{version}\"}}").as_bytes())
                .unwrap()
                .unresolved
        );
        let large_string = "x".repeat(MAX_NAME_BYTES + 1);
        assert!(parse_map_config(format!("{{\"Other\":\"{large_string}\"}}").as_bytes()).is_err());
    }
}
