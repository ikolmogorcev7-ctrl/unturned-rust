//! Presentation state and post-animation head and torso rotations. U3 SDK c8f74c43, PlayerAnimator.cs:1017–1049
//! and HumanAnimator.cs:11–76. See LICENSE.txt, THIRDPARTYNOTICES.txt and
//! docs/agents/agent-3/GPU-036.md for the native basis and integration boundary.
use glam::{Quat, Vec3};
use native_engine::PlayerStance;

pub(crate) mod active;

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LookJoints {
    pub spine: usize,
    pub skull: usize,
    pub left_shoulder: usize,
    pub right_shoulder: usize,
    pub spine_hook: usize,
}
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
pub(super) struct LookInput {
    pub(super) stance: PlayerStance,
    /// Native camera pitch, positive up. Yaw is already in the character placement.
    pub(super) pitch_radians: f32,
    /// Resolved body lean before handedness, +1 left and -1 right. Independent of camera side.
    pub(super) lean: f32,
    pub(super) left_handed: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LookState {
    pitch: f32,
    lean: f32,
    offset_m: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LookPose {
    pub(super) spine_local: Quat,
    pub(super) skull_local: Quat,
    /// Add to the skull's world position after rotating both joints.
    pub(super) skull_shift_world: Vec3,
}

impl LookState {
    /// Keep pitch current behind the first-person model, so switching views
    /// does not start a second transition. Camera roll is already resolved.
    pub(crate) fn update(
        previous: Option<Self>,
        stance: PlayerStance,
        pitch_radians: f32,
        roll: f32,
        dt: f32,
    ) -> Result<Self, &'static str> {
        let input = LookInput {
            stance,
            pitch_radians,
            lean: roll / 20_f32.to_radians(),
            left_handed: false,
        };
        let mut state = previous.unwrap_or_default();
        if previous.is_none() {
            state.force(input)?;
        } else {
            state.advance(input, dt)?;
            state.lean = input.lean.clamp(-1., 1.);
        }
        Ok(state)
    }

    pub(crate) fn pitch_degrees(self) -> f32 {
        self.pitch.to_degrees()
    }

    fn target(input: LookInput) -> Result<Self, &'static str> {
        if !input.pitch_radians.is_finite() || !input.lean.is_finite() {
            return Err("Look pitch and lean must be finite");
        }
        let [min, max] = input.stance.pitch_limits_radians();
        // SDK pitch is 90 degrees minus native elevation. HumanAnimator limits
        // it to [1,179] after the stance limit. Store the native sign throughout.
        let limit = 89_f32.to_radians();
        let pitch = input.pitch_radians.clamp(min, max).clamp(-limit, limit);
        let lean = input.lean.clamp(-1., 1.);
        Ok(Self {
            pitch,
            lean: if input.left_handed { -lean } else { lean },
            offset_m: match input.stance {
                PlayerStance::Stand => 0.,
                PlayerStance::Crouch => 0.1,
                PlayerStance::Prone => 0.2,
            },
        })
    }

    pub(super) fn force(&mut self, input: LookInput) -> Result<(), &'static str> {
        *self = Self::target(input)?;
        Ok(())
    }

    /// Call once per presentation update. Rendering retries only read sample().
    pub(super) fn advance(&mut self, input: LookInput, dt: f32) -> Result<(), &'static str> {
        if !dt.is_finite() || dt < 0. {
            return Err("Look frame duration must be finite and nonnegative");
        }
        let target = Self::target(input)?;
        // Both endpoints stay less than 180 degrees apart, so the direct
        // difference already takes the short arc used by LerpAngle.
        let approach = |from: f32, to: f32, rate: f32| {
            if dt >= 1. / rate {
                to
            } else {
                from + (to - from) * (rate * dt)
            }
        };
        self.pitch = approach(self.pitch, target.pitch, 8.);
        self.lean = approach(self.lean, target.lean, 4.);
        // HumanAnimator.apply reads offset directly, despite the separate
        // smoothed _offset updated in LateUpdate.
        self.offset_m = target.offset_m;
        Ok(())
    }

    /// Supply the current unmodified animation rotations in native space, without
    /// scale. The skull is a direct child of the spine. Keep signed scales separate.
    pub(super) fn sample(
        &self,
        spine_parent_world: Quat,
        spine_local: Quat,
        skull_local: Quat,
    ) -> Result<LookPose, &'static str> {
        if [spine_parent_world, spine_local, skull_local]
            .iter()
            .any(|q| !q.is_finite() || !q.is_normalized())
        {
            return Err("Look pose needs finite unit rotations");
        }
        // Unity's local Z, X, Y order with X zero. Reflecting Z reverses
        // the Y angle (cancelling the pitch sign change) and preserves roll.
        // Leave unaffected channels bit-exact for the client's pose reuse check.
        let (spine_local, skull_local) = if self.pitch == 0. && self.lean == 0. {
            (spine_local, skull_local)
        } else {
            let half_pitch = Quat::from_rotation_y(self.pitch * 0.5);
            let roll = Quat::from_rotation_z(self.lean * 20_f32.to_radians());
            let spine = (spine_local * half_pitch * roll).normalize();
            let skull = if self.pitch == 0. {
                skull_local
            } else {
                (skull_local * half_pitch).normalize()
            };
            (spine, skull)
        };
        let skull_shift_world = if self.offset_m == 0. {
            Vec3::ZERO
        } else {
            let skull_world = (spine_parent_world * spine_local * skull_local).normalize();
            skull_world * Vec3::NEG_Z * self.offset_m
        };
        Ok(LookPose {
            spine_local,
            skull_local,
            skull_shift_world,
        })
    }
}
