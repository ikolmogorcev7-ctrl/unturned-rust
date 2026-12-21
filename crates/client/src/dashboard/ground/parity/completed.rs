//! Observe an offline step before processing a single body notification.
//! A fresh reader then consumes the same next command as the host.
use super::*;
use native_engine::{
    ground::InteractionRay,
    inventory::{actor::Control, refill::Button},
    simulation::{CompletedSeat, TurnInput},
};
use winit::keyboard::KeyCode::{Digit3, Tab};

fn gameplay(view: CompletedSeat<'_>) -> serde_json::Value {
    let mut snapshot = serde_json::to_value(view.freeze()).unwrap();
    // Only the sending host has acknowledgements and a retransmission queue.
    for field in ["cursor", "recent", "changed_id", "ack"] {
        snapshot.as_object_mut().unwrap().remove(field).unwrap();
    }
    snapshot
}

#[test]
fn completed_seat_precedes_presentation_and_resumes_the_same_next_turn() {
    check_completed(true);
    check_completed(false);
}

fn check_completed(present: bool) {
    let sim = Simulator::new(1).unwrap();
    let (rules, mut panel, mut host) = setup(7, Some(2), false);
    let mut world = empty_world();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let sight = DropWorld::default();
    let scene = Scene::default();
    assert!(panel.completed(&world, &player, &life, &gestures).is_err());
    panel.initialize_ground(&player, sight).unwrap();
    let mut resumed = panel
        .completed(&world, &player, &life, &gestures)
        .unwrap()
        .freeze()
        .restore(&rules)
        .unwrap();
    let mut starts = Vec::new();
    for tick in 1..=280 {
        let mut cmd = Command::default();
        let request = |action| {
            Some(GroundRequest {
                revision: host.snapshot().revision,
                id: 1,
                action,
            })
        };
        match tick {
            1 => {
                panel.apply(panel.state.revision(), panel.quick_transfer(1));
                cmd.ground = request(GroundAction::Drop);
            }
            8 => {
                let body = panel.ground.as_ref().unwrap().bodies.get(1).unwrap();
                let aim = (body.base - InteractionRay::eyes(&player)).normalize();
                cmd.yaw = (aim.x.atan2(-aim.z).to_degrees() * 100.).round() as i16;
                cmd.pitch = (aim.y.asin().to_degrees() * 100.).round() as i16;
                cmd.ground = request(GroundAction::Pick);
                panel.pick_at_tick(
                    panel.state.ground_item(1).unwrap(),
                    ItemView::aimed(&player, aim, false, &[], sight),
                );
            }
            9 => {
                panel.set_mode(Mode::Inventory);
                panel.context = Some((1, [0., 0.]));
                panel.key(Digit3, None, false);
                cmd.control = Some((
                    host.snapshot().revision,
                    Control::Bind {
                        index: 0,
                        item: Some(1),
                    },
                ));
            }
            10 | 24 => {
                // A direct pickup already draws the flask. Stow it, then draw
                // again after the release so the two hand transitions are real.
                if tick == 10 {
                    assert_eq!(panel.actor.selected(), Some(1));
                    panel.key(Tab, None, false);
                } else {
                    assert_eq!(panel.actor.held(), None);
                }
                assert!(panel.select_key(Digit3));
                cmd.slot = Some(2);
            }
            55 | 56 => {
                assert_eq!(panel.actor.held(), Some(1));
                assert!(panel.actor.equip_complete);
                cmd.primary = tick == 55;
                panel.button(Button::Primary, cmd.primary, &life);
            }
            210 => {
                // Same external hit between ticks, after the drink finished.
                assert!(panel.using.is_none());
                // Leave one health point. Both simulations apply the fatal bleed
                // on their own input frame 54, with a fully equipped item.
                life.damage(life.vitals().health - 1, true);
                assert!(life.alive() && life.vitals().bleeding);
                for session in [&mut host, &mut resumed] {
                    let mut image = serde_json::to_value(session.freeze()).unwrap();
                    image["life"] = serde_json::to_value(&life).unwrap();
                    *session = serde_json::from_value::<SessionSave>(image)
                        .unwrap()
                        .restore(&rules)
                        .unwrap();
                }
            }
            265 => {
                assert!(
                    Session::respawn_player(
                        &mut player,
                        &mut life,
                        &mut gestures,
                        [0.; 3],
                        sight,
                        Some(&mut panel.actor)
                    )
                    .unwrap()
                );
                cmd.respawn = true;
            }
            _ => {}
        }
        let actions = panel.turn_actions(&life, cmd.respawn);
        panel.commit_item_input(tick, actions.active(), &player, sight);
        if matches!(tick, 1 | 8) {
            assert!(panel.completed(&world, &player, &life, &gestures).is_err());
        }
        let input = TurnInput::looking(
            (f32::from(cmd.yaw) * 0.01).to_radians(),
            (f32::from(cmd.pitch) * 0.01).to_radians(),
        );
        let step = PlayerTick {
            tick,
            input: input.movement,
            ladder: input.ladder,
            direction: input.direction,
            desired: cmd.stance,
            simulator: &sim,
            world: &mut world,
            scene,
            attached: false,
        }
        .for_respawn(cmd.respawn);
        let local = panel
            .simulate_player(step, &mut player, &mut life, &mut gestures, input.yaw)
            .unwrap()
            .hands
            .unwrap();
        let event = host.step(&sim, tick, cmd, &scene).unwrap();
        let next = resumed.step(&sim, tick, cmd, &scene).unwrap();
        if event.started {
            starts.push(tick);
        }
        assert_eq!(local.action.started, event.started);
        assert_eq!(next.started, event.started);
        let state = panel.completed(&world, &player, &life, &gestures).unwrap();
        assert!(state.valid_controller(0), "controller at {tick}");
        assert!(std::ptr::eq(state.world(), &world));
        assert!(std::ptr::eq(state.player(), &player));
        assert!(std::ptr::eq(state.life(), &life));
        assert!(std::ptr::eq(state.gestures(), &gestures));
        assert!(std::ptr::eq(state.actor(), &panel.actor));
        let ground = panel.ground.as_ref().unwrap();
        assert!(std::ptr::eq(state.ground().unwrap(), &ground.bodies));
        assert_eq!(state.world().tick, tick);
        assert_eq!(state.ground().unwrap().len(), usize::from(tick < 8));
        assert_eq!(state.life().alive(), !(260..265).contains(&tick));
        if matches!(tick, 1 | 8) {
            assert_eq!(ground.render.len(), usize::from(present && tick == 8));
        }
        let expected = gameplay(host.completed());
        assert_eq!(gameplay(state), expected, "window after tick {tick}");
        assert_eq!(
            gameplay(resumed.completed()),
            expected,
            "restored after tick {tick}"
        );
        let bytes = serde_json::to_vec(&state.freeze()).unwrap();
        resumed = serde_json::from_slice::<SessionSave>(&bytes)
            .unwrap()
            .restore(&rules)
            .unwrap();
        if present {
            panel.present_bodies();
            compare(&panel, &host);
        } else {
            assert!(panel.ground.as_ref().unwrap().render.is_empty());
        }
        assert_eq!(
            gameplay(panel.completed(&world, &player, &life, &gestures).unwrap()),
            expected
        );
    }
    assert_eq!(starts, [58]);
    assert_eq!(panel.state.item(1).unwrap().water, WaterKind::Empty);
    assert_eq!(panel.quick().key(1), Some("3"));
    assert_eq!(panel.actor.held(), Some(1));
}

#[test]
fn restored_nearby_projection_preserves_the_next_pickup() {
    let sim = Simulator::new(1).unwrap();
    let (rules, mut panel, mut host) = setup(83, None, false);
    let mut world = empty_world();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let sight = DropWorld::default();
    panel.initialize_ground(&player, sight).unwrap();
    panel.set_mode(Mode::Inventory);
    let revision = panel.state.revision();
    show_nearby(&mut panel);
    assert!(panel.state.revision() > revision);
    assert_eq!(panel.state.gameplay_revision(), host.snapshot().revision);
    let view = panel.completed(&world, &player, &life, &gestures).unwrap();
    let mut loaded = view.freeze().restore(&rules).unwrap();
    assert_eq!(gameplay(view), gameplay(loaded.completed()));
    let cmd = Command {
        ground: Some(GroundRequest {
            id: 1,
            revision: host.snapshot().revision,
            action: GroundAction::Nearby,
        }),
        ..Default::default()
    };
    panel.check_action(1);
    assert!(panel.commit_item_input(1, true, &player, sight));
    let scene = Scene::default();
    for session in [&mut host, &mut loaded] {
        assert_eq!(
            session
                .step(&sim, 1, cmd, &scene)
                .unwrap()
                .pickup
                .unwrap()
                .id,
            1
        );
    }
    move_local(
        &mut panel,
        &mut player,
        &mut life,
        &mut gestures,
        (&sim, &mut world, sight),
        1,
        cmd,
    );
    assert_eq!(loaded.snapshot(), host.snapshot());
    assert_eq!(loaded.actor().state.item(1), host.actor().state.item(1));
    assert_eq!(
        gameplay(panel.completed(&world, &player, &life, &gestures).unwrap()),
        gameplay(loaded.completed())
    );
    compare(&panel, &host);
}
