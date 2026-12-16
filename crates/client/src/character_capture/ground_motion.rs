//! Ground and ladder clip choice from U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203,
//! PlayerAnimator.cs:932-1014, PlayerMovement.cs:1106-1108 and CharacterAnimator.cs:11,145-153.
//! See LICENSE.txt, THIRDPARTYNOTICES.txt and docs/agents/agent-3/GPU-032.md.
//! The fixed-tick weights and interruption policy are native preview choices.
use native_engine::{
    PlayerStance,
    motion_audio::{MotionMode, MotionSoundSample},
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroundMotion {
    IdleStand,
    MoveWalk,
    MoveRun,
    IdleCrouch,
    MoveCrouch,
    IdleProne,
    MoveProne,
    IdleClimb,
    MoveClimb,
}

impl GroundMotion {
    /// Channel order for the returned weights.
    pub(super) const ALL: [Self; 7] = [
        Self::IdleStand,
        Self::MoveWalk,
        Self::MoveRun,
        Self::IdleCrouch,
        Self::MoveCrouch,
        Self::IdleProne,
        Self::MoveProne,
    ];

    /// Optional ladder clips follow the original seven in the descriptor.
    pub(super) const WITH_CLIMB: [Self; 9] = [
        Self::IdleStand,
        Self::MoveWalk,
        Self::MoveRun,
        Self::IdleCrouch,
        Self::MoveCrouch,
        Self::IdleProne,
        Self::MoveProne,
        Self::IdleClimb,
        Self::MoveClimb,
    ];

    pub(super) fn clip_name(self) -> &'static str {
        match self {
            Self::IdleStand => "Idle_Stand",
            Self::MoveWalk => "Move_Walk",
            Self::MoveRun => "Move_Run",
            Self::IdleCrouch => "Idle_Crouch",
            Self::MoveCrouch => "Move_Crouch",
            Self::IdleProne => "Idle_Prone",
            Self::MoveProne => "Move_Prone",
            Self::IdleClimb => "Idle_Climb",
            Self::MoveClimb => "Move_Climb",
        }
    }

    /// The resolved stance and movement intent survive a blocked move.
    /// Ground contact gates footsteps separately, including during a jump.
    pub(super) fn select(sample: &MotionSoundSample) -> Option<Self> {
        if sample.mode != MotionMode::Ground {
            return None;
        }
        Some(match (sample.stance, sample.requested_moving) {
            (PlayerStance::Stand, false) => Self::IdleStand,
            (PlayerStance::Stand, true) if sample.sprinting => Self::MoveRun,
            (PlayerStance::Stand, true) => Self::MoveWalk,
            (PlayerStance::Crouch, false) => Self::IdleCrouch,
            (PlayerStance::Crouch, true) => Self::MoveCrouch,
            (PlayerStance::Prone, false) => Self::IdleProne,
            (PlayerStance::Prone, true) => Self::MoveProne,
        })
    }
}

// 0.25 seconds at 60 Hz. A unit split into 2^24 parts keeps every weight
// and every partial sum exactly representable in f32, even after interruptions.
const FADE_TICKS: u8 = 15;
const UNIT: u32 = 1 << 24;

/// One start distribution and the target of the current simulation interval.
/// The caller owns clip phase, missing-clip policy and the audio clock.
#[derive(Debug)]
pub(super) struct GroundBlend<const N: usize = 7> {
    start: [u32; N],
    target: GroundMotion,
    remaining_at_tick_start: u8,
}

impl<const N: usize> GroundBlend<N> {
    /// An unavailable initial ladder pose falls back to standing in a seven-clip set.
    pub(super) fn new(initial: GroundMotion) -> Self {
        const { assert!(N == GroundMotion::ALL.len() || N == GroundMotion::WITH_CLIMB.len()) }
        Self {
            start: [0; N],
            target: if (initial as usize) < N {
                initial
            } else {
                GroundMotion::IdleStand
            },
            remaining_at_tick_start: 0,
        }
    }

    /// Call once per simulation tick. Unavailable modes leave the interval intact.
    /// On ladders the source selects by movement intent, even when blocked.
    pub(super) fn record(&mut self, sample: &MotionSoundSample) -> Option<GroundMotion> {
        let target = if N == GroundMotion::WITH_CLIMB.len() && sample.mode == MotionMode::Climb {
            if sample.requested_moving {
                GroundMotion::MoveClimb
            } else {
                GroundMotion::IdleClimb
            }
        } else {
            GroundMotion::select(sample)?
        };
        if self.target != target {
            self.start = self.parts(1.);
            self.target = target;
            self.remaining_at_tick_start = FADE_TICKS;
        } else {
            self.remaining_at_tick_start = self.remaining_at_tick_start.saturating_sub(1);
        }
        Some(target)
    }

    /// Read the last interval at alpha in [0,1] without advancing it.
    pub(super) fn sample(&self, alpha: f32) -> Option<[f32; N]> {
        if !(0.0..=1.0).contains(&alpha) {
            return None;
        }
        Some(self.parts(alpha).map(|part| part as f32 / UNIT as f32))
    }

    fn parts(&self, alpha: f32) -> [u32; N] {
        let mut parts = [0; N];
        let target = self.target as usize;
        let mut left = UNIT;
        if self.remaining_at_tick_start > 0 {
            let keep = (f64::from(self.remaining_at_tick_start) - f64::from(alpha))
                / f64::from(FADE_TICKS);
            // Each outgoing channel stays in [0, start]. Assign all remaining
            // parts to the target, including its share of an interrupted fade.
            for (i, part) in parts.iter_mut().enumerate() {
                if i != target {
                    *part = (f64::from(self.start[i]) * keep).round() as u32;
                    left -= *part;
                }
            }
        }
        parts[target] = left;
        parts
    }
}
