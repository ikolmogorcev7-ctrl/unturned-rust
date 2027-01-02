//! Authoritative inventory, hotkeys and equipment. No OS keys, menu,
//! audio, animation, wall-clock time or renderer are inputs here.
use super::{
    Action, DefinitionId, Grant, Inventory, ItemId, Reject,
    equipment::{Change, EquipClock, Selection},
    refill::{Action as RefillAction, Attempt, Button, Hit},
    use_action::{Completion, Outcome, Reward, Use},
};
use crate::{
    life::{Consumable, Life, WaterKind},
    quests::QuestFlags,
};

mod addresses;
pub use addresses::{ShortcutAddresses, ShortcutCell};
mod archive;
pub use archive::EquipmentAges;
pub(crate) use archive::Kit;
mod buttons;
mod controls;
mod craft;
pub use craft::{Offer, Operation, Recipe};
mod edit;
pub use controls::{Control, Interaction, Response};
pub(crate) use edit::AfterPlacement;
pub use edit::Edit;
mod rules;
pub use buttons::{Buttons, Events as UseEvents};
pub use rules::{GroundRule, MAX_RULES_BYTES, Rule, RuleLoadError, Rules, Scenario};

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
    // Runtime invalidation token, local to this owner. A new scene always
    // starts with an empty projection cache, including on v3 restore.
    ground_revision: u64,
    pub(crate) binding: Option<crate::simulation::BindingAck>,
    rules: Rules,
    pub(crate) view: ActorView,
    pub(crate) quick: QuickSlots,
    pub(crate) in_hand: Option<ItemId>,
    selection: Selection,
    pub(crate) clock: EquipClock,
}
/// Borrowed by presentation. Only validated engine operations can mutate it.
#[derive(Clone)]
pub struct ActorView {
    pub state: Inventory,
    pub flags: QuestFlags,
    pub climbing: bool,
    pub changing: bool,
    pub equip_complete: bool,
    pub using: Option<Use>,
}
impl std::ops::Deref for Actor {
    type Target = ActorView;
    fn deref(&self) -> &ActorView {
        &self.view
    }
}
#[derive(Debug, Clone, Copy)]
pub struct MoveResult {
    pub id: ItemId,
    pub picked_up: bool,
    pub draw_requested: bool,
    pub sent_to_ground: bool,
}

impl Actor {
    /// Only used on the already validated, carried-only copy of a seat.
    /// The published state has no pending ground physics or distant items.
    pub(crate) fn for_display(&self) -> Self {
        Self {
            ground_revision: self.ground_revision,
            binding: self.binding,
            rules: self.rules.clone(),
            view: self.view.clone(),
            quick: self.quick.clone(),
            in_hand: self.in_hand,
            selection: self.selection.clone(),
            clock: self.clock.clone(),
        }
    }

    pub fn into_state(self) -> Inventory {
        self.view.state
    }

    /// Last mutation of the set of world instances. Changing Nearby cells
    /// or moving an item between personal cells does not change this token.
    pub fn ground_revision(&self) -> u64 {
        self.ground_revision
    }

    pub fn project_nearby(
        &mut self,
        visible: &std::collections::BTreeSet<ItemId>,
    ) -> Result<bool, Reject> {
        self.view.state.project_ids(visible, |_| {})
    }

    /// Begin a new visit to Nearby. Never change the gameplay revision
    /// or the positions of world bodies while filling the visible cells.
    pub fn reopen_nearby(
        &mut self,
        visible: &std::collections::BTreeSet<ItemId>,
    ) -> Result<bool, Reject> {
        self.view
            .state
            .project_cells(visible, super::ground::Arrivals::Reopen, |_| {})
    }

    /// The caller records the first body update after the previous display.
    /// This does not depend on presentation of sounds or rendering frames.
    pub fn project_releases(
        &mut self,
        visible: &std::collections::BTreeSet<ItemId>,
        world: &crate::ground::Dynamics,
        since: u64,
    ) -> Result<bool, Reject> {
        self.view.state.project_cells(
            visible,
            super::ground::Arrivals::Released { world, since },
            |_| {},
        )
    }

    pub fn place_map_item(
        &mut self,
        world: &mut crate::ground::Dynamics,
        spawn: crate::ground::LooseSpawn,
        shape: crate::ground::Shape,
    ) -> Result<crate::ground::Body, Reject> {
        let body = world.place(&mut self.view.state, spawn, shape)?;
        self.ground_revision = self.state.revision();
        Ok(body)
    }

    #[cfg(feature = "test-fixtures")]
    pub fn fixture_mut(&mut self) -> &mut ActorView {
        &mut self.view
    }

    #[cfg(feature = "test-fixtures")]
    pub fn fixture_select(&mut self, id: Option<ItemId>) {
        self.quick.selected = id;
    }
    #[cfg(feature = "test-fixtures")]
    pub fn fixture_hand(&mut self, id: Option<ItemId>) {
        self.in_hand = id;
    }
    #[cfg(feature = "test-fixtures")]
    pub fn fixture_commit(&mut self) -> bool {
        self.commit_selection()
    }
    pub fn last_binding(&self) -> Option<crate::simulation::BindingAck> {
        self.binding
    }
    pub fn quick(&self) -> &QuickSlots {
        &self.quick
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }
    pub fn new(state: Inventory, rules: Rules) -> Result<Self, Reject> {
        if !super::InventoryCatalog::player_pages(state.hands(), state.nearby())
            || state.definitions.len() != rules.entries().len()
            || rules.entries().any(|r| {
                !super::InventoryCatalog::player_storage(r.definition)
                    || state.definition(r.definition.id) != Some(r.definition)
            })
        {
            return Err(Reject::InvalidData);
        }
        let mut quick = QuickSlots::default();
        quick.reconcile(&state);
        Ok(Self {
            binding: None,
            ground_revision: 0,
            rules,
            quick,
            in_hand: None,
            view: ActorView {
                state,
                flags: Default::default(),
                climbing: false,
                changing: false,
                equip_complete: false,
                using: None,
            },
            selection: Selection::default(),
            clock: EquipClock::default(),
        })
    }

    pub fn set_climbing(&mut self, climbing: bool) -> bool {
        self.view.climbing = climbing;
        climbing && self.quick.selected.take().is_some()
    }

    pub fn can_select(&self) -> bool {
        !self.view.climbing && self.view.using.is_none()
    }
    pub fn hands_busy(&self) -> bool {
        // A released item is immediately ineligible for actions. The hands
        // remain reserved until the next equipment step acknowledges release.
        self.selected().is_some() || self.in_hand.is_some()
    }
    pub fn blocked_by_use(&self, action: Action) -> bool {
        self.view
            .using
            .as_ref()
            .is_some_and(|active| active.blocks(&self.view.state, action))
    }

    fn draw_acquired(&mut self, id: ItemId) {
        if let Some(item) = self.view.state.item(id)
            && self.rules.get(item.kind).is_some_and(|rule| rule.usable)
            && item.place.is_some_and(|place| {
                self.view
                    .state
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
        let grant = self.view.state.give_or_drop(revision, kind, quantity)?;
        if grant.dropped != 0 {
            self.ground_revision = self.state.revision();
        }
        self.quick.reconcile(&self.view.state);
        if !self.view.climbing && !self.hands_busy() {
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
                .view
                .state
                .item(id)
                .and_then(|i| i.place)
                .is_some_and(|p| p.page == self.view.state.nearby().page),
            _ => false,
        };
        let auto = from_ground
            && (matches!(action, Action::Pickup(_))
                || matches!(action,Action::Transfer(_,page) if page==self.view.state.hands().page));
        let draw = auto && !self.view.climbing && can_draw && !self.hands_busy();
        // Garments can spill items even when no new cell can be shown.
        // Count unlisted instances in constant time. Taking a ground
        // garment is detected separately, even at the same total count.
        let ground_count = |state: &Inventory| {
            state.distant.len() + state.items.iter().filter(|i| state.is_ground(i)).count()
        };
        let old_count = matches!(action, Action::Wear(_) | Action::Remove(_))
            .then(|| ground_count(&self.state));
        let result = self.view.state.apply(revision, action);
        if result.is_ok()
            && let Action::Swap { moving, other, .. } = action
        {
            self.quick.swapped(&self.view.state, moving, other);
        }
        if result.is_ok() {
            self.quick.reconcile(&self.view.state);
        }

        Some(result.map(|id| {
            let dropped = self.view.state.ground_item(id).is_some();
            if from_ground != dropped || old_count.is_some_and(|n| n != ground_count(&self.state)) {
                self.ground_revision = self.state.revision();
            }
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

    pub fn held(&self) -> Option<ItemId> {
        self.in_hand.filter(|&id| self.eligible(id))
    }
    pub fn selected(&self) -> Option<ItemId> {
        self.quick.selected.filter(|&id| self.eligible(id))
    }
    fn eligible(&self, id: ItemId) -> bool {
        self.view.state.item(id).is_some_and(|item| {
            item.place.is_some_and(|place| {
                (place.page < 2 || self.view.state.personal(place.page))
                    && self
                        .rules
                        .get(item.kind)
                        .is_some_and(|r| r.usable && r.definition.slot.allows(place.page))
            })
        })
    }
    fn validate_selection(&mut self) {
        self.quick.selected = self.selected();
        self.in_hand = self.held();
    }
    fn commit_selection(&mut self) -> bool {
        self.validate_selection();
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
        let revision_before = self.view.state.revision();
        let consuming = self
            .view
            .using
            .as_ref()
            .is_some_and(|action| matches!(action.completion(), Completion::Consume(..)));
        let action = buttons.step(self, life, tick, input_enabled, hit);
        let completed_consumption = consuming && !matches!(action.outcome, Outcome::Waiting);
        let previous_hand = self.in_hand;
        let was_changing = self.view.changing;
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

    /// A death between ticks can bypass the usual cancellation in step().
    /// Committed costs belong to the item. The old deadline belongs to the life.
    pub(crate) fn respawn(&mut self, life: &Life) {
        self.view.using = None;
        self.view.climbing = false;
        self.clock = Default::default();
        self.view.equip_complete = self.clock.ready(life);
    }

    pub fn step_equipment(&mut self, buttons: &mut Buttons, life: &Life, tick: u64) -> Change {
        self.validate_selection();
        let change = self.selection.step(
            tick,
            self.view.state.gameplay_revision(),
            self.quick.selected,
            self.view.climbing,
        );
        self.view.changing = change == Change::Releasing;
        if change == Change::Apply && self.commit_selection() {
            let ticks = self
                .in_hand
                .and_then(|id| self.view.state.item(id))
                .and_then(|item| self.rules.get(item.kind)?.equip_ticks);
            self.clock.equip(life, tick, ticks);
            buttons.on_equip();
        }
        self.view.equip_complete = self.clock.ready(life);
        buttons.retain_pending(self.equipped_target());
        change
    }

    #[cfg(feature = "test-fixtures")]
    pub fn fixture_equip(&mut self, life: &Life, tick: u64, ticks: u32) {
        self.clock.equip(life, tick, Some(ticks));
    }

    pub fn ready_target(&self, life: &Life) -> Option<ItemId> {
        self.equipped_target().filter(|_| self.clock.ready(life))
    }

    pub fn equipped_target(&self) -> Option<ItemId> {
        self.held().filter(|id| self.selected() == Some(*id))
    }

    #[cfg(feature = "test-fixtures")]
    pub fn fixture_treatment(&self, frame: u64) -> Option<Use> {
        self.treatment(frame)
    }
    fn treatment(&self, frame: u64) -> Option<Use> {
        if self.view.changing || !self.can_select() {
            return None;
        }
        let item = self.view.state.item(self.equipped_target()?)?;
        let ItemAction::Consume {
            ticks,
            effect,
            reward,
        } = self.rules.get(item.kind)?.action?
        else {
            return None;
        };
        if ticks == 0 || self.view.state.definition(item.kind)?.flask.is_some() {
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
    #[cfg(feature = "test-fixtures")]
    pub fn fixture_flask(
        &mut self,
        button: Button,
        hit: Option<Hit<'_>>,
        life: &Life,
    ) -> Option<Option<WaterKind>> {
        self.try_flask(button, hit, life)
    }

    fn try_flask(
        &mut self,
        button: Button,
        hit: Option<Hit<'_>>,
        life: &Life,
    ) -> Option<Option<WaterKind>> {
        if self.view.changing || !self.can_select() || !life.alive() {
            return None;
        }
        let item = self.view.state.item(self.equipped_target()?)?;
        let ItemAction::Flask { drink, transfer } = self.rules.get(item.kind)?.action? else {
            return None;
        };
        if drink == 0 || transfer == 0 {
            return None;
        }
        let plan = match self.view.state.plan_refill(item.id, button, hit).ok()? {
            Attempt::Empty => return Some(None),
            Attempt::Rejected => return None,
            Attempt::Start(plan) => plan,
        };
        let (ticks, completion) = match plan.action() {
            RefillAction::Transfer => (transfer, Completion::Transfer),
            RefillAction::Drink { effect, .. } => (drink, Completion::Drink(effect)),
        };
        let water = plan.commit();
        self.view.using = Some(Use::new(item, life.input_frame(), ticks, completion));
        Some(Some(water))
    }

    pub fn advance(&mut self, life: &mut Life) -> Outcome {
        let Some(active) = self.view.using.as_ref() else {
            return Outcome::Waiting;
        };
        let active_id = active.id();
        let consume = matches!(active.completion(), Completion::Consume(..));
        let current = self.equipped_target();
        let outcome = Use::advance(
            &mut self.view.using,
            current.filter(|_| !self.view.climbing),
            &mut self.view.state,
            life,
            &mut self.view.flags,
        );
        if consume && !matches!(outcome, Outcome::Waiting) {
            if current == Some(active_id) {
                self.quick.selected = None
            }
            if let Outcome::Consumed(spent) = &outcome {
                if spent.reward.is_some_and(|item| self.state.is_ground(&item)) {
                    self.ground_revision = self.state.revision();
                }
                self.quick.selected = spent.replacement;
                self.quick
                    .follow_consumption(spent.item.id, spent.replacement, &self.view.state);
            } else {
                self.quick.reconcile(&self.view.state);
            }
        }
        outcome
    }
}
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct QuickSlots {
    items: [Option<ItemId>; 8],
    pub(crate) selected: Option<ItemId>,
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
    /// The key at the vacated cell selects the replacement. Its old
    /// cell no longer selects it, even if the spent copy had no key.
    pub fn follow_consumption(
        &mut self,
        spent: ItemId,
        replacement: Option<ItemId>,
        state: &Inventory,
    ) {
        if let Some(next) = replacement {
            if let Some(index) = self.items.iter().position(|v| *v == Some(spent)) {
                self.assign(index, next);
            } else if state.turn_rules != super::TurnRules::ThroughV3 {
                self.unbind(next);
            }
        }
        self.reconcile(state);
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
                    .is_some_and(|p| state.personal(p.page))
            });
        }
        self.selected = self.selected.filter(|id| {
            state.item(*id).is_some_and(|i| {
                i.place.is_some_and(|p| {
                    (p.page < 2 || state.personal(p.page))
                        && state
                            .definition(i.kind)
                            .is_some_and(|d| d.slot.allows(p.page))
                })
            })
        });
    }
}
