//! Each successful assignment refreshes all eight remembered addresses.
//! Receipts describe only the last *attempt*. One later failure can hide
//! earlier changes, but cannot itself create a successful write.
use super::{Changes, History, LocalSeat};
use native_engine::{
    inventory::{
        MAX_SIDE, PERSONAL_PAGES,
        actor::{Actor, Scenario, ShortcutCell},
    },
    simulation::{BindingAck, possible_observed_item},
};

const PAGE_COUNT: usize = *PERSONAL_PAGES.end() as usize + 1;

/// For each page and required width, the greatest height of one
/// garment which also supplies that width. Separate maxima could join
/// a wide, short bag and a tall, narrow one into a nonexistent shape.
pub(super) struct Storage([[u8; MAX_SIDE as usize]; PAGE_COUNT]);
impl Storage {
    pub fn from_rules(scenario: &Scenario) -> Self {
        let mut storage = Self([[0; MAX_SIDE as usize]; PAGE_COUNT]);
        for grid in scenario
            .rules()
            .entries()
            .filter_map(|r| r.definition.storage)
        {
            if let Some(extent) = storage.0.get_mut(usize::from(grid.page)) {
                for height in extent.iter_mut().take(grid.size[0] as usize) {
                    *height = (*height).max(grid.size[1] as u8);
                }
            }
        }
        storage
    }

    fn possible(&self, actor: &Actor, id: u32, address: ShortcutCell) -> bool {
        if !possible_observed_item(id) || !actor.state.personal(address.page) {
            return false;
        }
        let Some(rule) = actor.rules().get(address.kind) else {
            return false;
        };
        let hands = actor.state.hands();
        let [x, y] = address.cell;
        if x >= MAX_SIDE || y >= MAX_SIDE {
            return false;
        }
        let fits = |width, height| {
            if address.page == hands.page {
                x + width <= hands.size[0] && y + height <= hands.size[1]
            } else {
                self.0[usize::from(address.page)]
                    .get((x + width - 1) as usize)
                    .is_some_and(|&h| y + height <= u32::from(h))
            }
        };
        let [w, h] = rule.definition.size;
        rule.usable
            && rule.definition.slot.allows(hands.page)
            && (fits(w, h) || fits(h, w))
            && actor
                .state
                .item(id)
                .is_none_or(|item| item.kind == address.kind)
    }
}

fn exact(actor: &Actor, id: u32, address: ShortcutCell) -> bool {
    actor.bindable(id) && actor.state.item(id).and_then(ShortcutCell::from_item) == Some(address)
}

pub(super) fn consistent(
    old: Option<&LocalSeat>,
    next: &LocalSeat,
    history: &History,
    storage: &Storage,
    changes: Option<&Changes>,
    missing: Option<super::Item>,
) -> bool {
    let Some(old) = old else {
        return changes.is_none();
    };
    let before = old.actor();
    let after = next.actor();
    let Some(BindingAck(last, key, target, error)) = after
        .last_binding()
        .filter(|_| before.last_binding() != after.last_binding())
    else {
        return changes.is_none();
    };
    if next.ack.is_some_and(|(tick, _, _)| tick == last) {
        return false;
    }
    let edits = after.state.gameplay_revision() - before.state.gameplay_revision();
    let stable = edits == 0;
    // A ground receipt consumes a turn even when the request failed.
    // With no kit change the only possible binding is then fully known.
    let one_edit = last - old.tick == 1
        || (stable
            && last - old.tick == 2
            && next.ack.is_some_and(|(tick, _, _)| tick == old.tick + 1));
    if one_edit {
        if error.is_some() {
            return changes.is_none();
        }
        // No intervening action can have changed the layout or addresses
        // before this request. A completion on this turn follows binding.
        return history
            .binding(before, last, key, target)
            .is_some_and(|expected| Some(expected.as_ref()) == changes);
    }
    if error.is_none() {
        let Some(write) = changes.and_then(|c| c.0.get(usize::from(key))?.as_ref()) else {
            return false;
        };
        if write.tick != last || !write.keep.is_empty() || write.assigned.map(|a| a.0) != target {
            return false;
        }
    }
    if stable && !stable_slots(before, after, changes, last, key) {
        return false;
    }
    let Some(changes) = changes else { return true };
    if changes.0.iter().all(Option::is_none) {
        return false;
    }
    for (i, write) in changes.0.iter().enumerate() {
        let Some(write) = write else { continue };
        if write.tick <= old.tick
            || write.tick > last
            || (write.tick == last && error.is_some())
            || next.ack.is_some_and(|(tick, _, _)| tick == write.tick)
        {
            return false;
        }
        let current = after.quick().iter().nth(i + 2).flatten();
        if stable && current != write.assigned.map(|a| a.0) {
            return false;
        }
        if !write.keep.is_empty() {
            let previous = history.choices(i);
            // Without a new displayed position the set can only shrink.
            if write.assigned.is_some()
                || write.keep.len() >= previous.len()
                || write.keep.windows(2).any(|p| p[0] >= p[1])
                || write.keep.iter().any(|a| !previous.contains(a))
            {
                return false;
            }
        }
        if let Some((id, address)) = write.assigned {
            if stable || write.tick == old.tick + 1 {
                if !exact(before, id, address) {
                    return false;
                }
            } else if !storage.possible(after, id, address)
                || before
                    .state
                    .item(id)
                    .is_some_and(|item| item.kind != address.kind)
            {
                return false;
            }
            // A replacement can clear the spare's old binding only by
            // moving that instance away from its original address.
            if write.tick == next.tick && (current == Some(id)) != exact(after, id, address) {
                return false;
            }
        }
    }
    // A Bind excludes a second command. Only a completion can replace
    // an item later on this turn. With just one revision, the consumed
    // instance must have disappeared from both carried and loose items.
    let may_replace = next.life.equipment_frame() && (edits > 1 || missing.is_some());
    let know_layout = stable || (error.is_none() && last == next.tick && !may_replace);
    !know_layout || refreshed(after, history, changes, last)
}

fn stable_slots(
    before: &Actor,
    after: &Actor,
    changes: Option<&Changes>,
    last: u64,
    key: u8,
) -> bool {
    // One edit can move a binding and remove other addresses. It cannot
    // fill two new keys on the same turn, even before a later rejection.
    let mut stamps = [0; 8];
    for (i, (a, b)) in before
        .quick()
        .iter()
        .zip(after.quick().iter())
        .skip(2)
        .enumerate()
    {
        let update = changes.and_then(|c| c.0[i].as_ref());
        if a != b {
            let Some(write) = update else { return false };
            if b.is_some() {
                if stamps[..i].contains(&write.tick)
                    || (write.tick == last && i != usize::from(key))
                {
                    return false;
                }
                stamps[i] = write.tick;
            }
        }
    }
    true
}

// A successful assignment refreshed all digits. A previous edit may
// survive that refresh only if its address still describes the current
// binding or an eligible unassigned occupant. A moved spare can have the
// same address as the spent item but a different instance number.
fn refreshed(actor: &Actor, history: &History, changes: &Changes, last: u64) -> bool {
    for (i, key) in actor.quick().iter().skip(2).enumerate() {
        let write = changes.0[i].as_ref();
        if write.is_some_and(|w| w.tick == last && w.assigned.map(|a| a.0) != key) {
            return false;
        }
        let previous = history.choices(i);
        let cells = write.map(|w| match &w.assigned {
            Some((_, cell)) => std::slice::from_ref(cell),
            None => w.keep.as_slice(),
        });
        let len = cells.map_or_else(|| previous.len(), |c| c.len());
        let contains = |cell: &ShortcutCell| {
            cells.map_or_else(
                || previous.contains(cell),
                |c| c.binary_search(cell).is_ok(),
            )
        };
        if let Some(id) = key {
            if len != 1
                || actor
                    .state
                    .item(id)
                    .and_then(ShortcutCell::from_item)
                    .is_none_or(|cell| !contains(&cell))
            {
                return false;
            }
        } else if len != 0 {
            let count = actor
                .state
                .items()
                .iter()
                .filter(|item| {
                    ShortcutCell::from_item(**item).is_some_and(|cell| contains(&cell))
                        && !actor.quick().iter().any(|key| key == Some(item.id))
                })
                .count();
            if count != len {
                return false;
            }
        }
    }
    true
}
