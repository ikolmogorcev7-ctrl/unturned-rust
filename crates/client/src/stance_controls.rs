//! Local stance intent, separate from the collider accepted by the simulation.
//! U3 SDK PlayerStance.Update: combined O, then X, then Z; blocked growth keeps
//! the intent so releasing a low passage can complete the standing request.
use native_engine::stance::PlayerStance;
use std::time::Duration;

const COMBINED_HOLD_SECONDS: f64 = 0.33;

#[derive(Clone, Copy)]
pub enum StanceKey {
    Crouch,
    Prone,
    Combined,
}

#[derive(Default)]
pub struct StanceControls {
    desired: PlayerStance,
    crouch_pending: bool,
    prone_pending: bool,
    combined_since: Option<Duration>,
    combined_tap: bool,
}

impl StanceControls {
    /// Only distinct key edges are passed here; OS keyboard repeats are ignored.
    pub fn key_event(&mut self, key: StanceKey, pressed: bool, now: Duration) {
        match key {
            StanceKey::Crouch if pressed => self.crouch_pending = true,
            StanceKey::Prone if pressed => self.prone_pending = true,
            StanceKey::Combined => {
                if pressed {
                    self.combined_since.get_or_insert(now);
                } else if let Some(start) = self.combined_since.take() {
                    let elapsed = now.saturating_sub(start).as_secs_f64();
                    self.combined_tap |= elapsed < COMBINED_HOLD_SECONDS;
                }
            }
            _ => {}
        }
    }

    pub fn sample(
        &mut self,
        actual: PlayerStance,
        jump_held: bool,
        climbing: bool,
        now: Duration,
    ) -> PlayerStance {
        let held = self
            .combined_since
            .is_some_and(|start| now.saturating_sub(start).as_secs_f64() > COMBINED_HOLD_SECONDS);
        if held {
            self.desired = PlayerStance::Prone;
        }
        if std::mem::take(&mut self.combined_tap) {
            self.toggle(PlayerStance::Crouch);
        }
        if std::mem::take(&mut self.crouch_pending) {
            self.toggle(PlayerStance::Crouch);
        }
        if std::mem::take(&mut self.prone_pending) {
            self.toggle(PlayerStance::Prone);
        }
        if climbing || (jump_held && actual != PlayerStance::Stand) {
            self.desired = PlayerStance::Stand;
        }
        self.desired
    }

    pub fn desired(&self) -> PlayerStance {
        self.desired
    }
    pub fn adopt(&mut self, stance: PlayerStance) {
        self.desired = stance;
    }

    fn toggle(&mut self, target: PlayerStance) {
        self.desired = if self.desired == target {
            PlayerStance::Stand
        } else {
            target
        };
    }

    /// Focus loss cancels unfinished key actions, while preserving the chosen
    /// toggle stance (the player must not suddenly grow beneath a ceiling).
    pub fn cancel_keys(&mut self) {
        self.crouch_pending = false;
        self.prone_pending = false;
        self.combined_since = None;
        self.combined_tap = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(controls: &mut StanceControls, actual: PlayerStance) -> PlayerStance {
        controls.sample(actual, false, false, Duration::ZERO)
    }

    #[test]
    fn first_sample_adopts_saved_intent_even_if_pose_differs() {
        use PlayerStance::{Crouch, Prone, Stand};
        for (actual, desired) in [(Crouch, Crouch), (Prone, Prone), (Crouch, Stand)] {
            let mut controls = StanceControls::default();
            controls.adopt(desired);
            assert_eq!(sample(&mut controls, actual), desired);
        }
    }
    #[test]
    fn toggles_use_intent_even_when_geometry_has_blocked_growth() {
        let mut controls = StanceControls::default();
        controls.key_event(StanceKey::Crouch, true, Duration::ZERO);
        assert_eq!(
            sample(&mut controls, PlayerStance::Stand),
            PlayerStance::Crouch
        );
        controls.key_event(StanceKey::Crouch, true, Duration::ZERO);
        assert_eq!(
            sample(&mut controls, PlayerStance::Crouch),
            PlayerStance::Stand
        );
        // Still crouching under a ceiling: another X reselects crouch, rather
        // than toggling the collider that was unable to follow the last request.
        controls.key_event(StanceKey::Crouch, true, Duration::ZERO);
        assert_eq!(
            sample(&mut controls, PlayerStance::Crouch),
            PlayerStance::Crouch
        );
    }

    #[test]
    fn simultaneous_x_and_z_obey_source_order() {
        let mut controls = StanceControls::default();
        controls.key_event(StanceKey::Prone, true, Duration::ZERO);
        controls.key_event(StanceKey::Crouch, true, Duration::ZERO);
        assert_eq!(
            sample(&mut controls, PlayerStance::Stand),
            PlayerStance::Prone
        );
    }

    #[test]
    fn combined_tap_hold_and_exact_boundary_are_distinct() {
        for (millis, expected) in [
            (329, PlayerStance::Crouch),
            (330, PlayerStance::Stand),
            (331, PlayerStance::Stand),
        ] {
            let mut controls = StanceControls::default();
            controls.key_event(StanceKey::Combined, true, Duration::ZERO);
            controls.key_event(StanceKey::Combined, false, Duration::from_millis(millis));
            assert_eq!(sample(&mut controls, PlayerStance::Stand), expected);
        }
        let mut controls = StanceControls::default();
        controls.key_event(StanceKey::Combined, true, Duration::ZERO);
        assert_eq!(
            controls.sample(
                PlayerStance::Stand,
                false,
                false,
                Duration::from_millis(331)
            ),
            PlayerStance::Prone
        );
        // X is processed after the held O in this frame. Releasing a long O
        // afterwards must not reassert prone and undo that explicit choice.
        controls.key_event(StanceKey::Crouch, true, Duration::ZERO);
        assert_eq!(
            controls.sample(
                PlayerStance::Prone,
                false,
                false,
                Duration::from_millis(332)
            ),
            PlayerStance::Crouch
        );
        controls.key_event(StanceKey::Combined, false, Duration::from_millis(333));
        assert_eq!(
            sample(&mut controls, PlayerStance::Crouch),
            PlayerStance::Crouch
        );
    }

    #[test]
    fn jump_and_ladder_clear_low_intent_and_focus_loss_cancels_pending_keys() {
        let mut controls = StanceControls::default();
        controls.key_event(StanceKey::Prone, true, Duration::ZERO);
        assert_eq!(
            sample(&mut controls, PlayerStance::Stand),
            PlayerStance::Prone
        );
        assert_eq!(
            controls.sample(PlayerStance::Prone, true, false, Duration::ZERO),
            PlayerStance::Stand
        );
        controls.key_event(StanceKey::Crouch, true, Duration::ZERO);
        assert_eq!(
            controls.sample(PlayerStance::Stand, false, true, Duration::ZERO),
            PlayerStance::Stand
        );
        controls.key_event(StanceKey::Combined, true, Duration::ZERO);
        controls.cancel_keys();
        assert_eq!(
            controls.sample(PlayerStance::Stand, false, false, Duration::from_secs(2)),
            PlayerStance::Stand
        );
    }
}
