use std::{path::PathBuf, sync::Arc};

/// Independent ceilings for each table and for the entire multi-generation cache.
pub const MAX_ENTRIES: usize = 65_536;
pub const MAX_METADATA_BYTES: usize = 16 * 1024 * 1024;
const MAX_FORMAT: usize = 128;
const MAX_PATH: usize = 1024;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    Model,
    Texture,
    Sound,
    Animation,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Key {
    /// Digest of the authenticated package/manifest, not a local load counter.
    pub generation: [u8; 32],
    pub kind: Kind,
    pub id: u64,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub key: Key,
    /// Complete decoding contract, including version and any external
    /// interpretation (e.g. channel layout or texture dimensions).
    pub format: Arc<str>,
    /// Exact encoded length and digest. For a prepared range, both refer to
    /// the range; only use get_or_load for complete files.
    pub bytes: usize,
    pub sha256: [u8; 32],
    /// Portable slash-separated path relative to the immutable package root.
    pub path: PathBuf,
}

impl Entry {
    fn validate(&self) -> Result<(), String> {
        if self.bytes == 0 {
            return Err("empty resource input".into());
        }
        let format = &self.format;
        if format.is_empty()
            || format.len() > MAX_FORMAT
            || format.trim() != &**format
            || format.chars().any(char::is_control)
        {
            return Err("invalid resource format".into());
        }
        let path = self.path.to_str().ok_or("non-UTF8 resource path")?;
        if path.len() > MAX_PATH
            || path.contains(['\\', ':'])
            || path.chars().any(char::is_control)
            || path
                .split('/')
                .any(|p| p.is_empty() || p == "." || p.ends_with(['.', ' ']))
        {
            return Err("invalid relative resource path".into());
        }
        Ok(())
    }
}

/// Sorted once in memory. Lookups borrow the description without opening a
/// file, hashing payloads or allocating auxiliary maps per generation.
#[derive(Debug)]
pub struct Registry {
    entries: Box<[Entry]>,
    metadata_bytes: usize,
}

impl Registry {
    pub fn new(mut entries: Vec<Entry>) -> Result<Self, String> {
        if entries.len() > MAX_ENTRIES {
            return Err("too many resource entries".into());
        }
        let mut bytes = size_of::<Self>() + entries.len() * size_of::<Entry>();
        for entry in &entries {
            entry.validate()?;
            // Count retained path capacity and charge even shared format text
            // per row. Reject hostile spare capacity as well as long paths.
            bytes = bytes
                .checked_add(entry.path.capacity())
                .and_then(|n| n.checked_add(entry.format.len()))
                .filter(|&n| n <= MAX_METADATA_BYTES)
                .ok_or("resource registry metadata budget exceeded")?;
        }
        entries.sort_unstable_by_key(|e| e.key);
        if entries.windows(2).any(|p| p[0].key == p[1].key) {
            return Err("duplicate resource key".into());
        }
        Ok(Self {
            entries: entries.into_boxed_slice(),
            metadata_bytes: bytes,
        })
    }

    pub fn get(&self, key: Key) -> Option<&Entry> {
        self.entries
            .binary_search_by_key(&key, |e| e.key)
            .ok()
            .map(|i| &self.entries[i])
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Logical metadata, excluding Arc headers and allocator overhead.
    pub fn metadata_bytes(&self) -> usize {
        self.metadata_bytes
    }
}
