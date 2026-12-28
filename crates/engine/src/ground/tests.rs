use super::*;
use crate::{Aabb, collision::StaticTriangleScene, terrain::HeightField};
use std::f32::consts::FRAC_PI_2;

const FLOOR: Aabb = Aabb {
    min: [-12., -1., -12.],
    max: [12., 0., 12.],
};
const TABLE: Aabb = Aabb {
    min: [-2., 0.88, -1.],
    max: [0., 1., 1.],
};

fn canister() -> Shape {
    let orientation = Quat::from_rotation_x(FRAC_PI_2);
    let pivot = Vec3::Y * 0.132144;
    Shape {
        half: Vec3::new(0.83744, 0.27500007, 0.8250002) * 0.5,
        center: pivot + orientation * Vec3::new(0.0024, 0., -0.28035605),
        orientation,
        pivot,
        height: 0.4125,
    }
}

fn rest(f: &mut Fall, shape: Shape, world: DropWorld<'_>) -> Body {
    for _ in 0..360 {
        if f.step(shape, world) {
            assert!(f.can_rest(shape, world), "lost support {f:?}");
            let b = f.body(23, shape);
            assert!(f.step(shape, world));
            assert_eq!(f.body(23, shape).base, b.base);
            return b;
        }
    }
    panic!("did not sleep {f:?}");
}

#[test]
fn targets_follow_the_fall_and_only_supported_bodies_sleep() {
    let m = canister();
    let mut fall = m.spawn(23, Vec3::ZERO, 0.45, 99);
    let start = fall.body(23, m);
    assert!((start.pivot.y - 0.75).abs() < 1e-5);
    assert!(start.hit(start.visual + Vec3::Z, -Vec3::Z, 2.).is_some());
    assert_eq!(start.hit(Vec3::Z, -Vec3::Z, 2.), None);
    let mut last = start.visual.y;
    for _ in 0..18 {
        assert!(!fall.step(m, DropWorld::default()));
        let b = fall.body(23, m);
        assert!(b.visual.y < last);
        last = b.visual.y;
    }
    let b = rest(
        &mut fall,
        m,
        DropWorld {
            boxes: &[FLOOR],
            ..Default::default()
        },
    );
    assert_eq!(b.anchor, Vec3::ZERO);
    assert!(b.hit(b.visual + Vec3::Z, -Vec3::Z, 2.).is_some());
    assert_eq!(b.hit(start.visual + Vec3::Z, -Vec3::Z, 2.), None);
}

fn vertical(m: Shape, p: Vec3) -> Fall {
    let mut f = m.spawn(1, p, 0., 0);
    f.turn = Quat::IDENTITY;
    f.center = p + Vec3::Y * 0.75 + m.center - m.pivot;
    f
}

fn table_cases(world: DropWorld<'_>) {
    let m = canister();
    for x in [-0.75, -0.09, -0.02, 0.005, 0.09, 0.26] {
        let start = Vec3::new(x, 1., 0.);
        let mut f = vertical(m, start);
        let mut turned = false;
        for _ in 0..180 {
            if f.step(m, world) {
                break;
            }
            turned |= (f.turn * Vec3::Y).x > 0.1 && f.center.y > 0.85;
        }
        let b = rest(&mut f, m, world);
        let bottom = b.center.y - (b.inverse * Vec3::Y).abs().dot(b.half);
        assert_eq!(b.anchor, start);
        if x < 0. {
            assert!(
                (bottom - 1.).abs() < 0.002 && (b.rotation * Vec3::Y).y > 0.999,
                "{x} {b:?}"
            );
        } else {
            assert!(
                turned && bottom.abs() < 0.002 && b.center.x > 0.4,
                "{x} {b:?}"
            );
            assert!(b.hit(b.center + Vec3::Y * 2., -Vec3::Y, 3.).is_some());
        }
    }
}

#[test]
fn overhang_is_stable_until_center_passes_the_table_edge() {
    table_cases(DropWorld {
        boxes: &[TABLE, FLOOR],
        ..Default::default()
    });
}

#[test]
fn two_triangles_of_a_thin_shelf_can_pivot_the_box_onto_terrain() {
    let a = [-2., 1., -1.];
    let b = [0., 1., -1.];
    let c = [0., 1., 1.];
    let d = [-2., 1., 1.];
    let mesh = StaticTriangleScene::new(vec![[a, b, c], [c, d, a]]).unwrap();
    let floor = HeightField::new([-5.; 2], 1., [11; 2], vec![0.; 121]).unwrap();
    table_cases(DropWorld {
        triangles: Some(&mesh),
        terrain: Some(&floor),
        ..Default::default()
    });
}

#[test]
fn canister_rocks_on_a_flat_floor_without_a_forced_rest_rotation() {
    let m = canister();
    let world = DropWorld {
        boxes: &[FLOOR],
        ..Default::default()
    };
    let mut upright = 0;
    let mut rocked = 0;
    let mut drift = 0_f32;
    for id in 1..=90 {
        let mut f = m.spawn(id, Vec3::ZERO, id as f32 * 0.31, 7);
        let start = f.turn * Vec3::Y;
        let mut reverse = false;
        for _ in 0..150 {
            if f.step(m, world) {
                break;
            }
            let up = f.turn * Vec3::Y;
            reverse |= start.x * up.x + start.z * up.z < -0.0001;
        }
        let b = rest(&mut f, m, world);
        let bottom = b.center.y - (b.inverse * Vec3::Y).abs().dot(b.half);
        assert!(bottom.abs() < 0.002, "{id} {b:?}");
        if (b.rotation * Vec3::Y).y > 0.999 {
            upright += 1;
            drift = drift.max(b.base.length());
        }
        if reverse {
            rocked += 1;
        }
    }
    println!("upright {upright}/90, rocked {rocked}, max drift {drift}");
    assert!(upright >= 85 && rocked > 20 && drift < 0.3);
    // A genuinely sideways initial pose must also be able to stay sideways.
    let mut f = vertical(m, Vec3::ZERO);
    f.turn = Quat::from_rotation_x(FRAC_PI_2);
    let side = rest(&mut f, m, world);
    assert!((side.center.y - m.half.y).abs() < 0.002);
}

#[test]
fn thin_wall_blocks_a_tumbling_box_and_a_ramp_can_hold_it() {
    // Additional definition with a different scale and no baked pivot.
    let m = Shape {
        half: Vec3::new(0.06, 0.12, 0.09),
        center: Vec3::ZERO,
        pivot: Vec3::ZERO,
        orientation: Quat::IDENTITY,
        height: 0.,
    };
    let wall = Aabb {
        min: [0., 0., -2.],
        max: [0.02, 2., 2.],
    };
    let mut f = vertical(m, Vec3::NEG_X);
    f.velocity.x = 5.;
    let world = DropWorld {
        boxes: &[FLOOR, wall],
        ..Default::default()
    };
    for _ in 0..240 {
        let done = f.step(m, world);
        let edge = f.center.x + (f.turn.conjugate() * Vec3::X).abs().dot(m.half);
        assert!(edge < 0.002, "passed through wall {edge}");
        if done {
            break;
        }
    }
    assert!(f.step(m, world));
    let ramp = HeightField::new([-2.; 2], 4., [2; 2], vec![-0.2, 0.2, -0.2, 0.2]).unwrap();
    let mut f = vertical(m, Vec3::ZERO);
    let b = rest(
        &mut f,
        m,
        DropWorld {
            terrain: Some(&ramp),
            ..Default::default()
        },
    );
    let normal = Vec3::new(-0.1, 1., 0.).normalize();
    let local = (b.inverse * normal).abs();
    assert!(local.max_element() > 0.999);
    assert!((b.center.dot(normal) - local.dot(m.half)).abs() < 0.002);
}

#[test]
fn spawn_preserves_prefab_origin_and_integer_angles() {
    let m = canister();
    for id in 1..=128 {
        let f = m.spawn(id, Vec3::ZERO, 1.1, 0);
        let b = f.body(id, m);
        assert!(b.pivot.abs_diff_eq(Vec3::Y * 0.75, 1e-5));
        let local = Quat::from_rotation_y(-1.1) * b.rotation * m.orientation;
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
    }
}

#[test]
fn thin_fast_box_must_stay_on_the_incident_side() {
    for axis in 0..3 {
        for sign in [-1., 1.] {
            let mut half = Vec3::splat(0.1);
            half[axis] = 0.001;
            let shape = Shape {
                half,
                center: Vec3::ZERO,
                pivot: Vec3::ZERO,
                orientation: Quat::IDENTITY,
                height: 0.1,
            };
            let mut plane = Aabb {
                min: [-2.; 3],
                max: [2.; 3],
            };
            plane.min[axis] = if sign > 0. { -0.01 } else { 0. };
            plane.max[axis] = if sign > 0. { 0. } else { 0.01 };
            let mut f = shape.spawn(1, Vec3::ZERO, 0., 0);
            f.turn = Quat::IDENTITY;
            f.center = Vec3::ZERO;
            f.center[axis] = sign * 0.006;
            f.velocity[axis] = -sign * 12.;
            f.step(
                shape,
                DropWorld {
                    boxes: &[plane],
                    ..Default::default()
                },
            );
            assert!(
                sign * f.center[axis] > 0.,
                "axis {axis}, sign {sign}, {f:?}"
            );
        }
    }
}

#[test]
fn legacy_falls_recover_only_on_the_implicit_floor_and_stop_below_the_world() {
    let shape = canister();
    let mut old = shape.spawn(23, Vec3::NEG_Y * 5., 0., 0);
    let mut free = old;
    free.step(shape, DropWorld::default());
    assert!(free.center.y < old.center.y);
    for _ in 0..600 {
        if old.step_with_floor(shape, DropWorld::default(), true) {
            break;
        }
    }
    assert!(old.valid_phase(shape, Phase::Sleeping, true));
    assert!(old.center.y > 0.);
    // Drag limits terminal speed to about 19.6 metres per second.
    for _ in 0..4200 {
        if free.step(shape, DropWorld::default()) {
            break;
        }
    }
    assert!(free.valid_phase(shape, Phase::Sleeping, true));
    assert!(free.center.y >= -crate::POSITION_LIMITS[1]);
}

#[test]
fn sideways_flight_keeps_base_pivot_and_centre_in_the_world() {
    let shape = canister();
    for axis in [0, 2] {
        for sign in [-1., 1.] {
            let mut f = shape.spawn(2, Vec3::Y * 3., 0., 1);
            f.center[axis] = 4095.5 * sign;
            f.velocity[axis] = 100. * sign;
            f.spin = Vec3::Y * 2.;
            for _ in 0..30 {
                f.step(shape, DropWorld::default());
                let b = f.body(2, shape);
                for p in [b.center, b.base, b.pivot] {
                    assert!(crate::RegionCoordinate::checked(p.to_array()).is_some());
                }
            }
        }
    }
}

#[test]
fn separate_platform_outside_a_heightfield_still_supports_an_older_drop() {
    let terrain = HeightField::new([0., 0.], 1., [3, 3], vec![0.; 9]).unwrap();
    let boxes = [Aabb {
        min: [2.01, -1., 0.],
        max: [3., 0., 2.],
    }];
    let world = DropWorld {
        terrain: Some(&terrain),
        boxes: &boxes,
        triangles: None,
    };
    let shape = Shape {
        half: Vec3::splat(0.05),
        center: Vec3::ZERO,
        pivot: Vec3::ZERO,
        height: 0.05,
        orientation: Quat::IDENTITY,
    };
    let anchor = Vec3::new(2.4, 0., 1.);
    let mut f = shape.spawn(2, anchor, 0., 1);
    let at = rest(&mut f, shape, world);
    assert_eq!(at.anchor, anchor);
    assert!(at.base.x > 2.1 && at.base.y.abs() < 0.2);
}

#[test]
fn resting_contact_distinguishes_a_wall_a_wedge_and_an_incline() {
    let shape = Shape {
        half: Vec3::splat(0.05),
        center: Vec3::ZERO,
        pivot: Vec3::ZERO,
        orientation: Quat::IDENTITY,
        ..canister()
    };
    let mut f = shape.spawn(1, Vec3::ZERO, 0., 0);
    f.center = Vec3::ZERO;
    f.turn = Quat::IDENTITY;
    let left = Aabb {
        min: [-2., -1., -1.],
        max: [-0.05, 1., 1.],
    };
    let right = Aabb {
        min: [0.05, -1., -1.],
        max: [2., 1., 1.],
    };
    let mut boxes = vec![left];
    assert!(!f.can_rest(
        shape,
        DropWorld {
            boxes: &boxes,
            ..Default::default()
        }
    ));
    boxes.push(right);
    assert!(f.can_rest(
        shape,
        DropWorld {
            boxes: &boxes,
            ..Default::default()
        }
    ));
    let slope =
        StaticTriangleScene::new(vec![[[-1., -0.1, -1.], [0., 0., 1.], [1., 0.1, -1.]]]).unwrap();
    let world = DropWorld {
        triangles: Some(&slope),
        ..Default::default()
    };
    f.turn = Quat::from_rotation_z(0.1_f32.atan());
    f.center = f.turn * Vec3::Y * 0.05;
    assert!(f.can_rest(shape, world));
    f.center.y += 0.1;
    assert!(!f.can_rest(shape, world));
}
