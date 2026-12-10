//! Installed tag names are read from the audited player TagManager layout.
//! Numeric mapping evidence is documented separately from the SDK YAML names.
use super::*;

#[derive(Clone, Debug, Serialize)]
pub struct TagCatalog {
    pub sdk_revision: &'static str,
    pub sdk_tag_manager_sha256: &'static str,
    pub unity_version: String,
    pub serialized_format: u32,
    pub endianness: u8,
    pub target_platform: i32,
    pub object_path_id: String,
    pub object_bytes: u64,
    pub object_class_id: i32,
    pub object_sha256: String,
    pub custom_tags: Vec<String>,
    pub layers: Vec<String>,
    pub numeric_mapping_evidence: &'static str,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TagNameStatus {
    BuiltIn,
    InstalledCustom,
    UnknownId,
    Unavailable,
}
#[derive(Clone, Debug, Serialize)]
pub struct TagName {
    pub status: TagNameStatus,
    pub name: Option<String>,
    pub diagnostic: Option<String>,
}
impl TagName {
    pub(super) fn unavailable(reason: &str) -> Self {
        Self {
            status: TagNameStatus::Unavailable,
            name: None,
            diagnostic: Some(reason.into()),
        }
    }
}
impl TagCatalog {
    pub fn resolve(&self, id: Option<u16>) -> TagName {
        let Some(id) = id else {
            return TagName::unavailable("Owner raw tag ID missing/malformed/unavailable");
        };
        // Unity player ushort encoding, independently documented by AssetRipper
        // f60b38cc TagManagerExtensions. ID4 is reserved, not MainCamera.
        let builtin = match id {
            0 => Some("Untagged"),
            1 => Some("Respawn"),
            2 => Some("Finish"),
            3 => Some("EditorOnly"),
            5 => Some("MainCamera"),
            6 => Some("Player"),
            7 => Some("GameController"),
            _ => None,
        };
        if let Some(name) = builtin {
            return TagName {
                status: TagNameStatus::BuiltIn,
                name: Some(name.into()),
                diagnostic: None,
            };
        }
        if let Some(index) = id.checked_sub(20000)
            && let Some(name) = self.custom_tags.get(usize::from(index))
            && !name.is_empty()
        {
            return TagName {
                status: TagNameStatus::InstalledCustom,
                name: Some(name.clone()),
                diagnostic: None,
            };
        }
        TagName {
            status: TagNameStatus::UnknownId,
            name: None,
            diagnostic: Some(format!(
                "Unmapped raw tag ID{id}; no parent/visual fallback"
            )),
        }
    }
}

/// Same bounded/version-pinned reader as legacy ladder verification. Caller
/// fingerprints globalgamemanagers before/after to scope the object identity.
pub fn read_tag_catalog(path: &Path) -> ImportResult<TagCatalog> {
    let (file, index) = super::super::tag_manager_file(path)?;
    let bytes = file
        .read_object_bytes(index, 64 * 1024)
        .map_err(text_error)?;
    let (custom_tags, layers) = parse_prefix(&bytes)?;
    let object = &file.objects[index];
    Ok(TagCatalog {
        sdk_revision: "c8f74c43e229e0510f246b17c0650c050ae0d203",
        sdk_tag_manager_sha256: "866c7e633a8b78234b2cdf7180eaa84b6a0508629ca035d0c846449f50ab7255",
        unity_version: file.unity_version.full_version.clone(),
        serialized_format: file.header.version.0,
        endianness: file.header.endianness,
        target_platform: file.target_platform,
        object_path_id: object.path_id.to_string(),
        object_bytes: object.byte_size,
        object_class_id: object.class_id,
        object_sha256: format!("{:x}", Sha256::digest(&bytes)),
        custom_tags,
        layers,
        numeric_mapping_evidence: "AssetRipper/f60b38cc3726ae8dd7097c5ad2744b6e4f35f893/TagManagerExtensions; SDK names audited separately",
    })
}

pub(in super::super) fn parse_prefix(bytes: &[u8]) -> ImportResult<(Vec<String>, Vec<String>)> {
    use std::io::{Cursor, Seek, SeekFrom};
    if bytes.len() > 64 * 1024 {
        return Err("TagManager object exceeds64KiB".into());
    }
    let mut cursor = Cursor::new(bytes);
    let names = |cursor: &mut Cursor<&[u8]>| -> ImportResult<Vec<String>> {
        let mut word = [0; 4];
        cursor.read_exact(&mut word).map_err(text_error)?;
        let count = u32::from_le_bytes(word) as usize;
        if count > 256 {
            return Err("TagManager name count exceeds256".into());
        }
        let mut names = Vec::with_capacity(count);
        let mut seen = BTreeSet::new();
        for _ in 0..count {
            cursor.read_exact(&mut word).map_err(text_error)?;
            let len = u32::from_le_bytes(word) as usize;
            if len > 256 {
                return Err("TagManager name exceeds256bytes".into());
            }
            let mut raw = vec![0; len];
            cursor.read_exact(&mut raw).map_err(text_error)?;
            let name = String::from_utf8(raw).map_err(text_error)?;
            if name.chars().any(char::is_control)
                || (!name.is_empty() && !seen.insert(name.clone()))
            {
                return Err("Duplicate/invalid TagManager name".into());
            }
            names.push(name);
            let aligned = cursor
                .position()
                .checked_add(3)
                .ok_or("TagManager alignment overflow")?
                & !3;
            if aligned > bytes.len() as u64 {
                return Err("Truncated TagManager string alignment".into());
            }
            cursor.seek(SeekFrom::Start(aligned)).map_err(text_error)?;
        }
        Ok(names)
    };
    let tags = names(&mut cursor)?;
    let layers = names(&mut cursor)?;
    if layers.len() != 32 {
        return Err("TagManager requires32 layer slots".into());
    }
    Ok((tags, layers))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn prefix(tags: &[&str], layers: &[&str]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for names in [tags, layers] {
            bytes.extend_from_slice(&(names.len() as u32).to_le_bytes());
            for name in names {
                bytes.extend_from_slice(&(name.len() as u32).to_le_bytes());
                bytes.extend_from_slice(name.as_bytes());
                while bytes.len() % 4 != 0 {
                    bytes.push(0);
                }
            }
        }
        bytes
    }
    #[test]
    fn bounded_names_reject_truncation_duplicate_and_shape_before_mapping() {
        let good = prefix(&["Ground", "Ladder"], &[""; 32]);
        let (names, layers) = parse_prefix(&good).unwrap();
        assert_eq!(names, ["Ground", "Ladder"]);
        assert_eq!(layers.len(), 32);
        for cut in 0..good.len() {
            assert!(parse_prefix(&good[..cut]).is_err());
        }
        assert!(parse_prefix(&prefix(&["Ground", "Ground"], &[""; 32])).is_err());
        assert!(parse_prefix(&prefix(&["Ground"], &[""; 31])).is_err());
        assert!(parse_prefix(&257_u32.to_le_bytes()).is_err());
        assert!(parse_prefix(&prefix(&[&"x".repeat(257)], &[""; 32])).is_err());
    }
    #[test]
    fn builtins_reserved_id_and_installed_custom_mapping_are_separate() {
        let catalog = TagCatalog {
            sdk_revision: "synthetic",
            sdk_tag_manager_sha256: "synthetic",
            unity_version: "2022.3.62f3".into(),
            serialized_format: 22,
            endianness: 0,
            target_platform: 19,
            object_path_id: "1".into(),
            object_bytes: 64,
            object_class_id: 78,
            object_sha256: "a".repeat(64),
            custom_tags: vec!["Ground".into(), "Ladder".into()],
            layers: vec![String::new(); 32],
            numeric_mapping_evidence: "synthetic",
        };
        assert_eq!(catalog.resolve(Some(0)).name.as_deref(), Some("Untagged"));
        assert_eq!(catalog.resolve(Some(5)).name.as_deref(), Some("MainCamera"));
        assert_eq!(catalog.resolve(Some(4)).status, TagNameStatus::UnknownId);
        assert_eq!(catalog.resolve(Some(20000)).name.as_deref(), Some("Ground"));
        assert_eq!(
            catalog.resolve(Some(20001)).status,
            TagNameStatus::InstalledCustom
        );
        assert_eq!(
            catalog.resolve(Some(20002)).status,
            TagNameStatus::UnknownId
        );
        assert_eq!(catalog.resolve(None).status, TagNameStatus::Unavailable);
    }
}
