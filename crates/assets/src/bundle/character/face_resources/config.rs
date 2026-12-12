//! CONTENT-015 pure config admission, using the existing SDK-derived DAT grammar.
//! This is the selected core generation6 profile, not a general bundle loader.
use native_dat::{Dictionary, ParseOptions, Value};

const MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Config {
    pub(super) asset_prefix: String,
    pub(super) generation: u32,
}

pub(super) fn parse(bytes: &[u8]) -> Result<Config, String> {
    if bytes.len() > MAX_BYTES {
        return Err("Face config exceeds64KiB before UTF8/DAT parsing".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|e| format!("Face config UTF8: {e}"))?;
    // Standard UTF8 BOM is transport syntax, not part of the first DAT key.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let document = native_dat::parse_with_options(
        text,
        ParseOptions {
            max_input_bytes: MAX_BYTES,
            max_depth: 128,
            max_tokens: MAX_BYTES,
            max_nodes: MAX_BYTES + 1,
            max_diagnostics: 256,
        },
    )
    .map_err(|e| format!("Face config DAT: {e}"))?;
    // Strict public parse rejects all diagnostics, including ASCII-folded
    // duplicates. Never recover the dictionary's last-value-wins replacement.
    let root = &document.root;
    if required(root, "Asset_Bundle_Name")? != "core.masterbundle" {
        return Err("Face config requires exact Asset_Bundle_Name core.masterbundle".into());
    }
    let prefix = required(root, "Asset_Prefix")?;
    validate_path(prefix, false)?;
    // Malformed relevant fields are refused even if the preferred field would
    // otherwise shadow the fallback. Numeric precedence itself matches SDK.
    let master = version(root, "Master_Bundle_Version")?;
    let legacy = version(root, "Asset_Bundle_Version")?;
    let generation = master.or(legacy).unwrap_or(2);
    if generation != 6 {
        return Err(format!(
            "Face config unsupported effective generation{generation}; requires6"
        ));
    }
    Ok(Config {
        asset_prefix: prefix.into(),
        generation: 6,
    })
}

fn required<'a>(root: &'a Dictionary, key: &str) -> Result<&'a str, String> {
    root.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Face config {key} must be a scalar string"))
}
fn version(root: &Dictionary, key: &str) -> Result<Option<i32>, String> {
    root.get(key)
        .map(|node| {
            let value = node
                .as_str()
                .ok_or_else(|| format!("Face config {key} must be a scalar Int32"))?;
            value
                .trim_ascii()
                .parse::<i32>()
                .map_err(|_| format!("Face config malformed Int32 {key}"))
        })
        .transpose()
}

/// Prefix is a relative ASCII path. A single terminal slash remains authored.
/// The request may begin with one slash because SDK formatAssetPath handles it.
fn validate_path(path: &str, allow_leading: bool) -> Result<(), String> {
    if path.is_empty() || path.len() > MAX_BYTES {
        return Err("Face config/request path is empty or exceeds64KiB".into());
    }
    if !path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.' | b' '))
    {
        return Err(
            "Face config/request requires safe ASCII path; no backslash/colon/control/escape"
                .into(),
        );
    }
    let relative = if allow_leading {
        path.strip_prefix('/').unwrap_or(path)
    } else {
        path
    };
    let relative = relative.strip_suffix('/').unwrap_or(relative);
    if relative.is_empty()
        || relative
            .split('/')
            .any(|p| p.is_empty() || p.trim_ascii() != p || p == "." || p == "..")
    {
        return Err(
            "Face config/request forbids absolute prefix, traversal or empty interior segment"
                .into(),
        );
    }
    Ok(())
}

impl Config {
    pub(super) fn formatted(&self, key: &str) -> Result<String, String> {
        validate_path(&self.asset_prefix, false)?;
        validate_path(key, true)?;
        if self.generation != 6 {
            return Err("Face config formatting requires admitted generation6".into());
        }
        // SDK204..221 concatenates without normalization in either slash case.
        // Both supplied slashes therefore remain doubled; the two fixed C015
        // requested keys have no initial slash. No basename/extension retry.
        let separator = !self.asset_prefix.ends_with('/') && !key.starts_with('/');
        let length = self
            .asset_prefix
            .len()
            .checked_add(key.len())
            .and_then(|n| n.checked_add(usize::from(separator)))
            .filter(|n| *n <= MAX_BYTES)
            .ok_or("Formatted face path exceeds64KiB before allocation")?;
        let mut result = String::new();
        result
            .try_reserve_exact(length)
            .map_err(|e| format!("Formatted face path allocation: {e}"))?;
        result.push_str(&self.asset_prefix);
        if separator {
            result.push('/');
        }
        result.push_str(key);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = "Asset_Bundle_Name core.masterbundle\nAsset_Prefix Assets/CoreMasterBundle\nMaster_Bundle_Version 6\n";
    fn with_prefix(prefix: &str) -> String {
        format!(
            "Asset_Bundle_Name core.masterbundle\nAsset_Prefix \"{prefix}\"\nMaster_Bundle_Version 6\n"
        )
    }
    #[test]
    fn sdk_slash_branches_preserve_spelling_without_normalization_or_retry() {
        let config = parse(BASE.as_bytes()).unwrap();
        assert_eq!(config.asset_prefix, "Assets/CoreMasterBundle");
        assert_eq!(config.generation, 6);
        let key = "Items/Faces/0/Texture.png";
        assert_eq!(
            config.formatted(key).unwrap(),
            "Assets/CoreMasterBundle/Items/Faces/0/Texture.png"
        );
        assert_eq!(
            config.formatted(&format!("/{key}")).unwrap(),
            config.formatted(key).unwrap()
        );
        let trailing = parse(with_prefix("Assets/CoreMasterBundle/").as_bytes()).unwrap();
        assert_eq!(
            trailing.formatted(key).unwrap(),
            config.formatted(key).unwrap()
        );
        assert_eq!(
            trailing.formatted(&format!("/{key}")).unwrap(),
            "Assets/CoreMasterBundle//Items/Faces/0/Texture.png"
        );
        assert_eq!(
            config.formatted("Items/Faces/0/Emission.png").unwrap(),
            "Assets/CoreMasterBundle/Items/Faces/0/Emission.png"
        );
    }
    #[test]
    fn public_dat_bom_case_comments_and_scalar_quoting_are_reused() {
        let bytes = "\u{feff}//comment\r\nasset_bundle_name \"core.masterbundle\"\r\nASSET_PREFIX \"Assets/My CoreBundle/\"\r\nmaster_bundle_version \" +6 \"\r\n";
        let config = parse(bytes.as_bytes()).unwrap();
        assert_eq!(config.asset_prefix, "Assets/My CoreBundle/");
        assert_eq!(config.generation, 6);
    }
    #[test]
    fn effective_generation_uses_master_then_legacy_then_sdk_default2() {
        let no_version = BASE.replace("Master_Bundle_Version 6\n", "");
        assert!(
            parse(no_version.as_bytes())
                .unwrap_err()
                .contains("generation2")
        );
        assert_eq!(
            parse(
                BASE.replace("Master_Bundle_Version", "Asset_Bundle_Version")
                    .as_bytes()
            )
            .unwrap()
            .generation,
            6
        );
        assert_eq!(
            parse(format!("{BASE}Asset_Bundle_Version 5\n").as_bytes())
                .unwrap()
                .generation,
            6
        );
        assert!(
            parse(
                BASE.replace("6\n", "5\nAsset_Bundle_Version 6\n")
                    .as_bytes()
            )
            .is_err()
        );
        for value in ["", "no", "6.0", "2147483648", "-6", "0", "2", "7"] {
            assert!(
                parse(
                    BASE.replace(
                        "Master_Bundle_Version 6",
                        &format!("Master_Bundle_Version \"{value}\"")
                    )
                    .as_bytes()
                )
                .is_err(),
                "{value}"
            );
        }
        assert!(parse(format!("{BASE}Asset_Bundle_Version invalid\n").as_bytes()).is_err());
    }
    #[test]
    fn duplicate_relevant_keys_never_use_public_dictionary_last_value_wins() {
        for duplicate in [
            "asset_bundle_name core.masterbundle",
            "asset_prefix Assets/Other",
            "master_bundle_version 6",
        ] {
            assert!(
                parse(format!("{BASE}{duplicate}\n").as_bytes())
                    .unwrap_err()
                    .contains("duplicate key")
            );
        }
        let bytes = BASE.replace(
            "Master_Bundle_Version 6",
            "Asset_Bundle_Version 6\nasset_bundle_version 6",
        );
        assert!(
            parse(bytes.as_bytes())
                .unwrap_err()
                .contains("duplicate key")
        );
    }
    #[test]
    fn relevant_flags_containers_missing_and_wrong_bundle_are_refused() {
        for key in ["Asset_Bundle_Name", "Asset_Prefix", "Master_Bundle_Version"] {
            let original = BASE.lines().find(|line| line.starts_with(key)).unwrap();
            for value in ["", "{}", "[]"] {
                assert!(
                    parse(BASE.replace(original, &format!("{key} {value}")).as_bytes()).is_err()
                );
            }
        }
        assert!(
            parse(
                BASE.replace("core.masterbundle", "CORE.MASTERBUNDLE")
                    .as_bytes()
            )
            .is_err()
        );
        assert!(
            parse(
                BASE.replace("Asset_Prefix Assets/CoreMasterBundle\n", "")
                    .as_bytes()
            )
            .is_err()
        );
        assert!(parse(b"\xff").is_err());
    }
    #[test]
    fn unsafe_prefixes_and_requests_are_rejected_without_path_cleanup() {
        for prefix in [
            "",
            " ",
            "Assets/ Core",
            "Assets/Core ",
            "/Assets/Core",
            "Assets//Core",
            "Assets/Core//",
            "Assets/../Core",
            "Assets/./Core",
            "Assets\\Core",
            "C:/Assets",
            "Assets/\0Core",
            "Assets/é",
            "Assets/*",
            "Assets/%2e%2e",
        ] {
            assert!(parse(with_prefix(prefix).as_bytes()).is_err(), "{prefix:?}");
        }
        let config = parse(BASE.as_bytes()).unwrap();
        for key in [
            "",
            "//Items/Face",
            "Items//Faces",
            "../Texture.png",
            "Items/./Texture.png",
            "Items\\Texture.png",
            "C:/Texture.png",
            "Items/\0Texture.png",
        ] {
            assert!(config.formatted(key).is_err(), "{key:?}");
        }
    }
    #[test]
    fn exact64k_input_passes_and_plus_one_stops_before_utf8_or_dat() {
        let mut exact = BASE.as_bytes().to_vec();
        exact.push(b'/');
        exact.resize(MAX_BYTES, b'x'); // SDK DAT comment at token boundary.
        assert_eq!(parse(&exact).unwrap().generation, 6);
        exact.push(0xff);
        assert!(parse(&exact).unwrap_err().contains("before UTF8/DAT"));
        let config = parse(BASE.as_bytes()).unwrap();
        let available = MAX_BYTES - config.asset_prefix.len() - 1;
        assert_eq!(
            config.formatted(&"x".repeat(available)).unwrap().len(),
            MAX_BYTES
        );
        assert!(config.formatted(&"x".repeat(available + 1)).is_err());
    }
}
