use super::*;
use crate::{
    character_capture::{gesture_mask::GestureMask, look_pose::LookInput},
    gesture_clock::GestureClock,
};
use glam::{DMat4, DVec3};
use native_engine::PlayerStance::{self, Crouch, Prone, Stand};

// Euclidean distances in metres for points and on the unit sphere for axes.
const POINT_EPS: f64 = 5e-6;
const AXIS_EPS: f64 = 5e-6;

fn input(stance: PlayerStance, degrees: f32, lean: f32, left_handed: bool) -> LookInput {
    LookInput {
        stance,
        pitch_radians: degrees.to_radians(),
        lean,
        left_handed,
    }
}

fn local(x: f32, y: f32, z: f32, rotation: Quat, scale: f32) -> Local {
    Local {
        translation: Vec3::new(x, y, z),
        rotation,
        scale: Vec3::splat(scale),
    }
}

#[derive(Clone, Copy)]
enum Clip {
    Walk,
    Salute,
    Wave,
}

// Two authored strides. Nodes 0..5 are parent, Spine, Skull, L, R and hook.
// The last two nodes are descendants of the shoulders.
fn mixed(stride: f32, clip: Clip) -> MixedPose {
    let parents = [
        None,
        Some(0),
        Some(1),
        Some(1),
        Some(1),
        Some(1),
        Some(3),
        Some(4),
    ];
    let roots: &[u32] = match clip {
        Clip::Walk => &[],
        Clip::Salute => &[4],
        Clip::Wave => &[3, 4, 2],
    };
    let mask = (!roots.is_empty()).then(|| GestureMask::new(&parents, roots).unwrap());
    let selected = |i| mask.as_ref().is_some_and(|m| m.contains(i));
    assert!(!selected(1) && !selected(5));
    assert_eq!(selected(3), selected(6));
    assert_eq!(selected(4), selected(7));
    let swing = 0.32 * stride;
    MixedPose {
        spine_parent_world: Quat::from_rotation_y(-0.74) * Quat::from_rotation_x(0.27),
        spine_parent_scale: Vec3::splat(1.5),
        spine: local(
            0.04,
            0.92,
            -0.07,
            Quat::from_rotation_z(-1.08) * Quat::from_rotation_x(0.24 + 0.12 * stride),
            0.8,
        ),
        skull: local(
            0.36,
            0.14,
            -0.02,
            Quat::from_rotation_z(0.31)
                * Quat::from_rotation_x(if selected(2) { -0.35 } else { 0.11 }),
            0.75,
        ),
        followers: Followers {
            left_shoulder: local(
                0.2,
                0.17,
                0.13,
                Quat::from_rotation_y(if selected(3) { -0.8 } else { swing }),
                1.,
            ),
            right_shoulder: local(
                0.18,
                -0.13,
                0.1,
                Quat::from_rotation_x(if selected(4) { 0.95 } else { -swing }),
                1.2,
            ),
            spine_hook: local(0.08, -0.02, -0.18, Quat::from_rotation_z(0.61), 0.9),
        },
    }
}

fn roots(f: Followers) -> [Local; 3] {
    [f.left_shoulder, f.right_shoulder, f.spine_hook]
}

// Independent reference in the SDK basis. Use full affine f64 matrices,
// explicit world-preserving parent changes and an unsigned Euler angle.
fn source(t: Local) -> DMat4 {
    let reflect = DMat4::from_scale(DVec3::new(1., 1., -1.));
    reflect
        * DMat4::from_scale_rotation_translation(
            t.scale.as_dvec3(),
            t.rotation.as_dquat().normalize(),
            t.translation.as_dvec3(),
        )
        * reflect
}

#[derive(Default)]
struct Errors {
    points: f64,
    axes: f64,
    comparisons: usize,
}

impl Errors {
    fn compare(&mut self, actual: DMat4, expected: DMat4) {
        let marker = DVec3::new(-0.32, 0.04, 0.15);
        for point in [DVec3::ZERO, marker] {
            let d = actual
                .transform_point3(point)
                .distance(expected.transform_point3(point));
            assert!(d < POINT_EPS, "point error {d:e}");
            self.points = self.points.max(d);
        }
        for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
            let a = actual.transform_vector3(axis).normalize();
            let b = expected.transform_vector3(axis).normalize();
            let d = a.distance(b);
            assert!(d < AXIS_EPS, "axis error {d:e}");
            self.axes = self.axes.max(d);
        }
        self.comparisons += 1;
    }

    fn check(&mut self, pose: &MixedPose, actual: Sample, elevation: f64, roll: f64, metres: f64) {
        let parent = source(Local {
            translation: Vec3::new(-2.1, 0.37, 4.),
            rotation: pose.spine_parent_world,
            scale: pose.spine_parent_scale,
        });
        let spine = source(pose.spine);
        let skull = source(pose.skull);
        let old_world = parent * spine;
        let old_head = old_world * skull;
        let attached =
            roots(pose.followers).map(|child| old_head.inverse() * old_world * source(child));

        let half = -elevation.to_radians() * 0.5;
        let turn = DMat4::from_rotation_y(half);
        let new_local = spine * turn * DMat4::from_rotation_z(roll.to_radians());
        let new_world = parent * new_local;
        let head = new_world * skull * turn;
        let offset = head.z_axis.truncate().normalize() * metres;
        let x = (-new_local.z_axis.truncate().normalize().y)
            .asin()
            .rem_euclid(std::f64::consts::TAU);
        let temporary = DMat4::from_translation(offset) * head * DMat4::from_rotation_y(-x + half);
        let restored = temporary * DMat4::from_rotation_y(x - half);

        let actual_world = parent
            * source(Local {
                rotation: actual.look.spine_local,
                ..pose.spine
            });
        let shift = actual.look.skull_shift_world.as_dvec3() * DVec3::new(1., 1., -1.);
        let actual_head = DMat4::from_translation(shift)
            * actual_world
            * source(Local {
                rotation: actual.look.skull_local,
                ..pose.skull
            });
        self.compare(actual_world, new_world);
        self.compare(actual_head, restored);
        let replacements = roots(actual.followers.unwrap());
        for ((root, original), under_head) in replacements
            .into_iter()
            .zip(roots(pose.followers))
            .zip(attached)
        {
            assert_eq!(root.scale, original.scale);
            assert!(root.rotation.is_normalized());
            let world = temporary * under_head;
            self.compare(source(root), new_world.inverse() * world);
            self.compare(actual_world * source(root), world);
        }
    }
}

fn ordinary(state: &LookState, pose: &MixedPose) -> LookPose {
    state
        .sample(
            pose.spine_parent_world,
            pose.spine.rotation,
            pose.skull.rotation,
        )
        .unwrap()
}

#[test]
fn both_clips_follow_the_world_preserving_hierarchy_over_walk() {
    let mut errors = Errors::default();
    for stride in [-1., 1.] {
        for clip in [Clip::Salute, Clip::Wave] {
            let pose = mixed(stride, clip);
            let mut state = LookState::default();
            for (target, pitch, roll, offset) in [
                (input(Stand, 120., 1., false), 89., 20., 0.),
                (input(Stand, -120., 0., false), -89., 0., 0.),
                (input(Crouch, -82., 0.7, true), -70., -14., 0.1),
                (input(Crouch, 43., -0.5, true), 43., 10., 0.1),
                (input(Prone, 80., -1., false), 30., -20., 0.2),
                (input(Prone, -40., 1., false), -30., 20., 0.2),
                (input(Stand, 0., 0., false), 0., 0., 0.),
            ] {
                state.force(target).unwrap();
                let result = state.sample_with_gesture(&pose, true).unwrap();
                assert_eq!(result.look, ordinary(&state, &pose));
                errors.check(&pose, result, pitch, roll, offset);
            }
            // Advance from neutral once. Reuse GPU-036's smoothed pitch and lean,
            // with the immediate stance offset, even during a gesture.
            state
                .advance(input(Prone, 24., 1., false), 1. / 16.)
                .unwrap();
            errors.check(
                &pose,
                state.sample_with_gesture(&pose, true).unwrap(),
                12.,
                5.,
                0.2,
            );
        }
    }
    assert_eq!(errors.comparisons, 32 * 8);
    eprintln!(
        "active hierarchy: {} transforms, max point {:.9e} m, max axis {:.9e}",
        errors.comparisons, errors.points, errors.axes
    );
}

#[test]
fn salute_mask_does_not_limit_the_post_mix_followers() {
    let ground = mixed(1., Clip::Walk);
    let pose = mixed(1., Clip::Salute);
    assert_eq!(ground.skull, pose.skull);
    assert_eq!(ground.followers.left_shoulder, pose.followers.left_shoulder);
    assert_ne!(
        ground.followers.right_shoulder,
        pose.followers.right_shoulder
    );
    assert_eq!(ground.followers.spine_hook, pose.followers.spine_hook);
    let wave = mixed(1., Clip::Wave);
    assert_ne!(ground.skull, wave.skull);
    assert_ne!(ground.followers.left_shoulder, wave.followers.left_shoulder);
    let mut state = LookState::default();
    state.force(input(Prone, -23., 0.6, false)).unwrap();
    let result = state.sample_with_gesture(&pose, true).unwrap();
    for (before, after) in roots(pose.followers)
        .into_iter()
        .zip(roots(result.followers.unwrap()))
    {
        assert!(before.translation.distance(after.translation) > 0.05);
        assert!(before.rotation.dot(after.rotation).abs() < 0.999);
    }
}

#[test]
fn repeated_reads_and_stop_use_the_displayed_clip_without_accumulation() {
    let mut clock = GestureClock::new();
    clock.play(1, 10, 4).unwrap();
    clock.stop(1, 12).unwrap();
    let mut state = LookState::default();
    state.force(input(Crouch, 36., 0.8, false)).unwrap();
    let sample = |tick, alpha| {
        let playing = clock.sample(tick, alpha).unwrap().is_some();
        let pose = mixed(-1., if playing { Clip::Salute } else { Clip::Walk });
        state.sample_with_gesture(&pose, playing).unwrap()
    };
    let base = Sample {
        look: ordinary(&state, &mixed(-1., Clip::Walk)),
        followers: None,
    };
    assert_eq!(sample(10, 0.5), base);
    let active = sample(10, 1.);
    assert!(active.followers.is_some());
    for _ in 0..64 {
        assert_eq!(sample(12, 0.75), active);
    }
    assert_eq!(sample(12, 1.), base);
    assert_eq!(sample(13, 0.), base);
    assert_eq!(sample(11, 0.), active);
}

#[test]
fn local_spine_x_uses_the_post_look_angle_and_the_reflected_sign() {
    let mut pose = mixed(1., Clip::Wave);
    pose.spine.rotation = Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2);
    pose.skull.rotation = Quat::IDENTITY;
    pose.followers.left_shoulder.rotation = Quat::IDENTITY;
    let mut state = LookState::default();
    state.force(input(Stand, 60., 0., false)).unwrap();
    // Updated Unity X is -30° (330°). The temporary Y turn cancels,
    // leaving just the usual native half-pitch, even under a rotated parent.
    let actual = state.sample_with_gesture(&pose, true).unwrap();
    let left = actual.followers.unwrap().left_shoulder;
    let expected = Quat::from_rotation_y(30_f32.to_radians());
    assert!((left.rotation * Vec3::Z).distance(expected * Vec3::Z) < 1e-6);
}

#[test]
fn principal_x_on_both_sides_of_the_poles_and_explicit_exclusion() {
    let mut pose = mixed(-1., Clip::Salute);
    let state = LookState::default();
    let mut errors = Errors::default();
    for sign in [-1., 1.] {
        for degrees in [89_f32, 91.] {
            pose.spine.rotation = Quat::from_rotation_x(sign * degrees.to_radians());
            errors.check(
                &pose,
                state.sample_with_gesture(&pose, true).unwrap(),
                0.,
                0.,
                0.,
            );
        }
        for degrees in [89.99_f32, 90., 90.01] {
            pose.spine.rotation = Quat::from_rotation_x(sign * degrees.to_radians());
            assert!(state.sample_with_gesture(&pose, true).is_err());
            assert_eq!(
                state.sample_with_gesture(&pose, false).unwrap().look,
                ordinary(&state, &pose)
            );
        }
    }
}

#[test]
fn invalid_scales_and_transforms_refuse_the_whole_sample_then_recover() {
    let pose = mixed(-1., Clip::Wave);
    let mut state = LookState::default();
    state.force(input(Prone, -24., 1., true)).unwrap();
    let initial = state.sample_with_gesture(&pose, true).unwrap();
    for scale in [
        Vec3::ZERO,
        Vec3::NEG_ONE,
        Vec3::new(1., -1., 1.),
        Vec3::new(1., 2., 1.),
        Vec3::splat(f32::NAN),
        Vec3::splat(f32::INFINITY),
    ] {
        for index in 0..6 {
            let mut bad = pose;
            match index {
                0 => bad.spine_parent_scale = scale,
                1 => bad.spine.scale = scale,
                2 => bad.skull.scale = scale,
                3 => bad.followers.left_shoulder.scale = scale,
                4 => bad.followers.right_shoulder.scale = scale,
                _ => bad.followers.spine_hook.scale = scale,
            }
            assert!(state.sample_with_gesture(&bad, true).is_err());
            assert_eq!(
                state.sample_with_gesture(&bad, false).unwrap().followers,
                None
            );
        }
    }
    let mut bad = pose;
    bad.followers.spine_hook.rotation = Quat::from_xyzw(0., 0., 0., 0.);
    assert!(state.sample_with_gesture(&bad, true).is_err());
    bad = pose;
    bad.skull.translation.y = f32::NAN;
    assert!(state.sample_with_gesture(&bad, true).is_err());
    bad = pose;
    bad.spine_parent_scale = Vec3::splat(f32::MAX);
    bad.spine.scale = Vec3::splat(2.);
    assert!(state.sample_with_gesture(&bad, true).is_err());
    bad = pose;
    bad.skull.translation.x = -f32::MAX;
    bad.followers.spine_hook.translation.x = f32::MAX;
    assert!(state.sample_with_gesture(&bad, true).is_err());
    assert_eq!(state.sample_with_gesture(&pose, true).unwrap(), initial);
}
