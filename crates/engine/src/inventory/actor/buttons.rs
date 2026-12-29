//! Button sampling uses equipment frames. Opening a menu suppresses new
//! samples, without dropping an already queued click for this instance.
use super::{Actor, Button, Hit, ItemAction, ItemId, Life, Outcome, WaterKind};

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
    // At an equipment frame, Start is processed before Stop, for each
    // button. A release must survive both a new press and a save/load.
    #[serde(default, skip_serializing_if = "Self::no_stops")]
    stops: [bool; 2],
    // Down edges belong to this tick only. Unlike a pending action they
    // are not yet accepted and never cross a save boundary.
    #[serde(skip)]
    pressed: [Option<ItemId>; 2],
    // Only the level/pulse command for this step uses the historical
    // hold sampling rule. Never carry the input format into a checkpoint.
    #[serde(skip)]
    levels_only: bool,
}

impl Buttons {
    fn no_stops(stops: &[bool; 2]) -> bool {
        *stops == [false; 2]
    }
    pub(crate) fn release(&mut self, primary: bool, secondary: bool) {
        self.stops[0] |= primary;
        self.stops[1] |= secondary;
    }
    fn finish_stops(&mut self) {
        self.primary_latched &= !self.stops[0];
        self.secondary_latched &= !self.stops[1];
        self.stops = [false; 2];
    }
    /// Early v3 writers sampled before consumption and kept clicks across
    /// holstering. Discard only inputs whose old target has gone away.
    /// All remaining IDs must pass the normal readiness check in valid_at.
    pub(crate) fn restore_v3(mut self, actor: &Actor, life: &Life) -> Self {
        match actor.held() {
            None => self.retain_pending(None),
            Some(id)
                if actor.changing
                    && actor.selected() != Some(id)
                    && actor.clock.ready(life)
                    && actor
                        .selection
                        .releasing(actor.state.gameplay_revision(), id) =>
            {
                self.pending = self.pending.filter(|&target| target != id);
                self.secondary_pending = self.secondary_pending.filter(|&target| target != id);
            }
            _ => {}
        }
        self
    }

    pub(crate) fn valid_at(&self, tick: u64, life: &Life, actor: &Actor) -> bool {
        let draw_matches = actor.held().is_none_or(|id| {
            actor.equip_complete == actor.clock.ready(life)
                && (!life.alive()
                    || actor
                        .state
                        .item(id)
                        .and_then(|it| actor.rules.get(it.kind)?.equip_ticks)
                        .is_some_and(|duration| actor.clock.matches_draw(tick, life, duration)))
        });
        draw_matches
            && (!self.primary_latched || self.held || self.stops[0])
            && (!self.secondary_latched || self.secondary_held || self.stops[1])
            && actor.clock.valid_at(tick, life, super::rules::MAX_TICKS)
            && [self.pending, self.secondary_pending]
                .into_iter()
                .flatten()
                .all(|id| Some(id) == actor.ready_target(life))
            && (actor.using.is_none() || actor.clock.ready(life))
    }
    pub(super) fn retain_pending(&mut self, target: Option<ItemId>) {
        if self.pending != target {
            self.pending = None;
        }
        if self.secondary_pending != target {
            self.secondary_pending = None;
        }
    }
    pub(super) fn on_equip(&mut self) {
        self.stops = [false; 2];
        self.pressed = [None; 2];
        self.pending = None;
        self.secondary_pending = None;
        self.primary_latched = false;
        self.secondary_latched = false;
    }

    /// A remap changes logical levels. It cannot revoke an accepted
    /// start or rearm a latched action before the next equipment poll.
    /// The new hold is bound to the current item just like a fresh edge.
    pub fn swap_held(&mut self, target: Option<ItemId>, life: &Life) {
        if self.held != self.secondary_held {
            self.levels(self.secondary_held, self.held, target);
            self.sample(target, life);
        }
    }

    /// Opening a cursor gates further gameplay input. It cannot revoke
    /// a press that arrived in gameplay before the cursor opened.
    pub fn release_latches(&mut self) {
        self.release(self.held, self.secondary_held);
    }

    pub fn sample(&mut self, target: Option<ItemId>, life: &Life) {
        self.capture(self.held, self.secondary_held, target, life);
    }
    /// The v1/v2 diagnostic driver and its recorded commands historically
    /// reserved a retry on each native step. Keep that behavior scoped to
    /// these inputs, including when a run crosses a replay boundary.
    pub(crate) fn diagnostic_levels(
        &mut self,
        primary: bool,
        secondary: bool,
        hand: Option<ItemId>,
    ) {
        self.finish_stops();
        self.levels_only = true;
        self.levels(primary, secondary, hand);
    }

    /// Short presses survive release until the next sample. A live hold
    /// is sampled at the 80 ms boundary only. It cannot reserve a retry
    /// before the player lets go or opens a menu between these samples.
    pub(crate) fn begin_tick(&mut self, target: Option<ItemId>, life: &Life, enabled: bool) {
        self.sample_tick(
            target,
            life,
            enabled && (self.levels_only || life.equipment_due()),
            [false; 2],
        );
    }

    /// A fresh press can also arrive right as the draw becomes ready.
    /// An edge already attempted on this frame cannot reserve a retry.
    pub(crate) fn sample_tick(
        &mut self,
        target: Option<ItemId>,
        life: &Life,
        allow_hold: bool,
        attempted: [bool; 2],
    ) {
        let Some(id) = target else { return };
        let active = |i: usize, held: bool| match self.pressed[i] {
            Some(original) => original == id && !attempted[i],
            None => allow_hold && held,
        };
        self.capture(
            active(0, self.held),
            active(1, self.secondary_held),
            target,
            life,
        );
    }
    fn capture(&mut self, primary: bool, secondary: bool, target: Option<ItemId>, life: &Life) {
        if life.alive()
            && let Some(item) = target
        {
            if primary && !self.primary_latched {
                self.pending = Some(item);
            }
            if secondary && !self.secondary_latched {
                self.secondary_pending = Some(item);
            }
        }
    }

    /// Keep a queued click and the release separate. The legacy command
    /// had no stop flags and rearmed immediately on a low level.
    pub(crate) fn levels(&mut self, primary: bool, secondary: bool, hand: Option<ItemId>) {
        if hand.is_some() {
            if primary && !self.held {
                self.pressed[0] = hand;
            }
            if secondary && !self.secondary_held {
                self.pressed[1] = hand;
            }
        }
        if self.levels_only {
            self.primary_latched &= primary;
            self.secondary_latched &= secondary;
        } else {
            self.release(self.held && !primary, self.secondary_held && !secondary);
        }
        self.held = primary;
        self.secondary_held = secondary;
    }

    /// Keep a sub-tick click on the item actually in the hand, even while
    /// selection is changing. Only a ready target may enter pending now.
    pub fn edge(&mut self, button: Button, down: bool, actor: &Actor, life: &Life, enabled: bool) {
        let hand = actor.held().filter(|_| enabled && life.alive());
        let target = actor.ready_target(life).filter(|_| enabled);
        match button {
            Button::Primary => self.levels(down, self.secondary_held, hand),
            Button::Secondary => self.levels(self.held, down, hand),
        }
        self.capture(
            down && button == Button::Primary,
            down && button == Button::Secondary,
            target,
            life,
        );
    }
    pub fn input(&mut self, down: bool, target: Option<ItemId>, life: &Life) {
        self.levels(down, self.secondary_held, target);
        self.capture(down, false, target, life);
    }

    pub fn secondary(&mut self, down: bool, target: Option<ItemId>, life: &Life) {
        self.levels(self.held, down, target);
        self.capture(false, down, target, life);
    }
    pub fn cancel(&mut self) {
        *self = Self::default();
    }
    pub(crate) fn held_levels(&self) -> [bool; 2] {
        [self.held, self.secondary_held]
    }
    /// The new window has a new physical input device state. Keep only
    /// actions already queued on a ready instance. Resuming a server
    /// checkpoint instead continues the same equipment sample.
    pub(crate) fn reopen_window(&mut self) {
        *self = Self {
            pending: self.pending,
            secondary_pending: self.secondary_pending,
            ..Self::default()
        };
    }

    pub fn idle(&self) -> bool {
        !self.held
            && !self.secondary_held
            && self.pending.is_none()
            && self.secondary_pending.is_none()
            && self.pressed == [None; 2]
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
            actor.clock = Default::default();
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
                && actor.clock.can_start(tick)
                && idle
                && let Some(item) = actor.ready_target(life).and_then(|id| actor.state.item(id))
                && let Some(action) = actor.rules.get(item.kind).and_then(|rule| rule.action)
            {
                match action {
                    ItemAction::Flask { .. } => {
                        if primary
                            && let Some(result) = actor.try_flask(Button::Primary, hit(), life)
                        {
                            water = result;
                            self.primary_latched = self.held && input_enabled;
                        }
                        if secondary
                            && actor.using.is_none()
                            && let Some(result) = actor.try_flask(Button::Secondary, hit(), life)
                        {
                            water = result;
                            self.secondary_latched = self.secondary_held && input_enabled;
                        }
                    }
                    ItemAction::Consume { .. } if primary => {
                        actor.view.using = actor.treatment(life.input_frame());
                    }
                    _ => {}
                }
            }
            // The first sample with a now-ready item is a fresh press,
            // even if the physical key went down during the draw. A hold
            // that already missed on a ready item must wait for next time.
            let just_ready = !actor.equip_complete && actor.clock.ready(life);
            self.sample_tick(
                actor.ready_target(life),
                life,
                input_enabled && (self.levels_only || just_ready),
                [primary, secondary],
            );
            // Commit Stop last. Otherwise a blocked press received on this
            // exact tick could slip through the draw-readiness sample above.
            self.finish_stops();
        }
        self.pressed = [None; 2];
        self.levels_only = false;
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
    fn a_release_cannot_sample_the_other_button_or_discard_a_short_click() {
        let life = Life::default();
        for primary in [true, false] {
            let mut buttons = Buttons::default();
            buttons.levels(true, true, None);
            if primary {
                buttons.input(false, Some(2), &life);
            } else {
                buttons.secondary(false, Some(2), &life);
            }
            buttons.levels(false, false, None);
            buttons.sample(Some(2), &life);
            assert!(buttons.idle());
            if primary {
                buttons.input(true, Some(2), &life);
                buttons.input(false, Some(2), &life);
            } else {
                buttons.secondary(true, Some(2), &life);
                buttons.secondary(false, Some(2), &life);
            }
            buttons.sample(Some(2), &life);
            assert_eq!(buttons.pending, primary.then_some(2));
            assert_eq!(buttons.secondary_pending, (!primary).then_some(2));
        }
    }

    #[test]
    fn unsampled_pulses_cannot_transfer_to_a_different_hand_or_survive_cancel() {
        let life = Life::default();
        for primary in [true, false] {
            let mut b = Buttons::default();
            b.levels(primary, !primary, Some(2));
            b.levels(false, false, Some(2));
            b.sample_tick(Some(3), &life, true, [false; 2]);
            assert_eq!((b.pending, b.secondary_pending), (None, None));
            let saved = serde_json::to_value(&b).unwrap();
            assert!(saved.get("pressed").is_none());
            let mut restored: Buttons = serde_json::from_value(saved).unwrap();
            restored.sample_tick(Some(2), &life, true, [false; 2]);
            assert!(restored.idle());
            b.cancel();
            b.sample_tick(Some(2), &life, true, [false; 2]);
            assert!(b.idle());
        }
    }

    #[test]
    fn changed_mapping_tracks_physical_holds_without_stale_actions() {
        let target = Some(2);
        let life = Life::default();
        let mut p = Buttons::default();
        p.input(true, target, &life);
        assert_eq!(p.pending, Some(2));
        p.swap_held(target, &life);
        assert_eq!((p.held, p.secondary_held), (false, true));
        assert_eq!((p.pending, p.secondary_pending), (target, target));
        assert_eq!(p.stops, [true, false]);
        p.swap_held(target, &life);
        assert_eq!((p.pending, p.secondary_pending), (target, target));
        assert_eq!(p.stops, [true, true]);
        // A release alone preserves the short presses. Switching items
        // then clears them, and a remap with no hold adds no new edge.
        p.input(false, target, &life);
        assert_eq!((p.pending, p.secondary_pending), (target, target));
        p.on_equip();
        p.swap_held(Some(3), &life);
        assert!(
            !p.held && !p.secondary_held && p.pending.is_none() && p.secondary_pending.is_none()
        );
        assert_eq!(p.stops, [false; 2]);
        p.held = true;
        p.secondary_held = true;
        p.primary_latched = true;
        p.swap_held(target, &life);
        assert!(p.primary_latched && p.held && p.secondary_held);
    }
}
