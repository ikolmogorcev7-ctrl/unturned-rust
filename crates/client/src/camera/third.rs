//! On-foot camera, U3 SDK c8f74c43 PlayerLook.cs:1087-1129,1234-1240,
//! 1654,1794-1809 and PlayerAnimator.cs:1321-1334,1543-1552.
//! Controlled by presentation only. Never write the camera yaw back to movement.
use super::obstruction::safe_distance;
use glam::Vec3;
use native_engine::{Aabb, PlayerStance, collision::StaticTriangleScene, terrain::HeightField};
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, Debug, clap::ValueEnum, PartialEq, Eq)]
pub(crate) enum Start {
    Left,
    Right,
    First,
}

pub(crate) struct Frame<'a> {
    pub feet: Vec3,
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub stance: PlayerStance,
    pub dt: f32,
    pub obstacles: &'a [Aabb],
    pub triangles: Option<&'a StaticTriangleScene>,
    pub terrain: Option<&'a HeightField>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct View {
    pub eye: Vec3,
    pub target: Vec3,
    pub show_body: bool,
    pub distance: f32,
    pub constrained: bool,
    pub shoulder: f32,
}

const REACH: f32 = 2.;
const MIN_PIVOT: f32 = 0.395;
// Avoid placing the near plane inside the animated head or torso.
const MIN_DISTANCE: f32 = 0.62;
// Require 3 cm of extra room to restore the body after an automatic fallback.
const RESUME_DISTANCE: f32 = 0.65;

pub(crate) struct Follow {
    third: bool,
    auto_first: bool,
    selected: f32,
    side: f32,
    height: f32,
    distance: f32,
}

fn height(stance: PlayerStance) -> f32 {
    stance
        .eye_height()
        .clamp(MIN_PIVOT, stance.source_height() - MIN_PIVOT)
}

impl Follow {
    pub fn new(start: Start) -> Self {
        let side = if start == Start::Left { -1. } else { 1. };
        Self {
            third: start != Start::First,
            auto_first: false,
            selected: side,
            side,
            height: height(PlayerStance::Stand),
            distance: REACH,
        }
    }

    /// The caller filters repeats, synthetic keys, and lost focus.
    pub fn press(&mut self, code: KeyCode) {
        match code {
            KeyCode::KeyH => self.third = !self.third,
            KeyCode::KeyQ if self.third => self.selected = -1.,
            KeyCode::KeyE if self.third => self.selected = 1.,
            _ => {}
        }
    }

    pub fn update(&mut self, f: Frame<'_>) -> View {
        let dt = if f.dt.is_finite() { f.dt.max(0.) } else { 0. };
        self.side += (self.selected - self.side) * (8. * dt).min(1.);
        let desired_height = height(f.stance);
        self.height += (desired_height - self.height) * (4. * dt).min(1.);
        let forward = |yaw: f32| {
            Vec3::new(
                yaw.sin() * f.pitch.cos(),
                f.pitch.sin(),
                -yaw.cos() * f.pitch.cos(),
            )
        };
        let first = |constrained, shoulder| View {
            eye: f.eye,
            target: f.eye + forward(f.yaw),
            show_body: false,
            distance: 0.,
            constrained,
            shoulder,
        };
        if !self.third {
            return first(false, self.side);
        }
        let yaw = f.yaw - self.side * 5_f32.to_radians();
        let look = forward(yaw);
        let right = Vec3::new(yaw.cos(), 0., yaw.sin());
        let up = right.cross(look);
        let direction = (-1.5 * look + 0.25 * up + self.side * right).normalize();
        // A shrinking capsule can already be under a ceiling while the
        // smoothed pivot is still above it. Sweep upward from the new pivot
        // before any rearward sweep, including for ceilings thinner than a tick.
        if self.height > desired_height + 0.001 {
            let from = f.feet + Vec3::Y * desired_height;
            let rise = safe_distance(
                from,
                Vec3::Y,
                self.height - desired_height,
                f.obstacles,
                f.triangles,
                f.terrain,
            );
            self.height = desired_height + rise;
        }
        let origin = f.feet + Vec3::Y * self.height;
        let free = safe_distance(
            origin,
            direction,
            REACH,
            f.obstacles,
            f.triangles,
            f.terrain,
        );
        // Pull in immediately. Ease out only along a newly checked clear path.
        self.distance = free.min(self.distance + (REACH - self.distance) * (8. * dt).min(1.));
        self.auto_first =
            self.distance < MIN_DISTANCE || (self.auto_first && self.distance < RESUME_DISTANCE);
        if self.auto_first {
            return first(true, self.side);
        }
        let eye = origin + direction * self.distance;
        View {
            eye,
            target: eye + look,
            show_body: true,
            distance: self.distance,
            constrained: free < REACH,
            shoulder: self.side,
        }
    }
}

#[cfg(test)]
mod regressions;
#[cfg(test)]
mod tests {
    use super::*;
    fn frame(dt: f32) -> Frame<'static> {
        Frame {
            feet: Vec3::ZERO,
            eye: Vec3::Y * 1.75,
            yaw: 0.,
            pitch: -0.06,
            stance: PlayerStance::Stand,
            dt,
            obstacles: &[],
            triangles: None,
            terrain: None,
        }
    }

    #[test]
    fn shoulder_framing_keeps_the_middle_free_on_an_ultrawide_screen() {
        for (start, sign) in [(Start::Left, -1.), (Start::Right, 1.)] {
            let v = Follow::new(start).update(frame(1. / 60.));
            assert!(v.show_body && (v.distance - 2.).abs() < 1e-5);
            let cam = glam::Mat4::perspective_rh(
                crate::renderer::PLAYER_FOV.to_radians(),
                3440. / 1440.,
                0.08,
                300.,
            ) * glam::Mat4::look_at_rh(v.eye, v.target, Vec3::Y);
            let head = cam.project_point3(Vec3::Y * 1.96);
            assert!((head.x * 0.5 + sign * 0.116).abs() < 0.01);
            assert!((head.y * 0.5 - 0.044).abs() < 0.05);
            assert!(v.eye.x * sign > 0.);
        }
    }

    #[test]
    fn reversing_and_repeating_do_not_snap_or_turn_the_player() {
        for hz in [30, 60, 144, 240] {
            let mut camera = Follow::new(Start::Right);
            camera.press(KeyCode::KeyQ);
            let mut side = 1.;
            for _ in 0..hz / 3 {
                let next = camera.update(frame(1. / hz as f32)).shoulder;
                assert!(next < side && next >= -1.);
                side = next;
            }
            assert!(side < -0.84);
            camera.press(KeyCode::KeyE);
            let next = camera.update(frame(1. / hz as f32)).shoulder;
            assert!(next > side && next < 0.);
            camera.press(KeyCode::KeyH);
            let v = camera.update(frame(0.));
            assert!(!v.show_body && v.eye == frame(0.).eye && v.target.x == 0.);
            camera.press(KeyCode::KeyH);
            assert!(camera.update(frame(0.)).show_body);
        }
    }

    #[test]
    fn wall_shortens_the_boom_then_camera_returns_smoothly() {
        let mut camera = Follow::new(Start::Right);
        let wall = [Aabb {
            min: [-5., 0., 1.4],
            max: [5., 3., 1.5],
        }];
        let near = camera.update(Frame {
            obstacles: &wall,
            ..frame(1. / 60.)
        });
        assert!(near.constrained && near.eye.z <= 1.01 && near.show_body);
        let clear = camera.update(frame(1. / 60.));
        assert!(clear.distance > near.distance && clear.distance < REACH);
        let close = [Aabb {
            min: [-5., 0., 0.46],
            max: [5., 3., 0.5],
        }];
        let hidden = camera.update(Frame {
            obstacles: &close,
            ..frame(1. / 60.)
        });
        assert!(!hidden.show_body && hidden.constrained);
        for stance in [PlayerStance::Crouch, PlayerStance::Prone] {
            for _ in 0..150 {
                camera.update(Frame {
                    stance,
                    ..frame(1. / 60.)
                });
            }
            assert!((camera.height - height(stance)).abs() < 0.001);
        }
    }

    #[test]
    fn dropping_under_a_thin_ceiling_does_not_leave_the_pivot_above_it() {
        let ceiling = [Aabb {
            min: [-4., 0.88, -4.],
            max: [4., 0.90, 4.],
        }];
        let mut camera = Follow::new(Start::Right);
        let v = camera.update(Frame {
            stance: PlayerStance::Prone,
            eye: Vec3::Y * 0.35,
            obstacles: &ceiling,
            ..frame(1. / 144.)
        });
        assert!(v.eye.y < 0.88 && camera.height < 0.5);
    }

    #[test]
    fn a_follow_view_is_mutually_exclusive_with_a_fixed_observer() {
        use clap::Parser;
        let args = [
            "client",
            "--character-live",
            "--character-preview",
            "preview.json",
            "--character-preview-sha256",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "--player-view",
            "right",
        ];
        let parsed = crate::Args::try_parse_from(args).unwrap();
        assert_eq!(parsed.player_view, Some(Start::Right));
        assert!(
            crate::Args::try_parse_from(
                args.into_iter().chain(["--character-observer=0,0,1,0,0,0"])
            )
            .is_err()
        );
        assert!(crate::Args::try_parse_from(args.into_iter().chain(["--view-smoke"])).is_err());
    }
}
