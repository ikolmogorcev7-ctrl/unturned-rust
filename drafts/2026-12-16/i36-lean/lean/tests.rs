use super::*;
use native_engine::{Aabb, PlayerStance, collision::StaticTriangleScene, terrain::HeightField};

fn frame<'a>(dt: f32) -> Frame<'a> {
    Frame {
        feet: Vec3::ZERO,
        eye: Vec3::Y * PlayerStance::Stand.eye_height(),
        yaw: 0.,
        pitch: 0.,
        stance: PlayerStance::Stand,
        dt,
        obstacles: &[],
        triangles: None,
        terrain: None,
    }
}

fn wall(x: f32) -> Aabb {
    Aabb {
        min: [x, -2., -3.],
        max: [x + 0.01, 4., 3.],
    }
}

fn mesh(x: f32) -> StaticTriangleScene {
    StaticTriangleScene::new(vec![[[x, -4., -4.], [x, 6., -4.], [x, 1., 4.]]]).unwrap()
}

fn right(f: &Frame<'_>) -> LeanSample {
    Lean::default().update(f, false, true, false, false)
}

#[test]
fn first_person_is_immediate_and_third_waits_past_the_threshold() {
    for left in [false, true] {
        let sign = if left { 1. } else { -1. };
        let mut lean = Lean::default();
        let press = lean.update(&frame(0.25), left, !left, false, false);
        assert_eq!((press.target, press.amount), (sign, sign));
        lean.reset();
        for dt in [0.25, f32::NAN, -1., f32::INFINITY, 0.075] {
            assert_eq!(
                lean.update(&frame(dt), left, !left, true, false),
                LeanSample::default()
            );
        }
        let held = lean.update(&frame(0.001), left, !left, true, false);
        assert_eq!(held.target, sign);
        assert!((0.003..0.005).contains(&(held.amount * sign)));
        lean.reset();
        assert_eq!(
            lean.update(&frame(0.1), left, !left, true, false),
            LeanSample::default()
        );
    }
}

#[test]
fn tapping_a_shoulder_and_pressing_both_keys_do_not_request_lean() {
    for hz in [30, 60, 120, 144] {
        let f = frame(1. / hz as f32);
        let mut lean = Lean::default();
        for _ in 0..3 {
            assert_eq!(
                lean.update(&f, true, false, true, false),
                LeanSample::default()
            );
            assert_eq!(
                lean.update(&f, false, false, true, false),
                LeanSample::default()
            );
        }
        for tick in 0..=hz {
            let state = lean.update(&f, true, false, true, false);
            let held = tick * 1000 > hz * 75;
            assert_eq!(state.target, if held { 1. } else { 0. });
        }
        assert_eq!(lean.update(&f, true, true, true, false).target, 0.);
        assert_eq!(lean.update(&f, false, true, true, false).target, 0.);
        assert_eq!(
            lean.update(&frame(0.08), false, true, true, false).target,
            -1.
        );
    }
}

#[test]
fn release_sprint_and_ladder_cancel_target_and_smooth_back_to_center() {
    for (left, right, forbidden) in [
        (false, false, false),
        (true, true, false),
        (true, false, true),
        (false, true, true),
    ] {
        let mut lean = Lean::default();
        let full = lean.update(&frame(1.), true, false, false, false);
        assert_eq!(full.amount, 1.);
        let mid = lean.update(&frame(0.125), left, right, false, forbidden);
        assert_eq!(mid.target, 0.);
        assert!(!mid.obstructed);
        assert!((mid.amount - 0.5).abs() < 1e-6);
        assert_eq!(
            lean.update(&frame(0.25), left, right, false, forbidden),
            LeanSample::default()
        );
    }
}

#[test]
fn a_new_wall_or_turn_snaps_even_between_ticks_and_clearance_restores_lean() {
    let boxes = [wall(0.65)];
    let mut f = Frame {
        obstacles: &boxes,
        ..frame(0.25)
    };
    let mut lean = Lean::default();
    assert_eq!(lean.update(&f, true, false, true, false).amount, 0.);
    assert_eq!(lean.update(&f, true, false, true, false).amount, 1.);
    f.dt = 0.;
    f.yaw = std::f32::consts::PI;
    let blocked = lean.update(&f, true, false, true, false);
    assert_eq!(
        blocked,
        LeanSample {
            obstructed: true,
            ..LeanSample::default()
        }
    );
    f.yaw = 0.;
    f.dt = 0.125;
    let clear = lean.update(&f, true, false, true, false);
    assert!(!clear.obstructed);
    assert!((clear.amount - 0.5).abs() < 1e-6);
    f.yaw = std::f32::consts::PI;
    // The remaining roll during a key release must not enter the wall.
    assert_eq!(lean.update(&f, false, false, true, false), blocked);
}

#[test]
fn full_capsule_includes_initial_penetration_inward_touch_and_far_cap() {
    for (x, obstructed) in [
        (0.399, true),
        (0.4, true),
        (0.81, true),
        (1.199, true),
        (1.201, false),
    ] {
        let walls = [wall(x)];
        let triangles = mesh(x);
        for (obstacles, triangles) in [(&walls[..], None), (&[][..], Some(&triangles))] {
            let f = Frame {
                obstacles,
                triangles,
                ..frame(0.25)
            };
            assert_eq!(right(&f).obstructed, obstructed, "wall at {x}");
            // Initial overlap blocks both sides, a separating touch can leave.
            let away = Lean::default().update(&f, true, false, false, false);
            assert_eq!(away.obstructed, x < STANCE_RADIUS);
        }
    }
}

#[test]
fn thin_obstacle_inside_swept_section_uses_the_larger_stance_radius() {
    // At 395 mm off axis neither endpoint touches this wall, and a 390 mm
    // camera sphere would miss the whole middle section too.
    let boxes = [Aabb {
        min: [0.39, 1.5, 0.395],
        max: [0.41, 2., 0.405],
    }];
    let f = Frame {
        obstacles: &boxes,
        ..frame(0.25)
    };
    assert!(right(&f).obstructed);
    assert_eq!(
        Lean::default().update(&f, true, false, false, false).amount,
        1.
    );
}

#[test]
fn stance_height_and_interpolated_eye_are_both_checked() {
    for height in [1.2, 1.75] {
        let boxes = [Aabb {
            min: [0.5, height - 0.01, -1.],
            max: [0.55, height + 0.01, 1.],
        }];
        let f = Frame {
            stance: PlayerStance::Crouch,
            obstacles: &boxes,
            ..frame(0.25)
        };
        assert!(right(&f).obstructed);
    }
    let flat = HeightField::new([-1., -1.], 0.25, [9, 9], vec![0.; 81]).unwrap();
    let mut f = Frame {
        terrain: Some(&flat),
        ..frame(0.25)
    };
    assert!(!right(&f).obstructed);
    // SDK prone height 0.35 m places the 0.4 m capsule partly below y=0.
    f.stance = PlayerStance::Prone;
    f.eye = Vec3::Y * f.stance.eye_height();
    assert!(right(&f).obstructed);
    f.eye = Vec3::NAN;
    f.stance = PlayerStance::Stand;
    assert!(right(&f).obstructed);
}

#[test]
fn terrain_ridge_and_bad_yaw_block_the_affected_side() {
    let mut heights = vec![0.; 81];
    for row in heights.as_chunks_mut::<9>().0 {
        row[7] = 2.;
    }
    let ridge = HeightField::new([-1., -1.], 0.25, [9, 9], heights).unwrap();
    let mut f = Frame {
        terrain: Some(&ridge),
        ..frame(0.25)
    };
    assert!(right(&f).obstructed);
    assert_eq!(
        Lean::default().update(&f, true, false, false, false).amount,
        1.
    );
    f.yaw = f32::NAN;
    assert!(right(&f).obstructed);
}
