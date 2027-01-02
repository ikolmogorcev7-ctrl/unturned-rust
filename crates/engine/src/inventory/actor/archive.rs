//! A save carries instances, clocks and assignments. Definitions always come
//! from the independently pinned rules used to construct the destination.
use super::*;
use crate::inventory::Item;
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Kit {
    items: Vec<Item>,
    distant: Vec<Item>,
    revision: u64,
    projection: u64,
    next_id: ItemId,
    flags: QuestFlags,
    quick: QuickSlots,
    climbing: bool,
    changing: bool,
    equip_complete: bool,
    in_hand: Option<ItemId>,
    using: Option<Use>,
    selection: Selection,
    binding: Option<crate::simulation::BindingAck>,
}
impl Kit {
    /// A snapshot for one player omits region projection activity and
    /// the group's next instance number. Reject a checkpoint in its place.
    pub(crate) fn is_carried(&self) -> bool {
        self.projection == 0
            && self.distant.is_empty()
            && self
                .items
                .iter()
                .map(|i| i.id)
                .max()
                .unwrap_or(0)
                .checked_add(1)
                == Some(self.next_id)
    }
    /// A guest only borrows the shared allocator during its turn. Its
    /// cached cursor can be behind after a different player crafted an item.
    pub(crate) fn with_cursor(mut self, next: ItemId) -> Self {
        self.next_id = next;
        self
    }
}
/// Elapsed 60 Hz ticks for an existing transition. Loading must not
/// restart a completed draw or replay the gameplay action that owns it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EquipmentAges {
    pub draw: Option<u32>,
    pub release: Option<u32>,
    pub using: Option<u32>,
}

impl Actor {
    fn use_start(&self, active: &Use) -> Result<u64, Reject> {
        use Reject::InvalidData;
        let item = self.view.state.item(active.id()).ok_or(InvalidData)?;
        if item.kind != active.kind() || self.equipped_target() != Some(active.id()) {
            return Err(InvalidData);
        }
        let action = self
            .rules
            .get(item.kind)
            .and_then(|r| r.action)
            .ok_or(InvalidData)?;
        let ticks = match (action, active.completion()) {
            (
                ItemAction::Consume {
                    effect,
                    reward,
                    ticks,
                },
                Completion::Consume(a, b),
            ) if (effect, reward) == (*a, *b) => ticks,
            (ItemAction::Flask { transfer, .. }, Completion::Transfer) => transfer,
            (ItemAction::Flask { drink, .. }, Completion::Drink(effect))
                if item.water == WaterKind::Empty =>
            {
                let value = self
                    .view
                    .state
                    .definition(item.kind)
                    .and_then(|d| d.flask)
                    .ok_or(InvalidData)?
                    .clean_water;
                if ![WaterKind::Clean, WaterKind::Salty, WaterKind::Dirty]
                    .into_iter()
                    .any(|mut w| w.take_drink(value) == Some(*effect))
                {
                    return Err(InvalidData);
                }
                drink
            }
            _ => return Err(InvalidData),
        };
        let start = active
            .finish_frame()
            .checked_sub(Life::use_frames(ticks))
            .ok_or(InvalidData)?;
        Ok(start)
    }

    pub fn equipment_ages(&self, tick: u64, life: &Life) -> Result<EquipmentAges, Reject> {
        let age = |start| {
            tick.checked_sub(start)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or(Reject::InvalidData)
        };
        let mut ages = EquipmentAges::default();
        // The hand remains occupied during the entire holster interval,
        // even when death clears the use and draw clocks in the same tick.
        if let Some(start) = self.selection.release_start() {
            ages.release = Some(age(start)?);
        }
        if let Some(id) = self.held().filter(|_| life.alive()) {
            if let Some(action) = &self.using {
                let start = life
                    .input_tick(tick, self.use_start(action)?)
                    .ok_or(Reject::InvalidData)?;
                ages.using = Some(age(start)?);
            } else if self.clock.draw_start() != 0 {
                // A clip has an exact duration in ticks. Readiness is
                // quantized independently on the Life input clock.
                let elapsed = tick
                    .checked_sub(self.clock.draw_start())
                    .ok_or(Reject::InvalidData)?;
                if self
                    .state
                    .item(id)
                    .and_then(|i| self.rules.get(i.kind)?.equip_ticks)
                    .is_some_and(|duration| elapsed < u64::from(duration))
                {
                    ages.draw = Some(elapsed as u32);
                }
            }
        }
        Ok(ages)
    }

    pub(crate) fn freeze(&self) -> Kit {
        let state = &self.view.state;
        self.kit(
            state.items.clone(),
            state.distant.values().copied().collect(),
            state.next_id,
            state.revision,
            state.projection_changes,
        )
    }

    /// The local UI needs the carried items and their gameplay revision.
    /// No map item, projected cell, or global allocator travels with them.
    /// The read-only replica has its own minimal cursor, never used to
    /// assign authoritative instance IDs.
    pub(crate) fn carried(&self) -> Kit {
        let state = &self.view.state;
        let items: Vec<_> = state
            .items
            .iter()
            .filter(|item| !state.is_ground(item))
            .copied()
            .collect();
        let cursor = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        self.kit(items, Vec::new(), cursor, state.gameplay_revision(), 0)
    }

    fn kit(
        &self,
        items: Vec<Item>,
        distant: Vec<Item>,
        next_id: ItemId,
        revision: u64,
        projection: u64,
    ) -> Kit {
        Kit {
            items,
            distant,
            revision,
            projection,
            next_id,
            flags: self.view.flags.clone(),
            quick: self.quick.clone(),
            climbing: self.view.climbing,
            changing: self.view.changing,
            equip_complete: self.view.equip_complete,
            in_hand: self.in_hand,
            using: self.view.using.clone(),
            selection: self.selection.clone(),
            binding: self.binding,
        }
    }
    pub(crate) fn restore(&mut self, kit: Kit, tick: u64, life: &Life) -> Result<(), Reject> {
        use Reject::InvalidData;
        let s = &mut self.view.state;
        if kit.items.len() + kit.distant.len() > s.item_limit
            || kit.projection > kit.revision
            || kit.next_id == 0
            || !kit.selection.valid_at(
                tick,
                kit.revision - kit.projection,
                kit.in_hand,
                kit.quick.selected,
                kit.changing,
                kit.climbing,
            )
            || kit.binding.is_some_and(|a| a.0 > tick || a.1 >= 8)
        {
            return Err(InvalidData);
        }
        let mut ids = std::collections::BTreeSet::new();
        s.items.clear();
        s.distant.clear();
        for item in kit.items.iter().chain(&kit.distant) {
            let def = s.definition(item.kind).ok_or(Reject::UnknownDefinition)?;
            if item.id == 0
                || item.id >= kit.next_id
                || !ids.insert(item.id)
                || item.quality > 100
                || item.fill_percent > 100
                || (item.water != WaterKind::Empty && def.flask.is_none())
            {
                return Err(InvalidData);
            }
        }
        for item in kit.distant {
            if !s.is_ground(&item) {
                return Err(InvalidData);
            }
            s.distant.insert(item.id, item);
        }
        let mut cells = crate::inventory::GroundSlots::new(s, []);
        for item in kit
            .items
            .iter()
            .filter(|i| i.place.is_none())
            .chain(kit.items.iter().filter(|i| i.place.is_some()))
        {
            let def = s.definition(item.kind).ok_or(Reject::UnknownDefinition)?;
            if let Some(p) = item.place {
                if p.page == s.nearby.page {
                    cells.restore_cell(def, p)?;
                    // Keep the ordinary personal-page checks independent
                    // of Nearby. The final assignment restores saved order.
                    continue;
                }
                s.check(None, def, p)?;
            } else if s.grid(def.storage.ok_or(InvalidData)?.page).is_some() {
                return Err(InvalidData);
            }
            s.items.push(*item);
        }
        s.items = kit.items;
        s.next_id = kit.next_id;
        s.revision = kit.revision;
        s.projection_changes = kit.projection;
        self.quick = kit.quick;
        let mut seen = std::collections::BTreeSet::new();
        if self
            .quick
            .items
            .iter()
            .flatten()
            .any(|&id| !self.bindable(id) || !seen.insert(id))
            || self.quick.weapons
                != std::array::from_fn(|i| self.view.state.weapon(i as u8).map(|w| w.id))
        {
            return Err(InvalidData);
        }
        self.in_hand = kit.in_hand;
        if self.held() != self.in_hand || self.selected() != self.quick.selected {
            return Err(InvalidData);
        }
        if let Some(active) = &kit.using {
            let start = self.use_start(active)?;
            if active.finish_frame() <= life.input_frame()
                || !self.clock.allowed_at(life, tick, start)
                || kit.changing
            {
                return Err(InvalidData);
            }
        }
        self.view.using = kit.using;
        self.view.flags = kit.flags;
        self.selection = kit.selection;
        self.view.climbing = kit.climbing;
        self.view.changing = kit.changing;
        self.view.equip_complete = kit.equip_complete;
        self.binding = kit.binding;
        Ok(())
    }
}
