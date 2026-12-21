//! Authoritative inventory, hotkeys and equipment. No OS keys, menu,
//! audio, animation, wall-clock time or renderer are inputs here.
use super::{
    Action, DefinitionId, Grant, Inventory, ItemId, Reject,
    equipment::{Change, Selection},
    refill::{Action as RefillAction, Attempt, Button, Hit},
    use_action::{Completion, Outcome, Reward, Use},
};
use crate::{
    life::{Consumable, Life, WaterKind},
    quests::QuestFlags,
};

mod buttons;
mod controls;
mod craft;
pub use craft::{Offer, Operation, Recipe};
mod edit;
pub use controls::{Control, Interaction, Response};
pub use edit::Edit;
mod rules;
pub use buttons::{Buttons, Events as UseEvents};
pub use rules::{GroundRule, MAX_RULES_BYTES, Rule, Rules, Scenario};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ItemAction {
    Consume {
        ticks: u32,
        effect: Consumable,
        reward: Option<Reward>,
    },
    Flask {
        drink: u32,
        transfer: u32,
    },
}

/// One committed inventory tick. Presentation may observe the outcome
/// after all gameplay state is settled, or skip it entirely.
pub struct TickEvents {
    pub revision_before: u64,
    pub deselected: bool,
    pub completed_consumption: bool,
    pub action: UseEvents,
    pub previous_hand: Option<ItemId>,
    pub was_changing: bool,
    pub equipment: Change,
}

pub struct Actor {
    rules: Rules,
    pub state: Inventory,
    pub flags: QuestFlags,
    pub quick: QuickSlots,
    pub climbing: bool,
    pub changing: bool,
    pub equip_complete: bool,
    pub in_hand: Option<ItemId>,
    pub using: Option<Use>,
    selection: Selection,
}
#[derive(Debug, Clone, Copy)]
pub struct MoveResult {
    pub id: ItemId,
    pub picked_up: bool,
    pub draw_requested: bool,
    pub sent_to_ground: bool,
}

impl Actor {
    pub fn rules(&self) -> &Rules {
        &self.rules
    }
    pub fn new(state: Inventory, rules: Rules) -> Self {
        let mut quick = QuickSlots::default();
        quick.reconcile(&state);
        Self {
            rules,
            state,
            quick,
            flags: Default::default(),
            climbing: false,
            changing: false,
            equip_complete: false,
            in_hand: None,
            using: None,
            selection: Selection::default(),
        }
    }

    pub fn set_climbing(&mut self, climbing: bool) -> bool {
        self.climbing = climbing;
        climbing && self.quick.selected.take().is_some()
    }

    pub fn can_select(&self) -> bool {
        !self.climbing && self.using.is_none()
    }
    pub fn hands_busy(&self) -> bool {
        self.quick.selected.is_some() || self.in_hand.is_some()
    }
    pub fn blocked_by_use(&self, action: Action) -> bool {
        self.using
            .as_ref()
            .is_some_and(|active| active.blocks(&self.state, action))
    }

    fn draw_acquired(&mut self, id: ItemId) {
        if let Some(item) = self.state.item(id)
            && self.rules.get(item.kind).is_some_and(|rule| rule.usable)
            && item.place.is_some_and(|place| {
                self.state
                    .definition(item.kind)
                    .is_some_and(|d| d.slot.allows(place.page))
            })
        {
            self.quick.selected = Some(id);
        }
    }

    pub fn grant(
        &mut self,
        revision: u64,
        kind: DefinitionId,
        quantity: u16,
    ) -> Result<Grant, Reject> {
        let grant = self.state.give_or_drop(revision, kind, quantity)?;
        self.quick.reconcile(&self.state);
        if !self.climbing && !self.hands_busy() {
            for n in 0..grant.carried {
                self.draw_acquired(grant.first_id + u32::from(n));
                if self.hands_busy() {
                    break;
                }
            }
        }
        Ok(grant)
    }

    /// A busy item ignores moves of itself or its containing garment.
    /// Explicit placement still uses Inventory's atomic, revision-checked commit.
    pub fn apply(
        &mut self,
        revision: u64,
        action: Action,
        can_draw: bool,
    ) -> Option<Result<MoveResult, Reject>> {
        if self.blocked_by_use(action) {
            return None;
        }
        let from_ground = match action {
            Action::Pickup(_) => true,
            Action::Move(id, _) | Action::Wear(id) | Action::Transfer(id, _) => self
                .state
                .item(id)
                .and_then(|i| i.place)
                .is_some_and(|p| p.page == self.state.nearby().page),
            _ => false,
        };
        let auto = from_ground
            && (matches!(action, Action::Pickup(_))
                || matches!(action,Action::Transfer(_,page) if page==self.state.hands().page));
        let draw = auto && !self.climbing && can_draw && !self.hands_busy();
        let result = self.state.apply(revision, action);
        if result.is_ok()
            && let Action::Swap { moving, other, .. } = action
        {
            self.quick.swapped(&self.state, moving, other);
        }
        if result.is_ok() {
            self.quick.reconcile(&self.state);
        }

        Some(result.map(|id| {
            let place = self.state.item(id).and_then(|i| i.place);
            let dropped = place.is_some_and(|p| p.page == self.state.nearby().page);
            let picked_up = from_ground && !dropped;
            if picked_up && draw {
                self.draw_acquired(id);
            }
            MoveResult {
                id,
                picked_up,
                draw_requested: false,
                sent_to_ground: !from_ground
                    && dropped
                    && matches!(action, Action::Move(..) | Action::Transfer(..)),
            }
        }))
    }

    pub fn commit_selection(&mut self) -> bool {
        if self.in_hand == self.quick.selected {
            return false;
        }
        self.in_hand = self.quick.selected;
        true
    }

    /// Apply ladder restrictions, resolve pending actions and advance the
    /// selection clock in that order. A UI can suppress new input samples,
    /// but cannot suspend an action that has already started.
    pub fn step(
        &mut self,
        buttons: &mut Buttons,
        life: &mut Life,
        tick: u64,
        climbing: bool,
        input_enabled: bool,
        hit: impl FnMut() -> Option<Hit<'static>>,
    ) -> TickEvents {
        if climbing {
            buttons.cancel();
        }
        let deselected = self.set_climbing(climbing);
        let revision_before = self.state.revision();
        let consuming = self
            .using
            .as_ref()
            .is_some_and(|action| matches!(action.completion(), Completion::Consume(..)));
        let action = buttons.step(self, life, tick, input_enabled, hit);
        let completed_consumption = consuming && !matches!(action.outcome, Outcome::Waiting);
        let previous_hand = self.in_hand;
        let was_changing = self.changing;
        let equipment = self.step_equipment(buttons, life, tick);
        TickEvents {
            revision_before,
            deselected,
            completed_consumption,
            action,
            previous_hand,
            was_changing,
            equipment,
        }
    }

    pub fn step_equipment(&mut self, buttons: &mut Buttons, life: &Life, tick: u64) -> Change {
        let change = self.selection.step(
            tick,
            self.state.gameplay_revision(),
            self.quick.selected,
            self.climbing,
        );
        self.changing = change == Change::Releasing;
        if change == Change::Apply && self.commit_selection() {
            let ticks = self
                .in_hand
                .and_then(|id| self.state.item(id))
                .and_then(|item| self.rules.get(item.kind)?.equip_ticks);
            buttons.equip(life, tick, ticks);
        }
        self.equip_complete = buttons.ready(life);
        change
    }

    pub fn equipped_target(&self) -> Option<ItemId> {
        self.in_hand.filter(|id| self.quick.selected == Some(*id))
    }

    pub fn treatment(&self, frame: u64, rule: ItemAction) -> Option<Use> {
        if self.changing || !self.can_select() {
            return None;
        }
        let item = self.state.item(self.equipped_target()?)?;
        let ItemAction::Consume {
            ticks,
            effect,
            reward,
        } = rule
        else {
            return None;
        };
        if ticks == 0 || self.state.definition(item.kind)?.flask.is_some() {
            return None;
        }
        Some(Use::new(
            item,
            frame,
            ticks,
            Completion::Consume(effect, reward),
        ))
    }

    /// None means rejected. An empty primary press succeeds without starting an action.
    pub fn try_flask(
        &mut self,
        rule: ItemAction,
        button: Button,
        hit: Option<Hit<'_>>,
        life: &Life,
    ) -> Option<Option<WaterKind>> {
        if self.changing || !self.can_select() || !life.alive() {
            return None;
        }
        let item = self.state.item(self.equipped_target()?)?;
        let ItemAction::Flask { drink, transfer } = rule else {
            return None;
        };
        if drink == 0 || transfer == 0 {
            return None;
        }
        let plan = match self.state.plan_refill(item.id, button, hit).ok()? {
            Attempt::Empty => return Some(None),
            Attempt::Rejected => return None,
            Attempt::Start(plan) => plan,
        };
        let (ticks, completion) = match plan.action() {
            RefillAction::Transfer => (transfer, Completion::Transfer),
            RefillAction::Drink { effect, .. } => (drink, Completion::Drink(effect)),
        };
        let water = plan.commit();
        self.using = Some(Use::new(item, life.input_frame(), ticks, completion));
        Some(Some(water))
    }

    pub fn advance(&mut self, life: &mut Life) -> Outcome {
        let Some(active) = self.using.as_ref() else {
            return Outcome::Waiting;
        };
        let active_id = active.id();
        let consume = matches!(active.completion(), Completion::Consume(..));
        let current = self.equipped_target();
        let outcome = Use::advance(
            &mut self.using,
            current.filter(|_| !self.climbing),
            &mut self.state,
            life,
            &mut self.flags,
        );
        if consume && !matches!(outcome, Outcome::Waiting) {
            if current == Some(active_id) {
                self.quick.selected = None
            }
            if let Outcome::Consumed(spent) = &outcome {
                self.quick.selected = spent.replacement;
                if let Some(next) = spent.replacement {
                    self.quick.replace_consumed(spent.item.id, next)
                }
            }
            self.quick.reconcile(&self.state);
        }
        outcome
    }
}
#[derive(Default)]
pub struct QuickSlots {
    items: [Option<ItemId>; 8],
    pub selected: Option<ItemId>,
    weapons: [Option<ItemId>; 2],
}
impl QuickSlots {
    pub fn iter(&self) -> impl Iterator<Item = Option<ItemId>> + '_ {
        self.weapons.iter().chain(&self.items).copied()
    }
    pub fn toggle(&mut self, slot: usize) -> bool {
        let Some(item) = self.iter().nth(slot) else {
            return false;
        };
        if let Some(id) = item {
            self.selected = (self.selected != Some(id)).then_some(id);
        }
        true
    }
    pub fn assign(&mut self, index: usize, id: ItemId) {
        if index >= self.items.len() {
            return;
        }
        self.unbind(id);
        self.items[index] = Some(id);
    }
    pub fn unbind(&mut self, id: ItemId) {
        for slot in &mut self.items {
            if *slot == Some(id) {
                *slot = None;
            }
        }
    }
    fn replace_consumed(&mut self, spent: ItemId, replacement: ItemId) {
        if let Some(index) = self.items.iter().position(|v| *v == Some(spent)) {
            self.assign(index, replacement);
        }
    }
    pub fn clear(&mut self, index: usize) {
        if let Some(slot) = self.items.get_mut(index) {
            *slot = None;
        }
    }
    fn swapped(&mut self, state: &Inventory, a: ItemId, b: ItemId) {
        // SDK hotkeys 3–0 refer to a definition at an address. After
        // exchanging identical copies that address contains the other ID.
        let same = state
            .item(a)
            .zip(state.item(b))
            .is_some_and(|(x, y)| x.kind == y.kind);
        for key in &mut self.items {
            if *key == Some(a) {
                *key = same.then_some(b);
            } else if *key == Some(b) {
                *key = same.then_some(a);
            }
        }
        if self.selected == Some(a) || self.selected == Some(b) {
            self.selected = None;
        }
    }
    pub fn reconcile(&mut self, state: &Inventory) {
        self.weapons = std::array::from_fn(|i| state.weapon(i as u8).map(|w| w.id));
        for slot in &mut self.items {
            *slot = slot.filter(|id| {
                state
                    .item(*id)
                    .and_then(|i| i.place)
                    .is_some_and(|p| p.page >= 2 && p.page != state.nearby().page)
            });
        }
        self.selected = self.selected.filter(|id| {
            state.item(*id).is_some_and(|i| {
                i.place.is_some_and(|p| {
                    p.page != state.nearby().page
                        && state
                            .definition(i.kind)
                            .is_some_and(|d| d.slot.allows(p.page))
                })
            })
        });
    }
}
