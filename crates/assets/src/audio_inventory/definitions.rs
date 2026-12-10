//! Pinned SDK PhysicsMaterialAsset / MasterBundleReference metadata, not runtime overrides.
use native_dat::Value;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const EVENTS: [&str; 3] = ["BipedLand", "FootstepRun", "FootstepWalk"];
#[derive(Clone, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct AudioReference {
    pub bundle: String,
    pub asset_path: String,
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
    let value = value.replace('-', "").to_ascii_lowercase();
    if value.len() != 32
        || !value.bytes().all(|b| b.is_ascii_hexdigit())
        || value.bytes().all(|b| b == b'0')
    {
        return Err("Missing/invalid nonzero physics-material GUID".into());
    }
    Ok(value)
}
pub(super) fn reference(node: &Value, current_bundle: &str) -> Result<AudioReference, String> {
    let (bundle, path) = if let Some(value) = node.as_str() {
        if value.len() < 2 {
            return Err("Empty/one-character MasterBundleReference is invalid".into());
        }
        value.split_once(':').unwrap_or((current_bundle, value))
    } else if let Some(dictionary) = node.as_object() {
        (
            dictionary.get_str("MasterBundle").unwrap_or(""),
            dictionary.get_str("AssetPath").unwrap_or(""),
        )
    } else {
        return Err("Unsupported MasterBundleReference shape".into());
    };
    safe_path(bundle)?;
    if bundle.contains('/') {
        return Err("Master bundle name must be a basename".into());
    }
    safe_path(path)?;
    Ok(AudioReference {
        bundle: bundle.to_owned(),
        asset_path: path.to_owned(),
    })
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
            if name.is_empty()
                || name.len() > 256
                || names
                    .insert(name.to_ascii_lowercase(), name.to_owned())
                    .is_some()
            {
                return Err("Empty/oversized/duplicate UnityName".into());
            }
        }
    }
    let fallback = asset
        .get_str("Fallback")
        .filter(|s| !s.is_empty())
        .map(guid)
        .transpose()?;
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
                None => break Some(format!("Missing fallback GUID {fallback}")),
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
                status: if issue.is_some() {
                    "blocked"
                } else if selected.is_some() {
                    "authored_reference"
                } else {
                    "no_authored_definition"
                }
                .into(),
                diagnostics: issue.iter().cloned().collect(),
            });
        }
    }
    bindings.sort_by(|a, b| (&a.surface_source, &a.event).cmp(&(&b.surface_source, &b.event)));
    bindings
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn inherited_binding_is_deterministic_and_declared_missing_reference_never_falls_through() {
        let mut parent = surface(1, None);
        let mut child = surface(2, Some(1));
        parent.audio_defs.insert(
            "FootstepWalk".into(),
            AudioReference {
                bundle: "core.masterbundle".into(),
                asset_path: "parent.asset".into(),
            },
        );
        child.audio_defs.insert(
            "BipedLand".into(),
            AudioReference {
                bundle: "missing.masterbundle".into(),
                asset_path: "missing.asset".into(),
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
}
