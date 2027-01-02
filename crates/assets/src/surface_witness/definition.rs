//! Bounded source .dat observations for runtime-witness consumers.
//!
//! Fields derive from U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203,
//! Assets/Runtime/Assembly-CSharp/Unturned/Bundles/ObjectAsset.cs, PopulateAsset.
//! See LICENSE.txt and THIRDPARTYNOTICES.txt. These are authored node facts, not
//! effective enum/bool values, SDK defaults, rubble precedence, or eligibility.
//! The caller separately supplies the source path and exact-byte fingerprint.

use native_dat::Value;
use serde::Serialize;

pub const MAX_INPUT_BYTES: usize = 64 * 1024;
pub const MAX_RAW_SCALAR_BYTES: usize = 1024;
const MAX_DEPTH: usize = 16;
const MAX_TOKENS: usize = 16_384;
const MAX_NODES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FactStatus {
    Missing,
    Observed,
    Malformed,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RawNodeKind {
    Flag,
    String,
    Object,
    List,
}

/// Observed means the raw shape was retained, not that SDK conversion succeeds.
/// In particular a scalar is never silently converted to NONE/false/ALIVE.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RawFact {
    pub status: FactStatus,
    pub node_kind: Option<RawNodeKind>,
    /// String values only. A flag has no scalar; a quoted empty string has Some("").
    pub raw: Option<String>,
    pub raw_scalar_bytes: Option<usize>,
    /// Only container length is retained, never arbitrary object/list payload.
    pub container_entries: Option<usize>,
    pub diagnostic: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DefinitionLayout {
    LegacyRoot,
    SdkV2,
    MalformedEnvelope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DefinitionBodyScope {
    Root,
    Asset,
}

#[derive(Debug, Clone, Serialize)]
pub struct DefinitionFacts {
    pub schema: u32,
    pub scope: &'static str,
    pub layout: DefinitionLayout,
    pub body_scope: Option<DefinitionBodyScope>,
    pub envelope_status: FactStatus,
    pub envelope_diagnostic: Option<&'static str>,
    /// Metadata.Type declares the asset class; it is not EObjectType.
    pub metadata_type: RawFact,
    /// Type from the selected gameplay body, without inference from class/name.
    pub object_type: RawFact,
    pub interactability: RawFact,
    pub rubble: RawFact,
    pub rubble_editor: RawFact,
    pub interactability_editor: RawFact,
    pub is_clutter: RawFact,
    pub decal_x: RawFact,
    pub decal_y: RawFact,
    pub decal_lod_bias: RawFact,
    /// SDK ContainsKey observation: any node shape remains explicit.
    pub decal_alpha: RawFact,
}

/// Parse only selected source fields. Duplicate keys, syntax/encoding errors,
/// and parser/input limits return Err; no recovered last-value-wins data escapes.
pub fn parse_definition_facts(bytes: &[u8]) -> Result<DefinitionFacts, String> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err("definition facts input exceeds64KiB before parsing".into());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "unsupported definition encoding: expected UTF-8 source DAT".to_owned())?
        .trim_start_matches('\u{feff}');
    if text
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\t' | '\r' | '\n'))
    {
        return Err("unsupported binary/control bytes in source definition DAT".into());
    }
    if ["%YAML", "%TAG !u!", "--- !u!"]
        .iter()
        .any(|prefix| text.trim_start().starts_with(prefix))
    {
        return Err("unsupported definition format: Unity YAML is not source DAT".into());
    }
    let document = native_dat::parse_with_options(
        text,
        native_dat::ParseOptions {
            max_input_bytes: MAX_INPUT_BYTES,
            max_depth: MAX_DEPTH,
            max_tokens: MAX_TOKENS,
            max_nodes: MAX_NODES,
            max_diagnostics: 1,
        },
    )
    .map_err(|error| error.to_string())?;
    let root = &document.root;
    let metadata_node = root.get("Metadata");
    let metadata_type = match metadata_node {
        Some(Value::Object(metadata)) => raw_fact(metadata.get("Type"), ReadShape::Scalar),
        None => raw_fact(None, ReadShape::Scalar),
        Some(_) => unavailable("Metadata.Type is unavailable because Metadata is not a dictionary"),
    };
    let (layout, body_scope, body, envelope_diagnostic) = match (metadata_node, root.get("Asset")) {
        (Some(metadata), _) if !matches!(metadata, Value::Object(_)) => (
            DefinitionLayout::MalformedEnvelope,
            None,
            None,
            Some("Metadata must be a dictionary; gameplay body is not inferred"),
        ),
        (_, Some(Value::Object(asset))) => (
            DefinitionLayout::SdkV2,
            Some(DefinitionBodyScope::Asset),
            Some(asset),
            None,
        ),
        (_, Some(_)) => (
            DefinitionLayout::MalformedEnvelope,
            None,
            None,
            Some("Asset must be a dictionary; root fields are not substituted"),
        ),
        (Some(_), None) => (
            DefinitionLayout::MalformedEnvelope,
            None,
            None,
            Some("Metadata envelope is present but Asset dictionary is absent"),
        ),
        (None, None) => (
            DefinitionLayout::LegacyRoot,
            Some(DefinitionBodyScope::Root),
            Some(root),
            None,
        ),
    };
    let fact = |key, shape| match body {
        Some(body) => raw_fact(body.get(key), shape),
        None => unavailable("gameplay field unavailable because definition envelope is malformed"),
    };
    Ok(DefinitionFacts {
        schema: 1,
        scope: "source_definition_nodes_not_runtime_eligibility_or_effective_defaults",
        layout,
        body_scope,
        envelope_status: if envelope_diagnostic.is_some() {
            FactStatus::Malformed
        } else {
            FactStatus::Observed
        },
        envelope_diagnostic,
        metadata_type,
        object_type: fact("Type", ReadShape::Scalar),
        interactability: fact("Interactability", ReadShape::Scalar),
        rubble: fact("Rubble", ReadShape::Scalar),
        rubble_editor: fact("Rubble_Editor", ReadShape::Scalar),
        interactability_editor: fact("Interactability_Editor", ReadShape::Scalar),
        is_clutter: fact("Is_Clutter", ReadShape::BooleanNode),
        decal_x: fact("Decal_X", ReadShape::Scalar),
        decal_y: fact("Decal_Y", ReadShape::Scalar),
        decal_lod_bias: fact("Decal_LOD_Bias", ReadShape::Scalar),
        decal_alpha: fact("Decal_Alpha", ReadShape::Presence),
    })
}

#[derive(Clone, Copy)]
enum ReadShape {
    Scalar,
    BooleanNode,
    Presence,
}

fn unavailable(diagnostic: &'static str) -> RawFact {
    RawFact {
        status: FactStatus::Unsupported,
        node_kind: None,
        raw: None,
        raw_scalar_bytes: None,
        container_entries: None,
        diagnostic: Some(diagnostic),
    }
}

fn raw_fact(value: Option<&Value>, shape: ReadShape) -> RawFact {
    let Some(value) = value else {
        return RawFact {
            status: FactStatus::Missing,
            node_kind: None,
            raw: None,
            raw_scalar_bytes: None,
            container_entries: None,
            diagnostic: None,
        };
    };
    let mut result = RawFact {
        status: FactStatus::Observed,
        node_kind: None,
        raw: None,
        raw_scalar_bytes: None,
        container_entries: None,
        diagnostic: None,
    };
    match value {
        Value::Flag => {
            result.node_kind = Some(RawNodeKind::Flag);
            if matches!(shape, ReadShape::Scalar) {
                result.status = FactStatus::Malformed;
                result.diagnostic =
                    Some("SDK scalar field contains a null flag; no string/default is inferred");
            }
        }
        Value::String(raw) => {
            result.node_kind = Some(RawNodeKind::String);
            result.raw_scalar_bytes = Some(raw.len());
            if raw.len() > MAX_RAW_SCALAR_BYTES {
                result.status = FactStatus::Unsupported;
                result.diagnostic =
                    Some("raw scalar exceeds1024byte retention scope; content was not copied");
            } else {
                result.raw = Some(raw.clone());
            }
        }
        Value::Object(dictionary) => {
            result.node_kind = Some(RawNodeKind::Object);
            result.container_entries = Some(dictionary.len());
            if !matches!(shape, ReadShape::Presence) {
                result.status = FactStatus::Malformed;
                result.diagnostic =
                    Some("SDK scalar/bool field has a dictionary node; no value is inferred");
            }
        }
        Value::List(list) => {
            result.node_kind = Some(RawNodeKind::List);
            result.container_entries = Some(list.len());
            if !matches!(shape, ReadShape::Presence) {
                result.status = FactStatus::Malformed;
                result.diagnostic =
                    Some("SDK scalar/bool field has a list node; no value is inferred");
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_source_keeps_raw_values_and_does_not_apply_sdk_precedence_or_defaults() {
        let facts = parse_definition_facts(b"Type Medium\nInteractability rUbBlE\nRubble None\nRubble_Editor DEAD\nInteractability_Editor 1\nIs_Clutter false\n").unwrap();
        assert_eq!(facts.layout, DefinitionLayout::LegacyRoot);
        assert_eq!(facts.body_scope, Some(DefinitionBodyScope::Root));
        assert_eq!(facts.object_type.raw.as_deref(), Some("Medium"));
        assert_eq!(facts.interactability.raw.as_deref(), Some("rUbBlE"));
        assert_eq!(facts.rubble.raw.as_deref(), Some("None"));
        assert_eq!(facts.rubble_editor.raw.as_deref(), Some("DEAD"));
        assert_eq!(facts.interactability_editor.raw.as_deref(), Some("1"));
        assert_eq!(facts.is_clutter.raw.as_deref(), Some("false"));
        assert_eq!(facts.is_clutter.status, FactStatus::Observed);
        assert_eq!(facts.metadata_type.status, FactStatus::Missing);
        let empty = parse_definition_facts(b"").unwrap();
        assert_eq!(empty.object_type.status, FactStatus::Missing);
        assert_eq!(empty.is_clutter.status, FactStatus::Missing);
        assert_eq!(empty.rubble_editor.raw, None);
    }

    #[test]
    fn sdk_envelope_separates_asset_class_from_gameplay_type_without_fallback() {
        let facts = parse_definition_facts(b"Type Large\nMetadata\n{\nType \"SDG.Unturned.ObjectAsset, Assembly-CSharp\"\n}\nAsset\n{\nType Medium\nIs_Clutter\n}\n").unwrap();
        assert_eq!(facts.layout, DefinitionLayout::SdkV2);
        assert_eq!(facts.body_scope, Some(DefinitionBodyScope::Asset));
        assert_eq!(
            facts.metadata_type.raw.as_deref(),
            Some("SDG.Unturned.ObjectAsset, Assembly-CSharp")
        );
        assert_eq!(facts.object_type.raw.as_deref(), Some("Medium"));
        assert_eq!(facts.is_clutter.node_kind, Some(RawNodeKind::Flag));
        assert_eq!(facts.is_clutter.status, FactStatus::Observed);
        assert_eq!(facts.is_clutter.raw, None);
        let facts = parse_definition_facts(b"Asset\n{\nType Small\n}\n").unwrap();
        assert_eq!(facts.object_type.raw.as_deref(), Some("Small"));
        assert_eq!(facts.metadata_type.status, FactStatus::Missing);
    }

    #[test]
    fn missing_flag_empty_and_wrong_shapes_remain_distinct() {
        let facts = parse_definition_facts(b"Type\nInteractability \"\"\nRubble\n[\nDestroy\n]\nRubble_Editor\n{\nValue Alive\n}\nIs_Clutter\n{\nValue true\n}\n").unwrap();
        assert_eq!(facts.object_type.node_kind, Some(RawNodeKind::Flag));
        assert_eq!(facts.object_type.status, FactStatus::Malformed);
        assert_eq!(facts.interactability.raw.as_deref(), Some(""));
        assert_eq!(facts.interactability.raw_scalar_bytes, Some(0));
        assert_eq!(facts.rubble.node_kind, Some(RawNodeKind::List));
        assert_eq!(facts.rubble.container_entries, Some(1));
        assert_eq!(facts.rubble.status, FactStatus::Malformed);
        assert_eq!(facts.rubble_editor.node_kind, Some(RawNodeKind::Object));
        assert_eq!(facts.is_clutter.status, FactStatus::Malformed);
        assert_eq!(facts.interactability_editor.status, FactStatus::Missing);
        assert_eq!(facts.interactability_editor.node_kind, None);
    }

    #[test]
    fn decal_parameters_are_raw_and_never_derive_runtime_decal_child_state() {
        let facts = parse_definition_facts(
            b"Type Medium\nDecal_X 2\nDecal_Y -3\nDecal_LOD_Bias NaN\nDecal_Alpha false\n",
        )
        .unwrap();
        assert_eq!(facts.object_type.raw.as_deref(), Some("Medium"));
        assert_eq!(facts.decal_x.raw.as_deref(), Some("2"));
        assert_eq!(facts.decal_y.raw.as_deref(), Some("-3"));
        assert_eq!(facts.decal_lod_bias.raw.as_deref(), Some("NaN"));
        assert_eq!(facts.decal_alpha.node_kind, Some(RawNodeKind::String));
        assert_eq!(facts.decal_alpha.raw.as_deref(), Some("false"));
        assert_eq!(facts.decal_alpha.status, FactStatus::Observed);
        let json = serde_json::to_value(facts).unwrap();
        assert!(json.get("is_decal").is_none());
        assert!(json.get("runtime_eligible").is_none());
        let facts = parse_definition_facts(b"Decal_Alpha\n{\nIgnored value\n}\n").unwrap();
        assert_eq!(facts.decal_alpha.status, FactStatus::Observed);
        assert_eq!(facts.decal_alpha.node_kind, Some(RawNodeKind::Object));
        assert_eq!(facts.decal_alpha.container_entries, Some(1));
    }

    #[test]
    fn malformed_envelopes_do_not_substitute_root_or_missing_facts() {
        for bytes in [
            &b"Type Large\nAsset bad\n"[..],
            &b"Type Large\nMetadata bad\nAsset\n{\nType Medium\n}\n"[..],
            &b"Type Large\nMetadata\n{\nType Class\n}\n"[..],
        ] {
            let facts = parse_definition_facts(bytes).unwrap();
            assert_eq!(facts.layout, DefinitionLayout::MalformedEnvelope);
            assert_eq!(facts.envelope_status, FactStatus::Malformed);
            assert!(facts.envelope_diagnostic.is_some());
            assert_eq!(facts.object_type.status, FactStatus::Unsupported);
            assert_eq!(facts.object_type.raw, None);
            assert_eq!(facts.body_scope, None);
        }
    }

    #[test]
    fn strict_parse_rejects_case_insensitive_duplicates_even_in_unrelated_containers() {
        for text in [
            "Type Small\ntYPE Large\n",
            "Asset\n{\nRubble None\nrUbBlE Destroy\n}\n",
            "Type Medium\nUnrelated\n{\nValue A\nvalue B\n}\n",
        ] {
            assert!(parse_definition_facts(text.as_bytes()).is_err());
        }
        for bytes in [
            &b"Type \"unterminated"[..],
            &b"Type Medium\0"[..],
            &[0xff, 0xfe][..],
            &b"Type Medium\x01"[..],
            &b"%YAML 1.1\nType Medium\n"[..],
        ] {
            assert!(parse_definition_facts(bytes).is_err());
        }
    }

    #[test]
    fn parser_and_retained_scalar_budgets_are_enforced_without_partial_claims() {
        assert!(parse_definition_facts(&vec![b' '; MAX_INPUT_BYTES + 1]).is_err());
        let oversized = format!("Type \"{}\"\n", "x".repeat(MAX_RAW_SCALAR_BYTES + 1));
        let facts = parse_definition_facts(oversized.as_bytes()).unwrap();
        assert_eq!(facts.object_type.status, FactStatus::Unsupported);
        assert_eq!(
            facts.object_type.raw_scalar_bytes,
            Some(MAX_RAW_SCALAR_BYTES + 1)
        );
        assert_eq!(facts.object_type.raw, None);
        let deep = format!(
            "{}Value x\n{}",
            "Nested\n{\n".repeat(MAX_DEPTH + 1),
            "}\n".repeat(MAX_DEPTH + 1)
        );
        assert!(parse_definition_facts(deep.as_bytes()).is_err());
        let mut broad = String::new();
        for index in 0..MAX_NODES {
            broad.push_str(&format!("Key{index} Value\n"));
        }
        assert!(broad.len() <= MAX_INPUT_BYTES);
        assert!(parse_definition_facts(broad.as_bytes()).is_err());
    }

    #[test]
    fn bom_crlf_case_insensitive_keys_and_unknown_scalar_spelling_are_preserved() {
        let facts = parse_definition_facts(
            "\u{feff}tYpE \"Custom, Type\"\r\nRUBBLE -123\r\nIs_Clutter \"\"\r\n".as_bytes(),
        )
        .unwrap();
        assert_eq!(facts.object_type.raw.as_deref(), Some("Custom, Type"));
        assert_eq!(facts.object_type.status, FactStatus::Observed);
        assert_eq!(facts.rubble.raw.as_deref(), Some("-123"));
        assert_eq!(facts.is_clutter.raw.as_deref(), Some(""));
        assert_eq!(facts.is_clutter.node_kind, Some(RawNodeKind::String));
    }
}
