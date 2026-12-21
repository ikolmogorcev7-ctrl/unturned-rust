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
impl Actor {
    pub(crate) fn freeze(&self) -> Kit {
        Kit {
            items: self.view.state.items.clone(),
            distant: self.view.state.distant.values().copied().collect(),
            revision: self.view.state.revision,
            projection: self.view.state.projection_changes,
            next_id: self.view.state.next_id,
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
        for item in kit
            .items
            .iter()
            .filter(|i| i.place.is_none())
            .chain(kit.items.iter().filter(|i| i.place.is_some()))
        {
            let def = s.definition(item.kind).ok_or(Reject::UnknownDefinition)?;
            if let Some(p) = item.place {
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
