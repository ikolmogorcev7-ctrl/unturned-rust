//! Self-use is attached to one instance, independently of inventory layout.
//! The simulation owns completion. Neither a sound nor a rendered pose commits it.
use super::*;
use native_engine::life::{Consumable, Life};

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
    pub oxygen: u8,
}

#[derive(Clone, Copy)]
pub(super) struct Use {
    id: ItemId,
    kind: DefinitionId,
    started: u64,
    duration: u32,
    changes: Consumable,
    fixed_pitch: bool,
}

impl Panel {
    fn treatment(&self, tick: u64) -> Option<(Use, &str)> {
        if self.mode != Mode::Closed || self.changing || self.climbing || self.using.is_some() {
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
            started: tick,
            duration: t.ticks,
            fixed_pitch: t.fixed_pitch,
            changes: Consumable {
                health: d.health,
                food: d.food,
                water: d.water,
                virus: t.virus,
                disinfectant: t.disinfectant,
                energy: t.energy,
                oxygen: t.oxygen,
                bleeding: d.bleeding.then_some(false),
                broken: d.bones.then_some(false),
            },
        };
        Some((action, &t.action))
    }

    fn start_use(&mut self, action: Use) {
        self.using = Some(action);
        self.sounds.queue(
            action.kind,
            Cue::Use {
                fixed_pitch: action.fixed_pitch,
            },
        );
    }

    fn advance_use(&mut self, life: &mut Life, tick: u64) {
        let Some(action) = self.using else { return };
        let current = self.quick.selected == Some(action.id) && self.in_hand == Some(action.id);
        let valid = current && life.alive() && !self.climbing;
        if valid
            && (!life.equipment_frame()
                || tick.saturating_sub(action.started) <= u64::from(action.duration))
        {
            return;
        }
        self.using = None;
        // Only a successful removal can grant the effect. Moving a similar
        // item to this cell, death or a forced dequip never spends a substitute.
        if current {
            self.quick.selected = None;
        }
        if valid && let Ok((item, next)) = self.state.consume(action.id, action.kind) {
            life.consume(action.changes, item.quality);
            self.quick.selected = next;
            if let Some(next) = next {
                self.quick.replace_consumed(item.id, next);
            }
        }
        self.quick.reconcile(&self.state);
        self.context = None;
        self.item_hint = None;
        self.layout.rebuild(&self.state);
        self.dirty = true;
    }
}

impl Dashboard {
    pub fn primary(
        &mut self,
        preview: &mut crate::Preview,
        tick: u64,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let Some((panel, _)) = self.active.as_deref_mut()
            && let Some((action, name)) = panel.treatment(tick)
            && preview.use_held(name, tick)?
        {
            panel.start_use(action);
        }
        Ok(())
    }

    pub fn using_item(&self) -> bool {
        self.active
            .as_deref()
            .is_some_and(|(p, _)| p.using.is_some())
    }

    pub fn advance_use(&mut self, life: &mut Life, tick: u64) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.advance_use(life, tick);
        }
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

    fn advance(p: &mut Panel, life: &mut Life, tick: u64) {
        life.begin_tick(PlayerInput::default(), Default::default());
        life.finish_tick(false, false, None);
        p.advance_use(life, tick);
    }

    #[test]
    fn use_waits_for_strict_completion_and_commits_one_instance_once() {
        for bones in [false, true] {
            let mut p = setup(bones);
            let mut life = Life::default();
            life.hit(Hit::landing(-26.).unwrap()).unwrap();
            let action = p.treatment(0).unwrap().0;
            p.start_use(action);
            assert!(p.treatment(1).is_none());
            assert_eq!(p.sounds.events.len(), 1);
            let finish = if bones { 101 } else { 140 };
            for tick in 1..finish {
                advance(&mut p, &mut life, tick);
                assert!(life.vitals().bleeding && life.vitals().broken);
                assert!(p.state.item(2).is_some());
            }
            let hp = life.vitals().health;
            advance(&mut p, &mut life, finish);
            assert_eq!(life.vitals().health, if bones { 100 } else { hp + 15 });
            assert_eq!(life.vitals().broken, !bones);
            assert!(!life.vitals().bleeding);
            assert!(p.state.item(2).is_none() && p.state.item(1).is_some());
            assert!(p.quick.key(2).is_none() && p.quick.selected.is_none());
            let revision = p.state.revision();
            p.advance_use(&mut life, finish + 1);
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
            let action = p.treatment(0).unwrap().0;
            p.start_use(action);
            if death {
                life.hit(Hit::new(Cause::Bullet, 100.)).unwrap();
            } else {
                life.damage(10, false);
                p.quick.selected = Some(1);
            }
            advance(&mut p, &mut life, 1);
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
        let action = p.treatment(0).unwrap().0;
        p.start_use(action);
        for tick in 1..=138 {
            advance(&mut p, &mut life, tick);
        }
        assert_eq!(life.vitals().water, 20);
        life.apply(Effect {
            food: 78,
            ..Default::default()
        });
        for tick in 139..=140 {
            advance(&mut p, &mut life, tick);
        }
        let v = life.vitals();
        assert_eq!((v.food, v.water, v.immunity), (100, 22, 85));
        assert!(p.state.item(2).is_none());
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
            let action = p.treatment(0).unwrap().0;
            p.start_use(action);
            for tick in 1..=144 {
                advance(&mut p, &mut life, tick);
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
        let action = p.treatment(0).unwrap().0;
        p.start_use(action);
        for tick in 1..=101 {
            advance(&mut p, &mut life, tick);
        }
        assert!(!life.vitals().broken && p.state.item(2).is_none());
        assert_eq!(life.vitals().health, 100);
    }
}
