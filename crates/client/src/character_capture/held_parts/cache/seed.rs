//! Hand the validated installation graph to the one streaming owner. This
//! runs after the immutable upload and Inspect have finished borrowing it.
use super::{Catalog, Entry, HeldBank, HeldCache, HeldLoader, Pool, Result};
use crate::held_parts::{Mode, load, require};
use std::{path::Path, sync::Arc};

pub(crate) struct Seed {
    bank: HeldBank,
    catalog: Catalog,
    pool: Pool,
    generation: String,
    hints: [Option<u16>; 2],
}

impl Seed {
    pub(crate) fn read(
        index: &Path,
        hash: &str,
        ids: &[u16],
        hints: [Option<u16>; 2],
    ) -> Result<Self> {
        Self::build(index, hash, ids, hints, Mode::Install)
    }
    #[cfg(test)]
    pub(crate) fn reference(index: &Path, hash: &str, ids: &[u16]) -> Result<Self> {
        Self::build(index, hash, ids, [None; 2], Mode::Playback)
    }
    fn build(
        index: &Path,
        hash: &str,
        ids: &[u16],
        hints: [Option<u16>; 2],
        mode: Mode,
    ) -> Result<Self> {
        let (bank, catalog, pool) = load::graph(index, hash, Some(ids), mode, hints)?;
        Ok(Self {
            bank,
            catalog,
            pool,
            generation: hash.to_owned(),
            hints,
        })
    }
    pub(crate) fn bank(&self) -> &HeldBank {
        &self.bank
    }

    fn finish(self, budget: usize) -> Result<HeldCache> {
        require(budget <= load::RETAINED_LIMIT, "held cache budget")?;
        let mut cache = HeldCache::from_checked(self.catalog, self.pool, &self.generation, budget)?;
        // Drop the installation-only models before sweeping the shared
        // slots. A header can never be used to satisfy a playback request.
        for item in self.bank.items {
            if let Some(rank) = self.hints.iter().position(|&id| id == Some(item.id)) {
                for action in &item.actions {
                    action.clip.playable()?;
                }
                let index = cache.index_of(item.id)?;
                let last = (self.hints.len() - rank) as u64;
                cache.entries[index] = Some(Entry {
                    item: Arc::new(item),
                    last,
                });
                cache.stats.items += 1;
                cache.clock = cache.clock.max(last);
            }
        }
        cache.sweep();
        // Speculation never raises the working limit. Discard lowest
        // priority first and re-count shared dependencies after each drop.
        for id in self.hints.into_iter().rev().flatten() {
            if cache.stats.resident_bytes <= budget {
                break;
            }
            if let Ok(index) = cache.index_of(id)
                && cache.entries[index].take().is_some()
            {
                cache.stats.items -= 1;
                cache.sweep();
            }
        }
        require(cache.stats.resident_bytes <= budget, "held seed overflow")?;
        cache.publish(cache.stats.resident_bytes);
        Ok(cache)
    }
}
impl HeldLoader {
    pub(crate) fn from_install(seed: Seed, budget: usize) -> Result<Self> {
        let cache = seed.finish(budget)?;
        let mut io = Self::spawn()?;
        io.cache = Some(Box::new(cache));
        Ok(io)
    }
}
