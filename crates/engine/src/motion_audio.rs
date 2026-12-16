//! Pure local-character sound requests from the pinned U3 SDK:
//! c8f74c43e229e0510f246b17c0650c050ae0d203, paths under
//! Assets/Runtime/Assembly-CSharp/Unturned/:
//! Player/PlayerMovement.cs:726-844,1173-1177,1339-1361,1622-1659,2051.
//! See repository LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! The caller samples this observer at fixed simulation ticks. The source checks
//! footsteps in frame Update using Time.time, so request times have native
//! fixed-tick quantization rather than exact frame-timing parity. This module
//! performs no collision queries, I/O, allocation, clip selection, pitch RNG or
//! playback. A request does not establish that a source clip exists.

/// Read-only native geometry query for later source physical-surface routing.
pub mod ground;

/// Source query timing, separate from the native controller's grounded state.
pub mod phase;

use crate::PlayerStance;
use std::{error::Error, fmt};

// Keep existing audio callers source-compatible.
pub use crate::player::MotionMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionSoundKind {
    FootstepWalk,
    FootstepRun,
    Land,
}

/// Values are presentation inputs, not commands that change player physics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionSoundSample {
    /// Monotonic seconds from the same clock used to construct the tracker.
    pub now: f64,
    /// Nominal stance speed, including confirmed multipliers, not displacement/dt.
    pub nominal_speed: f32,
    /// Source local input intent, including movement blocked by a wall.
    pub requested_moving: bool,
    pub stance: PlayerStance,
    /// Effective standing sprint state; a held key cannot make crouch/climb run.
    pub sprinting: bool,
    pub mode: MotionMode,
    pub grounded: bool,
    /// Signed vertical movement velocity at a caller-confirmed landing contact.
    /// The caller must establish the airborne->ground edge and correct solver
    /// phase. Previous-tick velocity or a jump request is not that evidence.
    /// SDK applies abs(value)>1; the tracker does not reconstruct the contact.
    pub landing_impact: Option<f32>,
    pub is_resimulating: bool,
    /// Confirmed Sneakybeaky mastery fraction. Zero is the unskilled character.
    pub sneaky_mastery: f32,
    pub position: [f32; 3],
}

impl MotionSoundSample {
    /// Local unmodified character. The sound observer has separate source
    /// contact gates, which can differ from the physical support snapshot.
    pub fn local(
        state: crate::player::MotionState,
        now: f64,
        sound_grounded: bool,
        landing_impact: Option<f32>,
    ) -> Self {
        Self {
            now,
            nominal_speed: if state.mode == MotionMode::Climb {
                4.5
            } else {
                state.stance.speed(state.sprinting)
            },
            requested_moving: state.requested_moving,
            stance: state.stance,
            sprinting: state.sprinting,
            mode: state.mode,
            grounded: sound_grounded,
            landing_impact,
            is_resimulating: false,
            sneaky_mastery: 0.,
            position: state.position,
        }
    }
}

/// Gain precedes the audio definition's own volume multiplier and mixer gain.
/// Rolloff fields describe source intent; no Unity DSP equivalence is implied.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct MotionSoundEvent {
    pub kind: MotionSoundKind,
    pub gain: f32,
    pub position: [f32; 3],
    pub min_distance: f32,
    pub max_distance: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct MotionSoundStats {
    /// Elapsed cadence deadlines, including checks gated by idle/airborne/prone.
    pub due_checks: u64,
    pub footstep_requests: u64,
    pub landing_requests: u64,
    /// Resolver acknowledged a nonnull selected source clip, not device playback.
    pub logically_handled: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionSoundError {
    InvalidClock,
    ClockRegression,
    InvalidNominalSpeed,
    InvalidSneakyMastery,
    InvalidPosition,
    InvalidLandingImpact,
}
impl fmt::Display for MotionSoundError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidClock => "motion sound clock or elapsed interval is nonfinite",
            Self::ClockRegression => "motion sound clock moved backwards",
            Self::InvalidNominalSpeed => "motion sound nominal speed must be positive and finite",
            Self::InvalidSneakyMastery => "motion sound mastery must be finite and in 0..=1",
            Self::InvalidPosition => "motion sound position must be finite",
            Self::InvalidLandingImpact => "motion sound landing impact must be finite",
        })
    }
}
impl Error for MotionSoundError {}

/// Result of one successfully advanced timer. A request still counts if no
/// bank is loaded or the audio output could not schedule the selected clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FootstepTiming {
    /// Seconds left until the strict deadline. The check fires after this time.
    Waiting(f64),
    /// The clock restarted without a step, e.g. while idle or on landing.
    Restarted,
    Requested,
}

/// Per-character observer. Rendering frequency does not advance this state.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionSoundTracker {
    last_sample: f64,
    last_footstep: f64,
    stats: MotionSoundStats,
}
impl MotionSoundTracker {
    pub fn new(start_time: f64) -> Result<Self, MotionSoundError> {
        if !start_time.is_finite() {
            return Err(MotionSoundError::InvalidClock);
        }
        Ok(Self {
            last_sample: start_time,
            last_footstep: start_time,
            stats: MotionSoundStats::default(),
        })
    }

    /// Emits at most two requests. True from sink means a definition/non-null
    /// clip was logically resolved. It must not be interpreted as confirmation
    /// that a backend accepted the command or that the user heard it.
    ///
    /// All input validation precedes mutation and callbacks. A panic in the
    /// caller's sink is not a transactional rollback boundary.
    pub fn advance(
        &mut self,
        sample: MotionSoundSample,
        sink: impl FnMut(MotionSoundEvent) -> bool,
    ) -> Result<(), MotionSoundError> {
        self.advance_with_timing(sample, sink).map(|_| ())
    }

    /// The same observer and sink as advance(), plus the timing of this tick.
    pub fn advance_with_timing(
        &mut self,
        sample: MotionSoundSample,
        mut sink: impl FnMut(MotionSoundEvent) -> bool,
    ) -> Result<FootstepTiming, MotionSoundError> {
        self.validate(&sample)?;
        self.last_sample = sample.now;

        // Only ordinary local motion enters the source landing branch. Ladder
        // attachment and entering another locomotion mode are not landings.
        if sample.mode == MotionMode::Ground
            && sample.grounded
            && sample.stance != PlayerStance::Prone
            && !sample.is_resimulating
            && sample
                .landing_impact
                .is_some_and(|impact| impact.abs() > 1.0)
        {
            self.stats.landing_requests = self.stats.landing_requests.saturating_add(1);
            if sink(event(MotionSoundKind::Land, &sample)) {
                self.stats.logically_handled = self.stats.logically_handled.saturating_add(1);
                self.last_footstep = sample.now;
                // The reset leaves zero elapsed time for the strict check.
                return Ok(FootstepTiming::Restarted);
            }
        }

        // Source arithmetic is f32. An extremely small valid speed can produce
        // an infinite period, which correctly never becomes due at finite time.
        let period = f64::from(2.1_f32 / sample.nominal_speed);
        let elapsed = sample.now - self.last_footstep;
        if elapsed > period {
            // In the source the clock advances before moving/ground/prone and
            // resource availability checks. Do not retry every tick while idle.
            self.last_footstep = sample.now;
            self.stats.due_checks = self.stats.due_checks.saturating_add(1);
            if sample.requested_moving
                && sample.stance != PlayerStance::Prone
                && (sample.mode == MotionMode::Climb
                    || (sample.mode == MotionMode::Ground && sample.grounded))
            {
                let kind = if sample.mode == MotionMode::Ground
                    && sample.stance == PlayerStance::Stand
                    && sample.sprinting
                {
                    MotionSoundKind::FootstepRun
                } else {
                    MotionSoundKind::FootstepWalk
                };
                self.stats.footstep_requests = self.stats.footstep_requests.saturating_add(1);
                if sink(event(kind, &sample)) {
                    self.stats.logically_handled = self.stats.logically_handled.saturating_add(1);
                }
                return Ok(FootstepTiming::Requested);
            }
            return Ok(FootstepTiming::Restarted);
        }
        Ok(FootstepTiming::Waiting(period - elapsed))
    }

    pub fn stats(&self) -> MotionSoundStats {
        self.stats
    }

    pub fn last_footstep_time(&self) -> f64 {
        self.last_footstep
    }

    fn validate(&self, sample: &MotionSoundSample) -> Result<(), MotionSoundError> {
        if !sample.now.is_finite()
            || !(sample.now - self.last_sample).is_finite()
            || !(sample.now - self.last_footstep).is_finite()
        {
            return Err(MotionSoundError::InvalidClock);
        }
        if sample.now < self.last_sample {
            return Err(MotionSoundError::ClockRegression);
        }
        if !sample.nominal_speed.is_finite() || sample.nominal_speed <= 0.0 {
            return Err(MotionSoundError::InvalidNominalSpeed);
        }
        if !sample.sneaky_mastery.is_finite() || !(0.0..=1.0).contains(&sample.sneaky_mastery) {
            return Err(MotionSoundError::InvalidSneakyMastery);
        }
        if sample.position.iter().any(|value| !value.is_finite()) {
            return Err(MotionSoundError::InvalidPosition);
        }
        if sample
            .landing_impact
            .is_some_and(|impact| !impact.is_finite())
        {
            return Err(MotionSoundError::InvalidLandingImpact);
        }
        Ok(())
    }
}

fn event(kind: MotionSoundKind, sample: &MotionSoundSample) -> MotionSoundEvent {
    let (base_gain, max_distance) = if kind == MotionSoundKind::Land {
        (0.15, 24.0)
    } else {
        (0.125, 32.0)
    };
    let crouch = if sample.stance == PlayerStance::Crouch {
        0.5
    } else {
        1.0
    };
    MotionSoundEvent {
        kind,
        gain: base_gain * (1.0 - 0.75 * sample.sneaky_mastery) * crouch,
        position: sample.position,
        min_distance: 1.0,
        max_distance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_contact_does_not_change_physical_support_or_motion_intent() {
        use crate::{Player, PlayerInput};
        let mut player = Player::spawn([0.; 3]);
        player.request_stance(PlayerStance::Crouch);
        let input = PlayerInput {
            wish_direction: [0.5, 0.],
            sprint: true,
            jump: false,
        };
        player.step(input, &[]);
        let motion = player.motion_state(input);
        assert!(motion.grounded && motion.requested_moving && !motion.sprinting);
        let sample = MotionSoundSample::local(motion, 1., false, None);
        assert!(!sample.grounded);
        assert_eq!(sample.position, player.position);
        assert_eq!(sample.nominal_speed, 2.5);
        assert_eq!(motion, player.motion_state(input));
    }

    fn sample(now: f64) -> MotionSoundSample {
        MotionSoundSample {
            now,
            // This speed gives an exact one-second period in source arithmetic.
            nominal_speed: 2.1,
            requested_moving: true,
            stance: PlayerStance::Stand,
            sprinting: false,
            mode: MotionMode::Ground,
            grounded: true,
            landing_impact: None,
            is_resimulating: false,
            sneaky_mastery: 0.0,
            position: [1.0, 2.0, 3.0],
        }
    }
    fn collect(
        tracker: &mut MotionSoundTracker,
        input: MotionSoundSample,
        handled: bool,
    ) -> Vec<MotionSoundEvent> {
        let mut events = Vec::new();
        tracker
            .advance(input, |event| {
                events.push(event);
                handled
            })
            .unwrap();
        events
    }

    #[test]
    fn cadence_is_strict_and_idle_advances_before_movement_gates() {
        let mut tracker = MotionSoundTracker::new(0.0).unwrap();
        assert!(collect(&mut tracker, sample(1.0), true).is_empty());
        let mut idle = sample(1.1);
        idle.requested_moving = false;
        assert!(collect(&mut tracker, idle, true).is_empty());
        assert_eq!(tracker.last_footstep_time(), 1.1);
        assert_eq!(tracker.stats().due_checks, 1);
        assert!(collect(&mut tracker, sample(2.0), true).is_empty());
        assert_eq!(collect(&mut tracker, sample(2.2), true).len(), 1);
        assert_eq!(tracker.stats().footstep_requests, 1);
    }

    #[test]
    fn wall_blocked_requested_motion_still_requests_a_footstep() {
        let mut tracker = MotionSoundTracker::new(0.0).unwrap();
        let first = collect(&mut tracker, sample(1.1), true);
        // Position has not changed. Native displacement is not the source gate.
        let second = collect(&mut tracker, sample(2.2), true);
        assert_eq!(first, second);
        assert_eq!(first[0].kind, MotionSoundKind::FootstepWalk);
        assert_eq!(first[0].gain, 0.125);
        assert_eq!((first[0].min_distance, first[0].max_distance), (1.0, 32.0));
    }

    #[test]
    fn airborne_prone_and_other_modes_do_not_pause_the_cadence_clock() {
        let mut tracker = MotionSoundTracker::new(0.0).unwrap();
        let mut airborne = sample(1.1);
        airborne.grounded = false;
        assert!(collect(&mut tracker, airborne, true).is_empty());
        let mut prone = sample(2.2);
        prone.stance = PlayerStance::Prone;
        assert!(collect(&mut tracker, prone, true).is_empty());
        let mut other = sample(3.3);
        other.mode = MotionMode::Other;
        assert!(collect(&mut tracker, other, true).is_empty());
        assert!(collect(&mut tracker, sample(3.5), true).is_empty());
        assert_eq!(tracker.stats().due_checks, 3);
        assert_eq!(tracker.stats().footstep_requests, 0);
        assert_eq!(collect(&mut tracker, sample(4.4), true).len(), 1);
    }

    #[test]
    fn effective_sprint_crouch_and_ladder_choose_source_keys_and_gains() {
        for (stance, sprinting, mode, kind, gain) in [
            (
                PlayerStance::Stand,
                true,
                MotionMode::Ground,
                MotionSoundKind::FootstepRun,
                0.125,
            ),
            (
                PlayerStance::Crouch,
                true,
                MotionMode::Ground,
                MotionSoundKind::FootstepWalk,
                0.0625,
            ),
            (
                PlayerStance::Stand,
                true,
                MotionMode::Climb,
                MotionSoundKind::FootstepWalk,
                0.125,
            ),
        ] {
            let mut tracker = MotionSoundTracker::new(0.0).unwrap();
            let mut input = sample(1.1);
            input.stance = stance;
            input.sprinting = sprinting;
            input.mode = mode;
            input.grounded = mode != MotionMode::Climb;
            let events = collect(&mut tracker, input, true);
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].kind, kind);
            assert_eq!(events[0].gain, gain);
        }
    }

    #[test]
    fn landing_acknowledgement_resets_clock_but_missing_definition_does_not() {
        let mut handled = MotionSoundTracker::new(0.0).unwrap();
        let mut missing = handled.clone();
        let mut landing = sample(0.5);
        landing.landing_impact = Some(-2.0);
        let event = collect(&mut handled, landing, true)[0];
        collect(&mut missing, landing, false);
        assert_eq!(event.kind, MotionSoundKind::Land);
        assert_eq!(event.gain, 0.15);
        assert_eq!((event.min_distance, event.max_distance), (1.0, 24.0));
        assert_eq!(handled.last_footstep_time(), 0.5);
        assert_eq!(missing.last_footstep_time(), 0.0);
        assert!(collect(&mut handled, sample(1.2), true).is_empty());
        assert_eq!(collect(&mut missing, sample(1.2), true).len(), 1);
    }

    #[test]
    fn land_first_allows_due_step_only_when_land_was_not_logically_resolved() {
        let mut landing = sample(2.2);
        landing.landing_impact = Some(-8.0);
        let mut handled = MotionSoundTracker::new(0.0).unwrap();
        assert_eq!(collect(&mut handled, landing, true).len(), 1);
        assert_eq!(handled.stats().due_checks, 0);

        let mut missing = MotionSoundTracker::new(0.0).unwrap();
        let mut kinds = Vec::new();
        missing
            .advance(landing, |event| {
                kinds.push(event.kind);
                event.kind != MotionSoundKind::Land
            })
            .unwrap();
        assert_eq!(
            kinds,
            [MotionSoundKind::Land, MotionSoundKind::FootstepWalk]
        );
        assert_eq!(
            missing.stats(),
            MotionSoundStats {
                due_checks: 1,
                footstep_requests: 1,
                landing_requests: 1,
                logically_handled: 1,
            }
        );
    }

    #[test]
    fn landing_requires_its_confirmed_contact_gates_and_strict_impact_threshold() {
        for edit in 0..6 {
            let mut input = sample(0.5);
            input.landing_impact = Some(-2.0);
            match edit {
                0 => input.grounded = false,
                1 => input.stance = PlayerStance::Prone,
                2 => input.is_resimulating = true,
                3 => input.mode = MotionMode::Climb,
                4 => input.mode = MotionMode::Other,
                _ => input.landing_impact = Some(-1.0),
            }
            let mut tracker = MotionSoundTracker::new(0.0).unwrap();
            assert!(collect(&mut tracker, input, true).is_empty(), "gate {edit}");
            assert_eq!(tracker.stats().landing_requests, 0);
        }
        let mut tracker = MotionSoundTracker::new(0.0).unwrap();
        let mut input = sample(0.5);
        input.landing_impact = Some(-1.0001);
        assert_eq!(collect(&mut tracker, input, true).len(), 1);
    }

    #[test]
    fn sneaky_mastery_and_crouch_apply_before_definition_multiplier() {
        let mut tracker = MotionSoundTracker::new(0.0).unwrap();
        let mut walking = sample(1.1);
        walking.sneaky_mastery = 1.0;
        walking.stance = PlayerStance::Crouch;
        assert_eq!(collect(&mut tracker, walking, true)[0].gain, 0.015625);
        let mut landing = walking;
        landing.now = 1.2;
        landing.landing_impact = Some(-2.0);
        let gain = collect(&mut tracker, landing, true)[0].gain;
        assert!((gain - 0.01875).abs() < 1e-7);
    }

    #[test]
    fn invalid_samples_do_not_mutate_state_or_call_the_sink() {
        let mut tracker = MotionSoundTracker::new(0.0).unwrap();
        collect(&mut tracker, sample(0.5), true);
        let before = tracker.clone();
        for edit in 0..11 {
            let mut input = sample(0.6);
            match edit {
                0 => input.now = f64::NAN,
                1 => input.now = 0.4,
                2 => input.nominal_speed = 0.0,
                3 => input.nominal_speed = -1.0,
                4 => input.nominal_speed = f32::INFINITY,
                5 => input.sneaky_mastery = -0.01,
                6 => input.sneaky_mastery = 1.01,
                7 => input.sneaky_mastery = f32::NAN,
                8 => input.position[1] = f32::NEG_INFINITY,
                9 => input.landing_impact = Some(f32::NAN),
                _ => {
                    input.mode = MotionMode::Other;
                    input.landing_impact = Some(f32::INFINITY);
                }
            }
            let mut callbacks = 0;
            assert!(
                tracker
                    .advance(input, |_| {
                        callbacks += 1;
                        true
                    })
                    .is_err()
            );
            assert_eq!(callbacks, 0);
            assert_eq!(tracker, before);
        }
        for time in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                MotionSoundTracker::new(time).unwrap_err(),
                MotionSoundError::InvalidClock
            );
        }
        let mut tracker = MotionSoundTracker::new(-f64::MAX).unwrap();
        let before = tracker.clone();
        assert_eq!(
            tracker.advance(sample(f64::MAX), |_| panic!("invalid clock")),
            Err(MotionSoundError::InvalidClock)
        );
        assert_eq!(tracker, before);
    }

    #[test]
    fn statistics_saturate_without_affecting_request_delivery() {
        let mut tracker = MotionSoundTracker::new(0.0).unwrap();
        tracker.stats = MotionSoundStats {
            due_checks: u64::MAX,
            footstep_requests: u64::MAX,
            landing_requests: u64::MAX,
            logically_handled: u64::MAX,
        };
        let before = tracker.stats();
        assert_eq!(collect(&mut tracker, sample(1.1), true).len(), 1);
        assert_eq!(tracker.stats(), before);
    }

    #[test]
    fn identical_fixed_samples_ignore_render_frame_partitioning() {
        fn run(partitions: &[usize]) -> (Vec<(usize, MotionSoundEvent)>, MotionSoundStats) {
            let mut tracker = MotionSoundTracker::new(0.0).unwrap();
            let mut events = Vec::new();
            let mut tick = 0;
            let mut frame = 0;
            while tick < 240 {
                let count = partitions[frame % partitions.len()];
                frame += 1;
                for _ in 0..count {
                    if tick == 240 {
                        break;
                    }
                    tick += 1;
                    let mut input = sample(tick as f64 / 60.0);
                    input.nominal_speed = 4.5;
                    tracker
                        .advance(input, |event| {
                            events.push((tick, event));
                            true
                        })
                        .unwrap();
                }
            }
            (events, tracker.stats())
        }
        let reference = run(&[1]);
        assert!(!reference.0.is_empty());
        assert_eq!(reference, run(&[2]));
        assert_eq!(reference, run(&[0, 0, 1]));
        assert_eq!(reference, run(&[4, 0, 3, 1, 0]));
    }
}
