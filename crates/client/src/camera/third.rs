//! On-foot camera, U3 SDK c8f74c43 PlayerLook.cs:1087-1129,1234-1240,
//! 1654,1794-1809 and PlayerAnimator.cs:1321-1334,1543-1552.
//! Controlled by presentation only. Never write the camera yaw back to movement.
use super::{lean, obstruction::safe_distance};
use glam::Vec3;
#[cfg(test)]
use native_engine::Aabb;
use native_engine::{PlayerStance, collision::StaticTriangleScene, terrain::HeightField};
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
    pub obstacles: &'a dyn native_engine::BoxSource,
    pub triangles: Option<&'a StaticTriangleScene>,
    pub terrain: Option<&'a HeightField>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct View {
    pub eye: Vec3,
    pub direction: Vec3,
    /// Absolute point for the observer report only.
    pub target: Vec3,
    pub show_body: bool,
    pub up: Vec3,
    pub lean_radians: f32,
    pub distance: f32,
    pub constrained: bool,
    pub shoulder: f32,
}

impl View {
    pub fn pose(self) -> crate::projection::CameraPose {
        crate::projection::CameraPose {
            eye: self.eye,
            forward: self.direction,
            up: self.up,
        }
    }
}

use native_engine::camera::{BOOM_LENGTH as REACH, Boom, Shoulder, pivot_height as height};

pub(crate) struct Follow {
    third: bool,
    lean: lean::State,
    selected: f32,
    side: f32,
    height: f32,
    distance: f32,
}

// A rounding stall of a few micrometres can move a grazing floor
// contact much farther. Snap only the small tail and keep collision
// checks after the easing. An arbitrarily small dt must not skip motion.
fn ease(value: f32, target: f32, step: f32) -> f32 {
    let next = value + (target - value) * step.min(1.);
    let rest = (target - next).abs();
    if step > 0. && (rest <= 1e-6 || (next == value && rest <= 1e-5)) {
        target
    } else {
        next
    }
}

impl Follow {
    pub fn new(start: Start) -> Self {
        let side = if start == Start::Left { -1. } else { 1. };
        Self {
            third: start != Start::First,
            lean: lean::State::default(),
            selected: side,
            side,
            height: height(PlayerStance::Stand),
            distance: REACH,
        }
    }

    /// Keep the chosen shoulder even while in first person. Interpolation
    /// and the held lean key are local to the lifetime of a window.
    pub fn resume(third: bool, left_shoulder: bool) -> Self {
        Self {
            third,
            ..Self::new(if left_shoulder {
                Start::Left
            } else {
                Start::Right
            })
        }
    }

    pub fn left_shoulder(&self) -> bool {
        self.selected < 0.
    }

    /// A fixed-tick action uses the selected side. The fraction between
    /// shoulders belongs to the presentation clock alone.
    pub fn shoulder(&self) -> Option<Shoulder> {
        self.third.then_some(if self.left_shoulder() {
            Shoulder::Left
        } else {
            Shoulder::Right
        })
    }

    /// The caller filters repeats, synthetic keys, and lost focus.
    pub fn press(&mut self, code: KeyCode) {
        match code {
            KeyCode::KeyH => self.third = !self.third,
            KeyCode::KeyQ => self.choose_side(lean::Side::Left),
            KeyCode::KeyE => self.choose_side(lean::Side::Right),
            _ => {}
        }
    }

    pub fn choose_side(&mut self, side: lean::Side) {
        // The shoulder is also remembered while it is hidden in 1P.
        // Only the lean delay depends on the active perspective.
        self.selected = -side.sign();
        self.lean.shoulder_pressed();
    }

    #[cfg(test)]
    pub fn update(&mut self, f: Frame<'_>) -> View {
        self.update_held(f, None)
    }

    pub fn third_person(&self) -> bool {
        self.third
    }

    pub fn update_held(&mut self, f: Frame<'_>, held: Option<lean::Side>) -> View {
        let dt = if f.dt.is_finite() { f.dt.max(0.) } else { 0. };
        self.side = ease(self.side, self.selected, 8. * dt);
        let desired_height = height(f.stance);
        let lower = self.height.min(desired_height);
        self.height = ease(self.height, desired_height, 4. * dt);
        let forward = |yaw: f32| {
            Vec3::new(
                yaw.sin() * f.pitch.cos(),
                f.pitch.sin(),
                -yaw.cos() * f.pitch.cos(),
            )
        };
        let (lean_radians, eye, up) = self.lean.update(&f, held, self.third, dt);
        if !self.third {
            let direction = forward(f.yaw) + (up - Vec3::Y) * f.pitch.sin();
            return View {
                eye,
                direction,
                target: eye + direction,
                lean_radians,
                up,
                show_body: false,
                distance: 0.,
                constrained: false,
                shoulder: self.side,
            };
        }
        let Boom { look, direction } = Boom::new(f.yaw, f.pitch, self.side);
        // The feet between two ticks may still be under a thin roof as
        // the stance grows, or already under it as the stance shrinks.
        // Sweep from the lower pivot before moving the boom in either case.
        if self.height > lower {
            let from = f.feet + Vec3::Y * lower;
            let rise = safe_distance(
                from,
                Vec3::Y,
                self.height - lower,
                f.obstacles,
                f.triangles,
                f.terrain,
            );
            self.height = lower + rise;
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
        self.distance = free.min(ease(self.distance, REACH, 8. * dt));
        // An obstruction shortens the boom, even to zero at the pivot.
        // Only a perspective command switches the body to camera-space arms.
        let eye = origin + direction * self.distance;
        View {
            eye,
            direction: look,
            target: eye + look,
            up: Vec3::Y,
            lean_radians,
            show_body: true,
            distance: self.distance,
            constrained: free < REACH,
            shoulder: self.side,
        }
    }
}

#[cfg(test)]
mod gameplay;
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
    fn first_person_lean_moves_eye_and_rotates_the_rendered_horizon() {
        for side in [lean::Side::Left, lean::Side::Right] {
            for hz in [30, 60, 144, 240] {
                let mut camera = Follow::new(Start::First);
                camera.choose_side(side);
                let mut v = camera.update_held(frame(1. / hz as f32), Some(side));
                assert!(v.lean_radians * side.sign() > 0.);
                for _ in 1..hz {
                    v = camera.update_held(frame(1. / hz as f32), Some(side));
                }
                let expected = 20. * (1. - (-4_f32).exp());
                assert!((v.lean_radians.to_degrees() * side.sign() - expected).abs() < 0.0001);
                assert!(v.eye.x * side.sign() < -0.5 && v.eye.y < 1.75);
                assert!(v.up.x * side.sign() < -0.3);
                for extent in [[1920, 1080], [3440, 1440], [1024, 768]] {
                    let cam = crate::renderer::validate_player_camera(v.pose(), extent).unwrap();
                    let horizon = cam.project_point3(v.target + Vec3::X)
                        - cam.project_point3(v.target - Vec3::X);
                    assert!(horizon.y * side.sign() < -0.5);
                }
                let back = camera.update(frame(1. / hz as f32));
                assert!(back.lean_radians.abs() < v.lean_radians.abs());
                for _ in 0..3 * hz {
                    v = camera.update(frame(1. / hz as f32));
                }
                assert_eq!((v.up, v.eye, v.lean_radians), (Vec3::Y, frame(0.).eye, 0.));
            }
        }
    }

    #[test]
    fn tap_and_hold_at_each_tick_do_not_depend_on_the_render_rate() {
        use native_engine::simulation::clock::deadline;
        for (start, side) in [
            (Start::Left, lean::Side::Right),
            (Start::Right, lean::Side::Left),
        ] {
            let pressed = deadline(15);
            for hz in [0_u64, 30, 60, 144] {
                let mut render = Follow::new(start);
                let mut input = Follow::new(start);
                input.choose_side(side);
                render.choose_side(side);
                let mut frames = 0;
                for tick in 16..=27 {
                    let elapsed = deadline(tick) - pressed;
                    let raw = (tick < 26).then_some(side);
                    while frames < (elapsed.as_nanos() * u128::from(hz) / 1_000_000_000) {
                        let view = render.update_held(frame(1. / hz as f32), raw);
                        frames += 1;
                        if frames * 1000 <= u128::from(hz) * 75 {
                            assert_eq!(view.lean_radians, 0.);
                        }
                        if frames * 1000 > u128::from(hz) * 75 && raw.is_some() {
                            assert!(view.lean_radians * side.sign() > 0.);
                        }
                    }
                    assert_eq!(input.shoulder(), Some(side.into()));
                    let held = lean::for_tick(
                        raw.map(Into::into),
                        input.third_person(),
                        Some(pressed),
                        tick,
                    );
                    assert_eq!(held, (20..26).contains(&tick).then_some(side.into()));
                }
                // A new press resets the 75 ms interval even on the same side.
                assert_eq!(
                    lean::for_tick(Some(side.into()), true, Some(deadline(27)), 28),
                    None
                );
            }
        }
    }

    #[test]
    fn shoulder_tap_and_held_lean_stay_in_third_person_at_a_wall() {
        let mut camera = Follow::new(Start::Right);
        let side = lean::Side::Left;
        camera.choose_side(side);
        let tap = camera.update_held(frame(0.06), Some(side));
        assert_eq!(tap.lean_radians, 0.);
        assert!(camera.update(frame(0.2)).shoulder < 0.);
        camera.choose_side(side);
        let hold = camera.update_held(frame(0.1), Some(side));
        assert!(hold.show_body && hold.lean_radians > 0. && hold.up == Vec3::Y);
        let wall = [Aabb {
            min: [-5., 0., 0.5],
            max: [5., 3., 0.6],
        }];
        let near = camera.update_held(
            Frame {
                obstacles: &wall,
                ..frame(0.1)
            },
            Some(side),
        );
        assert!(near.show_body && near.constrained && near.distance < 0.2);
        assert!(near.lean_radians > 0. && near.up == Vec3::Y);
        camera.press(KeyCode::KeyH);
        assert!(camera.update_held(frame(0.01), Some(side)).up.x < 0.);
    }

    #[test]
    fn lean_rechecks_clearance_at_the_current_heading_even_on_release() {
        let mut camera = Follow::new(Start::First);
        let wall = [Aabb {
            min: [-0.8, 0., -3.],
            max: [-0.6, 3., 3.],
        }];
        let v = camera.update_held(
            Frame {
                yaw: std::f32::consts::FRAC_PI_2,
                obstacles: &wall,
                ..frame(0.5)
            },
            Some(lean::Side::Left),
        );
        assert!(v.eye.z < -0.4 && v.up.z < 0.);
        let blocked = camera.update(Frame {
            obstacles: &wall,
            ..frame(0.01)
        });
        assert_eq!((blocked.eye, blocked.up), (frame(0.).eye, Vec3::Y));
        let v = camera.update_held(
            Frame {
                obstacles: &wall,
                ..frame(0.5)
            },
            Some(lean::Side::Right),
        );
        assert!(v.eye.x > 0.4 && v.up.x > 0.);
    }

    #[test]
    fn shoulder_framing_keeps_the_middle_free_on_an_ultrawide_screen() {
        for (start, sign) in [(Start::Left, -1.), (Start::Right, 1.)] {
            let v = Follow::new(start).update(frame(1. / 60.));
            assert!(v.show_body && (v.distance - 2.).abs() < 1e-5);
            let cam = crate::renderer::validate_player_camera(v.pose(), [3440, 1440]).unwrap();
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
        let close_view = camera.update(Frame {
            obstacles: &close,
            ..frame(1. / 60.)
        });
        assert!(close_view.show_body && close_view.constrained);
        assert!(close_view.distance > 0. && close_view.distance < 0.1);
        let release = camera.update(frame(1. / 60.));
        assert!(
            release.show_body && release.distance > close_view.distance && release.distance < REACH
        );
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
