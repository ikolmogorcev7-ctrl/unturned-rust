//! One animation timeline shared by the body and its first-person view.
//! No input, UI, capture, mesh or renderer dependencies.
use crate::gesture_clock::{GestureClock, GestureTime};
use crate::{
    animation_set::{HandBase, OverlayRole},
    held_actions::{Change, HeldActions},
};
use native_engine::player::MotionState;

pub(super) struct PoseLayer {
    pub(super) held: HeldActions,
    roles: Vec<OverlayRole>,
    gesture_count: usize,
    gestures_allowed: bool,
    durations: Vec<u32>,
    clock: GestureClock<usize>,
}

impl PoseLayer {
    pub(super) fn new(roles: Vec<OverlayRole>, durations: Vec<u32>) -> Result<Self, &'static str> {
        if roles.len() != durations.len() {
            return Err("Missing overlay duration");
        }
        let mut holds = Vec::new();
        for (i, role) in roles.iter().enumerate() {
            match *role {
                OverlayRole::Gesture(hold) => {
                    if holds.len() != i {
                        return Err("Gestures must precede action clips");
                    }
                    holds.push(hold);
                }
                OverlayRole::Action { hands: Some(h), .. }
                    if roles.get(h) != Some(&OverlayRole::Hands)
                        || durations[i] != durations[h] =>
                {
                    return Err("Action requires a matching first-person clip duration");
                }
                _ => {}
            }
        }
        Ok(Self {
            gesture_count: holds.len(),
            gestures_allowed: true,
            held: HeldActions::new(holds),
            roles,
            durations,
            clock: GestureClock::new(),
        })
    }

    pub(super) fn gesture_count(&self) -> usize {
        self.gesture_count
    }

    pub(super) fn is_action(&self, slot: usize) -> bool {
        matches!(self.roles.get(slot), Some(OverlayRole::Action { .. }))
    }

    /// Reports are written after playback, when only the sampled physical slot remains.
    pub(super) fn action_owner(&self, slot: usize) -> Option<usize> {
        match self.roles.get(slot)? {
            OverlayRole::Gesture(_) => None,
            OverlayRole::Action { .. } => Some(slot),
            OverlayRole::Hands => self.roles.iter().position(
                |role| matches!(role, OverlayRole::Action { hands: Some(i), .. } if *i == slot),
            ),
        }
    }

    pub(super) fn select_gesture(&mut self, slot: usize, ticks: u64) -> Result<(), &'static str> {
        if slot >= self.gesture_count {
            return Err("Gesture is not installed");
        }
        // Also gate direct bindings. An existing one-shot keeps its timeline.
        if !self.gestures_allowed {
            return Ok(());
        }
        match self.held.select(slot) {
            Some(Change::Start(i)) => self.clock.play(i, ticks, self.durations[i])?,
            Some(Change::Stop) => self.clock.cancel(ticks)?,
            None => {}
        }
        Ok(())
    }

    /// The caller resolves the logical action once. A pending or accepted
    /// posture owns the layer until it is released by the character controller.
    pub(super) fn play_action(&mut self, slot: usize, ticks: u64) -> Result<bool, &'static str> {
        if !self.is_action(slot) {
            return Err("Action is not installed");
        }
        if self.held.busy() {
            return Ok(false);
        }
        self.clock.play(slot, ticks, self.durations[slot])?;
        Ok(true)
    }

    pub(super) fn resolve(&mut self, state: &MotionState, ticks: u64) -> Result<(), &'static str> {
        self.gestures_allowed = crate::held_actions::gestures_allowed(state.stance);
        match self.held.resolve(state) {
            Some(Change::Start(i)) => self.clock.start(i, ticks, self.durations[i], true)?,
            Some(Change::Stop) => self.clock.cancel(ticks)?,
            None => {}
        }
        Ok(())
    }

    pub(super) fn cancel(&mut self, ticks: u64) -> Result<(), &'static str> {
        self.clock.cancel(ticks)?;
        self.held.cancel();
        Ok(())
    }

    pub(super) fn reset(&mut self) {
        self.held.cancel();
        self.clock.reset();
    }

    pub(super) fn hand_base(&self, ticks: u64) -> Result<HandBase, &'static str> {
        Ok(
            match self.clock.sample(ticks, 1.)?.map(|t| self.roles[t.id]) {
                Some(OverlayRole::Gesture(_)) => HandBase::Idle,
                Some(OverlayRole::Action { base, .. }) => base,
                _ => HandBase::Motion,
            },
        )
    }

    pub(super) fn sample(
        &self,
        ticks: u64,
        alpha: f32,
        first_person: bool,
    ) -> Result<Option<GestureTime<usize>>, &'static str> {
        let mut time = self.clock.sample(ticks, alpha)?;
        // Resolve after interpolation so the previous interval also uses its own variant.
        if first_person
            && let Some(t) = &mut time
            && let OverlayRole::Action { hands: Some(h), .. } = self.roles[t.id]
        {
            t.id = h;
        }
        Ok(time)
    }

    #[cfg(test)]
    pub(super) fn duration(&self, i: usize) -> u32 {
        self.durations[i]
    }
    #[cfg(test)]
    pub(super) fn stop(&mut self, i: usize, ticks: u64) -> Result<(), &'static str> {
        self.clock.stop(i, ticks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation_set::Hold;
    use OverlayRole::{Action, Gesture, Hands};
    use native_engine::{Player, PlayerInput};

    fn layer() -> PoseLayer {
        PoseLayer::new(
            vec![
                Gesture(None),
                Gesture(Some(Hold {
                    fade_ticks: 0,
                    stance: None,
                    level_view: false,
                })),
                Hands,
                Action {
                    hands: Some(2),
                    base: HandBase::Motion,
                },
                Action {
                    hands: None,
                    base: HandBase::Idle,
                },
            ],
            vec![8, 12, 9, 9, 6],
        )
        .unwrap()
    }

    #[test]
    fn one_clock_drives_both_views_even_at_replacement_and_end() {
        let mut p = layer();
        assert!(p.play_action(3, 10).unwrap());
        for (tick, alpha) in [(10, 1.), (12, 0.375), (19, 1.), (20, 0.)] {
            let body = p.sample(tick, alpha, false).unwrap().unwrap();
            let hands = p.sample(tick, alpha, true).unwrap().unwrap();
            assert_eq!((body.id, hands.id), (3, 2));
            assert_eq!((body.ticks, body.alpha), (hands.ticks, hands.alpha));
        }
        assert!(p.sample(20, 0.25, true).unwrap().is_none());
        assert_eq!(p.hand_base(12).unwrap(), HandBase::Motion);
        p.play_action(3, 21).unwrap();
        p.play_action(4, 25).unwrap();
        assert_eq!(p.sample(25, 0.75, true).unwrap().unwrap().id, 2);
        assert_eq!(p.sample(25, 1., true).unwrap().unwrap().id, 4);
        assert_eq!(p.hand_base(25).unwrap(), HandBase::Idle);
        assert_eq!(
            p.sample(27, 1., true).unwrap(),
            p.sample(27, 1., false).unwrap()
        );
        p.cancel(28).unwrap();
        assert_eq!(p.hand_base(28).unwrap(), HandBase::Motion);
        assert!(p.sample(28, 1., false).unwrap().is_none());
    }

    #[test]
    fn pending_and_active_postures_cannot_be_displaced_by_an_action() {
        let mut p = layer();
        p.select_gesture(1, 1).unwrap();
        assert!(!p.play_action(3, 1).unwrap());
        p.resolve(
            &Player::spawn([0.; 3]).motion_state(PlayerInput::default()),
            2,
        )
        .unwrap();
        assert!(!p.play_action(4, 3).unwrap());
        assert_eq!(p.sample(50, 1., true).unwrap().unwrap().id, 1);
        p.select_gesture(1, 51).unwrap();
        assert!(p.play_action(3, 51).unwrap());
        assert!(p.select_gesture(3, 52).is_err());
        assert!(p.play_action(2, 52).is_err());
        assert!(p.play_action(0, 52).is_err());
        assert_eq!(p.sample(52, 1., true).unwrap().unwrap().id, 2);
        p.reset();
        assert!(p.sample(52, 1., true).unwrap().is_none());
    }

    #[test]
    fn prone_blocks_new_gestures_without_restarting_a_running_clip() {
        let mut p = layer();
        let mut state = Player::spawn([0.; 3]).motion_state(PlayerInput::default());
        p.select_gesture(0, 0).unwrap();
        state.stance = native_engine::PlayerStance::Prone;
        p.resolve(&state, 1).unwrap();
        p.select_gesture(0, 2).unwrap();
        assert_eq!(p.sample(3, 1., false).unwrap().unwrap().ticks, 3);
        p.reset();
        p.select_gesture(0, 4).unwrap();
        p.select_gesture(1, 4).unwrap();
        assert!(!p.held.busy());
        assert!(p.sample(4, 1., true).unwrap().is_none());
        state.stance = native_engine::PlayerStance::Stand;
        p.resolve(&state, 5).unwrap();
        p.select_gesture(0, 6).unwrap();
        assert!(p.sample(6, 1., true).unwrap().is_some());
    }

    #[test]
    fn invalid_variants_and_missing_or_unequal_durations_fail_at_load() {
        let action = Action {
            hands: Some(0),
            base: HandBase::Motion,
        };
        assert!(PoseLayer::new(vec![Hands, action], vec![4, 5]).is_err());
        assert!(PoseLayer::new(vec![Gesture(None), action], vec![4, 4]).is_err());
        assert!(PoseLayer::new(vec![Hands, action], vec![4]).is_err());
        assert!(PoseLayer::new(vec![action, Gesture(None)], vec![4, 4]).is_err());
    }
}
