//! Eight per-connection edits for the last *displayed* kit. A local
//! opening can remember the assigned item's new position without sending
//! an input. Record the positions exposed by complete pictures, not a
//! log of mouse actions or a copy of the character's inventory.
use native_engine::inventory::{
    ItemId,
    actor::{Actor, ShortcutAddresses, ShortcutCell},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Write {
    pub tick: u64,
    pub assigned: Option<(ItemId, ShortcutCell)>,
    // Only needed when different openings could have remembered
    // different cells and only some of those cells remain valid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<ShortcutCell>,
}

#[derive(Default, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Changes(pub [Option<Write>; 8]);

#[derive(Default, Clone)]
pub(super) struct History {
    // At most the locations of one definition on the personal pages
    // per digit. A new assignment replaces the whole set.
    possible: [BTreeSet<ShortcutCell>; 8],
    latest: Changes,
    // Preserve the last absolute edit for a display which skipped it
    // and only saw a subsequent conditional refresh.
    direct: [Option<(u64, Option<ShortcutCell>)>; 8],
    revision: Option<u64>,
}

impl History {
    pub fn choices(&self, index: usize) -> &BTreeSet<ShortcutCell> {
        &self.possible[index]
    }
    pub fn observe(&mut self, actor: &Actor) {
        let now = Some(actor.state.gameplay_revision());
        if now == self.revision {
            return;
        }
        self.revision = now;
        for (i, key) in actor.quick().iter().skip(2).enumerate() {
            if let Some(address) = key
                .and_then(|id| actor.state.item(id))
                .and_then(ShortcutCell::from_item)
            {
                self.possible[i].insert(address);
            }
        }
    }

    /// The caller commits this candidate only after a successful receipt.
    /// Binding precedes consumable completion, so the final kit may have
    /// already lost the exact item and address being requested.
    pub fn binding(
        &self,
        actor: &Actor,
        tick: u64,
        index: u8,
        item: Option<ItemId>,
    ) -> Option<Box<Changes>> {
        let edited = usize::from(index);
        if edited >= 8 {
            return None;
        }
        let mut keys = actor.quick().clone();
        if let Some(id) = item {
            if !actor.bindable(id) {
                return None;
            }
            keys.assign(edited, id);
        } else {
            keys.clear(edited);
        }
        let mut changes = Box::<Changes>::default();
        for (i, key) in keys.iter().skip(2).enumerate() {
            let previous = &self.possible[i];
            let mut write = Write {
                tick,
                assigned: None,
                keep: Vec::new(),
            };
            if let Some(id) = key {
                let cell = ShortcutCell::from_item(actor.state.item(id)?)?;
                if i != edited && previous.len() == 1 && previous.contains(&cell) {
                    continue;
                }
                write.assigned = Some((id, cell));
            } else if i != edited {
                if previous.is_empty() {
                    continue;
                }
                // Traverse actual occupants once for a key, even if a
                // carried transfer exposed many distinct possible cells.
                for entry in actor.state.items() {
                    if let Some(cell) = ShortcutCell::from_item(*entry)
                        && previous.contains(&cell)
                        && !keys.iter().any(|key| key == Some(entry.id))
                    {
                        write.keep.push(cell);
                    }
                }
                if write.keep.len() == previous.len() {
                    continue;
                }
                write.keep.sort_unstable();
            }
            changes.0[i] = Some(write);
        }
        Some(changes)
    }

    pub fn extend(&mut self, changes: Box<Changes>) {
        for (i, update) in changes.0.into_iter().enumerate() {
            let Some(write) = update else { continue };
            let choices = &mut self.possible[i];
            choices.clear();
            if write.keep.is_empty() {
                let cell = write.assigned.map(|x| x.1);
                self.direct[i] = Some((write.tick, cell));
                choices.extend(cell);
            } else {
                choices.extend(write.keep.iter().copied());
            }
            self.latest.0[i] = Some(write);
        }
    }

    pub fn since(&self, base: u64) -> Option<Box<Changes>> {
        let mut out: Option<Box<Changes>> = None;
        for (i, edit) in self.latest.0.iter().enumerate() {
            if let Some(w) = edit
                && w.tick > base
            {
                out.get_or_insert_with(Default::default).0[i] = Some(w.clone());
            }
        }
        out
    }

    pub fn display(&self, keys: &mut ShortcutAddresses, after: u64) {
        for (i, edit) in self.latest.0.iter().enumerate() {
            if let Some((tick, cell)) = self.direct[i]
                && tick > after
            {
                keys.replace(i, cell);
            }
            if let Some(w) = edit
                && w.tick > after
                && !w.keep.is_empty()
                && keys
                    .get(i)
                    .is_some_and(|c| w.keep.binary_search(&c).is_err())
            {
                keys.replace(i, None);
            }
        }
    }
}
