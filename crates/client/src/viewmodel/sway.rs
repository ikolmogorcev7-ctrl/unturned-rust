//! Camera-relative motion of the hands. Translation is in metres, angles in
//! degrees. Only the first-person projection consumes these samples.
use glam::{Quat, Vec2, Vec3, Vec4};
use native_engine::{FIXED_DT, PlayerStance, player::MotionState};
use native_host::session_save::imported::SwayPhase;
use std::f32::consts::{PI, TAU};

#[derive(Default)]
pub(super) struct Sway {
    step: f32,
    roll: f32,
    lateral_tilt: f32,
    previous: Vec4,
    current: Vec4,
    velocity: Vec4,
    look: Option<Vec2>,
    turn: Vec3,
}

impl Sway {
    pub(super) fn phase(&self) -> SwayPhase {
        SwayPhase {
            step: self.step,
            roll: self.roll,
            lateral_tilt: self.lateral_tilt,
            previous: self.previous.to_array(),
            current: self.current.to_array(),
            velocity: self.velocity.to_array(),
        }
    }

    pub(super) fn resume(phase: &SwayPhase) -> Self {
        Self {
            step: phase.step,
            roll: phase.roll,
            lateral_tilt: phase.lateral_tilt,
            previous: Vec4::from_array(phase.previous),
            current: Vec4::from_array(phase.current),
            velocity: Vec4::from_array(phase.velocity),
            // Render-frequency mouse deflection must never replay on load.
            look: None,
            turn: Vec3::ZERO,
        }
    }

    /// One update per physics tick. Keep the phase across gait changes.
    pub fn record(&mut self, motion: &MotionState, wish: [f32; 2], yaw: f32) {
        let mut target = Vec4::ZERO;
        if motion.requested_moving {
            // PlayerAnimator bob, speed, tilt and roll at the default sway scale.
            let (speed, amplitude, tilt, roll_rate, roll_size) = match motion.stance {
                PlayerStance::Stand if motion.sprinting => (10., 0.075, 2.5, 1.25, 5.),
                PlayerStance::Stand => (8., 0.05, 1.5, 1.5, 1.5),
                PlayerStance::Crouch => (6., 0.025, 1., 0., 0.),
                PlayerStance::Prone => (4., 0.0125, 0.5, 0., 0.),
            };
            self.step = (self.step + speed * FIXED_DT) % TAU;
            self.roll = (self.roll + roll_rate * FIXED_DT) % TAU;
            let x = self.step.sin() * amplitude;
            let roll = self.roll.sin() * roll_size;
            let (s, c) = yaw.sin_cos();
            let dir = Vec2::from_array(wish).normalize_or_zero();
            let forward = dir.dot(Vec2::new(s, -c));
            let right = dir.dot(Vec2::new(c, s));
            // Filter only the change in strafe lean. The rhythmic roll and
            // vertical bounce keep the original phase and amplitude.
            let weight = -(-14. * FIXED_DT).exp_m1();
            self.lateral_tilt += (right * tilt - self.lateral_tilt) * weight;
            target = Vec4::new(x, x.abs(), forward * tilt + roll, self.lateral_tilt + roll);
        } else {
            self.lateral_tilt = 0.;
        }
        if !motion.grounded {
            target.z -= 5.;
        }
        // Exact critically damped spring for a constant goal within this tick.
        // Quicker vertical/lateral response, softer changes of angle.
        let rate = Vec4::new(25., 25., 16., 16.);
        let decay = (-rate * FIXED_DT).exp();
        self.previous = self.current;
        let delta = self.current - target;
        let slope = self.velocity + delta * rate;
        self.current = target + (delta + slope * FIXED_DT) * decay;
        self.velocity = (self.velocity - slope * rate * FIXED_DT) * decay;
    }

    /// The turning impulse follows mouse input at render frequency. An empty
    /// history sets the baseline without kicking the hands on the first frame.
    pub fn turn(&mut self, pitch: f32, yaw: f32, dt: f32) {
        let now = Vec2::new(pitch, yaw);
        let Some(last) = self.look.replace(now) else {
            return;
        };
        let dx = (yaw - last.y + PI).rem_euclid(TAU) - PI;
        let dy = pitch - last.x;
        let impulse = Vec3::new(-0.03 * dy, 0.015 * dx, 0.05 * dx);
        let t = 10. * dt.max(0.);
        let decay = (-t).exp();
        let weight = if t > 1e-5 { -(-t).exp_m1() / t } else { 1. };
        let limit = Vec3::splat(10f32.to_radians());
        self.turn = (self.turn * decay + impulse * weight).clamp(-limit, limit);
    }

    pub fn sample(&self, alpha: f32) -> ([f32; 3], Quat) {
        let m = self.previous.lerp(self.current, alpha.clamp(0., 1.));
        // The camera mount already includes +90 degrees about Z. After
        // reflecting forward into -Z, the mount-local order is pitch/yaw/roll.
        let rotation = Quat::from_euler(
            glam::EulerRot::XYZ,
            self.turn.x + m.z.to_radians(),
            self.turn.y,
            self.turn.z + m.w.to_radians(),
        );
        ([m.x, m.y, 0.], rotation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::player::MotionMode;

    fn moving(stance: PlayerStance, sprinting: bool) -> MotionState {
        MotionState {
            position: [0.; 3],
            mode: MotionMode::Ground,
            stance,
            requested_moving: true,
            sprinting,
            grounded: true,
        }
    }

    #[test]
    fn interrupted_gait_and_landing_recover_exact_springs_without_mouse_impulses() {
        let mut live = Sway::default();
        for t in 1..=12 {
            let mut m = moving(PlayerStance::Stand, true);
            m.grounded = t >= 9;
            live.record(&m, [0.6, -0.8], 0.1);
        }
        let mut paused = moving(PlayerStance::Stand, false);
        paused.requested_moving = false;
        for _ in 0..4 {
            live.record(&paused, [0.; 2], 0.1);
        }
        let phase = live.phase();
        live.turn(0., 0., 0.02);
        live.turn(0.1, 0.2, 0.02);
        assert_ne!(live.turn, Vec3::ZERO);
        assert_eq!(live.phase(), phase);
        let mut loaded = Sway::resume(&phase);
        assert!(loaded.look.is_none());
        assert_eq!(loaded.turn, Vec3::ZERO);
        live.turn = Vec3::ZERO;
        assert_eq!(loaded.sample(0.5), live.sample(0.5));
        for turn in 0..60 {
            let m = if turn < 5 {
                paused
            } else {
                moving(PlayerStance::Crouch, false)
            };
            for s in [&mut live, &mut loaded] {
                s.record(&m, [1., 0.], 0.1);
            }
            assert_eq!(loaded.phase(), live.phase());
            for a in [0., 0.5, 1.] {
                assert_eq!(loaded.sample(a), live.sample(a));
            }
        }
    }

    #[test]
    fn gait_changes_amplitude_and_interpolates_without_advancing_on_draw() {
        for (stance, sprint, min, max) in [
            (PlayerStance::Stand, true, 0.06, 0.0751),
            (PlayerStance::Stand, false, 0.04, 0.0501),
            (PlayerStance::Crouch, false, 0.02, 0.0251),
            (PlayerStance::Prone, false, 0.01, 0.0126),
        ] {
            let mut s = Sway::default();
            let mut m = moving(stance, sprint);
            let mut peak = 0f32;
            for _ in 0..180 {
                let last = s.sample(1.).0;
                s.record(&m, [0., -1.], 0.);
                let end = s.sample(1.).0;
                assert_eq!(last, s.sample(0.).0);
                assert!((s.sample(0.5).0[0] - (last[0] + end[0]) * 0.5).abs() < 1e-6);
                assert!(end[1] >= 0. && end[1] <= max);
                peak = peak.max(end[0].abs());
            }
            assert!(peak > min && peak < max);
            m.requested_moving = false;
            for _ in 0..60 {
                s.record(&m, [0.; 2], 0.);
            }
            assert!(s.current.length() < 0.0001);
        }
    }

    #[test]
    fn local_direction_and_airborne_tilt() {
        let mut s = Sway::default();
        let mut m = moving(PlayerStance::Crouch, false);
        for _ in 0..60 {
            s.record(&m, [1., 0.], PI * 0.5);
        }
        assert!((s.current.z - 1.).abs() < 0.001 && s.current.w.abs() < 0.001);
        assert!((s.sample(1.).1 * Vec3::NEG_Z).y > 0.);
        m.grounded = false;
        for _ in 0..60 {
            s.record(&m, [1., 0.], 0.);
        }
        assert!((s.current.z + 5.).abs() < 0.001 && (s.current.w - 1.).abs() < 0.001);
    }

    #[test]
    fn reversing_strafe_softens_the_roll_without_resetting_the_step() {
        let motion = moving(PlayerStance::Stand, true);
        let mut left = Sway::default();
        let mut switch = Sway::default();
        for _ in 0..60 {
            for s in [&mut left, &mut switch] {
                s.record(&motion, [-1., 0.], 0.);
            }
        }
        for tick in 0..60 {
            left.record(&motion, [-1., 0.], 0.);
            switch.record(&motion, [1., 0.], 0.);
            assert_eq!(switch.sample(1.).0, left.sample(1.).0);
            let diff = switch.current.w - left.current.w;
            if tick == 0 {
                assert!(diff > 0. && diff < 0.04);
            }
            if tick == 59 {
                assert!((diff - 5.).abs() < 0.002);
            }
        }
    }

    #[test]
    fn look_wrap_is_short_and_damping_matches_across_frame_rates() {
        let mut slow = None;
        for hz in [30, 60, 144] {
            let mut s = Sway::default();
            let dt = 1. / hz as f32;
            for step in 0..=hz {
                s.turn(0., (PI - 0.1 + step as f32 * dt).rem_euclid(TAU) - PI, dt);
                assert!(s.turn.length() < 0.006);
            }
            assert!(s.turn.z > 0.004);
            assert!(s.turn.distance(*slow.get_or_insert(s.turn)) < 1e-5);
            s.turn(0., PI - 0.001, dt);
            s.turn = Vec3::ZERO;
            s.turn(0., -PI + 0.001, dt);
            assert!(s.turn.length() < 0.0002);
        }
    }
}
