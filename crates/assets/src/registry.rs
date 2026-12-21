//! Bounded GUID resolution for the first official Tutorial preview.
//! Derived path rules: U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203,
//! Unturned/Bundles/{Assets,MasterBundle,MasterBundleConfig}.cs under
//! Assets/Runtime/Assembly-CSharp; see repository license and notices.
//! This is an explicitly scoped official-core resolver, not a Workshop registry.
use crate::{
    cache::SourceFile,
    import_map::{is_link, read_regular_file},
    tutorial::MapError,
};
use native_dat::{Dictionary, Value};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
};

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedDefinition {
    pub guid: String,
    pub name: String,
    pub kind: String,
    pub legacy_id: Option<u16>,
    pub prefab_path: Option<String>,
    pub texture_path: Option<String>,
    pub mask_path: Option<String>,
    pub physics_material: Option<String>,
    /// Fresh gameplay default: intact rubble sections, even if the authored
    /// prefab enables both Alive and Dead. This does not implement destruction.
    pub rubble_destroy: bool,
}

#[derive(Debug, Serialize)]
pub struct PreviewRegistry {
    pub assets: Vec<ResolvedDefinition>,
    pub sources: Vec<SourceFile>,
    pub scanned_definitions: usize,
}

/// Keep each selected file paired with its parsed definition until the
/// consumer chooses an ordering. The public preview format sorts them separately.
pub(crate) struct DefinitionSources {
    pub config: SourceFile,
    pub by_guid: BTreeMap<String, (ResolvedDefinition, SourceFile)>,
    pub scanned_definitions: usize,
}

/// Resolve selected object and landscape-material GUIDs from the original
/// installation. Definitions are scanned in the two relevant categories only.
/// Supported content must resolve to the official Windows core.masterbundle.
pub fn resolve_tutorial_definitions(
    installation_root: &Path,
    guids: &[String],
) -> Result<PreviewRegistry, MapError> {
    let resolved = resolve_tutorial_sources(installation_root, guids)?;
    let (assets, mut sources): (Vec<_>, Vec<_>) = resolved.by_guid.into_values().unzip();
    sources.push(resolved.config);
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(PreviewRegistry {
        assets,
        sources,
        scanned_definitions: resolved.scanned_definitions,
    })
}

pub(crate) fn resolve_tutorial_sources(
    installation_root: &Path,
    guids: &[String],
) -> Result<DefinitionSources, MapError> {
    let metadata = fs::symlink_metadata(installation_root).map_err(io_error)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(MapError(
            "installation root must be a regular directory".into(),
        ));
    }
    let root = fs::canonicalize(installation_root).map_err(io_error)?;
    let wanted = guids
        .iter()
        .map(|guid| canonical_guid(guid))
        .collect::<Result<HashSet<_>, _>>()?;
    if wanted.len() > 4096 {
        return Err(MapError("preview registry GUID budget exceeded".into()));
    }
    let config_path = "Bundles/MasterBundle.dat";
    let config_bytes = read_regular_file(&root, config_path, 1024 * 1024)?;
    let config_source = source(config_path, &config_bytes);
    let config = parse_text(&config_bytes)?;
    let config = &config.root;
    // The audit used to reject a matching GUID even in the bundle config.
    if let Some(guid) = definition_guid(config).and_then(crate::source::canonical_guid)
        && wanted.contains(&guid)
    {
        return Err(MapError(format!("ambiguous master bundle GUID {guid}")));
    }
    let bundle = config
        .get_str("Asset_Bundle_Name")
        .ok_or_else(|| MapError("missing core bundle name".into()))?;
    if !bundle.eq_ignore_ascii_case("core.masterbundle") {
        return Err(MapError(
            "preview resolver supports core.masterbundle only".into(),
        ));
    }
    let prefix = safe_asset_path(
        config
            .get_str("Asset_Prefix")
            .ok_or_else(|| MapError("missing core Asset_Prefix".into()))?,
    )?;
    let version = config
        .get_str("Master_Bundle_Version")
        .or_else(|| config.get_str("Asset_Bundle_Version"))
        .unwrap_or("2")
        .parse::<u32>()
        .map_err(|_| MapError("invalid core bundle version".into()))?;
    if !(2..=6).contains(&version) {
        return Err(MapError(format!(
            "unsupported SDK bundle generation {version}"
        )));
    }
    let mut pending = vec![
        "Bundles/Objects".to_owned(),
        "Bundles/Assets/Landscapes/Materials".to_owned(),
    ];
    let mut entries = 0;
    let mut scanned_definitions = 0;
    let mut total_bytes = 0;
    let mut resolved = BTreeMap::new();
    while let Some(relative) = pending.pop() {
        let directory = root.join(&relative);
        let metadata = fs::symlink_metadata(&directory).map_err(io_error)?;
        if !metadata.is_dir() || is_link(&metadata) {
            return Err(MapError(format!(
                "definition search directory is not regular: {relative}"
            )));
        }
        let canonical = fs::canonicalize(&directory).map_err(io_error)?;
        if !canonical.starts_with(&root) {
            return Err(MapError("definition directory escapes installation".into()));
        }
        for entry in fs::read_dir(&directory).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            entries += 1;
            if entries > 100_000 {
                return Err(MapError(
                    "definition traversal exceeds 100000 entries".into(),
                ));
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| MapError("definition path is not UTF-8".into()))?;
            let path = format!("{relative}/{name}");
            let metadata = fs::symlink_metadata(entry.path()).map_err(io_error)?;
            if is_link(&metadata) {
                return Err(MapError(format!("linked definition entry: {path}")));
            }
            if metadata.is_dir() {
                pending.push(path);
                continue;
            }
            if !metadata.is_file() {
                continue;
            }
            let extension = Path::new(&name)
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or_default();
            if !extension.eq_ignore_ascii_case("dat") && !extension.eq_ignore_ascii_case("asset") {
                continue;
            }
            scanned_definitions += 1;
            if scanned_definitions > 20_000 {
                return Err(MapError("definition budget exceeds 20000 files".into()));
            }
            let bytes = read_regular_file(&root, &path, 1024 * 1024)?;
            total_bytes += bytes.len();
            if total_bytes > 64 * 1024 * 1024 {
                return Err(MapError("definition text budget exceeds 64 MiB".into()));
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            let Ok(report) = native_dat::parse_report(text.trim_start_matches('\u{feff}')) else {
                continue;
            };
            let document = &report.document;
            let Some(guid) =
                definition_guid(&document.root).and_then(crate::source::canonical_guid)
            else {
                continue;
            };
            if !wanted.contains(&guid) {
                continue;
            }
            if !report.diagnostics.is_empty() {
                return Err(MapError(format!(
                    "selected definition has text diagnostics: {path}"
                )));
            }
            if resolved.contains_key(&guid) {
                return Err(MapError(format!(
                    "ambiguous duplicate definition GUID {guid}"
                )));
            }
            let body = document
                .root
                .get("Asset")
                .and_then(Value::as_object)
                .unwrap_or(&document.root);
            let kind = document
                .root
                .get("Metadata")
                .and_then(Value::as_object)
                .and_then(|m| m.get_str("Type"))
                .or_else(|| document.root.get_str("Type"))
                .ok_or_else(|| MapError(format!("selected definition missing Type: {path}")))?;
            ensure_core_definition(&root, &path, body, bundle)?;
            let legacy_id = body
                .get_str("ID")
                .map(|id| {
                    id.parse::<u16>()
                        .map_err(|_| MapError(format!("invalid ID in {path}")))
                })
                .transpose()?;
            let name = Path::new(&name)
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned();
            let (prefab_path, texture_path, mask_path) = if ["Small", "Medium", "Large"]
                .iter()
                .any(|expected| kind.eq_ignore_ascii_case(expected))
            {
                let relative_object =
                    if let Some(override_path) = body.get_str("Bundle_Override_Path") {
                        safe_asset_path(override_path.trim_start_matches('/'))?
                    } else if body
                        .get_str("Bundle_Path_Include_Filename")
                        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
                    {
                        path.strip_prefix("Bundles/")
                            .and_then(|path| path.rsplit_once('.').map(|(path, _)| path))
                            .ok_or_else(|| MapError("invalid object definition path".into()))?
                            .to_owned()
                    } else {
                        path.strip_prefix("Bundles/")
                            .and_then(|path| path.rsplit_once('/').map(|(path, _)| path))
                            .ok_or_else(|| MapError("invalid object definition path".into()))?
                            .to_owned()
                    };
                (
                    Some(safe_asset_path(&format!(
                        "{prefix}/{relative_object}/Object.prefab"
                    ))?),
                    None,
                    None,
                )
            } else if kind.split(',').next() == Some("SDG.Unturned.LandscapeMaterialAsset") {
                (
                    None,
                    reference_path(body, "Texture", bundle, &prefix)?,
                    reference_path(body, "Mask", bundle, &prefix)?,
                )
            } else {
                return Err(MapError(format!(
                    "unsupported selected definition type {kind}"
                )));
            };
            let physics_material = body.get_str("Physics_Material").map(str::to_owned);
            let rubble_destroy = prefab_path.is_some() && has_destroy_rubble(body)?;
            let definition = ResolvedDefinition {
                guid,
                name,
                kind: kind.to_owned(),
                legacy_id,
                prefab_path,
                texture_path,
                mask_path,
                physics_material,
                rubble_destroy,
            };
            resolved.insert(definition.guid.clone(), (definition, source(&path, &bytes)));
        }
    }
    let missing = wanted
        .iter()
        .filter(|guid| !resolved.contains_key(*guid))
        .cloned()
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(MapError(format!(
            "missing preview asset definitions: {}",
            missing.join(",")
        )));
    }
    Ok(DefinitionSources {
        config: config_source,
        by_guid: resolved,
        scanned_definitions,
    })
}

fn definition_guid(root: &Dictionary) -> Option<&str> {
    root.get("Metadata")
        .and_then(Value::as_object)
        .and_then(|metadata| metadata.get_str("GUID"))
        .or_else(|| root.get_str("GUID"))
}

fn has_destroy_rubble(body: &Dictionary) -> Result<bool, MapError> {
    // ObjectAsset.PopulateAsset: legacy Interactability.RUBBLE forces DESTROY
    // before consulting the separate Rubble field. Enum.Parse is case-insensitive
    // and accepts numeric values (RUBBLE=6; EObjectRubble NONE=0, DESTROY=1).
    if body.get_str("Interactability").is_some_and(|value| {
        value.trim().eq_ignore_ascii_case("Rubble") || value.trim().parse::<i32>() == Ok(6)
    }) {
        return Ok(true);
    }
    match body.get("Rubble") {
        None => Ok(false),
        Some(Value::String(value))
            if value.trim().eq_ignore_ascii_case("Destroy")
                || value.trim().parse::<i32>() == Ok(1) =>
        {
            Ok(true)
        }
        Some(Value::String(value))
            if value.trim().eq_ignore_ascii_case("None")
                || value.trim().parse::<i32>() == Ok(0) =>
        {
            Ok(false)
        }
        // Other enum spellings/bit combinations are outside this preview reader.
        _ => Err(MapError("unsupported or invalid Rubble enum value".into())),
    }
}

fn ensure_core_definition(
    root: &Path,
    path: &str,
    body: &Dictionary,
    bundle: &str,
) -> Result<(), MapError> {
    if body.get("Exclude_From_Master_Bundle").is_some() {
        return Err(MapError(format!(
            "selected definition is excluded from master bundle: {path}"
        )));
    }
    if body
        .get_str("Master_Bundle_Override")
        .is_some_and(|name| !name.eq_ignore_ascii_case(bundle))
    {
        return Err(MapError(format!(
            "non-core master bundle override in {path}"
        )));
    }
    // A nested config changes the SDK's nearest-directory bundle resolution.
    // Reject it until that bundle is explicitly loaded and checked too.
    let mut directory = Path::new(path).parent();
    while let Some(relative) = directory {
        if relative == Path::new("Bundles") {
            break;
        }
        if root
            .join(relative)
            .join("MasterBundle.dat")
            .try_exists()
            .map_err(io_error)?
        {
            return Err(MapError(format!(
                "nested master bundle is not supported for {path}"
            )));
        }
        directory = relative.parent();
    }
    Ok(())
}

fn reference_path(
    body: &Dictionary,
    key: &str,
    bundle: &str,
    prefix: &str,
) -> Result<Option<String>, MapError> {
    let Some(value) = body.get(key).and_then(Value::as_object) else {
        return Ok(None);
    };
    let name = value.get_str("Name").unwrap_or_default();
    let path = value.get_str("Path").unwrap_or_default();
    if name.is_empty() && path.is_empty() {
        return Ok(None);
    };
    if !name.eq_ignore_ascii_case(bundle) {
        return Err(MapError(format!(
            "{key} reference uses non-core bundle {name}"
        )));
    };
    let path = safe_asset_path(path)?;
    Ok(Some(safe_asset_path(&format!("{prefix}/{path}"))?))
}

fn source(path: &str, bytes: &[u8]) -> SourceFile {
    SourceFile {
        path: path.to_owned(),
        bytes: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
    }
}
fn io_error(error: std::io::Error) -> MapError {
    MapError(error.to_string())
}
fn parse_text(bytes: &[u8]) -> Result<native_dat::Document, MapError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| MapError("core configuration is not UTF-8".into()))?;
    native_dat::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|error| MapError(error.to_string()))
}
/// Fixed-width map references. Text definitions use source::canonical_guid.
fn canonical_guid(guid: &str) -> Result<String, MapError> {
    if guid.len() != 32
        || !guid.bytes().all(|byte| byte.is_ascii_hexdigit())
        || guid.bytes().all(|byte| byte == b'0')
    {
        return Err(MapError("registry requires nonzero 32-digit GUIDs".into()));
    }
    Ok(guid.to_ascii_lowercase())
}
fn safe_asset_path(path: &str) -> Result<String, MapError> {
    if path.is_empty()
        || path.contains(['\\', ':', '\0'])
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(MapError("invalid bundle-relative asset path".into()));
    }
    Ok(path.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intact_rubble_default_uses_sdk_interactability_precedence_and_enum_values() {
        for text in [
            "Rubble Destroy\n",
            "Rubble dEsTrOy\n",
            "Rubble 1\n",
            "Interactability Rubble\nRubble None\n",
            "Interactability 6\n",
        ] {
            let doc = native_dat::parse(text).unwrap();
            assert!(has_destroy_rubble(&doc.root).unwrap());
        }
        for text in [
            "Type Medium\n",
            "Rubble None\n",
            "Rubble 0\n",
            "Interactability Fuel\n",
        ] {
            let doc = native_dat::parse(text).unwrap();
            assert!(!has_destroy_rubble(&doc.root).unwrap());
        }
        for text in ["Rubble\n", "Rubble unknown\n", "Rubble 99\n"] {
            let doc = native_dat::parse(text).unwrap();
            assert!(has_destroy_rubble(&doc.root).is_err());
        }
        let dir = setup();
        let path = dir.path().join("Bundles/Objects/Large/House/House.dat");
        fs::write(
            &path,
            "GUID 0123456789abcdef1032547698badcfe\nType Large\nID 42\nRubble Destroy\n",
        )
        .unwrap();
        let registry =
            resolve_tutorial_definitions(dir.path(), &["0123456789abcdef1032547698badcfe".into()])
                .unwrap();
        assert!(registry.assets[0].rubble_destroy);
    }

    fn setup() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Bundles/Objects/Large/House")).unwrap();
        fs::create_dir_all(dir.path().join("Bundles/Assets/Landscapes/Materials")).unwrap();
        fs::write(dir.path().join("Bundles/MasterBundle.dat"),"Asset_Bundle_Name core.masterbundle\nAsset_Prefix Assets/CoreMasterBundle\nMaster_Bundle_Version 6\n").unwrap();
        fs::write(
            dir.path().join("Bundles/Objects/Large/House/House.dat"),
            "GUID 0123456789abcdef1032547698badcfe\nType Large\nID 42\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn resolves_paths_and_hashes_selected_definitions_without_rewriting() {
        let dir = setup();
        let result =
            resolve_tutorial_definitions(dir.path(), &["0123456789ABCDEF1032547698BADCFE".into()])
                .unwrap();
        assert_eq!(result.assets.len(), 1);
        assert_eq!(
            result.assets[0].prefab_path.as_deref(),
            Some("assets/coremasterbundle/objects/large/house/object.prefab")
        );
        assert_eq!(result.assets[0].legacy_id, Some(42));
        assert_eq!(result.sources.len(), 2);
        let before = fs::read(dir.path().join("Bundles/Objects/Large/House/House.dat")).unwrap();
        assert_eq!(
            result.sources[1].sha256,
            format!("{:x}", Sha256::digest(&before))
        );
        assert!(
            resolve_tutorial_definitions(dir.path(), &["11111111111111111111111111111111".into()])
                .is_err()
        );
        fs::copy(
            dir.path().join("Bundles/Objects/Large/House/House.dat"),
            dir.path().join("Bundles/Objects/Large/House/Other.dat"),
        )
        .unwrap();
        assert!(
            resolve_tutorial_definitions(dir.path(), &["0123456789abcdef1032547698badcfe".into()])
                .is_err()
        );
    }

    #[test]
    fn material_references_are_prefixed_once_and_paths_checked() {
        let doc=native_dat::parse("Texture\n{\nName core.masterbundle\nPath Terrain/Materials/Grass.png\n}\nMask\n{\nName\nPath\n}\n").unwrap();
        assert_eq!(
            reference_path(
                &doc.root,
                "Texture",
                "core.masterbundle",
                "assets/coremasterbundle"
            )
            .unwrap()
            .as_deref(),
            Some("assets/coremasterbundle/terrain/materials/grass.png")
        );
        assert_eq!(
            reference_path(
                &doc.root,
                "Mask",
                "core.masterbundle",
                "assets/coremasterbundle"
            )
            .unwrap(),
            None
        );
        for path in ["../bad", "/root", "a//b", "D:/bad", "a\\b", "a/./b"] {
            assert!(safe_asset_path(path).is_err());
        }
    }

    #[test]
    fn source_bundle_changes_are_not_silently_ignored() {
        let dir = setup();
        fs::write(
            dir.path()
                .join("Bundles/Objects/Large/House/MasterBundle.dat"),
            "Asset_Bundle_Name other.masterbundle\n",
        )
        .unwrap();
        assert!(
            resolve_tutorial_definitions(dir.path(), &["0123456789abcdef1032547698badcfe".into()])
                .unwrap_err()
                .0
                .contains("nested")
        );
    }

    #[test]
    fn text_guid_spellings_share_identity_but_map_references_stay_compact() {
        let dir = setup();
        let wanted = ["0123456789abcdef1032547698badcfe".to_owned()];
        let dashed = "01234567-89ab-cdef-1032-547698badcfe";
        let invalid = "0123456-789ab-cdef-1032-547698badcfe";
        let house = dir.path().join("Bundles/Objects/Large/House/House.dat");
        let other = house.with_file_name("Other.dat");
        fs::write(&other, format!("GUID {dashed}\nType Large\nID 43\n")).unwrap();
        let resolve = || resolve_tutorial_definitions(dir.path(), &wanted);
        assert!(resolve().unwrap_err().0.contains("ambiguous duplicate"));
        fs::remove_file(house).unwrap();
        assert_eq!(resolve().unwrap().assets[0].legacy_id, Some(43));
        fs::write(
            &other,
            format!("Metadata\n{{\nGUID {dashed}\nType Large\n}}\nAsset\n{{\nID 44\n}}\n"),
        )
        .unwrap();
        assert_eq!(resolve().unwrap().assets[0].legacy_id, Some(44));
        assert!(resolve_tutorial_definitions(dir.path(), &[dashed.into()]).is_err());
        let cfg = dir.path().join("Bundles/MasterBundle.dat");
        let base = fs::read_to_string(&cfg).unwrap();
        fs::write(&cfg, format!("{base}Metadata\n{{\nGUID {dashed}\n}}\n")).unwrap();
        assert!(resolve().unwrap_err().0.contains("ambiguous master"));
        fs::write(&cfg, format!("{base}GUID {invalid}\n")).unwrap();
        assert_eq!(resolve().unwrap().assets[0].legacy_id, Some(44));
        fs::write(&other, format!("GUID {invalid}\nType Large\nID 43\n")).unwrap();
        assert!(resolve().is_err());
    }

    #[test]
    fn metadata_guid_keeps_the_correct_file_and_preview_order() {
        let dir = setup();
        let path = "Bundles/Objects/A.asset";
        let a = "0123456789abcdef1032547698badcfe";
        let b = "facefacefacefacefacefacefaceface";
        fs::write(
            dir.path().join(path),
            format!("Metadata\n{{\nGUID {b}\nType Medium\n}}\nAsset\n{{\nID 7\n}}\n"),
        )
        .unwrap();
        let chosen = [b.to_uppercase(), a.into()];
        let resolved = resolve_tutorial_sources(dir.path(), &chosen).unwrap();
        assert_eq!(resolved.by_guid[b].1.path, path);
        assert_eq!(resolved.by_guid[b].0.legacy_id, Some(7));
        let registry = resolve_tutorial_definitions(dir.path(), &chosen).unwrap();
        assert_eq!(registry.assets[0].guid, a);
        assert_eq!(registry.sources[1].path, path);
        let value = serde_json::to_value(&registry).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 3);
        assert_eq!(value["assets"][1]["guid"], b);
        assert_eq!(value["sources"][0]["path"], "Bundles/MasterBundle.dat");
        assert_eq!(value["scanned_definitions"], 2);
        let mut reversed = chosen;
        reversed.reverse();
        assert_eq!(
            value,
            serde_json::to_value(resolve_tutorial_definitions(dir.path(), &reversed).unwrap())
                .unwrap()
        );
    }

    #[test]
    fn master_config_cannot_impersonate_a_selected_source() {
        let dir = setup();
        let path = dir.path().join("Bundles/MasterBundle.dat");
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str("GUID 01234567-89AB-CDEF-1032-547698BADCFE\n");
        fs::write(path, text).unwrap();
        assert!(
            resolve_tutorial_definitions(dir.path(), &["0123456789abcdef1032547698badcfe".into()])
                .unwrap_err()
                .0
                .contains("ambiguous")
        );
    }
}
