//! A small patch of water reveals which ray was cast at action time.
//! UseableRefill.cs:118–119 uses the player's aim in both perspectives.
use super::*;
use native_engine::{
    Aabb,
    camera::Shoulder::{self, Left, Right},
    simulation::TurnInput,
};

#[test]
fn narrow_water_uses_personal_aim_at_use_time_on_both_drivers() {
    // At 20 degrees the standing eye rotates around the feet. At pitch
    // -20 degrees the tilted up vector changes the hit point as well.
    let right = [0.598535, 1.644462, -2.];
    for (shoulder, held, pitch, point, accepted) in [
        (None, Some(Right), 0, right, true),
        (Some(Left), Some(Right), 0, right, true),
        (Some(Right), Some(Left), 0, [-0.598535, 1.644462, -2.], true),
        (None, Some(Right), -2000, [0.349565, 0.960422, -2.], true),
        (None, Some(Left), 0, right, false),
        (Some(Right), None, 0, right, false),
        (Some(Right), None, 0, [0., 1.75, -2.], true),
        // The shoulder ray alone hits the volume, 2.56 m from the camera.
        (Some(Right), None, 0, [1.016, 1.87972, -1.], false),
        (Some(Right), None, 0, [0., 1.75, -3.1], false),
        (None, Some(Right), 0, [0.598535, 1.644462, -3.1], false),
    ] {
        check_water(shoulder, |_| held, pitch, point, accepted, false);
    }
}

#[test]
fn a_blocked_side_cannot_lower_the_refill_ray_under_a_roof() {
    for held in [None, Some(Right)] {
        check_water(None, |_| held, 0, [0., 1.2, -2.], true, true);
        check_water(None, |_| held, 0, [0., 1.0499, -2.], false, true);
    }
}

#[test]
fn a_short_press_changes_shoulder_without_redirecting_the_refill() {
    use native_engine::simulation::clock::deadline;
    for side in [Left, Right] {
        let tilted = [0.598535 * side.side(), 1.644462, -2.];
        let centre = [0., 1.75, -2.];
        // The refill begins at tick 34. Tap, release before the action,
        // or keep the key down across consecutive simulation ticks.
        for (third, first, last, can_lean) in [
            (true, 34, 34, false),
            (true, 32, 33, false),
            (true, 30, 34, true),
            (false, 34, 34, true),
            (false, 32, 33, false),
        ] {
            let at = deadline(first - 1);
            let held = |t| {
                crate::camera::lean::for_tick(
                    (first..=last).contains(&t).then_some(side),
                    third,
                    Some(at),
                    t,
                )
            };
            for (point, hits) in [(tilted, can_lean), (centre, !can_lean)] {
                check_water(third.then_some(side), held, 0, point, hits, false);
            }
        }
    }
}

fn check_water(
    shoulder: Option<Shoulder>,
    lean: impl Fn(u64) -> Option<Shoulder>,
    pitch: i16,
    point: [f32; 3],
    accepted: bool,
    crouched: bool,
) {
    let sim = Simulator::new(1).unwrap();
    let (sc, mut panel, _) = setup(7, Some(0), false);
    let mut local = empty_world();
    local.obstacles.push(Aabb {
        min: [-2., 0., point[2] - 0.05],
        max: [2., 2.5, point[2]],
    });
    let mut host = Session::new(local.clone(), &sc).unwrap();
    let waters = [WaterVolume {
        center: point,
        size: [0.08; 3],
        water: WaterKind::Clean,
    }];
    // Only the camera sees the low beam. The player's stance is already
    // resolved by the time the short button press reaches the action.
    let window = crouched.then(|| {
        use native_engine::{
            RegionCoordinate,
            regions::{Collider, Mask, Region, Window},
        };
        let key = RegionCoordinate::checked([0.; 3]).unwrap();
        let region = Region {
            schema: 1,
            key,
            colliders: vec![
                Collider {
                    id: 1,
                    mask: Mask::CAMERA,
                    bounds: Aabb {
                        min: [0., 1.30, 0.],
                        max: [2., 1.6, 2.],
                    },
                },
                Collider {
                    id: 2,
                    mask: Mask::CAMERA,
                    bounds: Aabb {
                        min: [0.6, 0., 0.],
                        max: [0.7, 1.3, 1.],
                    },
                },
            ],
        };
        Window::new(key, &local.obstacles, [&region]).unwrap()
    });
    let scene = Scene {
        waters: &waters,
        regions: window.as_ref(),
        ..Default::default()
    };
    panel.ground.as_mut().unwrap().waters = waters.to_vec();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    panel
        .initialize_ground(
            &player,
            DropWorld {
                boxes: &local.obstacles,
                ..Default::default()
            },
        )
        .unwrap();
    let mut starts = Vec::new();
    for tick in 1..=144 {
        let held = lean(tick);
        let mut cmd = Command {
            third_person: shoulder.is_some(),
            shoulder,
            pitch,
            lean: held,
            ..Default::default()
        };
        if crouched {
            cmd.stance = native_engine::PlayerStance::Crouch;
        }
        if tick == 1 {
            panel.set_mode(Mode::Inventory);
            panel.context = Some((1, [0., 0.]));
            panel.key(Digit3, None, false);
            cmd.control = Some((
                0,
                Control::Bind {
                    index: 0,
                    item: Some(1),
                },
            ));
        }
        if tick == 2 {
            panel.key(Tab, None, false);
            assert!(panel.select_key(Digit3));
            cmd.slot = Some(2);
        }
        if tick == 30 {
            panel.button(Button::Secondary, true, &life);
            panel.button(Button::Secondary, false, &life);
            cmd.secondary = true;
        }
        panel.commit_item_input(
            tick,
            life.alive(),
            &player,
            DropWorld {
                boxes: &local.obstacles,
                ..Default::default()
            },
        );
        let remote = host.step(&sim, tick, cmd, &scene).unwrap();
        let look = TurnInput::looking(0., (f32::from(pitch) * 0.01).to_radians());
        let reply = panel
            .advance_player(
                PlayerTick {
                    tick,
                    input: look.movement,
                    desired: cmd.stance,
                    ladder: look.ladder,
                    direction: look.direction,
                    lean: held,
                    world: &mut local,
                    simulator: &sim,
                    scene,
                    attached: false,
                },
                &mut player,
                &mut life,
                &mut gestures,
                0.,
            )
            .unwrap()
            .hands
            .unwrap();
        assert_eq!(remote.started, reply.action.started);
        assert_eq!(remote.outcome, reply.action.outcome);
        if remote.started {
            starts.push(tick);
        }
        compare(&panel, &host);
    }
    let held = lean(34);
    assert_eq!(
        starts,
        if accepted { vec![34] } else { Vec::new() },
        "{shoulder:?} {held:?} {point:?}"
    );
    assert_eq!(
        panel.state.item(1).unwrap().water,
        if accepted {
            WaterKind::Clean
        } else {
            WaterKind::Empty
        }
    );
}
