//! Pinned SDK PhysicsMaterialAsset / MasterBundleReference metadata, not runtime overrides.
use crate::source::canonical_guid;
use native_dat::Value;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const EVENTS: [&str; 3] = ["BipedLand", "FootstepRun", "FootstepWalk"];
#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct AudioReference {
    pub bundle: String,
    pub asset_path: String,
    /// The event key was authored, but SDK parsing produced an invalid/null
    /// reference. It still stops lookup before any fallback event definition.
    pub declared_null: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct Surface {
    pub source: String,
    pub guid: String,
    pub unity_names: Vec<String>,
    pub fallback: Option<String>,
    pub audio_defs: BTreeMap<String, AudioReference>,
}
#[derive(Debug, Serialize)]
pub struct Binding {
    pub surface_source: String,
    pub surface_guid: String,
    pub event: String,
    pub defined_by: Option<String>,
    pub reference: Option<AudioReference>,
    pub status: String,
    pub diagnostics: Vec<String>,
}
pub(crate) fn safe_path(path: &str) -> Result<(), String> {
    if path.is_empty()
        || path.len() > 1024
        || path.chars().any(char::is_control)
        || path.contains(['\\', ':'])
        || path
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == ".." || p.ends_with(['.', ' ']))
    {
        return Err("Unsafe or oversized logical audio resource path".into());
    }
    Ok(())
}
fn guid(value: &str) -> Result<String, String> {
    canonical_guid(value).ok_or_else(|| "Missing/invalid nonzero physics-material GUID".into())
}
pub(super) fn reference(node: &Value, current_bundle: &str) -> Result<AudioReference, String> {
    let (bundle, path) = if let Some(value) = node.as_str() {
        // SDK String.Length counts UTF-16 code units rather than UTF-8 bytes.
        if value.encode_utf16().count() < 2 {
            ("", "")
        } else {
            value.split_once(':').unwrap_or((current_bundle, value))
        }
    } else if let Some(dictionary) = node.as_object() {
        (
            dictionary.get_str("MasterBundle").unwrap_or(""),
            dictionary.get_str("AssetPath").unwrap_or(""),
        )
    } else {
        // SDK TryParse also returns false for non-value/dictionary nodes.
        ("", "")
    };
    if !bundle.is_empty() {
        safe_path(bundle)?;
        if bundle.contains('/') {
            return Err("Master bundle name must be a basename".into());
        }
    }
    if !path.is_empty() {
        safe_path(path)?;
    }
    Ok(AudioReference {
        bundle: bundle.to_owned(),
        asset_path: path.to_owned(),
        declared_null: bundle.is_empty() || path.is_empty(),
    })
}

fn insert_unity_name(names: &mut BTreeMap<String, String>, name: &str) -> Result<(), String> {
    // The conflict index uses ASCII folding. Accepting Unicode here could hide
    // a collision recognized by the SDK's OrdinalIgnoreCase comparer.
    if !name.is_ascii() {
        return Err("Non-ASCII UnityName is unsupported by the ASCII conflict index".into());
    }
    if name.is_empty()
        || name.len() > 256
        || name.chars().any(char::is_control)
        || names
            .insert(name.to_ascii_lowercase(), name.to_owned())
            .is_some()
    {
        return Err("Empty/oversized/duplicate UnityName".into());
    }
    Ok(())
}

fn fallback(value: Option<&Value>) -> Result<Option<String>, String> {
    let raw = match value {
        None | Some(Value::Flag) => return Ok(None),
        Some(Value::String(value)) => value.trim(),
        _ => return Err("Unsupported physics-material Fallback shape".into()),
    };
    if raw.is_empty()
        || raw == "00000000000000000000000000000000"
        || raw == "00000000-0000-0000-0000-000000000000"
    {
        return Ok(None);
    }
    guid(raw).map(Some)
}
pub(super) fn parse(source: &str, bytes: &[u8], current_bundle: &str) -> Result<Surface, String> {
    if bytes.len() > 64 * 1024 {
        return Err("Physics-material metadata exceeds64KiB".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let document =
        native_dat::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let metadata = document
        .root
        .get("Metadata")
        .and_then(Value::as_object)
        .ok_or("Missing Metadata")?;
    let kind = metadata
        .get_str("Type")
        .ok_or("Missing physics material Type")?;
    if kind.split(',').next() != Some("SDG.Unturned.PhysicsMaterialAsset") {
        return Err("Only base PhysicsMaterialAsset is supported in selected official scope; extensions require explicit ordering".into());
    }
    let identity = guid(metadata.get_str("GUID").unwrap_or(""))?;
    let asset = document
        .root
        .get("Asset")
        .and_then(Value::as_object)
        .ok_or("Missing Asset dictionary")?;
    let mut names = BTreeMap::new();
    if let Some(node) = asset.get("UnityNames") {
        let list = node.as_list().ok_or("UnityNames must be a list")?;
        if list.len() > 32 {
            return Err("UnityNames exceeds32 entries".into());
        }
        for node in list {
            let name = node.as_str().ok_or("Invalid UnityNames entry")?;
            insert_unity_name(&mut names, name)?;
        }
    } else if let Some(node) = asset.get("UnityName") {
        let name = node.as_str().ok_or("Invalid singular UnityName")?;
        insert_unity_name(&mut names, name)?;
    }
    let fallback = fallback(asset.get("Fallback"))?;
    let mut audio_defs = BTreeMap::new();
    if let Some(node) = asset.get("AudioDefs") {
        let dictionary = node.as_object().ok_or("AudioDefs must be a dictionary")?;
        if dictionary.len() > 64 {
            return Err("AudioDefs exceeds64 entries".into());
        }
        for (key, node) in dictionary.entries() {
            if let Some(event) = EVENTS.iter().find(|event| event.eq_ignore_ascii_case(key)) {
                audio_defs.insert((*event).into(), reference(node, current_bundle)?);
            }
        }
    }
    Ok(Surface {
        source: source.into(),
        guid: identity,
        unity_names: names.into_values().collect(),
        fallback,
        audio_defs,
    })
}
/// No traversal order is treated as SDK asset enumeration precedence. Conflicts
/// stay visible. A declared but unresolved definition never retries the fallback.
pub(super) fn resolve(surfaces: &[Surface]) -> Vec<Binding> {
    let mut by_guid = BTreeMap::<&str, Vec<usize>>::new();
    let mut names = BTreeMap::<String, BTreeSet<usize>>::new();
    for (i, surface) in surfaces.iter().enumerate() {
        by_guid.entry(&surface.guid).or_default().push(i);
        for name in &surface.unity_names {
            names
                .entry(name.to_ascii_lowercase())
                .or_default()
                .insert(i);
        }
    }
    let mut bindings = Vec::new();
    for (i, surface) in surfaces.iter().enumerate() {
        let mut chain = Vec::new();
        let mut visited = BTreeSet::new();
        let mut current = i;
        let mut missing_fallback = None;
        let issue = loop {
            let entry = &surfaces[current];
            if !visited.insert(current) {
                break Some("Fallback cycle; SDK chain cannot terminate".to_owned());
            }
            if chain.len() >= 128 {
                break Some("Fallback chain exceeds128 entries".to_owned());
            }
            if by_guid[entry.guid.as_str()].len() != 1 {
                break Some("Duplicate physics-material GUID; no candidate chosen".to_owned());
            }
            if entry
                .unity_names
                .iter()
                .any(|name| names[&name.to_ascii_lowercase()].len() != 1)
            {
                break Some(
                    "Conflicting UnityName; SDK skip-whole-asset order is unavailable".to_owned(),
                );
            }
            chain.push(current);
            let Some(fallback) = &entry.fallback else {
                break None;
            };
            match by_guid.get(fallback.as_str()).map(Vec::as_slice) {
                Some([index]) => current = *index,
                Some(_) => break Some(format!("Ambiguous fallback GUID {fallback}")),
                None => {
                    missing_fallback = Some(format!(
                        "Missing fallback GUID {fallback}; SDK leaves fallback null"
                    ));
                    break None;
                }
            }
        };
        for event in EVENTS {
            let selected = if issue.is_none() {
                chain.iter().find_map(|index| {
                    surfaces[*index]
                        .audio_defs
                        .get(event)
                        .map(|reference| (*index, reference))
                })
            } else {
                None
            };
            bindings.push(Binding {
                surface_source: surface.source.clone(),
                surface_guid: surface.guid.clone(),
                event: event.into(),
                defined_by: selected.map(|(index, _)| surfaces[index].guid.clone()),
                reference: selected.map(|(_, reference)| reference.clone()),
                status: if issue.is_some() || (missing_fallback.is_some() && selected.is_none()) {
                    "blocked"
                } else if selected.is_some_and(|(_, reference)| reference.declared_null) {
                    "authored_null_definition"
                } else if selected.is_some() {
                    "authored_reference"
                } else {
                    "no_authored_definition"
                }
                .into(),
                diagnostics: issue
                    .iter()
                    .chain(missing_fallback.iter())
                    .cloned()
                    .collect(),
            });
        }
    }
    bindings.sort_by(|a, b| (&a.surface_source, &a.event).cmp(&(&b.surface_source, &b.event)));
    bindings
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse_asset(body: &str) -> Result<Surface, String> {
        let text = format!(
            "Metadata\n{{\nGUID 11111111111111111111111111111111\nType SDG.Unturned.PhysicsMaterialAsset, Assembly-CSharp\n}}\nAsset\n{{\n{body}\n}}\n"
        );
        parse("fixture.asset", text.as_bytes(), "owner.masterbundle")
    }

    fn surface(n: u8, fallback: Option<u8>) -> Surface {
        Surface {
            source: format!("{n}.asset"),
            guid: format!("{n:032x}"),
            unity_names: vec![format!("surface{n}")],
            fallback: fallback.map(|n| format!("{n:032x}")),
            audio_defs: BTreeMap::new(),
        }
    }

    #[test]
    fn singular_unity_name_is_used_only_when_the_list_is_absent() {
        assert_eq!(
            parse_asset("UnityName Concrete").unwrap().unity_names,
            ["Concrete"]
        );
        assert!(
            parse_asset("UnityNames\n[\n]\nUnityName Ignored")
                .unwrap()
                .unity_names
                .is_empty()
        );
        assert_eq!(
            parse_asset("UnityNames\n[\nMetal\n]\nUnityName Ignored")
                .unwrap()
                .unity_names,
            ["Metal"]
        );
        assert!(parse_asset("").unwrap().unity_names.is_empty());
        for body in [
            "UnityName",
            "UnityName \"\"",
            "UnityName Béton",
            "UnityNames\n[\nMetal\nMETAL\n]",
            "UnityNames\n[\nBéton\n]",
        ] {
            assert!(parse_asset(body).is_err(), "accepted {body:?}");
        }
    }

    #[test]
    fn guid_normalization_accepts_only_n_and_d_forms_with_exact_hyphens() {
        let compact = "ABCDEF0123456789ABCDEF0123456789";
        let dashed = "ABCDEF01-2345-6789-ABCD-EF0123456789";
        assert_eq!(guid(compact).unwrap(), compact.to_ascii_lowercase());
        assert_eq!(guid(dashed).unwrap(), compact.to_ascii_lowercase());
        for malformed in [
            format!("{compact}----"),
            format!("-{compact}"),
            "ABCDEF0-12345-6789-ABCD-EF0123456789".into(),
            "00000000000000000000000000000000".into(),
            "00000000-0000-0000-0000-000000000000".into(),
        ] {
            assert!(guid(&malformed).is_err(), "accepted {malformed:?}");
        }
    }

    #[test]
    fn absent_empty_and_zero_fallbacks_do_not_create_missing_dependencies() {
        for body in [
            "",
            "Fallback",
            "Fallback \"\"",
            "Fallback 00000000000000000000000000000000",
            "Fallback 00000000-0000-0000-0000-000000000000",
        ] {
            let parsed = parse_asset(body).unwrap();
            assert_eq!(parsed.fallback, None, "unexpected fallback for {body:?}");
            assert!(
                resolve(&[parsed])
                    .iter()
                    .all(|binding| binding.status == "no_authored_definition")
            );
        }
        assert_eq!(
            parse_asset("Fallback ABCDEF01-2345-6789-ABCD-EF0123456789")
                .unwrap()
                .fallback
                .as_deref(),
            Some("abcdef0123456789abcdef0123456789")
        );
        assert!(parse_asset("Fallback 11111111111111111111111111111111----").is_err());
        assert!(parse_asset("Fallback\n{\nGUID 11111111111111111111111111111111\n}").is_err());
    }

    #[test]
    fn authored_null_definition_keeps_the_key_and_stops_fallback() {
        let mut parent = surface(1, None);
        parent.audio_defs.insert(
            "FootstepWalk".into(),
            reference(
                &Value::String("Effects/parent.asset".into()),
                "parent.masterbundle",
            )
            .unwrap(),
        );
        for (authored, bundle, path) in [
            ("FootstepWalk", "", ""),
            ("FootstepWalk \"\"", "", ""),
            ("FootstepWalk x", "", ""),
            ("FootstepWalk я", "", ""),
            ("FootstepWalk\n[\nignored\n]", "", ""),
            ("FootstepWalk child.masterbundle:", "child.masterbundle", ""),
            (
                "FootstepWalk :Effects/child.asset",
                "",
                "Effects/child.asset",
            ),
            ("FootstepWalk\n{\n}", "", ""),
            (
                "FootstepWalk\n{\nMasterBundle child.masterbundle\n}",
                "child.masterbundle",
                "",
            ),
            (
                "FootstepWalk\n{\nAssetPath Effects/child.asset\n}",
                "",
                "Effects/child.asset",
            ),
            (
                "FootstepWalk\n{\nMasterBundle\nAssetPath Effects/child.asset\n}",
                "",
                "Effects/child.asset",
            ),
        ] {
            let mut child = parse_asset(&format!(
                "Fallback {}\nAudioDefs\n{{\n{authored}\n}}",
                parent.guid
            ))
            .unwrap();
            child.guid = format!("{:032x}", 2);
            let bindings = resolve(&[parent.clone(), child]);
            let binding = bindings
                .iter()
                .find(|binding| {
                    binding.surface_source == "fixture.asset" && binding.event == "FootstepWalk"
                })
                .unwrap();
            assert_eq!(binding.status, "authored_null_definition", "{authored}");
            assert_eq!(
                binding.defined_by.as_deref(),
                Some("00000000000000000000000000000002")
            );
            assert_eq!(
                binding.reference,
                Some(AudioReference {
                    bundle: bundle.into(),
                    asset_path: path.into(),
                    declared_null: true,
                }),
                "{authored}"
            );
        }
    }

    #[test]
    fn valid_references_preserve_their_owner_and_utf16_length_semantics() {
        let parsed = parse_asset("AudioDefs\n{\nFootstepWalk Effects/own.asset\nBipedLand other.masterbundle:Effects/land.asset\nFootstepRun\n{\nMasterBundle third.masterbundle\nAssetPath Effects/run.asset\n}\n}").unwrap();
        for (event, bundle, path) in [
            ("FootstepWalk", "owner.masterbundle", "Effects/own.asset"),
            ("BipedLand", "other.masterbundle", "Effects/land.asset"),
            ("FootstepRun", "third.masterbundle", "Effects/run.asset"),
        ] {
            assert_eq!(
                parsed.audio_defs[event],
                AudioReference {
                    bundle: bundle.into(),
                    asset_path: path.into(),
                    declared_null: false,
                }
            );
        }
        // One astral character occupies two UTF-16 units, so SDK TryParse
        // accepts it while rejecting a single BMP character above.
        let astral = reference(&Value::String("🎵".into()), "owner.masterbundle").unwrap();
        assert!(!astral.declared_null);
        assert_eq!(astral.asset_path, "🎵");
        for authored in [
            "FootstepWalk ../escape",
            "FootstepWalk core.masterbundle:Effects/bad\u{0}path.asset",
            "FootstepWalk\n{\nAssetPath ../escape\n}",
            "FootstepWalk\n{\nMasterBundle ../escape\n}",
        ] {
            assert!(parse_asset(&format!("AudioDefs\n{{\n{authored}\n}}")).is_err());
        }
    }

    #[test]
    fn inherited_binding_is_deterministic_and_declared_missing_reference_never_falls_through() {
        let mut parent = surface(1, None);
        let mut child = surface(2, Some(1));
        parent.audio_defs.insert(
            "FootstepWalk".into(),
            AudioReference {
                bundle: "core.masterbundle".into(),
                asset_path: "parent.asset".into(),
                declared_null: false,
            },
        );
        child.audio_defs.insert(
            "BipedLand".into(),
            AudioReference {
                bundle: "missing.masterbundle".into(),
                asset_path: "missing.asset".into(),
                declared_null: false,
            },
        );
        let a = resolve(&[parent.clone(), child.clone()]);
        let b = resolve(&[child, parent]);
        assert_eq!(
            serde_json::to_vec(&a).unwrap(),
            serde_json::to_vec(&b).unwrap()
        );
        assert_eq!(
            a.iter()
                .find(|b| b.surface_source == "2.asset" && b.event == "FootstepWalk")
                .unwrap()
                .defined_by
                .as_deref(),
            Some("00000000000000000000000000000001")
        );
        assert_eq!(
            a.iter()
                .find(|b| b.surface_source == "2.asset" && b.event == "BipedLand")
                .unwrap()
                .reference
                .as_ref()
                .unwrap()
                .bundle,
            "missing.masterbundle"
        );
    }
    #[test]
    fn duplicate_guids_names_missing_and_cycles_remain_visible() {
        for surfaces in [
            vec![surface(1, None), surface(1, None)],
            vec![surface(1, Some(2))],
            vec![surface(1, Some(2)), surface(2, Some(1))],
            {
                let a = surface(1, None);
                let mut b = surface(2, None);
                b.unity_names = a.unity_names.clone();
                vec![a, b]
            },
        ] {
            assert!(resolve(&surfaces).iter().all(|b| b.status == "blocked"));
        }
        assert!(
            resolve(&[surface(1, None)])
                .iter()
                .all(|b| b.status == "no_authored_definition")
        );
    }
    #[test]
    fn missing_fallback_does_not_disable_an_available_local_definition() {
        let mut own = surface(1, Some(2));
        own.audio_defs.insert(
            "FootstepWalk".into(),
            AudioReference {
                bundle: "core.masterbundle".into(),
                asset_path: "own.asset".into(),
                declared_null: false,
            },
        );
        let bindings = resolve(&[own]);
        let walk = bindings
            .iter()
            .find(|binding| binding.event == "FootstepWalk")
            .unwrap();
        assert_eq!(walk.status, "authored_reference");
        assert_eq!(walk.reference.as_ref().unwrap().asset_path, "own.asset");
        assert!(walk.diagnostics[0].contains("fallback null"));
        assert!(
            bindings
                .iter()
                .filter(|binding| binding.event != "FootstepWalk")
                .all(|binding| binding.status == "blocked")
        );
    }
    #[test]
    fn paths_and_reference_forms_are_explicit_and_never_traverse() {
        let text = "Metadata\n{\nGUID 11111111111111111111111111111111\nType SDG.Unturned.PhysicsMaterialAsset, Assembly-CSharp\n}\nAsset\n{\nUnityNames\n[\nConcrete\n]\nAudioDefs\n{\nFootstepWalk\n{\nMasterBundle core.masterbundle\nAssetPath Effects/step.asset\n}\nBipedLand core.masterbundle:Effects/land.asset\n}\n}\n";
        let parsed = parse("Concrete.asset", text.as_bytes(), "core.masterbundle").unwrap();
        assert_eq!(parsed.audio_defs.len(), 2);
        for path in [
            "../escape",
            "/absolute",
            "C:/escape",
            "a\\b",
            "a/./b",
            "a//b",
            "a/stream:",
            "a/ambiguous.",
            "a/control\u{0}path",
            "a/control\npath",
            "a/control\u{7f}path",
        ] {
            assert!(safe_path(path).is_err());
        }
        assert!(parse("x", &vec![b' '; 65537], "core.masterbundle").is_err());
        assert!(
            parse(
                "x",
                text.replace("FootstepWalk\n{", "FootstepWalk bad\nFootstepWalk\n{")
                    .as_bytes(),
                "core.masterbundle"
            )
            .is_err()
        );
    }
    #[test]
    fn metal_variants_keep_their_own_steps_and_slip_inherits_high_steps() {
        let mut base = surface(1, None);
        base.source = "MetalBase.asset".into();
        base.audio_defs.insert(
            "BipedLand".into(),
            AudioReference {
                bundle: "core.masterbundle".into(),
                asset_path: "BipedLand_Metal.asset".into(),
                declared_null: false,
            },
        );
        let mut high = surface(2, Some(1));
        high.source = "Metal_High.asset".into();
        let mut low = surface(3, Some(1));
        low.source = "Metal_Low.asset".into();
        let mut slip = surface(4, Some(2));
        slip.source = "Metal_Slip.asset".into();
        for (material, name) in [(&mut high, "MetalHigh"), (&mut low, "MetalLow")] {
            for event in ["FootstepWalk", "FootstepRun"] {
                material.audio_defs.insert(
                    event.into(),
                    AudioReference {
                        bundle: "core.masterbundle".into(),
                        asset_path: format!("{name}_{event}.asset"),
                        declared_null: false,
                    },
                );
            }
        }
        let bindings = resolve(&[base, high, low, slip]);
        for event in ["FootstepWalk", "FootstepRun"] {
            let selected = |source: &str| {
                bindings
                    .iter()
                    .find(|binding| binding.surface_source == source && binding.event == event)
                    .unwrap()
            };
            assert_eq!(selected("MetalBase.asset").status, "no_authored_definition");
            assert!(
                selected("Metal_High.asset")
                    .reference
                    .as_ref()
                    .unwrap()
                    .asset_path
                    .starts_with("MetalHigh_")
            );
            assert!(
                selected("Metal_Low.asset")
                    .reference
                    .as_ref()
                    .unwrap()
                    .asset_path
                    .starts_with("MetalLow_")
            );
            assert_eq!(
                selected("Metal_Slip.asset").reference,
                selected("Metal_High.asset").reference
            );
        }
    }
}
