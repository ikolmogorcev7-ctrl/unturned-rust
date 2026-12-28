//! Compare the actual rendered centre and the fixed input ray after
//! settling. Intermediate display frames are deliberately not tick inputs.
use super::{Aabb, Follow, Frame, Start, Vec3, lean::Side};
use native_engine::{
    BoxSource, Player, PlayerStance, camera::eye_position, ground::DropWorld, simulation::TurnInput,
};

fn check(
    start: Start,
    held: Option<Side>,
    pose: PlayerStance,
    yaw: f32,
    pitch: f32,
    boxes: &dyn BoxSource,
) {
    let mut player = Player::spawn([0.; 3]);
    player.try_set_stance(pose, boxes, None, None);
    assert_eq!(player.stance(), pose);
    let inputs = TurnInput::looking(yaw, pitch);
    let world = DropWorld {
        boxes,
        ..Default::default()
    };
    let (eye, _) = eye_position(Vec3::ZERO, player.eye_height(), boxes, None);
    let controls = Follow::new(start);
    let fixed = inputs
        .sight(
            &player,
            &Default::default(),
            controls.shoulder(),
            held.map(Into::into),
            world,
        )
        .view;
    for hz in [30, 60, 144, 300, 360] {
        let mut render = Follow::new(start);
        let mut draw = || {
            render.update_held(
                Frame {
                    feet: Vec3::ZERO,
                    eye,
                    yaw,
                    pitch,
                    stance: pose,
                    dt: 1. / hz as f32,
                    obstacles: boxes,
                    terrain: None,
                    triangles: None,
                },
                held,
            )
        };
        let mut frame = draw();
        for _ in 1..4 * hz {
            frame = draw();
        }
        let direction = frame.direction.normalize();
        assert_eq!(frame.show_body, fixed.third_person);
        assert!(
            frame.eye.abs_diff_eq(fixed.eye, 1e-5),
            "{hz} {start:?} {pose:?} {held:?}: {frame:?} {fixed:?}"
        );
        assert!(
            direction.abs_diff_eq(fixed.direction, 1e-5),
            "{hz} {start:?} {pose:?} {held:?}: {frame:?} {fixed:?}"
        );
    }
}

#[test]
fn settled_render_and_tick_rays_match_for_each_stance_and_off_axis_look() {
    for stance in [
        PlayerStance::Stand,
        PlayerStance::Crouch,
        PlayerStance::Prone,
    ] {
        for (start, held) in [
            (Start::First, None),
            (Start::Left, None),
            (Start::Right, None),
            (Start::First, Some(Side::Left)),
            (Start::First, Some(Side::Right)),
        ] {
            for (yaw, pitch) in [
                (0., -std::f32::consts::FRAC_PI_6),
                (-2.31, 0.19),
                (0.73, 0.),
            ] {
                check(start, held, stance, yaw, pitch, &[]);
            }
        }
    }
}

#[test]
fn settled_render_and_tick_rays_match_under_a_low_roof_and_shortened_boom() {
    let wall = [Aabb {
        min: [-4., 0., 1.],
        max: [4., 4., 1.1],
    }];
    for start in [Start::Left, Start::Right] {
        check(
            start,
            None,
            PlayerStance::Stand,
            0.,
            -std::f32::consts::FRAC_PI_6,
            &wall,
        );
    }
    let roof = [
        Aabb {
            min: [-2., 1.30, -3.],
            max: [2., 1.60, 1.],
        },
        Aabb {
            min: [0.6, 0., -1.],
            max: [0.7, 1.3, 1.],
        },
    ];
    for held in [None, Some(Side::Right), Some(Side::Left)] {
        check(Start::First, held, PlayerStance::Crouch, 0., -0.18, &roof);
    }
}

#[test]
fn nearly_vertical_basis_is_independent_of_world_translation() {
    // At 3000 m the spacing of f32 coordinates is larger than a small
    // yaw change's effect on the unit sight vector near the pole.
    for (start, held) in [
        (Start::First, None),
        (Start::First, Some(Side::Right)),
        (Start::First, Some(Side::Left)),
        (Start::Right, None),
        (Start::Left, None),
    ] {
        for pitch in [1.569, -1.569] {
            for degrees in [3.8_f32, 4.] {
                let yaw = degrees.to_radians();
                let matrix = |x: f32| {
                    let feet = Vec3::new(x, 0., x);
                    let mut follow = Follow::new(start);
                    let v = follow.update_held(
                        Frame {
                            feet,
                            eye: feet + Vec3::Y * 1.75,
                            yaw,
                            pitch,
                            stance: PlayerStance::Stand,
                            dt: 4.,
                            obstacles: &[],
                            triangles: None,
                            terrain: None,
                        },
                        held,
                    );
                    let player =
                        crate::renderer::validate_player_camera(v.pose(), [1280, 720]).unwrap();
                    let ordinary = v.pose().scene([1280, 720]);
                    [player, ordinary]
                };
                let reference = matrix(0.);
                for x in [3000., -3000.] {
                    let translated = matrix(x);
                    for (reference, translated) in reference.into_iter().zip(translated) {
                        for i in [0, 1, 3] {
                            let expected = reference.row(i).truncate().normalize();
                            let actual = translated.row(i).truncate().normalize();
                            assert!(
                                actual.abs_diff_eq(expected, 1e-5),
                                "{x} {start:?} {held:?} {pitch} {degrees} row {i}: {actual:?} vs {expected:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
