//! Self-use is attached to one instance, independently of inventory layout.
//! The simulation owns completion. Neither a sound nor a rendered pose commits it.
#[cfg(test)]
mod cases;
use super::*;
use native_engine::{
    inventory::refill::Button,
    life::{Consumable, Life},
};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Treatment {
    pub action: String,
    pub ticks: u32,
    #[serde(default)]
    pub fixed_pitch: bool,
    #[serde(default)]
    pub virus: u8,
    #[serde(default)]
    pub disinfectant: u8,
    #[serde(default)]
    pub energy: u8,
    #[serde(default)]
    pub vision: u8,
    #[serde(default)]
    pub warmth: u32,
    #[serde(default)]
    pub oxygen: u8,
    pub reward: Option<Reward>,
}

/// One authored, unconditional grant on successful self-use.
/// Items are new instances. Flags are player state, never inventory items.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Reward {
    Item(DefinitionId),
    Flag { id: u16, value: bool },
}

pub(super) fn check_links(catalog: &Catalog) -> Result<(), String> {
    for (&kind, source) in catalog {
        let Some(t) = &source.details.treatment else {
            continue;
        };
        if let Some(Reward::Item(id)) = t.reward
            && !catalog.get(&id).is_some_and(|target| {
                id != kind && target.definition.can_return() && target.details.treatment.is_none()
            })
        {
            return Err(format!("Invalid item return for {kind}"));
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct Use {
    id: ItemId,
    kind: DefinitionId,
    finish_frame: u64,
    completion: Completion,
    fixed_pitch: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Completion {
    Consume(Consumable, Option<Reward>),
    Drink(native_engine::life::Effect),
    Transfer,
}

impl Use {
    pub(super) fn flask(item: Item, life: &Life, ticks: u32, completion: Completion) -> Self {
        Self {
            id: item.id,
            kind: item.kind,
            completion,
            fixed_pitch: false,
            finish_frame: life.input_frame().saturating_add(Life::use_frames(ticks)),
        }
    }
}

impl Panel {
    // PlayerInventory 700–719, 802–823, 986–992 and PlayerClothing
    // 381–388. Refuse changes to the occupied instance or its container
    // at command time. Other items on the page remain interactive.
    pub(super) fn blocked_by_use(&self, action: Action) -> bool {
        let Some(active) = self.using else {
            return false;
        };
        match action {
            Action::Move(id, _)
            | Action::Transfer(id, _)
            | Action::SlotWeapon(id)
            | Action::Pickup(id) => id == active.id,
            Action::Swap { moving, other, .. } => moving == active.id || other == active.id,
            Action::Wear(id) | Action::Remove(id) => {
                let storage = self
                    .state
                    .item(id)
                    .and_then(|i| self.catalog[&i.kind].definition.storage);
                let using = self.state.item(active.id).and_then(|i| i.place);
                id == active.id
                    || storage
                        .zip(using)
                        .is_some_and(|(slot, place)| slot.page == place.page)
            }
            Action::Give(_) => false,
        }
    }

    // PlayerEquipment 3085–3164, 3324–3353. The cursor gates the
    // sample, not the action already queued for the next input frame.
    pub(super) fn use_target(&self) -> Option<ItemId> {
        self.in_hand
            .filter(|id| self.mode == Mode::Closed && self.quick.selected == Some(*id))
    }

    fn treatment(&self, frame: u64) -> Option<(Use, &str)> {
        if self.changing || self.climbing || self.using.is_some() {
            return None;
        }
        let item = self.state.item(self.in_hand?)?;
        if self.quick.selected != Some(item.id) {
            return None;
        }
        let d = &self.catalog[&item.kind].details;
        let t = d.treatment.as_ref()?;
        let action = Use {
            id: item.id,
            kind: item.kind,
            finish_frame: frame.saturating_add(Life::use_frames(t.ticks)),
            fixed_pitch: t.fixed_pitch,
            completion: Completion::Consume(
                Consumable {
                    health: d.health,
                    food: d.food,
                    water: d.water,
                    virus: t.virus,
                    disinfectant: t.disinfectant,
                    energy: t.energy,
                    vision: t.vision,
                    warmth: t.warmth,
                    oxygen: t.oxygen,
                    bleeding: d.bleeding.then_some(false),
                    broken: d.bones.then_some(false),
                },
                t.reward,
            ),
        };
        Some((action, &t.action))
    }

    pub(super) fn start_use(&mut self, action: Use) {
        self.using = Some(action);
        if matches!(action.completion, Completion::Transfer) {
            return;
        }
        self.sounds.queue(
            action.kind,
            Cue::Use {
                fixed_pitch: action.fixed_pitch,
            },
        );
    }

    pub(super) fn advance_use(&mut self, life: &mut Life) {
        let Some(action) = self.using else { return };
        let current = self.quick.selected == Some(action.id) && self.in_hand == Some(action.id);
        let valid = current && life.alive() && !self.climbing;
        if valid && (!life.equipment_frame() || life.input_frame() < action.finish_frame) {
            return;
        }
        self.using = None;
        let (changes, reward) = match action.completion {
            Completion::Drink(effect) => {
                if valid
                    && self
                        .state
                        .item(action.id)
                        .is_some_and(|i| i.kind == action.kind)
                {
                    life.apply(effect);
                }
                return;
            }
            Completion::Transfer => return,
            Completion::Consume(changes, reward) => (changes, reward),
        };
        // Only a successful removal can grant the effect. Moving a similar
        // item to this cell, death or a forced dequip never spends a substitute.
        if current {
            self.quick.selected = None;
        }
        let container = match reward {
            Some(Reward::Item(kind)) => Some(kind),
            _ => None,
        };
        let revision = self.state.revision();
        if valid
            && let Ok(spent) = self
                .state
                .consume_with_return(action.id, action.kind, container)
        {
            if let Some(Reward::Flag { id, value }) = reward {
                self.flags.set(id, i16::from(value));
            }
            life.consume(changes, spent.item.quality);
            self.quick.selected = spent.replacement;
            // Completion can remove the dragged item or relocate a spare.
            // Only keep a prior gesture on a completely unrelated instance.
            let affected = |id| id == spent.item.id || Some(id) == spent.replacement;
            self.context = self.context.filter(|(id, _)| !affected(*id));
            if let Some(drag) = &mut self.drag {
                if affected(drag.id) || drag.revision != revision {
                    self.stop_drag();
                } else {
                    drag.revision = self.state.revision();
                }
            }
            if let Some(next) = spent.replacement {
                self.quick.replace_consumed(spent.item.id, next);
            }
        }
        self.quick.reconcile(&self.state);
        self.item_hint = None;
        if self.mode == Mode::Inventory {
            self.layout.refresh_open(&self.state);
        } else {
            self.layout.rebuild(&self.state);
        }
        self.dirty = true;
    }
}

// PlayerEquipment.cs 3086–3152, 3324–3353. A short press between input
// frames is remembered only if the held instance was already usable.
// Continuing to hold through the draw becomes a press when the gate opens.
#[derive(Default)]
pub(super) struct Primary {
    held: bool,
    pending: Option<ItemId>,
    secondary_held: bool,
    secondary_pending: Option<ItemId>,
    primary_latched: bool,
    secondary_latched: bool,
    ready_frame: u64,
    drawn: u64,
}

impl Primary {
    pub(super) fn equip(&mut self, life: &Life, tick: u64, duration: Option<u32>) {
        self.drawn = tick;
        self.pending = None;
        self.secondary_pending = None;
        self.primary_latched = false;
        self.secondary_latched = false;
        self.ready_frame = duration.map_or(u64::MAX, |ticks| {
            life.input_frame().saturating_add(Life::equip_frames(ticks))
        });
    }

    fn swap_held(&mut self, panel: &Panel, life: &Life) {
        if self.held != self.secondary_held {
            std::mem::swap(&mut self.held, &mut self.secondary_held);
            self.primary_latched = false;
            self.secondary_latched = false;
            self.pending = None;
            self.secondary_pending = None;
            self.sample(panel, life);
        }
    }

    pub(super) fn ready(&self, life: &Life) -> bool {
        life.alive() && life.input_frame() >= self.ready_frame
    }

    pub(super) fn release_latches(&mut self) {
        self.primary_latched = false;
        self.secondary_latched = false;
    }

    fn sample(&mut self, panel: &Panel, life: &Life) {
        if self.ready(life)
            && let Some(item) = panel.use_target()
        {
            if self.held && !self.primary_latched {
                self.pending = Some(item);
            }
            if self.secondary_held && !self.secondary_latched {
                self.secondary_pending = Some(item);
            }
        }
    }

    fn input(&mut self, down: bool, panel: &Panel, life: &Life) {
        self.held = down;
        if !down {
            self.primary_latched = false;
        }
        self.sample(panel, life);
    }

    fn step<E>(
        &mut self,
        panel: &mut Panel,
        life: &mut Life,
        tick: u64,
        aim: Option<Aim<'_>>,
        mut play: impl FnMut(&str) -> Result<bool, E>,
    ) -> Result<(), E> {
        if !life.alive() {
            *self = Self::default();
        } else if life.equipment_frame() {
            // Capture before resolving a previous use. A second press in
            // the completion frame cannot spend or start its replacement.
            let primary = self
                .pending
                .take()
                .is_some_and(|id| panel.in_hand == Some(id));
            let secondary = self
                .secondary_pending
                .take()
                .is_some_and(|id| panel.in_hand == Some(id));
            if (primary || secondary)
                && tick.saturating_sub(self.drawn) >= 6
                && panel.using.is_none()
            {
                if panel.flask_equipped() {
                    // Primary can acknowledge an empty flask without starting a clip.
                    // Retry a rejected secondary while held, latch only successful starts.
                    if primary
                        && panel.try_flask(
                            Button::Primary,
                            aim.and_then(|a| a.hit(panel)),
                            life,
                            &mut play,
                        )?
                    {
                        self.primary_latched = self.held && panel.mode == Mode::Closed;
                    }
                    if secondary && panel.using.is_none() {
                        let next = aim.and_then(|a| a.hit(panel));
                        if panel.try_flask(Button::Secondary, next, life, &mut play)? {
                            self.secondary_latched =
                                self.secondary_held && panel.mode == Mode::Closed;
                        }
                    }
                } else if primary
                    && let Some((action, name)) = panel.treatment(life.input_frame())
                    && play(name)?
                {
                    panel.start_use(action);
                }
            }
            self.sample(panel, life);
        }
        panel.advance_use(life);
        Ok(())
    }
}

impl Dashboard {
    pub fn primary_button(&mut self, down: bool, life: &Life) {
        if let Some((panel, _)) = self.active.as_deref() {
            self.primary.input(down, panel, life);
        }
    }

    pub fn secondary_button(&mut self, down: bool, life: &Life) {
        if let Some((panel, _)) = self.active.as_deref() {
            self.primary.secondary_held = down;
            if !down {
                self.primary.secondary_latched = false;
            }
            self.primary.sample(panel, life);
        }
    }

    pub fn swap_held_buttons(&mut self, life: &Life) {
        if let Some((panel, _)) = self.active.as_deref() {
            self.primary.swap_held(panel, life);
        }
    }

    pub(super) fn resume_buttons(&mut self, life: &Life) {
        if let Some((panel, _)) = self.active.as_deref() {
            self.primary.sample(panel, life);
        }
    }

    pub fn cancel_primary(&mut self) {
        self.primary.release_latches();
        self.primary.held = false;
        self.primary.pending = None;
        self.primary.secondary_held = false;
        self.primary.secondary_pending = None;
    }

    pub fn using_item(&self) -> bool {
        self.active
            .as_deref()
            .is_some_and(|(p, _)| p.using.is_some())
    }

    pub fn advance_use(
        &mut self,
        life: &mut Life,
        tick: u64,
        climbing: bool,
        aim: Option<Aim<'_>>,
        mut preview: Option<&mut crate::Preview>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if climbing {
            self.cancel_primary();
        }
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.climbing = climbing;
            self.primary
                .step(panel, life, tick, aim, |name| match &mut preview {
                    Some(view) => view.use_held(name, tick),
                    None => Ok(false),
                })?;
        }
        Ok(())
    }
}

// Synthetic definitions deliberately use different IDs from the local kit.
#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::PlayerInput;
    use native_engine::life::{Cause, Effect, Hit};

    fn setup(bones: bool) -> Panel {
        let mut p = super::super::tests::panel();
        p.set_mode(Mode::Closed);
        let d = &mut p.catalog.get_mut(&22).unwrap().details;
        d.usable = true;
        d.health = if bones { 75 } else { 15 };
        d.bleeding = true;
        d.bones = bones;
        d.treatment = Some(Treatment {
            action: "apply".into(),
            ticks: if bones { 98 } else { 138 },
            ..Default::default()
        });
        p.quick.assign(0, 2);
        p.quick.selected = Some(2);
        p.in_hand = Some(2);
        p
    }

    #[test]
    fn changed_mapping_tracks_physical_holds_without_stale_actions() {
        let panel = setup(false);
        let life = Life::default();
        let mut p = Primary::default();
        p.input(true, &panel, &life);
        assert_eq!(p.pending, Some(2));
        p.swap_held(&panel, &life);
        assert_eq!((p.held, p.secondary_held), (false, true));
        assert_eq!((p.pending, p.secondary_pending), (None, Some(2)));
        p.swap_held(&panel, &life);
        assert_eq!((p.pending, p.secondary_pending), (Some(2), None));
        p.input(false, &panel, &life);
        p.pending = None;
        p.swap_held(&panel, &life);
        assert!(
            !p.held && !p.secondary_held && p.pending.is_none() && p.secondary_pending.is_none()
        );
        p.held = true;
        p.secondary_held = true;
        p.primary_latched = true;
        p.swap_held(&panel, &life);
        assert!(p.primary_latched && p.held && p.secondary_held);
    }

    fn advance(p: &mut Panel, life: &mut Life) {
        life.begin_tick(PlayerInput::default(), Default::default());
        life.finish_tick(false, false, None);
        p.advance_use(life);
    }

    fn equipment_step(p: &mut Panel, life: &mut Life, input: &mut Primary, tick: u64) -> bool {
        life.begin_tick(PlayerInput::default(), Default::default());
        life.finish_tick(false, false, None);
        let mut played = false;
        input
            .step(p, life, tick, None, |name| {
                assert_eq!(name, "apply");
                played = true;
                Ok::<_, ()>(true)
            })
            .unwrap();
        played
    }

    #[test]
    fn held_through_draw_uses_one_input_clock_at_every_native_phase() {
        // Equip uses >=, Use uses >. Include equality, the can, both
        // drink clips and the two medical treatments.
        for (draw, ready, ticks, periods) in [
            (24, 5, 24, 6),
            (30, 7, 322, 68),
            (28, 6, 178, 38),
            (28, 6, 138, 29),
            (28, 6, 98, 21),
        ] {
            for offset in 0..24 {
                let mut p = setup(false);
                p.catalog
                    .get_mut(&22)
                    .unwrap()
                    .details
                    .treatment
                    .as_mut()
                    .unwrap()
                    .ticks = ticks;
                let mut life = Life::default();
                for _ in 0..offset {
                    advance(&mut p, &mut life);
                }
                let base = life.input_frame();
                let mut input = Primary::default();
                input.equip(&life, offset, Some(draw));
                input.input(true, &p, &life);
                let mut plays = 0;
                let end = ready + 1 + periods;
                for tick in offset + 1..offset + 501 {
                    let started = equipment_step(&mut p, &mut life, &mut input, tick);
                    let frame = life.input_frame() - base;
                    if started {
                        assert!(life.equipment_frame());
                        assert_eq!(frame, ready + 1);
                        plays += 1;
                    }
                    assert_eq!(p.state.item(2).is_some(), frame < end);
                    if frame == end + 1 {
                        break;
                    }
                }
                assert_eq!(plays, 1);
                assert_eq!(p.sounds.events.len(), 1);
                assert_eq!(p.state.revision(), 1);
            }
        }
    }

    #[test]
    fn short_tap_before_ready_is_dropped_and_a_ready_tap_waits_for_input() {
        let mut p = setup(false);
        let mut life = Life::default();
        let mut input = Primary::default();
        input.equip(&life, 0, Some(30));
        for tick in 1..=34 {
            if tick == 31 {
                // Raw draw clip is over, but only six input periods passed.
                input.input(true, &p, &life);
                input.input(false, &p, &life);
            }
            assert!(!equipment_step(&mut p, &mut life, &mut input, tick));
        }
        assert_eq!(life.input_frame(), 7);
        assert!(p.sounds.events.is_empty());
        input.input(true, &p, &life);
        input.input(false, &p, &life);
        for tick in 35..=39 {
            assert_eq!(
                equipment_step(&mut p, &mut life, &mut input, tick),
                tick == 39
            );
        }
        assert!(p.using.is_some());
        assert_eq!(p.sounds.events.len(), 1);
    }

    #[test]
    fn opening_inventory_keeps_only_the_press_sampled_before_the_cursor() {
        for before in [true, false] {
            let mut p = setup(false);
            let mut life = Life::default();
            let mut input = Primary::default();
            input.equip(&life, 0, Some(30));
            for tick in 1..=34 {
                assert!(!equipment_step(&mut p, &mut life, &mut input, tick));
            }
            assert_eq!(life.input_frame(), 7);
            if before {
                input.input(true, &p, &life);
            }
            p.set_mode(Mode::Inventory);
            input.release_latches();
            input.input(false, &p, &life);
            if !before {
                input.input(true, &p, &life);
                input.input(false, &p, &life);
            }
            for tick in 35..=200 {
                let start = equipment_step(&mut p, &mut life, &mut input, tick);
                assert_eq!(start, before && tick == 39);
                assert_eq!(p.mode, Mode::Inventory);
                assert_eq!(
                    p.state.item(2).is_none(),
                    before && life.input_frame() >= 37
                );
            }
            assert_eq!(p.sounds.events.len(), usize::from(before));
            assert!(input.pending.is_none() && !input.held);
        }
    }

    #[test]
    fn pending_use_is_bound_to_the_current_instance_and_cannot_survive_death() {
        for death in [false, true] {
            let mut p = setup(false);
            let mut life = Life::default();
            let mut input = Primary::default();
            input.input(true, &p, &life);
            input.input(false, &p, &life);
            if death {
                life.damage(100, false);
            } else {
                p.quick.selected = None;
            }
            for tick in 1..=10 {
                assert!(!equipment_step(&mut p, &mut life, &mut input, tick));
            }
            assert!(input.pending.is_none() && !input.held);
            assert!(p.using.is_none() && p.sounds.events.is_empty());
            assert!(p.state.item(2).is_some());
        }
    }

    #[test]
    fn use_waits_for_strict_completion_and_commits_one_instance_once() {
        for bones in [false, true] {
            let mut p = setup(bones);
            let mut life = Life::default();
            life.hit(Hit::landing(-26.).unwrap()).unwrap();
            let action = p.treatment(life.input_frame()).unwrap().0;
            p.start_use(action);
            assert!(p.treatment(1).is_none());
            assert_eq!(p.sounds.events.len(), 1);
            let finish = if bones { 101 } else { 140 };
            for _ in 1..finish {
                advance(&mut p, &mut life);
                assert!(life.vitals().bleeding && life.vitals().broken);
                assert!(p.state.item(2).is_some());
            }
            let hp = life.vitals().health;
            advance(&mut p, &mut life);
            assert_eq!(life.vitals().health, if bones { 100 } else { hp + 15 });
            assert_eq!(life.vitals().broken, !bones);
            assert!(!life.vitals().bleeding);
            assert!(p.state.item(2).is_none() && p.state.item(1).is_some());
            assert!(p.quick.key(2).is_none() && p.quick.selected.is_none());
            let revision = p.state.revision();
            p.advance_use(&mut life);
            assert_eq!(p.state.revision(), revision);
            let input = life.begin_tick(
                PlayerInput {
                    sprint: true,
                    jump: true,
                    ..Default::default()
                },
                Default::default(),
            );
            assert_eq!((input.sprint, input.jump), (bones, bones));
        }
    }

    #[test]
    fn forced_change_or_death_never_spends_a_substitute_or_revives() {
        for death in [true, false] {
            let mut p = setup(true);
            let mut life = Life::default();
            let action = p.treatment(life.input_frame()).unwrap().0;
            p.start_use(action);
            if death {
                life.hit(Hit::new(Cause::Bullet, 100.)).unwrap();
            } else {
                life.damage(10, false);
                p.quick.selected = Some(1);
            }
            advance(&mut p, &mut life);
            assert!(p.using.is_none() && p.state.item(2).is_some());
            assert_eq!(life.vitals().health, if death { 0 } else { 90 });
        }
    }

    #[test]
    fn use_takes_quality_from_the_spent_instance_and_caps_water_at_completion() {
        let mut p = setup(false);
        let mut items = p.state.items().to_vec();
        items.iter_mut().find(|i| i.id == 2).unwrap().quality = 25;
        p.state = Inventory::new(
            p.state.hands(),
            Grid {
                page: 8,
                size: [8, 3],
            },
            p.catalog.values().map(|e| e.definition),
            items,
        )
        .unwrap();
        let d = &mut p.catalog.get_mut(&22).unwrap().details;
        d.health = 0;
        d.bleeding = false;
        d.food = 40;
        d.water = 20;
        d.treatment.as_mut().unwrap().fixed_pitch = true;
        assert!(d.valid());
        let mut life = Life::default();
        life.apply(Effect {
            food: -80,
            water: -80,
            ..Default::default()
        });
        let action = p.treatment(life.input_frame()).unwrap().0;
        p.start_use(action);
        for _ in 1..=138 {
            advance(&mut p, &mut life);
        }
        assert_eq!(life.vitals().water, 20);
        life.apply(Effect {
            food: 78,
            ..Default::default()
        });
        for _ in 139..=140 {
            advance(&mut p, &mut life);
        }
        let v = life.vitals();
        assert_eq!((v.food, v.water, v.immunity), (100, 22, 85));
        assert!(p.state.item(2).is_none());
    }

    fn with_reward(reward: Reward) -> Panel {
        let mut p = setup(false);
        let d = &mut p.catalog.get_mut(&22).unwrap().details;
        d.treatment.as_mut().unwrap().reward = Some(reward);
        p
    }

    #[test]
    fn reward_bindings_reject_broken_self_and_wearable_links() {
        for kind in [0, 22, 23, 24] {
            let p = with_reward(Reward::Item(kind));
            assert!(check_links(&p.catalog).is_err());
        }
        let p = with_reward(Reward::Item(21));
        check_links(&p.catalog).unwrap();
        for bad in [
            r#"{"item":21,"flag":{"id":16,"value":true}}"#,
            r#"{"item":65536}"#,
            r#"{"flag":{"id":16,"value":1}}"#,
            r#"{"flag":{"id":16,"value":true,"other":0}}"#,
        ] {
            assert!(serde_json::from_str::<Reward>(bad).is_err());
        }
    }

    #[test]
    fn returns_commit_at_completion_only_and_never_steal_a_shortcut() {
        for reward in [
            Reward::Item(21),
            Reward::Flag {
                id: 61,
                value: true,
            },
        ] {
            for complete in [true, false] {
                let mut p = with_reward(reward);
                let mut life = Life::default();
                p.flags.set(61, -1);
                let action = p.treatment(0).unwrap().0;
                p.start_use(action);
                for _ in 1..140 {
                    advance(&mut p, &mut life);
                    assert_eq!(p.flags.get(61), Some(-1));
                    assert_eq!(p.state.revision(), 0);
                }
                if !complete {
                    p.in_hand = None;
                }
                advance(&mut p, &mut life);
                p.advance_use(&mut life);
                assert!(p.using.is_none());
                assert_eq!(p.state.revision(), u64::from(complete));
                assert_eq!(p.sounds.events.len(), 1);
                assert_eq!(p.state.item(2).is_none(), complete);
                let flag = complete && matches!(reward, Reward::Flag { .. });
                let returned = complete && !flag;
                assert_eq!(p.flags.get(61), Some(if flag { 1 } else { -1 }));
                assert_eq!(p.flags.revision(), 1 + u64::from(flag));
                assert_eq!(
                    p.state.item(4).map(|i| (i.kind, i.quality)),
                    returned.then_some((21, 100))
                );
                assert!(p.quick.key(4).is_none() && p.quick.selected != Some(4));
            }
        }
    }

    #[test]
    fn replacement_uses_page_order_and_preserves_the_spares_quality() {
        let mut p = setup(false);
        let mut items = p.state.items().to_vec();
        let original = p.state.item(2).unwrap();
        for (id, page, quality, x) in [(4, 8, 100, 1), (5, 3, 60, 0), (6, 2, 45, 4), (7, 2, 90, 2)]
        {
            items.push(Item {
                id,
                quality,
                place: Some(Place {
                    page,
                    cell: [x, 0],
                    turn: 1,
                }),
                ..original
            });
        }
        p.state = Inventory::new(
            p.state.hands(),
            Grid {
                page: 8,
                size: [8, 3],
            },
            p.catalog.values().map(|e| e.definition),
            items,
        )
        .unwrap();
        let mut life = Life::default();
        for (id, expected) in [(2, Some(6)), (6, Some(7)), (7, Some(5)), (5, None)] {
            p.in_hand = Some(id);
            let action = p.treatment(life.input_frame()).unwrap().0;
            p.start_use(action);
            for _ in 1..=144 {
                advance(&mut p, &mut life);
            }
            assert!(p.state.item(id).is_none());
            assert_eq!(p.quick.selected, expected);
            if let Some(next) = expected {
                assert_eq!(p.state.item(next).unwrap().place, original.place);
                assert_eq!(p.quick.key(next), Some("3"));
                if next == 6 {
                    assert_eq!(p.state.item(next).unwrap().quality, 45);
                }
            }
        }
        assert_eq!(p.state.revision(), 4);
        assert_eq!(p.state.item(4).unwrap().place.unwrap().page, 8);
    }

    #[test]
    fn full_health_still_spends_the_item_and_can_clear_an_isolated_fracture() {
        let mut p = setup(true);
        let mut life = Life::default();
        life.apply(Effect {
            broken: Some(true),
            ..Default::default()
        });
        let action = p.treatment(life.input_frame()).unwrap().0;
        p.start_use(action);
        for _ in 1..=101 {
            advance(&mut p, &mut life);
        }
        assert!(!life.vitals().broken && p.state.item(2).is_none());
        assert_eq!(life.vitals().health, 100);
    }
}
