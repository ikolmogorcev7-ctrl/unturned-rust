//! Held actions are accepted at a tick boundary after the controller resolves
//! the requested stance. SDK c8f74c43 PlayerAnimator:724–753,866–905,
//! PlayerStance:388–415,769–800. No knowledge of clips, input keys or rendering.
use crate::{
    player::{MotionMode, MotionState},
    stance::PlayerStance,
};

/// Only gameplay constraints belong to a gesture rule. Blend times,
/// samples and camera-specific clips are owned by presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequiredStance {
    Stand,
    Crouch,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub id: String,
    pub hold: Option<Hold>,
}

impl Definition {
    pub(crate) fn valid(entries: &[Self]) -> bool {
        let mut ids = std::collections::BTreeSet::new();
        !entries.is_empty()
            && entries.len() <= usize::from(u8::MAX) + 1
            && entries.iter().all(|e| {
                (1..=48).contains(&e.id.len())
                    && e.id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                    && ids.insert(&e.id)
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    pub stance: Option<RequiredStance>,
    #[serde(default)]
    pub level_view: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    Select(usize),
    Cancel,
}

impl Hold {
    pub(crate) fn permits(self, mode: MotionMode, stance: PlayerStance, sprinting: bool) -> bool {
        mode != MotionMode::Other
            && stance != PlayerStance::Prone
            && HeldActions::required(self).is_none_or(|required| {
                mode == MotionMode::Ground && stance == required && !sprinting
            })
    }
}

/// PlayerLifeUI.cs:316–338. The face ring remains available independently.
pub fn gestures_allowed(stance: PlayerStance, hands_busy: bool) -> bool {
    !hands_busy && stance != PlayerStance::Prone
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Start(usize),
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Posture(MotionMode, PlayerStance, bool);

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct HeldActions {
    #[serde(skip)]
    rules: std::sync::Arc<[Option<Hold>]>,
    command: Option<Command>,
    active: Option<(usize, Posture)>,
    pending: Option<usize>,
}

impl HeldActions {
    pub fn restore(&mut self, mut saved: Self) -> Result<(), crate::inventory::Reject> {
        if matches!(saved.command,Some(Command::Select(i)) if i>=self.rules.len())
            || saved
                .pending
                .is_some_and(|i| self.rules.get(i).copied().flatten().is_none())
            || saved.active.is_some_and(|(i, p)| !self.can_hold(i, p))
        {
            return Err(crate::inventory::Reject::InvalidData);
        }
        saved.rules = self.rules.clone();
        *self = saved;
        Ok(())
    }

    // A session snapshot is taken after begin and resolve. Local callers
    // of restore may still have the next input waiting in the queue.
    pub(crate) fn committed(&self, player: &crate::Player, allowed: bool) -> bool {
        self.command.is_none()
            && self.pending.is_none()
            && self.active.is_none_or(|(i, p)| {
                let actual = player.motion_state(crate::PlayerInput {
                    sprint: p.2,
                    ..Default::default()
                });
                allowed
                    && self.can_hold(i, p)
                    && p == Posture(actual.mode, actual.stance, actual.sprinting)
            })
    }

    pub fn new(rules: Vec<Option<Hold>>) -> Self {
        Self {
            rules: rules.into(),
            ..Self::default()
        }
    }
    fn rule(&self) -> Option<Hold> {
        self.active.and_then(|(i, _)| self.rules[i])
    }
    pub fn active_slot(&self) -> Option<usize> {
        self.active.map(|(i, _)| i)
    }
    pub fn has_holds(&self) -> bool {
        self.rules.iter().any(Option::is_some)
    }
    pub fn matches(&self, entries: &[Definition]) -> bool {
        self.rules
            .iter()
            .copied()
            .eq(entries.iter().map(|d| d.hold))
    }
    pub fn from_definitions(entries: &[Definition]) -> Self {
        Self::new(entries.iter().map(|d| d.hold).collect())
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
    /// Only the last intention before the next tick is actionable. An
    /// invalid slot cannot displace an accepted command or stop a hold.
    pub fn queue(&mut self, command: Command) -> bool {
        if let Command::Select(slot) = command
            && slot >= self.rules.len()
        {
            return false;
        }
        self.command = Some(command);
        true
    }

    /// Consume input before the controller resolves stance. A hold starts
    /// only after resolve() checks the resulting motion and ground state.
    pub fn begin(&mut self, stance: PlayerStance, hands_busy: bool) -> Option<Change> {
        let input = self.command.take();
        if hands_busy || input == Some(Command::Cancel) {
            let stop = self.active.is_some();
            self.cancel();
            return stop.then_some(Change::Stop);
        }
        if let Some(Command::Select(i)) = input
            && gestures_allowed(stance, hands_busy)
        {
            return self.select(i);
        }
        None
    }

    pub fn cancel(&mut self) {
        self.command = None;
        self.pending = None;
        self.active = None;
    }
    pub fn select(&mut self, slot: usize) -> Option<Change> {
        let rule = self.rules.get(slot)?;
        self.pending = None;
        if self.active.is_some_and(|(i, _)| i == slot) {
            self.active = None;
            Some(Change::Stop)
        } else if rule.is_some() {
            self.pending = Some(slot);
            None
        } else if self.active.is_none() {
            Some(Change::Start(slot))
        } else {
            None
        }
    }

    pub fn requested_stance(&self, player: &crate::Player) -> Option<PlayerStance> {
        self.request()
            .filter(|_| !player.is_climbing() && player.stance() != PlayerStance::Prone)
    }

    pub fn after_motion(&mut self, motion: &MotionState, can_gesture: bool) -> Option<Change> {
        if can_gesture {
            self.resolve(motion)
        } else {
            // Equipment and death already own the presentation layer.
            self.cancel();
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

    fn can_hold(&self, slot: usize, Posture(mode, stance, sprinting): Posture) -> bool {
        self.rules
            .get(slot)
            .copied()
            .flatten()
            .is_some_and(|h| h.permits(mode, stance, sprinting))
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
            && self.can_hold(slot, current)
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
    #[test]
    fn local_restore_keeps_valid_queued_and_pending_intentions() {
        let mut a = actions();
        let mut copy = actions();
        assert!(a.queue(Command::Select(2)));
        copy.restore(a).unwrap();
        copy.begin(Stand, false);
        let mut pending = actions();
        pending.restore(copy).unwrap();
        assert_eq!(pending.resolve(&motion(Crouch)), Some(Start(2)));
        let mut bad = actions();
        bad.pending = Some(0);
        assert!(pending.restore(bad).is_err());
        let mut bad = actions();
        bad.command = Some(Command::Select(4));
        assert!(pending.restore(bad).is_err());
        assert_eq!(pending.active_slot(), Some(2));
    }

    #[test]
    fn stance_and_cancel_are_tick_driven_without_presentation() {
        let mut a = actions();
        assert!(a.queue(Command::Select(2)));
        assert!(!a.queue(Command::Select(usize::MAX)));
        assert_eq!(a.request(), None);
        assert_eq!(a.begin(Stand, false), None);
        assert_eq!(a.request(), Some(Crouch));
        assert_eq!(a.resolve(&motion(Crouch)), Some(Start(2)));
        assert!(a.constrained());
        assert_eq!(a.select(usize::MAX), None);
        assert!(a.constrained());
        a.queue(Command::Cancel);
        assert_eq!(a.begin(Crouch, false), Some(Stop));
        assert_eq!(a.begin(Crouch, false), None);
        assert!(!a.busy());
    }
    #[test]
    fn busy_and_prone_discard_commands_and_do_not_replay() {
        let mut a = actions();
        for (pose, busy) in [(Prone, false), (Stand, true)] {
            a.queue(Command::Select(3));
            assert_eq!(a.begin(pose, busy), None);
            assert_eq!(a.begin(Stand, false), None);
            assert_eq!(a.resolve(&motion(Stand)), None);
            assert!(!a.busy());
        }
        a.queue(Command::Select(2));
        a.queue(Command::Select(0));
        assert_eq!(a.begin(Stand, false), Some(Start(0)));
        assert!(!a.busy());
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
