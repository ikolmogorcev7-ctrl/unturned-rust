//! Button sampling uses equipment frames. Opening a menu suppresses new
//! samples, without dropping an already queued click for this instance.
use super::{Actor, Button, Hit, ItemAction, ItemId, Life, Outcome, WaterKind};
use crate::inventory::equipment::EquipClock;

pub struct Events {
    pub started: bool,
    pub water: Option<WaterKind>,
    pub outcome: Outcome,
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Buttons {
    held: bool,
    pending: Option<ItemId>,
    secondary_held: bool,
    secondary_pending: Option<ItemId>,
    primary_latched: bool,
    secondary_latched: bool,
    clock: EquipClock,
}

impl Buttons {
    pub(crate) fn valid_at(&self, tick: u64, life: &Life) -> bool {
        self.clock.valid_at(tick, life, super::rules::MAX_TICKS)
    }
    pub fn equip(&mut self, life: &Life, tick: u64, duration: Option<u32>) {
        self.clock.equip(life, tick, duration);
        self.pending = None;
        self.secondary_pending = None;
        self.primary_latched = false;
        self.secondary_latched = false;
    }

    pub fn swap_held(&mut self, target: Option<ItemId>, life: &Life) {
        if self.held != self.secondary_held {
            std::mem::swap(&mut self.held, &mut self.secondary_held);
            self.primary_latched = false;
            self.secondary_latched = false;
            self.pending = None;
            self.secondary_pending = None;
            self.sample(target, life);
        }
    }

    pub fn ready(&self, life: &Life) -> bool {
        self.clock.ready(life)
    }

    pub fn release_latches(&mut self) {
        self.primary_latched = false;
        self.secondary_latched = false;
    }

    pub fn sample(&mut self, target: Option<ItemId>, life: &Life) {
        if self.ready(life)
            && let Some(item) = target
        {
            if self.held && !self.primary_latched {
                self.pending = Some(item);
            }
            if self.secondary_held && !self.secondary_latched {
                self.secondary_pending = Some(item);
            }
        }
    }

    pub fn input(&mut self, down: bool, target: Option<ItemId>, life: &Life) {
        self.held = down;
        if !down {
            self.primary_latched = false;
        }
        self.sample(target, life);
    }

    pub fn secondary(&mut self, down: bool, target: Option<ItemId>, life: &Life) {
        self.secondary_held = down;
        if !down {
            self.secondary_latched = false
        }
        self.sample(target, life);
    }
    pub fn cancel(&mut self) {
        self.release_latches();
        self.held = false;
        self.pending = None;
        self.secondary_held = false;
        self.secondary_pending = None;
    }
    pub fn idle(&self) -> bool {
        !self.held
            && !self.secondary_held
            && self.pending.is_none()
            && self.secondary_pending.is_none()
    }

    pub fn step(
        &mut self,
        actor: &mut Actor,
        life: &mut Life,
        tick: u64,
        input_enabled: bool,
        mut hit: impl FnMut() -> Option<Hit<'static>>,
    ) -> Events {
        let idle = actor.using.is_none();
        let mut water = None;
        if actor.climbing {
            self.cancel();
        }
        if !life.alive() {
            *self = Self::default();
        } else if life.equipment_frame() {
            let primary = self
                .pending
                .take()
                .is_some_and(|id| actor.in_hand == Some(id));
            let secondary = self
                .secondary_pending
                .take()
                .is_some_and(|id| actor.in_hand == Some(id));
            if (primary || secondary)
                && self.clock.can_start(tick)
                && idle
                && let Some(item) = actor.equipped_target().and_then(|id| actor.state.item(id))
                && let Some(action) = actor.rules.get(item.kind).and_then(|rule| rule.action)
            {
                match action {
                    ItemAction::Flask { .. } => {
                        if primary
                            && let Some(result) =
                                actor.try_flask(action, Button::Primary, hit(), life)
                        {
                            water = result;
                            self.primary_latched = self.held && input_enabled;
                        }
                        if secondary
                            && actor.using.is_none()
                            && let Some(result) =
                                actor.try_flask(action, Button::Secondary, hit(), life)
                        {
                            water = result;
                            self.secondary_latched = self.secondary_held && input_enabled;
                        }
                    }
                    ItemAction::Consume { .. } if primary => {
                        actor.view.using = actor.treatment(life.input_frame(), action);
                    }
                    _ => {}
                }
            }
            self.sample(actor.equipped_target().filter(|_| input_enabled), life);
        }
        let outcome = actor.advance(life);
        Events {
            started: idle && actor.using.is_some(),
            water,
            outcome,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_mapping_tracks_physical_holds_without_stale_actions() {
        let target = Some(2);
        let life = Life::default();
        let mut p = Buttons::default();
        p.input(true, target, &life);
        assert_eq!(p.pending, Some(2));
        p.swap_held(target, &life);
        assert_eq!((p.held, p.secondary_held), (false, true));
        assert_eq!((p.pending, p.secondary_pending), (None, Some(2)));
        p.swap_held(target, &life);
        assert_eq!((p.pending, p.secondary_pending), (Some(2), None));
        p.input(false, target, &life);
        p.pending = None;
        p.swap_held(target, &life);
        assert!(
            !p.held && !p.secondary_held && p.pending.is_none() && p.secondary_pending.is_none()
        );
        p.held = true;
        p.secondary_held = true;
        p.primary_latched = true;
        p.swap_held(target, &life);
        assert!(p.primary_latched && p.held && p.secondary_held);
    }
}
