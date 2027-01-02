//! Check the events between two installed states. These are endpoint
//! constraints. No attempt is made to replay unobserved inputs.
use super::super::{Ground, ItemId, invalid};
use super::{Effect, HISTORY, Log, Notice, Transfer};
use native_engine::{
    POSITION_LIMITS,
    inventory::{DefinitionId, actor::Interaction},
    simulation::{BindingAck, LocalSeat, possible_observed_item},
};
use std::{collections::BTreeMap, io};

impl Log {
    pub fn check(
        &self,
        before: Option<&LocalSeat>,
        after: &LocalSeat,
        old: &Ground,
        new: &Ground,
        add: Option<&Self>,
        has_terrain: bool,
    ) -> io::Result<()> {
        let Some(before) = before else {
            return if add.is_none() {
                Ok(())
            } else {
                Err(invalid("old actions on initial image"))
            };
        };
        let latest_ground = after.ack.filter(|a| a.0 > before.tick);
        let latest_binding = after.actor().last_binding().filter(|a| a.0 > before.tick);
        let Some(add) = add else {
            if latest_ground.is_some() || latest_binding.is_some() {
                return Err(invalid("missing item receipt"));
            }
            return Ok(());
        };
        let delta = add
            .total
            .checked_sub(self.total)
            .filter(|n| *n > 0 && *n <= after.tick - before.tick)
            .ok_or_else(|| invalid("invalid item event count"))?;
        if add.entries.len() != delta.min(HISTORY as u64) as usize {
            return Err(invalid("incomplete item event tail"));
        }
        let omitted = delta - add.entries.len() as u64;
        // A receipt older than the first retained event may have fallen
        // out of the queue. Newer receipts must still match exactly.
        let cutoff = if omitted > 0 {
            add.entries[0].tick.saturating_sub(1)
        } else {
            before.tick
        };
        let mut last = before.tick + omitted;
        let mut interval = Interval {
            before,
            after,
            old,
            new,
            has_terrain,
            complete: omitted == 0,
            revisions: after.actor().state.gameplay_revision()
                - before.actor().state.gameplay_revision(),
            changed: 0,
            ground: None,
            binding: None,
            path: BTreeMap::new(),
        };
        for &entry in &add.entries {
            if entry.tick <= last || entry.tick > after.tick {
                return Err(invalid("invalid item result order"));
            }
            last = entry.tick;
            if !interval.accept(entry) {
                return Err(invalid("invalid private item event"));
            }
        }
        if interval.ground != latest_ground.filter(|a| a.0 > cutoff)
            || interval.binding != latest_binding.filter(|a| a.0 > cutoff)
            || interval.changed > interval.revisions
            || !interval.ownership_consistent()
        {
            return Err(invalid("inconsistent private item results"));
        }
        Ok(())
    }
}

struct Interval<'a> {
    before: &'a LocalSeat,
    after: &'a LocalSeat,
    old: &'a Ground,
    new: &'a Ground,
    has_terrain: bool,
    complete: bool,
    revisions: u64,
    changed: u64,
    ground: Option<(u64, ItemId, bool)>,
    binding: Option<BindingAck>,
    path: BTreeMap<ItemId, LastTransfer>,
}

struct LastTransfer {
    kind: DefinitionId,
    earliest: u64,
    released_at: Option<[f32; 3]>,
}

impl Interval<'_> {
    fn accept(&mut self, Notice { tick, effect }: Notice) -> bool {
        // Inventory commands precede use completion. Consult the old
        // layout only when we know it also held at the start of this turn.
        let immediate = tick == self.before.tick + 1;
        let known = immediate || self.revisions == 0;
        let actor = self.before.actor();
        match effect {
            Effect::Binding { index, item, error } => {
                self.binding = Some(BindingAck(tick, index, item, error));
                index < 8
                    && (error.is_some()
                        || item.is_none_or(|id| {
                            possible_observed_item(id) && (!known || actor.bindable(id))
                        }))
            }
            Effect::Ground { id, result } => {
                self.ground = Some((tick, id, result.success()));
                id != 0 && self.transfer(tick, id, result)
            }
            Effect::Changed {
                id,
                wear,
                draw_requested,
            } => {
                self.changed += 1;
                // Craft can create an ID. Only a carried placement can
                // request a draw. A swap may actually draw the other item.
                if !possible_observed_item(id)
                    || wear.is_some_and(|kind| draw_requested || !wearable(self.after, kind))
                    || (draw_requested && immediate && actor.state.item(id).is_none())
                {
                    return false;
                }
                if tick != self.after.tick {
                    return true;
                }
                let item = self.after.actor().state.item(id);
                (!draw_requested || item.is_some_and(|i| i.place.is_some()))
                    && wear == item.and_then(|i| i.place.is_none().then_some(i.kind))
            }
            Effect::Unchanged(id) => {
                possible_observed_item(id) && (!known || actor.state.item(id).is_some())
            }
            Effect::Draw(id) | Effect::Stowed(id) => {
                if !possible_observed_item(id) {
                    return false;
                }
                if !known {
                    return true;
                }
                // A number key can change the hand without changing the
                // layout. Only the next turn fixes the direction as well.
                match actor.interaction(id) {
                    Some(Interaction::Equip) => !immediate || matches!(effect, Effect::Draw(_)),
                    Some(Interaction::Stow) => {
                        !immediate
                            || (matches!(effect, Effect::Stowed(_))
                                && actor.equipped_target() == Some(id)
                                && actor.can_select())
                    }
                    _ => false,
                }
            }
            Effect::Refused(_) => true,
        }
    }

    fn ownership_consistent(&self) -> bool {
        if self.path.is_empty() {
            return true;
        }
        for (seat, at_end) in [(self.before, false), (self.after, true)] {
            if seat.actor().state.items().iter().any(|i| {
                self.path
                    .get(&i.id)
                    .is_some_and(|t| t.kind != i.kind || (at_end && t.released_at.is_some()))
            }) {
                return false;
            }
        }
        true
    }

    fn transfer(&mut self, tick: u64, id: ItemId, result: Transfer) -> bool {
        let old = self.old.get(&id);
        let new = self.new.get(&id);
        let (kind, source, anchor, released) = match result {
            Transfer::Pickup {
                kind,
                appeared,
                anchor,
                worn,
                gesture,
            } => {
                if appeared >= tick || (worn && !wearable(self.after, kind)) {
                    return false;
                }
                if tick == self.after.tick
                    && ((gesture && self.after.actor().hands_busy())
                        || !self
                            .after
                            .actor()
                            .state
                            .item(id)
                            .is_some_and(|i| i.kind == kind && i.place.is_none() == worn))
                {
                    return false;
                }
                // Physics can return an item to the terrain while
                // preserving its release date. On the plane the anchor
                // is fixed. A pickup on the next turn always uses the
                // previously published position.
                if appeared <= self.before.tick {
                    let adjacent = tick == self.before.tick + 1;
                    if let Some(body) = old {
                        if body.appeared != appeared
                            || ((adjacent || !self.has_terrain) && body.anchor != anchor)
                        {
                            return false;
                        }
                    } else if adjacent || self.before.actor().state.item(id).is_some() {
                        // Only the surrounding regions were published.
                        // A distant release can enter range in the gap.
                        return false;
                    }
                }
                (kind, appeared, anchor, false)
            }
            Transfer::Drop { kind, anchor } => {
                if tick == self.after.tick && !new.is_some_and(|b| b.appeared == tick) {
                    return false;
                }
                if (!self.has_terrain || tick == self.after.tick)
                    && new.is_some_and(|b| b.appeared == tick && b.anchor != anchor)
                {
                    return false;
                }
                (kind, tick, anchor, true)
            }
            Transfer::Ignored | Transfer::Rejected(_) => return true,
        };
        self.changed += 1;
        let earliest = if released {
            tick
        } else {
            tick.saturating_add(1)
        };
        if !valid_sound(self.after, id, kind, anchor)
            || old.is_some_and(|b| b.pose.kind != kind || b.appeared > source)
            || new.is_some_and(|b| b.pose.kind != kind || b.appeared < earliest)
        {
            return false;
        }
        let current = LastTransfer {
            kind,
            earliest,
            released_at: released.then_some(anchor),
        };
        let Some(previous) = self.path.insert(id, current) else {
            return !released || !self.complete || old.is_none();
        };
        if previous.kind != kind || source < previous.earliest {
            return false;
        }
        // An intervening pickup is required between two manual drops.
        // Two pickups may be separated by clothing overflow. A neighbour
        // may also have picked up and released the same instance again.
        if let Some(position) = previous.released_at {
            !released && (source > previous.earliest || self.has_terrain || anchor == position)
        } else {
            true
        }
    }
}
fn wearable(seat: &LocalSeat, kind: DefinitionId) -> bool {
    seat.actor()
        .rules()
        .get(kind)
        .is_some_and(|r| r.definition.storage.is_some())
}
fn valid_sound(seat: &LocalSeat, id: ItemId, kind: DefinitionId, anchor: [f32; 3]) -> bool {
    possible_observed_item(id)
        && seat
            .actor()
            .rules()
            .get(kind)
            .is_some_and(|r| r.ground.is_some())
        && anchor
            .into_iter()
            .zip(POSITION_LIMITS)
            .all(|(p, limit)| p.abs() <= limit)
}
