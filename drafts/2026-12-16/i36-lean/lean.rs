//! Hold-mode leaning, separate from the on-press shoulder selection.
//! U3 SDK c8f74c43, PlayerAnimator.cs:1068–1142,1321–1366,1531–1538,
//! PlayerLook.cs:22–40,738–745, PlayerStance.cs:19. See LICENSE.txt and
//! THIRDPARTYNOTICES.txt. Uses the supplied native collision geometry.
#[cfg(test)]
mod tests;

use super::{obstruction::safe_distance_with_radius, third::Frame};
use glam::{Quat, Vec3};
use native_engine::stance::STANCE_RADIUS;

const DISTANCE: f32 = 1.2 - STANCE_RADIUS;
const HOLD_DELAY: f32 = 0.075;
const ANGLE: f32 = 20_f32.to_radians();

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LeanSample {
    /// +1 left, -1 right. Feed this to the separate body animator.
    pub target: f32,
    /// Current first-person roll as a fraction of 20 degrees.
    pub amount: f32,
    /// Cancel any outstanding visual lean immediately.
    pub obstructed: bool,
}

#[derive(Default)]
pub(crate) struct Lean {
    left: bool,
    right: bool,
    since_press: f64,
    amount: f32,
}

impl Lean {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// One call per presentation frame with unmodified eyes and character yaw.
    /// The caller resolves the requested perspective, sprint and ladder state.
    pub(crate) fn update(
        &mut self,
        frame: &Frame<'_>,
        left: bool,
        right: bool,
        third: bool,
        forbidden: bool,
    ) -> LeanSample {
        let dt = if frame.dt.is_finite() {
            frame.dt.max(0.)
        } else {
            0.
        };
        // A new key-down restarts the shared timer. The interval leading up
        // to the first observed press was not held. Releases do not restart it.
        if (!left && !right) || (left && !self.left) || (right && !self.right) {
            self.since_press = 0.;
        } else {
            self.since_press += f64::from(dt);
        }
        self.left = left;
        self.right = right;
        let allowed =
            !forbidden && left != right && (!third || self.since_press as f32 > HOLD_DELAY);
        let target = if !allowed {
            0.
        } else if left {
            1.
        } else {
            -1.
        };
        // Recheck even without a new simulation tick. During a release or
        // reversal an old roll may still point into a newly encountered wall.
        if (target != 0. && blocked(frame, target))
            || (self.amount != 0.
                && self.amount.signum() != target
                && blocked(frame, self.amount.signum()))
        {
            self.amount = 0.;
            return LeanSample {
                obstructed: true,
                ..LeanSample::default()
            };
        }
        self.amount = smooth(self.amount, target, dt);
        LeanSample {
            target,
            amount: self.amount,
            obstructed: false,
        }
    }
}

fn smooth(from: f32, to: f32, dt: f32) -> f32 {
    if from == to || dt == 0. {
        return from;
    }
    let factor = 4. * dt;
    if factor >= 1. {
        return to;
    }
    let start = Quat::from_rotation_z(from * ANGLE);
    let end = Quat::from_rotation_z(to * ANGLE);
    let q = start.lerp(end, factor);
    let amount = (2. * q.z.atan2(q.w) / ANGLE).clamp(-1., 1.);
    // Finish tiny tails to stop querying geometry once the camera is level.
    if (amount - to).abs() < 1e-6 {
        to
    } else {
        amount
    }
}

fn blocked(frame: &Frame<'_>, sign: f32) -> bool {
    let (sin, cos) = frame.yaw.sin_cos();
    let direction = -sign * Vec3::new(cos, 0., sin);
    // Sweeping a sphere covers both ends and the interior of a horizontal
    // capsule. Stance radius is 0.40 m, not the camera's 0.39 m.
    let occupied = |origin| {
        safe_distance_with_radius(
            origin,
            direction,
            DISTANCE,
            f64::from(STANCE_RADIUS),
            frame.obstacles,
            frame.triangles,
            frame.terrain,
        ) < DISTANCE
    };
    let origin = frame.feet + Vec3::Y * frame.stance.eye_height();
    // In addition to the SDK stance target, protect the interpolated or
    // ceiling-constrained eye while moving between heights.
    occupied(origin) || (frame.eye != origin && occupied(frame.eye))
}
