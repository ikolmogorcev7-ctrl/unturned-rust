//! Check shortcuts across ordinary bindings and automatic replacement.
//! Selection, including stowing a drawn item, does not reassign any key.
use native_engine::{
    inventory::{ItemId, actor::QuickSlots},
    simulation::{BindingAck, LocalSeat},
};

/// Applies to a carried inventory with the same gameplay revision.
pub(super) fn consistent(old: &LocalSeat, next: &LocalSeat) -> bool {
    let before = old.actor();
    let after = next.actor();
    let Some(BindingAck(tick, index, id, error)) = after
        .last_binding()
        .filter(|_| before.last_binding() != after.last_binding())
    else {
        return before.quick().iter().eq(after.quick().iter());
    };
    let Some(mut free) = tick.checked_sub(old.tick + 1) else {
        return false;
    };
    if next.ack.is_some_and(|(t, _, _)| old.tick < t && t < tick) {
        // A ground command and a binding cannot share an input, even
        // if one of them was rejected. Older unseen turns remain possible.
        free -= 1;
    }
    let last = error.is_none().then_some((index, id));
    minimum(before.quick(), after.quick(), last).is_some_and(|cost| cost <= free)
}

/// The replacement is computed from the old layout. Apply a simultaneous
/// binding before moving it, as the host does during the equipment step.
pub(super) fn after_use(
    old: &LocalSeat,
    next: &LocalSeat,
    spent: ItemId,
    spare: Option<ItemId>,
) -> bool {
    let before = old.actor();
    let after = next.actor();
    let mut keys = before.quick().clone();
    if before.last_binding() != after.last_binding() {
        // Only the last receipt is visible. A gap can hide more bindings,
        // either before or after the change of inventory.
        if next.tick - old.tick > 1 {
            return true;
        }
        if let Some(BindingAck(_, index, id, None)) = after.last_binding() {
            match id {
                Some(id) if before.bindable(id) => keys.assign(index.into(), id),
                Some(_) => return false,
                None => keys.clear(index.into()),
            }
        }
    }
    keys.follow_consumption(spent, spare, &after.state);
    keys.iter().eq(after.quick().iter())
}

/// Count *other* assignments before the final receipt. Moving one ID to
/// a different key clears its previous key for free. Every changed target
/// that ends occupied must be written, even in a cycle. Those writes can
/// be made in any order because each ID has only one final destination.
/// Remaining unoccupied targets whose old IDs disappeared each need a clear.
fn minimum(
    before: &QuickSlots,
    after: &QuickSlots,
    last: Option<(u8, Option<ItemId>)>,
) -> Option<u64> {
    let mut needed = 0;
    for (i, (a, b)) in before.iter().zip(after.iter()).enumerate() {
        if i < 2 {
            if a != b {
                return None;
            }
            continue;
        }
        if let Some((idx, target)) = last
            && usize::from(idx) == i - 2
        {
            if b != target {
                return None;
            }
            continue;
        }
        if a != b && (b.is_some() || !after.iter().skip(2).any(|x| x == a)) {
            needed += 1;
        }
    }
    Some(needed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, VecDeque};

    type Keys = [Option<ItemId>; 3];
    fn key(q: &QuickSlots) -> Keys {
        let mut keys = q.iter().skip(2);
        std::array::from_fn(|_| keys.next().unwrap())
    }
    fn apply(q: &QuickSlots, slot: u8, id: Option<ItemId>) -> QuickSlots {
        let mut next = q.clone();
        let index = usize::from(slot);
        match id {
            Some(id) => next.assign(index, id),
            None => next.clear(index),
        }
        next
    }
    fn choices() -> impl Iterator<Item = (u8, Option<ItemId>)> {
        (0..3).flat_map(|i| {
            [None, Some(1), Some(2), Some(3)]
                .into_iter()
                .map(move |id| (i, id))
        })
    }
    /// Independent shortest paths using only the actual single-key edits.
    fn paths(first: QuickSlots) -> BTreeMap<Keys, (u64, QuickSlots)> {
        let mut seen = BTreeMap::new();
        let mut queue = VecDeque::from([(0, first)]);
        while let Some((distance, q)) = queue.pop_front() {
            if seen.contains_key(&key(&q)) {
                continue;
            }
            for (slot, id) in choices() {
                queue.push_back((distance + 1, apply(&q, slot, id)));
            }
            seen.insert(key(&q), (distance, q));
        }
        seen
    }

    #[test]
    fn minimum_matches_shortest_edits_before_every_last_result_on_three_keys() {
        let all = paths(QuickSlots::default());
        assert_eq!(all.len(), 34);
        let mut checked = 0;
        for (_, start) in all.values() {
            let from = paths(start.clone());
            assert_eq!(from.len(), all.len());
            for last in std::iter::once(None).chain(choices().map(Some)) {
                let mut best = BTreeMap::<Keys, u64>::new();
                for (n, q) in from.values() {
                    let result = last.map_or_else(|| key(q), |(slot, id)| key(&apply(q, slot, id)));
                    let cost = best.entry(result).or_insert(*n);
                    *cost = (*cost).min(*n);
                }
                for (end, (_, layout)) in &all {
                    assert_eq!(
                        minimum(start, layout, last),
                        best.get(end).copied(),
                        "{:?} -> {end:?}, {last:?}",
                        key(start)
                    );
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, 34 * 34 * 13);
    }
}
