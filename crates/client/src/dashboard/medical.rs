//! Self-use is attached to one instance, independently of inventory layout.
//! The simulation owns completion. Neither a sound nor a rendered pose commits it.
#[cfg(test)]
mod cases;
use super::*;
#[cfg(test)]
use native_engine::inventory::actor::Buttons as Primary;
#[cfg(test)]
pub(super) type Input = Primary;
use native_engine::inventory::refill::Button;
use native_engine::life::{Consumable, Life, WaterKind};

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

#[cfg(test)]
pub(super) use native_engine::inventory::use_action::Use;
pub(super) use native_engine::inventory::use_action::{Completion, Outcome, Reward};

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

impl Entry {
    pub(super) fn action(&self) -> Option<ItemAction> {
        let d = &self.details;
        if let Some(clips) = &d.refill {
            return Some(ItemAction::Flask {
                drink: clips.drink.ticks,
                transfer: clips.refill.ticks,
            });
        }
        let t = d.treatment.as_ref()?;
        Some(ItemAction::Consume {
            ticks: t.ticks,
            effect: Consumable {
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
            reward: t.reward,
        })
    }
}

impl Panel {
    pub(super) fn use_target(&self, life: &Life) -> Option<ItemId> {
        self.actor
            .ready_target(life)
            .filter(|_| self.mode == Mode::Closed)
    }

    #[cfg(test)]
    fn treatment(&self, frame: u64) -> Option<Use> {
        self.actor.fixture_treatment(frame)
    }

    pub(super) fn use_clip(&self) -> Option<&str> {
        let action = self.using.as_ref()?;
        let d = &self.catalog[&action.kind()].details;
        Some(match action.completion() {
            Completion::Consume(..) => &d.treatment.as_ref()?.action,
            Completion::Drink(_) => &d.refill.as_ref()?.drink.action,
            Completion::Transfer => &d.refill.as_ref()?.refill.action,
        })
    }

    #[cfg(test)]
    pub(super) fn start_use(&mut self, action: Use) {
        self.actor.inventory.fixture_mut().using = Some(action);
        self.present_start(None);
    }

    pub(super) fn present_start(&mut self, water: Option<WaterKind>) {
        let Some(action) = self.actor.using.as_ref() else {
            return;
        };
        if !matches!(action.completion(), Completion::Transfer) {
            let fixed_pitch = self.catalog[&action.kind()]
                .details
                .treatment
                .as_ref()
                .is_some_and(|t| t.fixed_pitch);
            self.sounds.queue(action.kind(), Cue::Use { fixed_pitch });
        }

        if let Some(water) = water {
            self.show_message(
                MessageScope::Equipment,
                refill::label(water),
                Instant::now(),
            );
        }
    }

    fn show_completion(&mut self, revision: u64, outcome: Outcome) {
        if let Outcome::Consumed(spent) = outcome {
            // Completion can remove the dragged item or relocate a spare.
            // Only keep a prior gesture on a completely unrelated instance.
            let affected = |id| id == spent.item.id || Some(id) == spent.replacement;
            self.context = self.context.filter(|(id, _)| !affected(*id));
            if let Some(drag) = &mut self.drag {
                if affected(drag.id) || drag.revision != revision {
                    self.stop_drag();
                } else {
                    drag.revision = self.actor.state.revision();
                }
            }
        }
        self.item_hint = None;
        if self.mode == Mode::Inventory {
            self.layout.refresh_open(&self.actor.state);
        } else {
            self.layout.rebuild(&self.actor.state);
        }
        self.dirty = true;
    }

    #[cfg(test)]
    pub(super) fn advance_use(&mut self, life: &mut Life) {
        let revision = self.state.revision();
        let consume = self
            .using
            .as_ref()
            .is_some_and(|u| matches!(u.completion(), Completion::Consume(..)));
        let outcome = self.actor.inventory.advance(life);
        if consume && !matches!(outcome, Outcome::Waiting) {
            self.show_completion(revision, outcome);
        }
    }

    #[cfg(test)]
    fn step_use(
        &mut self,
        input: &mut Primary,
        life: &mut Life,
        tick: u64,
        aim: Option<Aim<'_>>,
    ) -> bool {
        let revision = self.state.revision();
        let consume = self
            .using
            .as_ref()
            .is_some_and(|u| matches!(u.completion(), Completion::Consume(..)));
        let waters = self
            .ground
            .as_ref()
            .map_or(&[][..], |g| g.waters.as_slice());
        let events = input.step(
            &mut self.actor.inventory,
            life,
            tick,
            self.mode == Mode::Closed,
            || aim.and_then(|a| a.hit(waters)),
        );
        if events.started {
            self.present_start(events.water)
        }
        if consume && !matches!(events.outcome, Outcome::Waiting) {
            self.show_completion(revision, events.outcome)
        }
        events.started
    }
}

impl Panel {
    pub(super) fn button(&mut self, button: Button, down: bool, life: &Life) {
        let target = self.use_target(life);
        match button {
            Button::Primary => self.actor.buttons.input(down, target, life),
            Button::Secondary => self.actor.buttons.secondary(down, target, life),
        }
    }

    pub(super) fn hands(&mut self) -> native_engine::simulation::Hands<'_> {
        self.actor.hands(
            self.ground
                .as_ref()
                .map_or(&[][..], |g| g.waters.as_slice()),
            self.mode == Mode::Closed,
        )
    }
}

impl Dashboard {
    pub fn primary_button(&mut self, down: bool, life: &Life) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.button(Button::Primary, down, life);
        }
    }

    pub fn secondary_button(&mut self, down: bool, life: &Life) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.button(Button::Secondary, down, life);
        }
    }

    pub fn swap_held_buttons(&mut self, life: &Life) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            let target = panel.use_target(life);
            panel.actor.buttons.swap_held(target, life);
        }
    }

    pub(super) fn resume_buttons(&mut self, life: &Life) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            let target = panel.use_target(life);
            panel.actor.buttons.sample(target, life);
        }
    }

    /// Lend the simulation its state for one tick. No visual or audio callback
    /// runs until after the action, items and gesture state have all committed.
    pub fn hands(&mut self) -> Option<native_engine::simulation::Hands<'_>> {
        let (panel, _) = self.active.as_deref_mut()?;
        Some(panel.hands())
    }
    #[cfg(test)]
    pub(crate) fn release_latches(&mut self) {
        if let Some((p, _)) = self.active.as_deref_mut() {
            p.actor.buttons.release_latches();
        }
    }

    pub fn present_inventory(
        &mut self,
        tick: u64,
        events: native_engine::inventory::actor::TickEvents,
        mut preview: Option<&mut crate::Preview>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some((panel, _)) = self.active.as_deref_mut() else {
            return Ok(());
        };
        panel.dirty |= events.deselected;
        if events.action.started {
            panel.present_start(events.action.water);
            if let Some(view) = preview.as_deref_mut()
                && let Some(name) = panel.use_clip()
            {
                view.use_held(name, tick)?;
            }
        }
        if events.completed_consumption {
            panel.show_completion(events.revision_before, events.action.outcome);
        }
        Self::present_equipment(
            panel,
            preview,
            tick,
            events.was_changing,
            events.previous_hand,
            events.equipment,
        )
    }

    pub fn cancel_primary(&mut self) {
        if let Some((p, _)) = self.active.as_deref_mut() {
            p.actor.buttons.cancel();
        }
    }

    pub fn using_item(&self) -> bool {
        self.active
            .as_deref()
            .is_some_and(|(p, _)| p.using.is_some())
    }

    /// Legacy sub-step used by isolated clip probes. The client and the
    /// standalone session both execute Actor::step before any view updates.
    #[cfg(test)]
    pub fn advance_use(
        &mut self,
        life: &mut Life,
        tick: u64,
        climbing: bool,
        aim: Option<Aim<'_>>,
        preview: Option<&mut crate::Preview>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if climbing {
            self.cancel_primary();
        }
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.set_climbing(climbing);
            // Presentation follows the gameplay decision. No view or an
            // unavailable pose cannot veto an already accepted action.
            let mut input = std::mem::take(&mut panel.actor.buttons);
            let started = panel.step_use(&mut input, life, tick, aim);
            panel.actor.buttons = input;
            if started
                && let Some(view) = preview
                && let Some(name) = panel.use_clip()
            {
                view.use_held(name, tick)?;
            }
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
        equipped(p)
    }

    fn equipped(mut p: Panel) -> Panel {
        p.actor = Actor::new(
            p.actor.inventory.into_state(),
            legacy_rules(&p.catalog, &BTreeMap::new()).unwrap(),
        )
        .unwrap()
        .into();
        assert!(p.actor.inventory.bind_slot(0, Some(2)));
        p.actor.inventory.fixture_select(Some(2));
        p.actor.inventory.fixture_hand(Some(2));
        p
    }

    fn advance(p: &mut Panel, life: &mut Life) {
        life.begin_tick(PlayerInput::default(), Default::default());
        life.finish_tick(false, false, None);
        p.advance_use(life);
    }

    fn equipment_step(p: &mut Panel, life: &mut Life, input: &mut Primary, tick: u64) -> bool {
        life.begin_tick(PlayerInput::default(), Default::default());
        life.finish_tick(false, false, None);
        let played = p.step_use(input, life, tick, None);
        if played {
            assert_eq!(p.use_clip(), Some("apply"));
        }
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
                p.actor = Actor::new(
                    p.actor.inventory.into_state(),
                    legacy_rules(&p.catalog, &BTreeMap::new()).unwrap(),
                )
                .unwrap()
                .into();
                assert!(p.actor.inventory.bind_slot(0, Some(2)));
                p.actor.inventory.fixture_select(Some(2));
                p.actor.inventory.fixture_hand(Some(2));
                let mut life = Life::default();
                for _ in 0..offset {
                    advance(&mut p, &mut life);
                }
                let base = life.input_frame();
                let mut input = Primary::default();
                p.actor.inventory.fixture_equip(&life, offset, draw);
                input.input(true, p.use_target(&life), &life);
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
        p.actor.inventory.fixture_equip(&life, 0, 30);
        for tick in 1..=34 {
            if tick == 31 {
                // Raw draw clip is over, but only six input periods passed.
                input.input(true, p.use_target(&life), &life);
                input.input(false, p.use_target(&life), &life);
            }
            assert!(!equipment_step(&mut p, &mut life, &mut input, tick));
        }
        assert_eq!(life.input_frame(), 7);
        assert!(p.sounds.events.is_empty());
        input.input(true, p.use_target(&life), &life);
        input.input(false, p.use_target(&life), &life);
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
            p.actor.inventory.fixture_equip(&life, 0, 30);
            for tick in 1..=34 {
                assert!(!equipment_step(&mut p, &mut life, &mut input, tick));
            }
            assert_eq!(life.input_frame(), 7);
            if before {
                input.input(true, p.use_target(&life), &life);
            }
            p.set_mode(Mode::Inventory);
            input.release_latches();
            input.input(false, p.use_target(&life), &life);
            if !before {
                input.input(true, p.use_target(&life), &life);
                input.input(false, p.use_target(&life), &life);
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
            assert!(input.idle());
        }
    }

    #[test]
    fn pending_use_is_bound_to_the_current_instance_and_cannot_survive_death() {
        for death in [false, true] {
            let mut p = setup(false);
            let mut life = Life::default();
            let mut input = Primary::default();
            input.input(true, p.use_target(&life), &life);
            input.input(false, p.use_target(&life), &life);
            if death {
                life.damage(100, false);
            } else {
                p.actor.inventory.fixture_select(None);
            }
            for tick in 1..=10 {
                assert!(!equipment_step(&mut p, &mut life, &mut input, tick));
            }
            assert!(input.idle());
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
            let action = p.treatment(life.input_frame()).unwrap();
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
            assert!(p.quick().key(2).is_none() && p.selected().is_none());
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
            let action = p.treatment(life.input_frame()).unwrap();
            p.start_use(action);
            if death {
                life.hit(Hit::new(Cause::Bullet, 100.)).unwrap();
            } else {
                life.damage(10, false);
                p.actor.inventory.fixture_select(Some(1));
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
        p.actor.inventory.fixture_mut().state = Inventory::new(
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
        let mut p = equipped(p);
        let mut life = Life::default();
        life.apply(Effect {
            food: -80,
            water: -80,
            ..Default::default()
        });
        let action = p.treatment(life.input_frame()).unwrap();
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
                let mut p = equipped(with_reward(reward));
                let mut life = Life::default();
                p.actor.inventory.fixture_mut().flags.set(61, -1);
                let action = p.treatment(0).unwrap();
                p.start_use(action);
                for _ in 1..140 {
                    advance(&mut p, &mut life);
                    assert_eq!(p.flags.get(61), Some(-1));
                    assert_eq!(p.state.revision(), 0);
                }
                if !complete {
                    p.actor.inventory.fixture_hand(None);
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
                assert!(p.quick().key(4).is_none() && p.selected() != Some(4));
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
        p.actor.inventory.fixture_mut().state = Inventory::new(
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
            p.actor.inventory.fixture_hand(Some(id));
            let action = p.treatment(life.input_frame()).unwrap();
            p.start_use(action);
            for _ in 1..=144 {
                advance(&mut p, &mut life);
            }
            assert!(p.state.item(id).is_none());
            assert_eq!(p.selected(), expected);
            if let Some(next) = expected {
                assert_eq!(p.state.item(next).unwrap().place, original.place);
                assert_eq!(p.quick().key(next), Some("3"));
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
        let action = p.treatment(life.input_frame()).unwrap();
        p.start_use(action);
        for _ in 1..=101 {
            advance(&mut p, &mut life);
        }
        assert!(!life.vitals().broken && p.state.item(2).is_none());
        assert_eq!(life.vitals().health, 100);
    }
}
