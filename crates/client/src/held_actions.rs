//! Held actions are accepted at a tick boundary after the controller resolves
//! the requested stance. SDK c8f74c43 PlayerAnimator:724–753,866–905,
//! PlayerStance:388–415,769–800. No knowledge of clips, input keys or rendering.
use crate::animation_set::{Hold, RequiredStance};
use native_engine::{
    player::{MotionMode, MotionState},
    stance::PlayerStance,
};

/// PlayerLifeUI.cs:316–338. The face ring remains available independently.
pub(crate) fn gestures_allowed(stance: PlayerStance, hands_busy: bool) -> bool {
    !hands_busy && stance != PlayerStance::Prone
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Start(usize),
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Posture(MotionMode, PlayerStance, bool);

#[derive(Default)]
pub(crate) struct HeldActions {
    rules: Vec<Option<Hold>>,
    active: Option<(usize, Posture)>,
    pending: Option<usize>,
}

impl HeldActions {
    pub fn new(rules: Vec<Option<Hold>>) -> Self {
        Self {
            rules,
            ..Self::default()
        }
    }
    fn rule(&self) -> Option<Hold> {
        self.active.and_then(|(i, _)| self.rules[i])
    }
    pub fn busy(&self) -> bool {
        self.active.is_some() || self.pending.is_some()
    }
    pub fn level_view(&self) -> bool {
        self.rule().is_some_and(|h| h.level_view)
    }
    pub fn constrained(&self) -> bool {
        self.rule().is_some_and(|h| h.stance.is_some())
    }
    pub fn cancel(&mut self) {
        self.pending = None;
        self.active = None;
    }
    pub fn select(&mut self, slot: usize) -> Option<Change> {
        self.pending = None;
        if self.active.is_some_and(|(i, _)| i == slot) {
            self.active = None;
            Some(Change::Stop)
        } else if self.rules[slot].is_some() {
            self.pending = Some(slot);
            None
        } else if self.active.is_none() {
            Some(Change::Start(slot))
        } else {
            None
        }
    }

    pub fn request(&self) -> Option<PlayerStance> {
        Self::required(self.rules[self.pending?]?)
    }

    fn required(rule: Hold) -> Option<PlayerStance> {
        rule.stance.map(|s| match s {
            RequiredStance::Stand => PlayerStance::Stand,
            RequiredStance::Crouch => PlayerStance::Crouch,
        })
    }

    pub fn resolve(&mut self, state: &MotionState) -> Option<Change> {
        let current = Posture(state.mode, state.stance, state.sprinting);
        let mut change = None;
        if self.active.is_some_and(|(_, p)| p != current) {
            self.active = None;
            change = Some(Change::Stop);
        }
        if let Some(slot) = self.pending.take()
            && self.active.is_none()
            && let Some(h) = self.rules[slot]
            && state.mode != MotionMode::Other
            && state.stance != PlayerStance::Prone
            && Self::required(h).is_none_or(|s| {
                state.mode == MotionMode::Ground && state.stance == s && !state.sprinting
            })
        {
            self.active = Some((slot, current));
            change = Some(Change::Start(slot));
        }
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Change::*;
    use PlayerStance::*;
    fn actions() -> HeldActions {
        let hold = |stance| {
            Some(Hold {
                stance,
                fade_ticks: 15,
                level_view: stance == Some(RequiredStance::Stand),
            })
        };
        HeldActions::new(vec![
            None,
            hold(None),
            hold(Some(RequiredStance::Crouch)),
            hold(Some(RequiredStance::Stand)),
        ])
    }
    fn motion(stance: PlayerStance) -> MotionState {
        MotionState {
            position: [0.; 3],
            stance,
            grounded: true,
            sprinting: false,
            requested_moving: false,
            mode: MotionMode::Ground,
        }
    }

    #[test]
    fn ladder_allows_hand_actions_and_only_stops_held_actions_on_transition() {
        let mut a = actions();
        let climb = MotionState {
            mode: MotionMode::Climb,
            ..motion(Stand)
        };
        assert_eq!(a.select(0), Some(Start(0)));
        assert_eq!(a.resolve(&climb), None);
        for i in [2, 3] {
            a.select(i);
            assert_eq!(a.resolve(&climb), None);
        }
        a.select(1);
        assert_eq!(a.resolve(&climb), Some(Start(1)));
        assert_eq!(
            a.resolve(&MotionState {
                requested_moving: true,
                ..climb
            }),
            None
        );
        assert_eq!(a.select(0), None);
        assert_eq!(a.resolve(&motion(Stand)), Some(Stop));
    }
    #[test]
    fn change_stance_before_start_and_do_not_queue_a_blocked_request() {
        let mut a = actions();
        a.select(1);
        a.resolve(&motion(Stand));
        a.select(3);
        assert_eq!(a.resolve(&motion(Stand)), None);
        a.select(2);
        assert_eq!(a.request(), Some(Crouch));
        assert_eq!(a.resolve(&motion(Crouch)), Some(Start(2)));
        a.select(3);
        assert_eq!(a.resolve(&motion(Crouch)), None);
        assert_eq!(a.request(), None);
        assert_eq!(a.resolve(&motion(Stand)), Some(Stop));
        a.select(3);
        assert_eq!(a.resolve(&motion(Stand)), Some(Start(3)));
        assert!(a.level_view());
        assert_eq!(a.select(3), Some(Stop));
        assert!(!a.level_view());
    }
}
