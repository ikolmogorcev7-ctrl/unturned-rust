use super::{LookInput, LookPose, LookState};
use glam::{DVec3, Quat, Vec3};
use native_engine::PlayerStance::{self, Crouch, Prone, Stand};

const EPS: f64 = 2e-6;

fn input(stance: PlayerStance, degrees: f32, lean: f32, left_handed: bool) -> LookInput {
    LookInput {
        stance,
        pitch_radians: degrees.to_radians(),
        lean,
        left_handed,
    }
}

// Independent component rotations in source space. Reflect each vector on
// entry and exit, without deriving a native quaternion from the implementation.
fn reflect(v: DVec3) -> DVec3 {
    DVec3::new(v.x, v.y, -v.z)
}

fn x(v: DVec3, degrees: f64) -> DVec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    DVec3::new(v.x, c * v.y - s * v.z, s * v.y + c * v.z)
}

fn y(v: DVec3, degrees: f64) -> DVec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    DVec3::new(c * v.x + s * v.z, v.y, c * v.z - s * v.x)
}

fn z(v: DVec3, degrees: f64) -> DVec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    DVec3::new(c * v.x - s * v.y, s * v.x + c * v.y, v.z)
}

// Non-commuting authored rotations on all three levels.
fn animated() -> [Quat; 3] {
    [
        Quat::from_rotation_y(-37_f32.to_radians()),
        Quat::from_rotation_z(-68_f32.to_radians()) * Quat::from_rotation_x(-21_f32.to_radians()),
        Quat::from_rotation_y(17_f32.to_radians()) * Quat::from_rotation_z(12_f32.to_radians()),
    ]
}

fn sample(state: &LookState) -> LookPose {
    let [parent, spine, skull] = animated();
    state.sample(parent, spine, skull).unwrap()
}

fn check(state: &LookState, elevation: f64, lean: f64, metres: f64) -> (f64, f64) {
    let pose = sample(state);
    let half = -elevation / 2.;
    let spine = |v| z(x(y(z(v, 20. * lean), half), 21.), -68.);
    let skull = |v| y(z(y(v, half), 12.), -17.);
    let shift = reflect(y(spine(skull(DVec3::Z)), 37.)) * metres;
    let shift_error = pose.skull_shift_world.as_dvec3().distance(shift);
    assert!(
        shift_error < EPS,
        "pose {pose:?}, expected shift {shift:?}, error {shift_error}"
    );
    let mut direction_error = 0_f64;
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        let v = reflect(axis.as_dvec3());
        for (rotation, expected) in [(pose.spine_local, spine(v)), (pose.skull_local, skull(v))] {
            let actual = (rotation * axis).as_dvec3();
            let difference = (actual - reflect(expected)).length();
            assert!(
                difference < EPS,
                "axis {axis:?}, elevation {elevation}, lean {lean}, error {difference}"
            );
            direction_error = direction_error.max(difference);
        }
    }
    (direction_error, shift_error)
}

#[test]
fn neutral_preserves_both_animated_rotations_and_repeated_reads_do_not_advance() {
    let mut state = LookState::default();
    let [_, spine, skull] = animated();
    let pose = sample(&state);
    assert_eq!(
        pose.spine_local.to_array().map(f32::to_bits),
        spine.to_array().map(f32::to_bits)
    );
    assert_eq!(
        pose.skull_local.to_array().map(f32::to_bits),
        skull.to_array().map(f32::to_bits)
    );
    assert_eq!(pose.skull_shift_world, Vec3::ZERO);
    let target = input(Crouch, 60., 1., false);
    state.advance(target, 1. / 16.).unwrap();
    let first = sample(&state);
    for _ in 0..128 {
        assert_eq!(sample(&state), first);
    }
    check(&state, 30., 0.25, 0.1);
    state.advance(target, 1. / 16.).unwrap();
    check(&state, 45., 0.4375, 0.1);
}

#[test]
fn both_half_angles_follow_camera_elevation_and_respect_stance_limits() {
    // In this fixture local Y points along native +X. The head therefore
    // tracks the camera ray, even when the character has nonzero yaw.
    let mut state = LookState::default();
    let yaw = 0.63_f64;
    let parent = Quat::from_rotation_y(-yaw as f32);
    let spine = Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2);
    for (stance, limit, offset) in [(Stand, 89., 0.), (Crouch, 70., 0.1), (Prone, 30., 0.2)] {
        for requested in [-120_f32, -90., -23., 0., 23., 90., 120.] {
            state.force(input(stance, requested, 0., false)).unwrap();
            let degrees = f64::from(requested).clamp(-limit, limit);
            check(&state, degrees, 0., offset);
            let pose = state.sample(parent, spine, Quat::IDENTITY).unwrap();
            let (s, c) = degrees.to_radians().sin_cos();
            let ray = DVec3::new(yaw.sin() * c, s, -yaw.cos() * c);
            let forward = parent * pose.spine_local * pose.skull_local * Vec3::NEG_Z;
            assert!(forward.as_dvec3().distance(ray) < EPS);
            assert!(pose.skull_shift_world.as_dvec3().distance(ray * offset) < EPS);
        }
    }
}

#[test]
fn combined_lean_and_pitch_use_local_z_first_and_mirror_only_lean() {
    let mut state = LookState::default();
    for (lean, resolved) in [(-2., -1.), (-0.4, -0.4), (0., 0.), (0.4, 0.4), (2., 1.)] {
        for left_handed in [false, true] {
            let signed = if left_handed { -resolved } else { resolved };
            state.force(input(Crouch, 54., lean, left_handed)).unwrap();
            check(&state, 54., signed, 0.1);
            // Positive lean tilts the top of an upright spine to the left.
            let pose = state
                .sample(Quat::IDENTITY, Quat::IDENTITY, Quat::IDENTITY)
                .unwrap();
            let top = pose.spine_local * Vec3::Y;
            assert!(
                (f64::from(top.x) + 27_f64.to_radians().cos() * (20. * signed).to_radians().sin())
                    .abs()
                    < EPS
            );
        }
    }
}

#[test]
fn changing_handedness_blends_the_lean_without_turning_the_skull_locally() {
    let mut state = LookState::default();
    state.force(input(Crouch, 0., 1., false)).unwrap();
    let left_handed = input(Crouch, 0., 1., true);
    for lean in [0., -0.5, -0.75] {
        state.advance(left_handed, 0.125).unwrap();
        check(&state, 0., lean, 0.1);
        assert_eq!(
            sample(&state).skull_local.to_array().map(f32::to_bits),
            animated()[2].to_array().map(f32::to_bits)
        );
    }
}

#[test]
fn offset_follows_the_current_stance_even_when_the_angles_are_frozen() {
    let mut state = LookState::default();
    state.force(input(Stand, 68., -1., false)).unwrap();
    for (stance, offset) in [(Crouch, 0.1), (Prone, 0.2), (Stand, 0.)] {
        state.advance(input(stance, -20., 1., false), 0.).unwrap();
        check(&state, 68., -1., offset);
    }
    // Changing stance limits the target, not the already smoothed pitch.
    state
        .advance(input(Prone, -80., 1., false), 1. / 32.)
        .unwrap();
    check(&state, 43.5, -0.75, 0.2);
}

#[test]
fn force_and_long_frames_saturate_each_channel_independently() {
    let mut state = LookState::default();
    let target = input(Prone, -90., 3., true);
    state.advance(target, 0.125).unwrap();
    check(&state, -30., -0.5, 0.2);
    state.advance(target, 0.25).unwrap();
    check(&state, -30., -1., 0.2);
    let from_frame = sample(&state);
    state.force(input(Stand, 90., 1., false)).unwrap();
    check(&state, 89., 1., 0.);
    state.force(target).unwrap();
    assert_eq!(sample(&state), from_frame);
    state
        .advance(
            LookInput {
                pitch_radians: f32::MAX,
                ..input(Stand, 0., f32::MAX, false)
            },
            f32::MAX,
        )
        .unwrap();
    check(&state, 89., 1., 0.);
}

#[test]
fn transitions_match_independent_closed_form_at_each_presentation_rate() {
    for hz in [30, 60, 144] {
        let mut state = LookState::default();
        state.force(input(Stand, 90., 1., false)).unwrap();
        let (mut pitch, mut lean) = (89., 1.);
        let (mut max_direction, mut max_shift) = (0_f64, 0_f64);
        for (target, end_pitch, end_lean, metres) in [
            (input(Stand, -90., -1., false), -89., -1., 0.),
            (input(Crouch, 80., -1., true), 70., 1., 0.1),
            (input(Prone, -60., -1., false), -30., -1., 0.2),
            (input(Stand, 0., 0., false), 0., 0., 0.),
        ] {
            let (p0, l0) = (pitch, lean);
            for n in 1..=hz / 2 {
                state.advance(target, 1. / hz as f32).unwrap();
                pitch = end_pitch + (p0 - end_pitch) * (1. - 8. / f64::from(hz)).powi(n);
                lean = end_lean + (l0 - end_lean) * (1. - 4. / f64::from(hz)).powi(n);
                let (direction, shift) = check(&state, pitch, lean, metres);
                max_direction = max_direction.max(direction);
                max_shift = max_shift.max(shift);
            }
        }
        eprintln!(
            "rate={hz} frames={} max_direction={max_direction:.9e} max_shift_m={max_shift:.9e}",
            2 * hz
        );
    }
}

#[test]
fn invalid_inputs_leave_the_last_pose_available_and_allow_recovery() {
    let mut state = LookState::default();
    state.force(input(Prone, 23., -1., false)).unwrap();
    let before = sample(&state);
    let target = input(Crouch, -32., 0.5, false);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for invalid in [
            LookInput {
                pitch_radians: bad,
                ..target
            },
            LookInput {
                lean: bad,
                ..target
            },
        ] {
            assert!(state.force(invalid).is_err());
            assert!(state.advance(invalid, 0.1).is_err());
            assert_eq!(sample(&state), before);
        }
        assert!(state.advance(target, bad).is_err());
        assert_eq!(sample(&state), before);
    }
    assert!(state.advance(target, -0.1).is_err());
    for bad in [0., 2., f32::NAN, f32::INFINITY] {
        for i in 0..3 {
            let mut rotations = animated();
            rotations[i] = Quat::from_xyzw(0., 0., 0., bad);
            let [parent, spine, skull] = rotations;
            assert!(state.sample(parent, spine, skull).is_err());
            assert_eq!(sample(&state), before);
        }
    }
    state.advance(target, 0.25).unwrap();
    check(&state, -32., 0.5, 0.1);
}

#[test]
fn resolved_lean_is_not_smoothed_twice_when_the_camera_changes_direction() {
    for hz in [30, 60, 144] {
        let mut state = LookState::update(None, Stand, 0., 0., 0.).unwrap();
        let dt = 1. / hz as f32;
        state = LookState::update(Some(state), Stand, 1., 0.2, dt).unwrap();
        let pitch = state.pitch;
        assert!((pitch - 8. * dt).abs() < 1e-6);
        state = LookState::update(Some(state), Stand, -1., -0.1, dt).unwrap();
        assert!(state.pitch < pitch);
        assert!((state.lean * 20_f32.to_radians() + 0.1).abs() < 1e-6);
    }
}
