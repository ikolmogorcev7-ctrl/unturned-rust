//! Compare the two complete images of a seat, including transfers
//! between the personal and shared sets. A release tick is local to
//! this world. No history is kept for IDs outside both images.
use super::super::{Ground, VisibleItem, invalid};
use native_engine::{
    inventory::{DefinitionId, Item, ItemId},
    life::WaterKind,
};
use std::{collections::BTreeMap, io};

struct Seen {
    kind: DefinitionId,
    fill: u8,
    quality: u8,
    water: WaterKind,
    on_ground_since: Option<u64>,
}

impl Seen {
    fn carried(i: &Item) -> Self {
        Self {
            kind: i.kind,
            fill: i.fill_percent,
            quality: i.quality,
            water: i.water,
            on_ground_since: None,
        }
    }

    fn loose(entry: &VisibleItem) -> Self {
        let i = &entry.pose;
        Self {
            kind: i.kind,
            fill: i.fill_percent,
            quality: i.quality,
            water: i.water,
            on_ground_since: Some(entry.appeared),
        }
    }

    fn follows(&self, old: &Self, from: u64, to: u64) -> bool {
        if (self.kind, self.fill) != (old.kind, old.fill) {
            return false;
        }
        let unchanged = (self.quality, self.water) == (old.quality, old.water);
        match (old.on_ground_since, self.on_ground_since) {
            // Contact recovery can change the anchor during a fall.
            (Some(a), Some(b)) if a == b => unchanged,
            // Time after the drop cannot be used to change a flask.
            // If it started on the ground the pickup took a turn too.
            (prior, Some(released)) => {
                let elapsed = released.saturating_sub(from);
                let transfers = 1 + u64::from(prior.is_some());
                elapsed > transfers || (elapsed == transfers && unchanged)
            }
            (Some(_), None) => to - from > 1 || unchanged,
            // Ordinary personal edits can change the condition of a flask.
            (None, None) => true,
        }
    }
}

// When precisely one previously carried ID vanished from both sets,
// report the actual instance. A replacement can precede the consumed
// item in the old list, and a new container can enter the new list.
pub(super) fn check(
    ground: &Ground,
    previous: &[Item],
    current: &[Item],
    changed: &[VisibleItem],
    from: u64,
    to: u64,
) -> io::Result<Option<Item>> {
    let mut carried: BTreeMap<ItemId, _> = previous.iter().map(|item| (item.id, item)).collect();
    let loose = changed.iter().map(|v| (v.pose.id, Seen::loose(v)));
    let own = current.iter().map(|i| (i.id, Seen::carried(i)));
    for (id, new) in loose.chain(own) {
        let old = carried
            .remove(&id)
            .map(Seen::carried)
            .or_else(|| ground.get(&id).map(Seen::loose));
        if old.is_some_and(|prior| !new.follows(&prior, from, to)) {
            return Err(invalid("inconsistent item transfer or release"));
        }
    }
    Ok(if carried.len() == 1 {
        carried.into_values().next().copied()
    } else {
        None
    })
}
