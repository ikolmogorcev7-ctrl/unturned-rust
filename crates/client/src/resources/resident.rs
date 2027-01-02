use super::{Entry, Key, Kind, MAX_ENTRIES, MAX_METADATA_BYTES, Registry};
use crate::character_cpu::read_input;
use std::{
    any::Any,
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub budget: usize,
    /// Unique resident payload charged by the decoders, not transient input.
    pub bytes: usize,
    pub entries: usize,
    pub high_water_bytes: usize,
    /// Separate admission limit for encoded bytes + one decoded candidate.
    pub staging_budget: usize,
    /// Admitted staging charges, including candidates rejected at publication.
    /// Conservative reservations include explicit decoder workspace. This
    /// is not a measurement of allocator overhead or parser internals.
    pub staging_peak: usize,
    pub peak_with_candidate: usize,
    /// Logical cache index storage, separate from Registry::metadata_bytes.
    pub metadata_bytes: usize,
    pub hits: u64,
    /// Absent content, including attempts which subsequently fail.
    pub misses: u64,
    /// Includes explicit clear_unused removals.
    pub evictions: u64,
    /// Successfully verified whole files and bytes read by get_or_load.
    pub files: u64,
    pub bytes_read: u64,
    /// Decoder calls and prepared-data adapter calls, including errors.
    pub decodes: u64,
    pub prepares: u64,
    pub errors: u64,
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct Content {
    generation: [u8; 32],
    kind: Kind,
    format: Arc<str>,
    bytes: usize,
    sha256: [u8; 32],
}

impl From<&Entry> for Content {
    fn from(e: &Entry) -> Self {
        Self {
            generation: e.key.generation,
            kind: e.key.kind,
            format: Arc::clone(&e.format),
            bytes: e.bytes,
            sha256: e.sha256,
        }
    }
}

// Erase the handle, not T: consumers can also store Arc<[u8]> or Arc<str>.
trait Handle: Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn unused(&mut self) -> bool;
}

impl<T: ?Sized + Send + Sync + 'static> Handle for Arc<T> {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn unused(&mut self) -> bool {
        // One atomic uniqueness check, conservative even for external Weak.
        Arc::get_mut(self).is_some()
    }
}

struct Slot {
    value: Box<dyn Handle>,
    bytes: usize,
    metadata: usize,
    last: u64,
}

/// Only mutate on the existing loading owner. Hits use indexed lookups;
/// the ordered index walks eviction candidates only under pressure or on clear.
pub struct Cache {
    slots: HashMap<Content, Slot>,
    order: BTreeMap<u64, Content>,
    clock: u64,
    stats: Stats,
}

impl Cache {
    pub fn new(budget: usize) -> Self {
        Self::with_staging(budget, budget.saturating_mul(2))
    }
    pub fn with_staging(budget: usize, staging_budget: usize) -> Self {
        Self {
            slots: HashMap::new(),
            order: BTreeMap::new(),
            clock: 0,
            stats: Stats {
                budget,
                staging_budget,
                metadata_bytes: size_of::<Self>(),
                ..Stats::default()
            },
        }
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// The caller supplies a stable package root and the consumer's encoded
    /// size limit. Reserve the declared output plus scratch before opening
    /// anything. On hits neither the root nor the file is touched.
    pub fn get_or_load<T: ?Sized + Send + Sync + 'static>(
        &mut self,
        registry: &Registry,
        key: Key,
        root: &Path,
        limit: usize,
        decode_budget: usize,
        decode: impl FnOnce(Vec<u8>) -> Result<(Arc<T>, usize), String>,
    ) -> Result<Arc<T>, String> {
        self.resolve(registry, key, limit, true, decode_budget, |entry, stats| {
            let root = root
                .canonicalize()
                .map_err(|e| format!("resource root: {e}"))?;
            let path = root
                .join(&entry.path)
                .canonicalize()
                .map_err(|e| format!("resource path: {e}"))?;
            if !path.starts_with(&root) {
                return Err("resource outside package".into());
            }
            let bytes = read_input(&path, "resource", entry.bytes, Some(entry.sha256))?;
            if bytes.len() != entry.bytes {
                return Err("resource length mismatch".into());
            }
            stats.files = stats.files.saturating_add(1);
            stats.bytes_read = stats.bytes_read.saturating_add(bytes.len() as u64);
            stats.decodes = stats.decodes.saturating_add(1);
            decode(bytes)
        })
    }

    /// Trusted adapter for existing verified data. On a miss return the Arc
    /// associated with this exact entry and its retained payload size. Never
    /// supply unverified bytes here. Include any input retained during the
    /// call and decoder scratch in prepare_budget. No second read or digest.
    pub fn get_or_insert_with<T: ?Sized + Send + Sync + 'static>(
        &mut self,
        registry: &Registry,
        key: Key,
        prepare_budget: usize,
        prepare: impl FnOnce(&Entry) -> Result<(Arc<T>, usize), String>,
    ) -> Result<Arc<T>, String> {
        self.resolve(
            registry,
            key,
            usize::MAX,
            false,
            prepare_budget,
            |entry, stats| {
                stats.prepares = stats.prepares.saturating_add(1);
                prepare(entry)
            },
        )
    }

    fn charge_staging(&mut self, n: usize) -> Result<(), String> {
        if n > self.stats.staging_budget {
            return Err("resource staging budget exceeded".into());
        }
        self.stats.staging_peak = self.stats.staging_peak.max(n);
        self.stats.peak_with_candidate = self
            .stats
            .peak_with_candidate
            .max(self.stats.bytes.saturating_add(n));
        Ok(())
    }

    fn resolve<T: ?Sized + Send + Sync + 'static>(
        &mut self,
        registry: &Registry,
        key: Key,
        limit: usize,
        reads_input: bool,
        reservation: usize,
        make: impl FnOnce(&Entry, &mut Stats) -> Result<(Arc<T>, usize), String>,
    ) -> Result<Arc<T>, String> {
        let result = (|| {
            let entry = registry.get(key).ok_or("unknown resource key")?;
            if entry.bytes > limit {
                return Err("resource input limit exceeded".into());
            }
            let content = Content::from(entry);
            let now = self
                .clock
                .checked_add(1)
                .ok_or("resource clock exhausted")?;
            if let Some(slot) = self.slots.get_mut(&content) {
                let value = slot
                    .value
                    .as_any()
                    .downcast_ref::<Arc<T>>()
                    .ok_or("resource type conflict")?;
                self.order.remove(&slot.last);
                self.order.insert(now, content);
                slot.last = now;
                self.clock = now;
                self.stats.hits = self.stats.hits.saturating_add(1);
                return Ok(Arc::clone(value));
            }

            self.stats.misses = self.stats.misses.saturating_add(1);
            // The owner handles at most one synchronous prepare. A hit makes
            // no reservation. Raw input must fit before opening a file.
            let input = if reads_input { entry.bytes } else { 0 };
            self.charge_staging(
                input
                    .checked_add(reservation)
                    .ok_or("resource staging overflow")?,
            )?;
            let (value, bytes) = make(entry, &mut self.stats)?;
            if bytes > reservation {
                return Err("resource decoder exceeded reservation".into());
            }
            // Charge both index records, the erased handle and one format
            // string. Tree nodes, hash table slack and allocator headers are
            // outside this logical count. Entry count is bounded separately.
            let metadata = size_of::<(Content, Slot)>()
                + size_of::<(u64, Content)>()
                + size_of::<Arc<T>>()
                + content.format.len();
            self.make_room(bytes, metadata)?;
            self.slots.insert(
                content.clone(),
                Slot {
                    value: Box::new(Arc::clone(&value)),
                    bytes,
                    metadata,
                    last: now,
                },
            );
            self.order.insert(now, content);
            self.clock = now;
            self.stats.entries += 1;
            self.stats.bytes += bytes;
            self.stats.metadata_bytes += metadata;
            self.stats.high_water_bytes = self.stats.high_water_bytes.max(self.stats.bytes);
            Ok(value)
        })();
        if result.is_err() {
            self.stats.errors = self.stats.errors.saturating_add(1);
        }
        result
    }

    // Plan the entire eviction before changing either index. Pinned victims
    // or an over-budget candidate must not displace any working content.
    fn make_room(&mut self, bytes: usize, metadata: usize) -> Result<(), String> {
        let remaining = self
            .stats
            .budget
            .checked_sub(bytes)
            .ok_or("resource exceeds cache budget")?;
        let mut projected = self.stats;
        let mut victims = Vec::new();
        let mut candidates = self.order.iter();
        while projected.bytes > remaining
            || projected.entries >= MAX_ENTRIES
            || projected.metadata_bytes > MAX_METADATA_BYTES - metadata
        {
            let (&stamp, content) = candidates
                .next()
                .ok_or("resource cache pinned or metadata full")?;
            let slot = self.slots.get_mut(content).expect("cache indices agree");
            if slot.value.unused() {
                projected.bytes -= slot.bytes;
                projected.metadata_bytes -= slot.metadata;
                projected.entries -= 1;
                victims.push(stamp);
            }
        }
        for stamp in victims {
            self.evict(stamp);
        }
        Ok(())
    }

    fn evict(&mut self, stamp: u64) {
        let content = self.order.remove(&stamp).expect("known LRU position");
        let slot = self.slots.remove(&content).expect("cache indices agree");
        self.stats.entries -= 1;
        self.stats.bytes -= slot.bytes;
        self.stats.metadata_bytes -= slot.metadata;
        self.stats.evictions = self.stats.evictions.saturating_add(1);
    }

    pub fn clear_unused(&mut self) -> usize {
        let victims: Vec<_> = self
            .slots
            .values_mut()
            .filter_map(|s| s.value.unused().then_some(s.last))
            .collect();
        for &stamp in &victims {
            self.evict(stamp);
        }
        if !victims.is_empty() {
            self.slots.shrink_to_fit();
        }
        victims.len()
    }
}
