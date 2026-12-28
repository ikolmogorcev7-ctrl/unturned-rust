//! Stable camera-centre selections. U3 SDK c8f74c43 PlayerInteract.cs:188–195,
//! PlayerLook.cs:1238–1240,1654,1794–1810, PlayerAnimator.cs:1068–1142.
//! Reference coordinates are independent of Follow (see CONTENT-092).
use super::{Aabb, Follow, Frame, KeyCode, PlayerStance, RATES, Start, Vec3, View, frame};
use crate::camera::lean::Bindings;
use glam::Quat;
use native_engine::{
    BoxSource, Player,
    ground::{Body, DropWorld, InteractionRay, RayTarget, Shape},
    inventory::ItemId,
};
use std::collections::HashSet;

const EPS: f32 = 1e-5;
const DOWN: f32 = -std::f32::consts::FRAC_PI_6;
const EYES: Vec3 = Vec3::new(0., 1.75, 0.);
const PITCHED: Vec3 = Vec3::new(0., -0.5, -0.866_025_4);
const CENTER: Vec3 = Vec3::new(0., 0.18, -2.719_319_8);
const RIGHT: Vec3 = Vec3::new(0.831_700_5, 0.18, -3.101_905_8);
const SHORT: Vec3 = Vec3::new(0.320_689_53, 0.18, -2.787_959_3);
const SMALL: f32 = 1. / 32.;

fn item(id: ItemId, center: Vec3, half: f32) -> Body {
    Shape {
        half: Vec3::splat(half),
        orientation: Quat::IDENTITY,
        center: Vec3::ZERO,
        pivot: Vec3::ZERO,
        height: 0.,
    }
    .at(id, center, 0.)
}

fn settled(
    camera: &mut Follow,
    hz: usize,
    pitch: f32,
    obstacles: &dyn BoxSource,
    keys: &[KeyCode],
) -> View {
    let bindings: Bindings = "Q,E".parse().unwrap();
    let held = bindings.held(&HashSet::from_iter(keys.iter().copied()));
    let mut step = || {
        camera.update_held(
            Frame {
                pitch,
                obstacles,
                ..frame(hz, Vec3::ZERO, PlayerStance::Stand)
            },
            held,
        )
    };
    let mut view = step();
    for _ in 1..4 * hz {
        view = step();
    }
    view
}

fn ray(view: View) -> InteractionRay {
    InteractionRay {
        eye: view.eye,
        direction: (view.target - view.eye).normalize(),
        third_person: view.show_body,
    }
}

fn check_pose(view: View, eye: Vec3, direction: Vec3, third: bool) -> InteractionRay {
    let actual = ray(view);
    assert_eq!(actual.third_person, third);
    assert!(actual.eye.abs_diff_eq(eye, EPS), "{actual:?} vs {eye:?}");
    assert!(
        actual.direction.abs_diff_eq(direction, EPS),
        "{actual:?} vs {direction:?}"
    );
    actual
}

fn check_point(ray: InteractionRay, point: Vec3) {
    let t = (point.y - ray.eye.y) / ray.direction.y;
    assert!(t > 0. && t <= ray.reach());
    let hit = ray.eye + t * ray.direction;
    assert!(hit.abs_diff_eq(point, 2. * EPS), "{hit:?} vs {point:?}");
}

fn check_id(ray: InteractionRay, boxes: &dyn BoxSource, bodies: &[Body], expected: Option<ItemId>) {
    let player = Player::spawn([0.; 3]);
    let world = DropWorld {
        boxes,
        ..DropWorld::default()
    };
    let id = |target| match target {
        RayTarget::Item(id) => id,
        RayTarget::Ladder(_) => panic!("no ladder in this scene"),
    };
    for hit in [
        ray.target(&player, &[], world, bodies),
        ray.target(&player, &[], world, bodies.iter().rev()),
    ] {
        assert_eq!(hit.map(id), expected, "{ray:?}");
    }
}

// Reflect the reference scene, never the measured view.
fn side(point: Vec3, sign: f32) -> Vec3 {
    point * Vec3::new(sign, 1., 1.)
}

fn shoulder(view: View, sign: f32, blocked: bool) -> InteractionRay {
    let (eye, length, point) = if blocked {
        (
            Vec3::new(0.617_868_36, 2.148_617_3, 0.608_810_54),
            1.023_685_1,
            SHORT,
        )
    } else {
        (Vec3::new(1.207_145_4, 2.667_079, 1.189_448_8), 2., RIGHT)
    };
    let direction = Vec3::new(-0.075_479_09, -0.5, -0.862_729_9);
    assert_eq!(view.constrained, blocked);
    assert!((view.distance - length).abs() <= EPS, "{view:?}");
    assert!((view.shoulder - sign).abs() <= EPS, "{view:?}");
    let aim = check_pose(view, side(eye, sign), side(direction, sign), true);
    check_point(aim, side(point, sign));
    aim
}

#[test]
fn shoulder_switches_and_first_person_select_distinct_targets() {
    let sides = [item(11, RIGHT, 0.18), item(12, side(RIGHT, -1.), 0.18)];
    let all = [sides[0], sides[1], item(13, CENTER, 0.18)];
    for hz in RATES {
        let mut camera = Follow::new(Start::Right);
        let right = shoulder(settled(&mut camera, hz, DOWN, &[], &[]), 1., false);
        check_id(right, &[], &all, Some(11));
        camera.press(KeyCode::KeyQ);
        let left = shoulder(settled(&mut camera, hz, DOWN, &[], &[]), -1., false);
        check_id(left, &[], &all, Some(12));

        camera.press(KeyCode::KeyH);
        let first = settled(&mut camera, hz, DOWN, &[], &[]);
        let center = check_pose(first, EYES, PITCHED, false);
        check_point(center, CENTER);
        check_id(center, &[], &all, Some(13));
        // Original tick origin with third-person range still misses both sides.
        check_id(
            InteractionRay {
                third_person: true,
                ..center
            },
            &[],
            &sides,
            None,
        );

        camera.press(KeyCode::KeyE);
        let leaning = settled(&mut camera, hz, DOWN, &[], &[KeyCode::KeyE]);
        assert!(!leaning.show_body && leaning.eye.x > 0.59);
        assert!(camera.left_shoulder());
        camera.press(KeyCode::KeyH);
        let back = shoulder(settled(&mut camera, hz, DOWN, &[], &[]), -1., false);
        check_id(back, &[], &all, Some(12));
        camera.press(KeyCode::KeyE);
        let switched = shoulder(settled(&mut camera, hz, DOWN, &[], &[]), 1., false);
        check_id(switched, &[], &all, Some(11));
    }
}

#[test]
fn rear_wall_changes_selection_without_turning_and_front_wall_hides_it() {
    let rear = [Aabb {
        min: [-4., 0., 1.],
        max: [4., 4., 1.1],
    }];
    let front = [Aabb {
        min: [-4., 0., -1.1],
        max: [4., 4., -1.],
    }];
    for hz in RATES {
        for (start, sign) in [(Start::Left, -1.), (Start::Right, 1.)] {
            let bodies = [
                item(11, side(RIGHT, sign), 0.18),
                item(14, side(SHORT, sign), 0.18),
            ];
            let mut camera = Follow::new(start);
            let open = shoulder(settled(&mut camera, hz, DOWN, &[], &[]), sign, false);
            check_id(open, &[], &bodies, Some(11));
            let short = shoulder(settled(&mut camera, hz, DOWN, &rear, &[]), sign, true);
            check_id(short, &rear, &bodies, Some(14));
            let restored = shoulder(settled(&mut camera, hz, DOWN, &[], &[]), sign, false);
            check_id(restored, &[], &bodies, Some(11));
            let hidden = shoulder(settled(&mut camera, hz, DOWN, &front, &[]), sign, false);
            check_id(hidden, &front, &bodies, None);
        }
    }
}

#[test]
fn first_person_lean_controls_the_eye_and_the_pitched_ray() {
    use KeyCode::{KeyE, KeyQ};
    let neutral = item(20, EYES - Vec3::Z * 2., SMALL);
    for hz in RATES {
        for (key, sign) in [(KeyQ, -1.), (KeyE, 1.)] {
            let mut camera = Follow::new(Start::First);
            let eye = Vec3::new(sign * 0.598_535_24, 1.644_462_1, 0.);
            let offset = item(21, eye - Vec3::Z * 2., SMALL);
            let flat = settled(&mut camera, hz, 0., &[], &[key]);
            let lean = check_pose(flat, eye, Vec3::NEG_Z, false);
            check_id(lean, &[], &[neutral, offset], Some(21));
            check_id(InteractionRay { eye: EYES, ..lean }, &[], &[offset], None);

            let down = settled(&mut camera, hz, DOWN, &[], &[key]);
            let direction = side(Vec3::new(-0.171_010_08, -0.469_846_3, -0.866_025_4), sign);
            let pitched = check_pose(down, eye, direction, false);
            let target = side(Vec3::new(0.256_515_12, 0.704_769_5, -1.732_050_8), sign);
            check_id(pitched, &[], &[item(22, target, SMALL)], Some(22));

            let wall = [Aabb {
                min: [if sign > 0. { 0.8 } else { -0.9 }, 0., -1.],
                max: [if sign > 0. { 0.9 } else { -0.8 }, 3., 1.],
            }];
            let blocked = settled(&mut camera, hz, 0., &wall, &[key]);
            let center = check_pose(blocked, EYES, Vec3::NEG_Z, false);
            check_id(center, &wall, &[neutral, offset], Some(20));

            // Enter each cancellation from a fresh, fully held lean.
            for keys in [&[KeyQ, KeyE][..], &[]] {
                check_pose(
                    settled(&mut camera, hz, 0., &[], &[key]),
                    eye,
                    Vec3::NEG_Z,
                    false,
                );
                let still = settled(&mut camera, hz, 0., &[], keys);
                let center = check_pose(still, EYES, Vec3::NEG_Z, false);
                check_id(center, &[], &[neutral, offset], Some(20));
            }
        }
    }
}

#[test]
fn nearest_face_and_inclusive_range_use_the_rendered_origin() {
    for hz in RATES {
        for (start, yaw, limit) in [
            (Start::First, 0., 4.),
            (Start::Right, 5_f32.to_radians(), 6.),
        ] {
            // Cancel shoulder yaw for an axis-aligned shot. The near face,
            // not the centre, is exactly on the inclusive range boundary.
            let mut camera = Follow::new(start);
            let view = camera.update(Frame {
                yaw,
                ..frame(hz, Vec3::ZERO, PlayerStance::Stand)
            });
            let aim = ray(view);
            assert!(aim.direction.abs_diff_eq(Vec3::NEG_Z, EPS));
            assert_eq!(aim.reach(), limit);
            let at = |id, distance| item(id, aim.eye - Vec3::Z * (distance + SMALL), SMALL);
            let edge = at(1, limit);
            check_id(aim, &[], &[edge], Some(1));
            check_id(aim, &[], &[at(1, limit + 0.001)], None);
            let near = at(8, 2.);
            check_id(aim, &[], &[near, edge], Some(8));
            check_id(aim, &[], &[at(7, 2.), near, edge], Some(7));
        }
    }
}
