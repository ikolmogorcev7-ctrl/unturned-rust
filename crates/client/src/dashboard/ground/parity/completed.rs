//! Observe an offline step before processing a single body notification.
//! A fresh reader then consumes the same next command as the host.
use super::*;
use native_engine::{
    ground::InteractionRay,
    inventory::{actor::Control, refill::Button},
    simulation::{CompletedSeat, TurnInput},
};
use winit::keyboard::KeyCode::{Digit3, Tab};

pub(super) fn gameplay(view: CompletedSeat<'_>) -> serde_json::Value {
    let mut snapshot = serde_json::to_value(view.freeze()).unwrap();
    // Only the sending host has acknowledgements and a retransmission queue.
    for field in ["cursor", "recent", "changed_id", "ack"] {
        snapshot.as_object_mut().unwrap().remove(field).unwrap();
    }
    snapshot
}

#[test]
fn completed_seat_precedes_presentation_and_resumes_the_same_next_turn() {
    for present in [true, false] {
        for input in [Switch::Resolved, Switch::Digit, Switch::Portrait] {
            check_completed(present, input);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Switch {
    // Preserve the original scripted slot change and both transitions
    // through the direct command API, independently of physical input.
    Resolved,
    Digit,
    Portrait,
}

fn check_completed(present: bool, switch: Switch) {
    let sim = Simulator::new(1).unwrap();
    let (rules, mut panel, mut host) = setup(7, Some(2), false);
    let mut world = empty_world();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut vision = crate::vision::VisionInput::new(Some(7));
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
                    ItemView::aimed(
                        &player,
                        TurnInput::looking(aim.x.atan2(-aim.z), aim.y.asin())
                            .aiming(&life, None, None, sight),
                        &[],
                        sight,
                    ),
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
                // Pickup starts the draw at 8. At 10 a physical digit is
                // premature. Only the portrait and the old resolved command
                // can interrupt it, leaving the hand empty at 24.
                if tick == 10 {
                    assert_eq!(panel.actor.equipped_target(), Some(1));
                    assert!(!panel.actor.equip_complete);
                    panel.key(Tab, None, false);
                } else {
                    assert_eq!(panel.actor.held(), (switch == Switch::Digit).then_some(1));
                }
                match (tick, switch) {
                    (10, Switch::Resolved) => {
                        use crate::dashboard::{PendingItem, item_input::Digit};
                        panel.queue_item(PendingItem::Slot(Digit::Assigned(2)));
                        cmd.slot = Some(2);
                    }
                    (10, Switch::Portrait) => {
                        let request = Control::CancelDraw(1);
                        panel.queue_control(request);
                        cmd.control = Some((host.snapshot().revision, request));
                    }
                    (_, Switch::Digit) => {
                        assert!(!panel.can_request_equip());
                        assert!(panel.select_key(Digit3));
                    }
                    _ => {
                        assert!(panel.select_key(Digit3));
                        cmd.slot = Some(2);
                    }
                }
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
        if !cmd.respawn {
            cmd.presses = Some(native_engine::simulation::Presses {
                hand: host.actor().held(),
                primary: tick == 55,
                primary_released: tick == 56,
                ..Default::default()
            });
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
            lean: None,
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
            .simulate_player(
                step,
                &mut player,
                &mut life,
                &mut gestures,
                input.yaw,
                &mut vision,
            )
            .unwrap()
            .hands
            .unwrap();
        let event = host.step(&sim, tick, cmd, &scene).unwrap();
        let next = resumed.step(&sim, tick, cmd, &scene).unwrap();
        if event.started {
            starts.push(tick);
        }
        assert_eq!(local.action.started, event.started);
        if (10..=24).contains(&tick) {
            let retained = switch == Switch::Digit;
            assert_eq!(
                panel.selected(),
                (retained || tick == 24).then_some(1),
                "{switch:?} at {tick}"
            );
            assert_eq!(
                panel.held(),
                (retained || tick < 22 || tick == 24).then_some(1),
                "{switch:?} at {tick}"
            );
        }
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
            panel.present_bodies().unwrap();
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

fn idle<'a>(simulator: &'a Simulator, world: &'a mut World) -> PlayerTick<'a> {
    PlayerTick {
        lean: None,
        tick: world.tick + 1,
        input: Default::default(),
        ladder: Default::default(),
        desired: native_engine::PlayerStance::Stand,
        direction: -Vec3::Z,
        simulator,
        world,
        scene: Scene::default(),
        attached: false,
    }
}

#[test]
fn stationary_nearby_follows_falling_body_without_presentation() {
    let sim = Simulator::new(1).unwrap();
    let mut outcomes = Vec::new();
    for present in [true, false] {
        let (_, mut p, mut host) = setup_with_height(7, None, false, 7.);
        let mut world = empty_world();
        let mut player = Player::spawn([0.; 3]);
        let mut life = Life::default();
        let mut gestures = Default::default();
        let mut vision = crate::vision::VisionInput::new(Some(7));
        let sight = DropWorld::default();
        p.initialize_ground(&player, sight).unwrap();
        p.set_mode(Mode::Inventory);
        let eyes = InteractionRay::eyes(&player);
        show_nearby(&mut p);
        assert!(p.state.item(1).is_none());
        let mut first = None;
        for tick in 1..=120 {
            p.simulate_player(
                idle(&sim, &mut world),
                &mut player,
                &mut life,
                &mut gestures,
                0.,
                &mut vision,
            )
            .unwrap();
            host.step(&sim, tick, Command::default(), &Scene::default())
                .unwrap();
            if present {
                p.present_bodies().unwrap();
            }
            assert_eq!(InteractionRay::eyes(&player), eyes);
            show_nearby(&mut p);
            let b = p.ground.as_ref().unwrap().bodies.get(1).unwrap();
            let reachable = b.nearby(eyes, |a, b| sight.visible(a, b));
            if reachable && first.is_none() {
                first = Some(tick);
            }
            assert_eq!(
                p.state.item(1).is_some(),
                reachable,
                "tick {tick}, present={present}"
            );
        }
        let revision = host.snapshot().revision;
        p.check_action(1);
        assert!(p.commit_item_input(121, true, &player, sight));
        let cmd = Command {
            ground: Some(GroundRequest {
                revision,
                id: 1,
                action: GroundAction::Nearby,
            }),
            ..Default::default()
        };
        let pickup = host
            .step(&sim, 121, cmd, &Scene::default())
            .unwrap()
            .pickup
            .unwrap();
        p.simulate_player(
            idle(&sim, &mut world),
            &mut player,
            &mut life,
            &mut gestures,
            0.,
            &mut vision,
        )
        .unwrap();
        if present {
            p.present_bodies().unwrap();
        }
        assert_eq!(pickup.id, 1);
        assert_eq!(p.state.item(1), host.actor().state.item(1));
        assert!(p.ground.as_ref().unwrap().bodies.is_empty());
        outcomes.push((first.unwrap(), p.state.item(1), p.state.gameplay_revision()));
    }
    assert_eq!(outcomes[0], outcomes[1]);
}

#[test]
fn resume_presentation_after_a_missed_drop_and_pickup() {
    let sim = Simulator::new(1).unwrap();
    let (_, mut p, mut host) = setup(7, Some(2), false);
    let mut world = empty_world();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut vision = crate::vision::VisionInput::new(Some(7));
    let sight = DropWorld::default();
    p.initialize_ground(&player, sight).unwrap();
    // Skip the initial drop, a pickup followed by an idle tick, and a
    // pickup immediately followed by a fresh drop on the next shown tick.
    for tick in 1..=8 {
        let mut cmd = Command::default();
        if matches!(tick, 1 | 4 | 6..=8) {
            p.set_mode(Mode::Inventory);
            show_nearby(&mut p);
            let action = if matches!(tick, 1 | 6 | 8) {
                p.apply(p.state.revision(), p.quick_transfer(1));
                GroundAction::Drop
            } else {
                p.check_action(1);
                GroundAction::Nearby
            };
            assert!(p.commit_item_input(tick, true, &player, sight));
            cmd.ground = Some(GroundRequest {
                revision: host.snapshot().revision,
                id: 1,
                action,
            });
        }
        let event = host.step(&sim, tick, cmd, &Scene::default()).unwrap();
        p.simulate_player(
            idle(&sim, &mut world),
            &mut player,
            &mut life,
            &mut gestures,
            0.,
            &mut vision,
        )
        .unwrap();
        if !matches!(tick, 1 | 4 | 7) {
            p.present_bodies().unwrap();
            compare(&p, &host);
            if tick == 5 {
                let ground = p.ground.as_ref().unwrap();
                assert!(ground.render.is_empty() && ground.slots.is_empty());
            }
        }
        let cue = event.pickup.map(|pickup| pickup.anchor).or_else(|| {
            matches!(tick, 6 | 8).then(|| p.ground.as_ref().unwrap().bodies.get(1).unwrap().anchor)
        });
        let expected: Vec<_> = cue
            .into_iter()
            .map(|anchor| ItemEvent {
                kind: 22,
                cue: Cue::World(anchor),
            })
            .collect();
        assert_eq!(
            std::mem::take(&mut p.sounds.events),
            expected,
            "tick {tick}"
        );
        if tick == 8 {
            p.present_bodies().unwrap();
            assert!(p.sounds.events.is_empty());
            compare(&p, &host);
        }
    }
}

#[test]
fn committed_buttons_include_expired_vision_before_release_and_reload() {
    use crate::vision::VisionInput;
    use native_engine::life::Consumable;
    let sim = Simulator::new(1).unwrap();
    let (rules, mut p, _) = setup(7, Some(2), false);
    let mut world = empty_world();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let sight = DropWorld::default();
    p.initialize_ground(&player, sight).unwrap();
    life.consume(
        Consumable {
            vision: 1,
            ..Default::default()
        },
        100,
    );
    let mut vision = (0..100)
        .find_map(|seed| {
            let mut v = VisionInput::new(Some(seed));
            v.update(life.vision()).then_some(v)
        })
        .unwrap();
    let mut resumed: Option<Session> = None;
    let mut starts = Vec::new();
    let mut same_at_expiry = false;
    for tick in 1..=240 {
        match tick {
            1 => {
                p.set_mode(Mode::Inventory);
                p.context = Some((1, [0., 0.]));
                p.key(Digit3, None, false);
            }
            2 => {
                p.key(Tab, None, false);
                assert!(p.mode == Mode::Closed && p.select_key(Digit3));
            }
            63 | 64 => {
                assert_eq!(vision.controls.swap, tick == 63);
                assert_eq!(p.use_target(&life), Some(1));
                let button = if vision.controls.swap {
                    Button::Secondary
                } else {
                    Button::Primary
                };
                p.button(button, tick == 63, &life);
            }
            _ => {}
        }
        p.commit_item_input(tick, true, &player, sight);
        let step = p
            .simulate_player(
                idle(&sim, &mut world),
                &mut player,
                &mut life,
                &mut gestures,
                0.,
                &mut vision,
            )
            .unwrap();
        let state = p
            .completed(&world, &player, &life, &gestures)
            .unwrap()
            .freeze();
        p.present_bodies().unwrap();
        let started = step.hands.unwrap().action.started;
        if let Some(reader) = resumed.as_mut() {
            let input = Command {
                presses: Some(native_engine::simulation::Presses {
                    hand: reader.actor().held(),
                    primary_released: tick == 64,
                    ..Default::default()
                }),
                ..Command::default()
            };
            let event = reader.step(&sim, tick, input, &Scene::default()).unwrap();
            assert_eq!(
                gameplay(p.completed(&world, &player, &life, &gestures).unwrap()),
                gameplay(reader.completed()),
                "tick {tick}"
            );
            if started || event.started {
                starts.push((tick, started, event.started));
            }
        }
        if tick == 63 {
            assert_eq!(life.vision().remaining, 0);
            let past = serde_json::to_value(&state).unwrap();
            let now = serde_json::to_value(
                p.completed(&world, &player, &life, &gestures)
                    .unwrap()
                    .freeze(),
            )
            .unwrap();
            same_at_expiry = past == now;
            let bytes = serde_json::to_vec(&state).unwrap();
            resumed = Some(
                serde_json::from_slice::<SessionSave>(&bytes)
                    .unwrap()
                    .restore(&rules)
                    .unwrap(),
            );
        }
    }
    assert!(p.using.is_none());
    let item = p.state.item(1).unwrap();
    let other = resumed.unwrap().actor().state.item(1).unwrap();
    assert_eq!(
        (same_at_expiry, starts, item.water, other.water),
        (
            true,
            vec![(68, true, true)],
            WaterKind::Empty,
            WaterKind::Empty
        )
    );
}
