//! Identity supplied by the caller is explicit; a numeric folder is not proof of Workshop ownership.
use clap::ValueEnum;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    #[default]
    Unknown,
    Sdk,
    Original,
    Workshop,
}

#[derive(Serialize)]
pub struct Origin {
    pub kind: SourceKind,
    pub workshop_id: Option<u64>,
    pub version: Option<String>,
    pub identity_evidence: &'static str,
    pub rights_status: &'static str,
}
impl Origin {
    pub fn new(
        kind: SourceKind,
        workshop_id: Option<u64>,
        version: Option<String>,
    ) -> Result<Self, &'static str> {
        if (kind == SourceKind::Workshop) != workshop_id.is_some() {
            return Err(
                "--source-kind workshop requires --workshop-id; other sources cannot carry a Workshop ID",
            );
        }
        Ok(Self {
            kind,
            workshop_id,
            version,
            identity_evidence: "caller_supplied_not_verified_with_steam",
            rights_status: "not_assessed",
        })
    }
}

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Hash containers with bounded memory. Never unpack or execute their contents.
/// The 8 GiB limit is an inventory work budget, not a supported asset size or a system requirement.
pub fn fingerprint(path: &Path) -> io::Result<(u64, String, Vec<u8>)> {
    let before = fs::symlink_metadata(path)?;
    let size = before.len();
    if size > 8 * 1024 * 1024 * 1024 {
        return Err(io::Error::other(
            "Container exceeds the 8 GiB inventory hashing budget",
        ));
    }
    let mut file = fs::File::open(path)?.take(size.saturating_add(1));
    let mut buffer = vec![0_u8; 64 * 1024];
    let mut header = vec![];
    let mut hash = Sha256::new();
    let mut count = 0_u64;
    loop {
        let length = file.read(&mut buffer)?;
        if length == 0 {
            break;
        }
        if header.len() < 64 {
            header.extend_from_slice(&buffer[..length.min(64 - header.len())]);
        }
        count += length as u64;
        hash.update(&buffer[..length]);
    }
    let after = fs::symlink_metadata(path)?;
    if count != size || after.len() != size || before.modified().ok() != after.modified().ok() {
        return Err(io::Error::other(
            "File changed while being inventoried; retry with a stable source",
        ));
    }
    Ok((count, format!("{:x}", hash.finalize()), header))
}

pub fn canonical_guid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let compact: String = if trimmed.len() == 32 {
        trimmed.to_owned()
    } else if trimmed.len() == 36
        && [8, 13, 18, 23]
            .iter()
            .all(|i| trimmed.as_bytes()[*i] == b'-')
    {
        trimmed.chars().filter(|c| *c != '-').collect()
    } else {
        return None;
    };
    (compact.len() == 32
        && compact.bytes().all(|b| b.is_ascii_hexdigit())
        && compact.bytes().any(|b| b != b'0'))
    .then(|| compact.to_ascii_lowercase())
}

pub fn safe_relative_reference(value: &str) -> bool {
    let normalized = value.replace('\\', "/");
    !normalized.is_empty()
        && !normalized.starts_with('/')
        && !normalized.contains(':')
        && !normalized.split('/').any(|part| part == "..")
}
