//! Actual Panel request and a separate session for both camera modes.
use super::*;

#[test]
fn aimed_release_and_host_recast_before_awarding_an_item() {
    use native_engine::ladder::LadderVolume;
    let sim = Simulator::new(1).unwrap();
    let world = DropWorld::default();
    use native_engine::{
        camera::Shoulder::{Left, Right},
        simulation::TurnInput,
    };
    let y = Player::spawn([0.; 3]).eye_height() - 0.75;
    // Keep the entire eyes-only matrix, then exercise the selected shoulder
    // and both first-person leans. Positions do not come from the ray code.
    for (historical, third_person, shoulder, lean, x, height) in [
        (true, false, None, None, 0., y),
        (true, true, None, None, 0., y),
        (false, false, None, None, 0., y),
        (false, true, None, None, 0.928, 1.13),
        (false, true, Some(Left), None, -0.928, 1.13),
        (false, true, Some(Right), Some(Left), 0.928, 1.13),
        (false, false, None, Some(Left), -0.598535, 0.894462),
        (false, false, None, Some(Right), 0.598535, 0.894462),
    ] {
        for (z, action, accepted) in [
            (-1., GroundAction::Pick, false),
            (-3., GroundAction::Pick, true),
            (-1., GroundAction::Nearby, true),
        ] {
            let (scenario, mut panel, mut host) = setup_at(83, None, false, [x, height, -2.]);
            let mut player = Player::spawn([0.; 3]);
            let ladders = [LadderVolume::new(
                [x, 2., z],
                [x, 2., z],
                [0.575, 0.075, 2.],
                [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
            )
            .unwrap()];
            let scene = Scene {
                ladders: &ladders,
                ..Default::default()
            };
            panel.initialize_ground(&player, world).unwrap();
            let revision = panel.state.gameplay_revision();
            let cmd = Command {
                third_person,
                shoulder,
                lean,
                ground: Some(GroundRequest {
                    revision,
                    id: 1,
                    action,
                }),
                ..Default::default()
            };
            let item = panel.state.ground_item(1).unwrap();
            if action == GroundAction::Pick {
                // The old eyes-only cases are within both ranges. Give the
                // panel an on-axis view; only journal replay can opt into
                // the historical six-metre ray from the player's eyes.
                let side = (!historical && third_person).then_some(shoulder.unwrap_or_default());
                let controls =
                    TurnInput::looking(0., 0.).aiming(&Life::default(), side, lean, world);
                panel.pick_at_tick(item, ItemView::aimed(&player, controls, &ladders, world));
            } else {
                panel.set_mode(Mode::Inventory);
                show_nearby(&mut panel);
                panel.check_action(item.id);
                assert!(panel.commit_item_input(1, true, &player, world));
            }
            let event = if historical {
                host.replay_journal_v2(&sim, 1, cmd, &scene)
            } else {
                host.step(&sim, 1, cmd, &scene)
            }
            .unwrap();
            let result = event.inventory.unwrap();
            if accepted {
                assert!(result.unwrap().picked_up);
                assert_eq!(panel.notice, None);
            } else {
                assert!(matches!(result, Err(Reject::InvalidData)));
                assert_eq!(panel.notice, Some(reason(Reject::InvalidData)));
            }
            panel
                .advance_player(
                    PlayerTick {
                        lean,
                        tick: 1,
                        input: Default::default(),
                        desired: cmd.stance,
                        ladder: LadderInput {
                            view_forward: [0., -1.],
                            forward: 0.,
                        },
                        direction: Vec3::NEG_Z,
                        world: &mut empty_world(),
                        simulator: &sim,
                        scene,
                        attached: false,
                    },
                    &mut player,
                    &mut Life::default(),
                    &mut Default::default(),
                    0.,
                )
                .unwrap();
            assert_eq!(player.position, host.snapshot().position);
            assert_eq!(event.pickup.is_some(), accepted);
            assert_eq!(panel.pickup_gesture, accepted);
            assert_eq!(panel.sounds.events.len(), usize::from(accepted));
            assert_eq!(
                panel.state.gameplay_revision(),
                revision + u64::from(accepted)
            );
            assert_eq!(panel.state.ground_item(1).is_none(), accepted);
            compare(&panel, &host);
            let bytes = serde_json::to_vec(&host.freeze()).unwrap();
            let restored = serde_json::from_slice::<SessionSave>(&bytes)
                .unwrap()
                .restore(&scenario)
                .unwrap();
            compare(&panel, &restored);
        }
    }
}

#[test]
fn nearby_view_is_not_a_pick_ray() {
    let (_, mut panel, _) = setup(83, None, false);
    let player = Player::spawn([0.; 3]);
    let world = DropWorld::default();
    panel.initialize_ground(&player, world).unwrap();
    let item = panel.state.ground_item(1).unwrap();
    let revision = panel.state.gameplay_revision();
    panel.pick_at_tick(item, ItemView::nearby(&player, world));
    assert_eq!(panel.notice, Some(reason(Reject::InvalidData)));
    assert_eq!(panel.state.gameplay_revision(), revision);
    assert_eq!(panel.state.ground_item(1), Some(item));
    assert!(panel.ground.as_ref().unwrap().bodies.get(1).is_some());
    assert!(panel.sounds.events.is_empty() && !panel.pickup_gesture);
}
