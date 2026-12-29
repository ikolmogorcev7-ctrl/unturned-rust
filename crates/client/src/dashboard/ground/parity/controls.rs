//! Window key samples and independent wire commands, each with its own player.
use super::*;
use crate::{player_tick::keyboard, vision::VisionInput};
use native_engine::{
    collision::StaticTriangleScene, inventory::actor::Control, ladder::LadderVolume,
    simulation::reach::Reach, terrain::HeightField,
};
use winit::keyboard::KeyCode::*;

mod addresses;

#[test]
fn window_keys_match_host_motion_and_do_not_leak_a_jump_through_a_menu() {
    let sim = Simulator::new(1).unwrap();
    let (_, mut p, mut host) = setup(7, Some(2), false);
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut world = empty_world();
    p.initialize_ground(&player, DropWorld::default()).unwrap();
    let mut stance = crate::stance_controls::StanceControls::default();
    let mut jumps = Vec::new();
    let mut sprinted = false;
    let mut jump = false;
    for tick in 1..=140 {
        let mut controls = VisionInput::new(Some(7)).controls;
        let (keys, axes, yaw, sprint) = match tick {
            2..=25 => (vec![KeyW, KeyD, ShiftLeft], [1000, 1000], 3000, true),
            26..=45 => (vec![KeyW, KeyD, KeyA], [0, 1000], 3700, false),
            46..=60 => (vec![KeyS, KeyD, ShiftLeft], [0, 0], -9000, false),
            65..=100 => {
                controls.forward = -1.;
                controls.right = -1.;
                (vec![KeyA, KeyS], [1000, 1000], -12100, false)
            }
            _ => (vec![], [0, 0], 0, false),
        };
        jump |= matches!(tick, 5 | 60);
        if tick == 46 {
            p.set_mode(Mode::Inventory);
        }
        if tick == 61 {
            p.set_mode(Mode::Closed);
        }
        let (input, desired) = crate::player_tick::KeyboardSample {
            keys: &keys.into_iter().collect(),
            controls,
            yaw: (f32::from(yaw) * 0.01).to_radians(),
            pitch: 15_f32.to_radians(),
            blocked: p.mode != Mode::Closed,
        }
        .sample(&mut jump, &mut stance, &player, tick);
        let cmd = Command {
            axes,
            yaw,
            pitch: 1500,
            sprint,
            jump: tick == 5,
            ..Default::default()
        };
        let remote = host.step(&sim, tick, cmd, &Scene::default()).unwrap();
        let local = p
            .advance_player(
                PlayerTick {
                    lean: None,
                    tick,
                    input: input.movement,
                    ladder: input.ladder,
                    direction: input.direction,
                    desired,
                    world: &mut world,
                    simulator: &sim,
                    scene: Default::default(),
                    attached: false,
                },
                &mut player,
                &mut life,
                &mut gestures,
                input.yaw,
            )
            .unwrap();
        assert_eq!(local.movement.jumped, remote.jumped);
        if remote.jumped {
            jumps.push(tick);
        }
        sprinted |= local.movement.motion.sprinting;
        let snapshot = host.snapshot();
        assert_eq!(player.position, snapshot.position, "tick {tick}");
        assert_eq!(player.velocity, snapshot.velocity, "tick {tick}");
        assert_eq!(player.stance(), snapshot.stance);
        assert_eq!(life.vitals(), snapshot.vitals);
        assert!(!jump);
        compare(&p, &host);
    }
    assert_eq!(jumps, [5]);
    assert!(sprinted);
}

#[test]
fn queued_card_action_wins_over_ladder_release_even_on_rejection() {
    let terrain = HeightField::new([-5.; 2], 1., [11; 2], vec![0.; 121]).unwrap();
    let triangles = StaticTriangleScene::new(vec![]).unwrap();
    let ladders = [LadderVolume::new(
        [0., 2., -3.],
        [0., 2., -3.],
        [0.575, 0.075, 2.],
        [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
    )
    .unwrap()];
    let scene = Scene {
        terrain: Some(&terrain),
        triangles: Some(&triangles),
        ladders: &ladders,
        ..Default::default()
    };
    let sight = DropWorld {
        terrain: Some(&terrain),
        triangles: Some(&triangles),
        ..Default::default()
    };
    let sim = Simulator::new(1).unwrap();
    for target in [1, 999] {
        let (_, mut p, mut host) = setup(7, Some(2), false);
        let mut player = Player::spawn([0.; 3]);
        let mut world = empty_world();
        let mut life = Life::default();
        let mut gestures = Default::default();
        let mut interaction = crate::interaction::Interaction::default();
        p.initialize_ground(&player, sight).unwrap();
        for tick in 1..=4 {
            let mut cmd = Command::default();
            if tick == 1 {
                p.set_mode(Mode::Inventory);
                p.context = Some((target, [0., 0.]));
                p.key(Digit3, None, false);
                p.key(Tab, None, false);
                cmd.control = Some((
                    0,
                    Control::Bind {
                        index: 0,
                        item: Some(target),
                    },
                ));
                // The window arbitrates before sending. A malformed wire
                // request containing both must leave the entire tick untouched.
                let before = host.snapshot();
                assert!(
                    host.step(
                        &sim,
                        tick,
                        Command {
                            ladder_target: Some(0),
                            ..cmd
                        },
                        &scene
                    )
                    .is_err()
                );
                assert_eq!(host.snapshot(), before);
            }
            if tick == 3 {
                cmd.ladder_target = Some(0);
            }
            let actions = p.turn_actions(&life, false);
            assert_eq!(
                p.commit_item_input(tick, actions.active(), &player, sight),
                tick == 1
            );
            let input = keyboard(
                &Default::default(),
                VisionInput::new(Some(7)).controls,
                &mut false,
                0.,
                0.,
                p.mode != Mode::Closed,
            );
            let selected = if matches!(tick, 1 | 3) {
                interaction.release_ladder(0, actions)
            } else {
                None
            };
            assert_eq!(selected, cmd.ladder_target.map(usize::from));
            let attached = selected
                .and_then(|index| {
                    input.aiming(&life, None, None, sight).enter_ladder(
                        &mut player,
                        index,
                        &Reach {
                            ladders: &ladders,
                            terrain: &terrain,
                            triangles: &triangles,
                            sight: sight.boxes,
                            boxes: sight.boxes,
                        },
                        p.ground.as_ref().map(|g| &g.bodies),
                    )
                })
                .is_some();
            let remote = host.step(&sim, tick, cmd, &scene).unwrap();
            if tick == 1 {
                assert_eq!(p.actor.last_binding(), remote.binding);
                assert_eq!(p.quick().key(1).is_some(), target == 1);
            }
            p.advance_player(
                PlayerTick {
                    lean: None,
                    tick,
                    input: input.movement,
                    ladder: input.ladder,
                    direction: input.direction,
                    desired: Default::default(),
                    world: &mut world,
                    simulator: &sim,
                    scene,
                    attached,
                },
                &mut player,
                &mut life,
                &mut gestures,
                input.yaw,
            )
            .unwrap();
            assert_eq!(attached, tick == 3);
            assert_eq!(player.is_climbing(), tick >= 3);
            assert_eq!(player.is_climbing(), host.snapshot().climbing);
            assert_eq!(player.position, host.snapshot().position);
            compare(&p, &host);
        }
    }
}

// PlayerEquipment.hotkey treats empty weapon and personal keys alike.
// The first press is sampled before the draw is ready, the second after.
#[test]
fn an_empty_digit_holsters_the_ready_flask_on_panel_and_host() {
    let sim = Simulator::new(1).unwrap();
    let sight = DropWorld::default();
    let mut wrong = vec![];
    for key in [
        Digit1, Digit2, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    ] {
        let (_, mut p, mut host) = setup(7, Some(2), false);
        let mut player = Player::spawn([0.; 3]);
        let mut life = Life::default();
        let mut gestures = Default::default();
        let mut world = empty_world();
        p.initialize_ground(&player, sight).unwrap();
        for tick in 1..=42 {
            let mut cmd = Command::default();
            match tick {
                1 => {
                    p.set_mode(Mode::Inventory);
                    p.context = Some((1, [0., 0.]));
                    p.key(Digit3, None, false);
                    p.key(Tab, None, false);
                    cmd.control = Some((
                        0,
                        Control::Bind {
                            index: 0,
                            item: Some(1),
                        },
                    ));
                }
                2 => {
                    assert!(p.select_key(Digit3));
                    cmd.slot = Some(2);
                }
                29 | 30 => {
                    assert!(p.select_key(key));
                    // A raw slot number on an empty address has no effect.
                    // The window issues a separate request only when ready.
                    if tick == 30 {
                        cmd.control = Some((0, Control::Holster(1)));
                    }
                }
                _ => {}
            }
            p.commit_item_input(tick, life.alive(), &player, sight);
            host.step(&sim, tick, cmd, &Scene::default()).unwrap();
            move_local(
                &mut p,
                &mut player,
                &mut life,
                &mut gestures,
                (&sim, &mut world, sight),
                tick,
                cmd,
            );
            compare(&p, &host);
            if tick == 29 {
                assert_eq!(p.actor.selected(), Some(1));
                assert_eq!(host.actor().ready_target(&life), Some(1));
            }
            if tick >= 30
                && (p.actor.selected().is_some() || p.actor.held() != (tick < 42).then_some(1))
            {
                wrong.push((key, tick));
                break;
            }
        }
        assert_eq!(p.quick().key(1), Some("3"));
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
