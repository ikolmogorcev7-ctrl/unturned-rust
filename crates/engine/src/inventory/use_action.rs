//! Timed equipment actions. Inputs come from validated gameplay definitions.
//! Durations use 60 Hz authoring units, deadlines use PlayerInput frames.
use super::{Action, Consumption, DefinitionId, Inventory, Item, ItemId};
use crate::{
    life::{Consumable, Effect, Life},
    quests::QuestFlags,
};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Reward {
    Item(DefinitionId),
    Flag { id: u16, value: bool },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Completion {
    Consume(Consumable, Option<Reward>),
    Drink(Effect),
    Transfer,
}

/// One active instance. Taking the slot before committing also makes a
/// second tick at the same deadline harmless, including a repeated drink.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Use {
    id: ItemId,
    kind: DefinitionId,
    finish_frame: u64,
    completion: Completion,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Waiting,
    Cancelled,
    Finished,
    Consumed(Consumption),
}

impl Use {
    pub(crate) fn reached(life: &Life, finish_frame: u64) -> bool {
        life.equipment_frame() && life.input_frame() >= finish_frame
    }
    pub fn new(item: Item, frame: u64, ticks: u32, completion: Completion) -> Self {
        Self {
            id: item.id,
            kind: item.kind,
            finish_frame: frame.saturating_add(Life::use_frames(ticks)),
            completion,
        }
    }

    pub fn id(&self) -> ItemId {
        self.id
    }

    pub fn kind(&self) -> DefinitionId {
        self.kind
    }

    pub fn finish_frame(&self) -> u64 {
        self.finish_frame
    }

    pub fn completion(&self) -> &Completion {
        &self.completion
    }

    /// PlayerInventory and PlayerClothing lock the active instance and
    /// the container holding it. Unrelated inventory changes remain legal.
    pub fn blocks(&self, inventory: &Inventory, action: Action) -> bool {
        match action {
            Action::Move(id, _)
            | Action::Transfer(id, _)
            | Action::SlotWeapon(id)
            | Action::Pickup(id) => id == self.id,
            Action::Swap { moving, other, .. } => moving == self.id || other == self.id,
            Action::Wear(id) | Action::Remove(id) => {
                let storage = inventory
                    .item(id)
                    .and_then(|i| inventory.definition(i.kind)?.storage);
                let using = inventory.item(self.id).and_then(|i| i.place);
                id == self.id
                    || storage
                        .zip(using)
                        .is_some_and(|(slot, place)| slot.page == place.page)
            }
            Action::Give(_) => false,
        }
    }

    /// The caller resolves the current equipment slot before advancing.
    /// A flask changed contents at start. Only drinking has a delayed effect.
    pub fn advance(
        slot: &mut Option<Self>,
        held: Option<ItemId>,
        inventory: &mut Inventory,
        life: &mut Life,
        flags: &mut QuestFlags,
    ) -> Outcome {
        let Some(active) = slot.as_ref() else {
            return Outcome::Waiting;
        };
        if !life.alive() || held != Some(active.id) {
            *slot = None;
            return Outcome::Cancelled;
        }
        if !Self::reached(life, active.finish_frame) {
            return Outcome::Waiting;
        }
        let action = slot.take().expect("checked above");
        match action.completion {
            Completion::Consume(changes, reward) => {
                let container = match reward {
                    Some(Reward::Item(kind)) => Some(kind),
                    _ => None,
                };
                let Ok(spent) = inventory.consume_with_return(action.id, action.kind, container)
                else {
                    return Outcome::Cancelled;
                };
                if let Some(Reward::Flag { id, value }) = reward {
                    flags.set(id, i16::from(value));
                }
                life.consume(changes, spent.item.quality);
                Outcome::Consumed(spent)
            }
            Completion::Drink(effect) => {
                if inventory
                    .item(action.id)
                    .is_none_or(|i| i.kind != action.kind)
                {
                    return Outcome::Cancelled;
                }
                life.apply(effect);
                Outcome::Finished
            }
            Completion::Transfer => Outcome::Finished,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Grid;

    #[test]
    fn consumption_is_identical_without_a_view_or_between_render_frames() {
        let hands = Grid {
            page: 2,
            size: [5, 3],
        };
        let nearby = Grid {
            page: 8,
            size: [8, 3],
        };
        let def =
            serde_json::from_str::<super::super::Definition>(r#"{"id":13,"size":[1,1]}"#).unwrap();
        let mut source = Inventory::new(hands, nearby, [def], vec![]).unwrap();
        let id = source.give_or_drop(0, 13, 2).unwrap().first_id;
        let item = source.item(id).unwrap();
        let run = |batch: usize| {
            let mut inv = source.clone();
            let mut life = Life::default();
            let mut flags = QuestFlags::default();
            life.apply(Effect {
                food: -90,
                ..Default::default()
            });
            let completion = Completion::Consume(
                Consumable {
                    food: 55,
                    ..Default::default()
                },
                Some(Reward::Flag {
                    id: 341,
                    value: true,
                }),
            );
            let mut slot = Some(Use::new(item, 0, 322, completion));
            let mut completed = vec![];
            for start in (0..400).step_by(batch) {
                for tick in start..(start + batch).min(400) {
                    life.begin_tick(Default::default(), Default::default());
                    life.finish_tick(false, false, None);
                    if let Outcome::Consumed(spent) =
                        Use::advance(&mut slot, Some(id), &mut inv, &mut life, &mut flags)
                    {
                        assert_eq!(spent.replacement, Some(id + 1));
                        completed.push((tick, life.input_frame()));
                    }
                }
            }
            assert_eq!(completed, [(326, 68)]);
            assert_eq!(flags.get(341), Some(1));
            assert_eq!(flags.revision(), 1);
            assert_eq!(life.vitals().food, 65);
            (inv, life, completed)
        };
        let every_tick = run(1);
        for batch in [2, 4, 13, 400] {
            assert_eq!(every_tick, run(batch));
        }
    }
}
