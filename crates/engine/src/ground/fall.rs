//! One dynamic drop against its queried static support plane. Source spawn
//! and drag: ItemManager.cs:475-515, LevelInfo.cs:200 (SDK c8f74c43).
//! The angular contact response is native, not a PhysX solver.
use super::{Body, ItemId, Quat, Shape, Vec3};
use crate::FIXED_DT;

#[derive(Clone, Copy, Debug)]
pub struct DropModel {
    pub shape: Shape,
    /// Mesh bounds and transform in its precomputed stable orientation.
    pub half: Vec3,
    pub baked: Quat,
    pub pivot: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct Fall {
    floor: Vec3,
    yaw: Quat,
    tilt: Quat,
    height: f32,
    speed: f32,
    angular_speed: f32,
    at_rest: bool,
}

impl DropModel {
    pub fn spawn(self, id: ItemId, floor: Vec3, yaw: f32, generation: u64) -> Fall {
        // Original rotation is YXZ in native coordinates. Undo the offline
        // broad-side roll first. Never draw from audio or quality streams.
        let mut x = (u64::from(id) ^ generation.rotate_left(31)).wrapping_mul(0x9E3779B97F4A7C15);
        x ^= x >> 29;
        // Both Random.Range calls use the integer overload [-15, 15).
        // Reflection of the source Z axis reverses the signed X rotation.
        let jitter = |v: u64| ((v % 30) as f32 - 15.).to_radians();
        let tilt = (Quat::from_rotation_x(std::f32::consts::FRAC_PI_2 - jitter(x))
            * Quat::from_rotation_z(jitter(x >> 32))
            * self.baked.conjugate())
        .normalize();
        let height = 0.75 + (tilt * (Vec3::Y * self.half.y - self.pivot)).y;
        Fall {
            floor,
            yaw: Quat::from_rotation_y(yaw),
            tilt,
            height: height.max(self.support(tilt)),
            speed: 0.,
            angular_speed: 0.,
            at_rest: false,
        }
    }

    fn support(self, tilt: Quat) -> f32 {
        // Project the whole oriented mesh box onto the support normal.
        (tilt.conjugate() * Vec3::Y).abs().dot(self.half)
    }
}

impl Fall {
    pub fn body(&self, id: ItemId, model: DropModel) -> Body {
        let turn = self.yaw * self.tilt;
        let base = self.floor + Vec3::Y * self.height - turn * Vec3::Y * model.half.y;
        let mut body = model.shape.placed(id, base, turn);
        body.anchor = self.floor;
        body
    }

    /// Advance exactly one simulation tick. Returns true once asleep.
    pub fn step(&mut self, model: DropModel) -> bool {
        if self.at_rest {
            return true;
        }
        let h = model.support(self.tilt);
        self.speed = (self.speed + 9.81 * FIXED_DT) * (1. - 0.5 * FIXED_DT);
        self.height -= self.speed * FIXED_DT;
        if self.height > h {
            return false;
        }
        // Inelastic normal contact. Tip toward the stable face under gravity,
        // keeping the lowest corner on the plane. No extra bounce or impact cue.
        self.speed = 0.;
        let angle = self.tilt.angle_between(Quat::IDENTITY);
        let radius = model.half.length().max(0.01);
        self.angular_speed =
            ((self.angular_speed + 9.81 / radius * FIXED_DT) * (1. - 0.1 * FIXED_DT)).min(7.);
        let delta = FIXED_DT * self.angular_speed;
        if angle <= delta {
            self.tilt = Quat::IDENTITY;
            self.at_rest = true;
        } else {
            self.tilt = self.tilt.slerp(Quat::IDENTITY, delta / angle).normalize();
        }
        self.height = model.support(self.tilt);
        self.at_rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> DropModel {
        let half = Vec3::new(0.12, 0.05, 0.18);
        let pivot = Vec3::Y * half.y;
        DropModel {
            half,
            pivot,
            baked: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            shape: Shape {
                half,
                orientation: Quat::IDENTITY,
                center: pivot,
                pivot,
                height: half.y,
            },
        }
    }

    #[test]
    fn airborne_target_and_contact_share_one_pose() {
        let m = sample();
        let floor = Vec3::new(-1., 3., -2.);
        let mut fall = m.spawn(23, floor, 0.45, 99);
        let start = fall.body(23, m);
        assert!((start.pivot.y - 3.75).abs() < 1e-5);
        assert!(start.hit(start.visual + Vec3::Z, -Vec3::Z, 2.).is_some());
        assert_eq!(start.hit(floor + Vec3::Z, -Vec3::Z, 2.), None);
        let mut last = start.visual.y;
        for tick in 1..=90 {
            let done = fall.step(m);
            let b = fall.body(23, m);
            assert!(b.visual.y >= floor.y + m.support(fall.tilt) - 1e-5);
            if tick < 20 {
                assert!(b.visual.y < last);
                last = b.visual.y;
            }
            if done {
                assert!((22..=40).contains(&tick));
                assert!(b.base.abs_diff_eq(floor, 1e-5));
                assert_eq!(b.id, 23);
                assert!(fall.step(m));
                assert_eq!(fall.body(23, m).base, b.base);
                return;
            }
        }
        panic!("did not sleep");
    }

    #[test]
    fn baked_side_and_initial_pitch_do_not_accumulate() {
        let mut m = sample();
        m.baked = Quat::IDENTITY;
        for id in 1..=128 {
            let mut a = m.spawn(id, Vec3::ZERO, 1.1, 0);
            let b = a.body(id, m);
            let local = Quat::from_rotation_y(-1.1) * b.rotation;
            let right = local * Vec3::X;
            let forward = local * Vec3::Z;
            let pitch = forward.y.atan2(forward.z).to_degrees() + 90.;
            let roll = (right.z * (-forward.y) + right.y * forward.z)
                .atan2(right.x)
                .to_degrees();
            for degrees in [pitch, roll] {
                assert!((-15.01..=14.01).contains(&degrees), "{degrees}");
                assert!((degrees - degrees.round()).abs() < 0.001);
            }
            for _ in 0..60 {
                a.step(m);
            }
            assert!(a.at_rest);
            assert!(
                a.body(id, m)
                    .rotation
                    .abs_diff_eq(Quat::from_rotation_y(1.1), 1e-5)
            );
        }
    }
}
