//! Exercise key events and drag requests against an independent host.
use super::*;
use native_engine::{inventory::actor::Control, simulation::BindingAck};
use winit::keyboard::KeyCode::Digit3;

#[test]
fn shortcuts_drag_and_ground_share_the_tick_and_reject_the_same_targets() {
    check_carried(0);
    check_carried(137);
}

fn check_carried(epoch: u64) {
    let sim = Simulator::new(1).unwrap();
    let (sc, mut p, _) = setup(7, Some(2), false);
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut local_world = empty_world();
    local_world.tick = epoch;
    let mut host = Session::new(local_world.clone(), &sc).unwrap();
    let world = DropWorld::default();
    p.initialize_ground(&player, world).unwrap();
    let bind = |item| Control::Bind { index: 0, item };
    let mut ack = None;
    let place = Place {
        page: 2,
        cell: [2, 0],
        turn: 0,
    };
    for tick in 1..=35 {
        let rev = host.snapshot().revision;
        let mut cmd = Command::default();
        let before = (p.selected(), p.quick().key(1), p.state.revision());
        match tick {
            1 | 5 | 6 | 8 | 11 => {
                let item = match tick {
                    5 => Some(999),
                    11 => None,
                    _ => Some(1),
                };
                p.set_mode(Mode::Inventory);
                if tick == 8 {
                    assert_eq!(p.state.item(1).unwrap().place.unwrap().page, 8);
                    assert_eq!(
                        host.actor()
                            .state
                            .ground_item(1)
                            .unwrap()
                            .place
                            .unwrap()
                            .page,
                        8
                    );
                }
                p.context = item.map(|id| (id, [0., 0.]));
                p.key(Digit3, None, false);
                cmd.control = Some((rev, bind(item)));
                if tick == 1 {
                    // A second, conflicting selection cannot run ahead of Bind.
                    assert!(p.select_key(Digit3));
                }
            }
            2 => {
                p.set_mode(Mode::Closed);
                assert!(p.select_key(Digit3));
                cmd.slot = Some(2);
                p.queue_control(bind(None));
            }
            3 => {
                p.set_mode(Mode::Inventory);
                let action = Action::Move(1, place);
                p.commit_drag(Edit {
                    revision: p.state.revision(),
                    action,
                });
                cmd.inventory = Some(Edit {
                    revision: rev,
                    action,
                });
                p.queue_control(bind(Some(1)));
            }
            4 => {
                let old = rev.checked_sub(1).unwrap();
                p.queue_item(PendingItem::Control(old, bind(Some(1))));
                cmd.control = Some((old, bind(Some(1))));
            }
            7 | 9 => {
                let action = if tick == 7 {
                    GroundAction::Drop
                } else {
                    GroundAction::Nearby
                };
                p.apply(p.state.revision(), p.quick_transfer(1));
                cmd.ground = Some(GroundRequest {
                    revision: rev,
                    id: 1,
                    action,
                });
            }
            _ => {}
        }
        assert_eq!((p.selected(), p.quick().key(1), p.state.revision()), before);
        let claimed = p.commit_item_input(epoch + tick, life.alive(), &player, world);
        assert_eq!(claimed, tick <= 9 || tick == 11);
        let events = host
            .step(&sim, epoch + tick, cmd, &Scene::default())
            .unwrap();
        if let Some((_, Control::Bind { item, .. })) = cmd.control {
            let why = match tick {
                4 => Some(Reject::Stale),
                5 => Some(Reject::UnknownItem),
                8 => Some(Reject::InvalidData),
                _ => None,
            };
            ack = Some(BindingAck(epoch + tick, 0, item, why));
            assert_eq!(events.binding, ack);
            if let Some(error) = why {
                assert_eq!(
                    p.overlay_message(false),
                    Some(match error {
                        Reject::Stale => "Inventory changed. Try again.",
                        Reject::UnknownItem => "Item no longer available",
                        _ => "Cannot bind this item",
                    })
                );
            }
            assert_eq!(p.context.is_some(), matches!(tick, 5 | 8));
        }
        move_local(
            &mut p,
            &mut player,
            &mut life,
            &mut gestures,
            (&sim, &mut local_world, world),
            epoch + tick,
            cmd,
        );
        let eyes = Vec3::from_array(player.position) + Vec3::Y * player.eye_height();
        p.project_nearby(eyes, |a, b| world.visible(a, b)).unwrap();
        if matches!(tick, 4 | 7 | 9) {
            let bytes = serde_json::to_vec(&host.freeze()).unwrap();
            host = serde_json::from_slice::<SessionSave>(&bytes)
                .unwrap()
                .restore(&sc)
                .unwrap();
        }
        compare(&p, &host);
        assert!(p.quick().iter().eq(host.actor().quick().iter()));
        assert_eq!(host.snapshot().binding, ack);
        assert_eq!(p.actor.last_binding(), ack);
        assert_eq!(std::mem::take(&mut p.pickup_gesture), tick == 9);
        if tick == 2 {
            assert_eq!(p.selected(), Some(1));
            assert_ne!(p.state.item(1).unwrap().place, Some(place));
        } else if tick == 3 {
            assert_eq!(p.state.item(1).unwrap().place, Some(place));
            assert_eq!(p.quick().key(1), None);
        }
    }
    p.context = Some((1, [0., 0.]));
    p.key(Digit3, None, false);
    assert!(!p.commit_item_input(epoch + 36, false, &player, world));
    assert_eq!(
        p.actor.last_binding(),
        Some(BindingAck(
            epoch + 36,
            0,
            Some(1),
            Some(Reject::InvalidData)
        ))
    );
    assert_eq!(p.quick().key(1), None);
    assert!(!p.commit_item_input(epoch + 37, true, &player, world));
}

#[test]
fn projected_map_item_and_unprojected_host_agree_on_binding_rejection() {
    let sim = Simulator::new(1).unwrap();
    let (_, mut p, mut host) = setup(7, None, false);
    let player = Player::spawn([0.; 3]);
    let world = DropWorld::default();
    p.initialize_ground(&player, world).unwrap();
    p.set_mode(Mode::Inventory);
    show_nearby(&mut p);
    assert!(p.state.item(1).is_some());
    assert!(host.actor().state.item(1).is_none());
    assert!(host.actor().state.ground_item(1).is_some());
    p.context = Some((1, [0., 0.]));
    p.key(Digit3, None, false);
    let rev = host.snapshot().revision;
    assert!(p.commit_item_input(1, true, &player, world));
    let event = host
        .step(
            &sim,
            1,
            Command {
                control: Some((
                    rev,
                    Control::Bind {
                        index: 0,
                        item: Some(1),
                    },
                )),
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
    assert_eq!(
        event.binding,
        Some(BindingAck(1, 0, Some(1), Some(Reject::InvalidData)))
    );
    assert_eq!(p.actor.last_binding(), event.binding);
    assert_eq!(p.overlay_message(false), Some("Cannot bind this item"));
    assert_eq!(p.state.gameplay_revision(), rev);
    assert_eq!(p.quick().key(1), None);
    assert_eq!(host.actor().quick().key(1), None);
    assert!(p.ground.as_ref().unwrap().bodies.get(1).is_some());
}

#[test]
fn drag_precedes_slot_even_when_keys_arrive_first_or_the_move_fails() {
    let sim = Simulator::new(1).unwrap();
    let world = DropWorld::default();
    for keys_first in [false, true] {
        for invalid in [false, true] {
            let (_, mut p, mut host) = setup(7, Some(2), false);
            let mut player = Player::spawn([0.; 3]);
            let mut life = Life::default();
            let mut gestures = Default::default();
            let mut local_world = empty_world();
            p.initialize_ground(&player, world).unwrap();
            for tick in 1..=3 {
                let mut cmd = Command::default();
                if tick == 1 {
                    p.set_mode(Mode::Inventory);
                    p.context = Some((1, [0., 0.]));
                    p.key(Digit3, None, false);
                    cmd.control = Some((
                        0,
                        Control::Bind {
                            index: 0,
                            item: Some(1),
                        },
                    ));
                } else if tick == 2 {
                    let edit = Edit {
                        revision: 0,
                        action: Action::Move(
                            1,
                            Place {
                                page: 2,
                                cell: [if invalid { 10 } else { 2 }, 0],
                                turn: 0,
                            },
                        ),
                    };
                    if keys_first {
                        p.set_mode(Mode::Closed);
                        assert!(p.select_key(Digit3));
                        p.set_mode(Mode::Inventory);
                    }
                    p.commit_drag(edit);
                    if !keys_first {
                        p.set_mode(Mode::Closed);
                        assert!(p.select_key(Digit3));
                    }
                    cmd.inventory = Some(edit);
                    cmd.slot = Some(2);
                    assert!(cmd.valid());
                    assert!(p.selected().is_none());
                    assert_eq!(p.quick().key(1), Some("3"));
                }
                assert_eq!(p.commit_item_input(tick, true, &player, world), tick <= 2);
                let result = host.step(&sim, tick, cmd, &Scene::default()).unwrap();
                if tick == 2 {
                    let status = result.inventory.unwrap();
                    assert_eq!(status.is_err(), invalid);
                    assert_eq!(p.notice, status.err().map(reason));
                    assert_eq!(p.selected(), invalid.then_some(1));
                    assert_eq!(p.quick().key(1), invalid.then_some("3"));
                }
                move_local(
                    &mut p,
                    &mut player,
                    &mut life,
                    &mut gestures,
                    (&sim, &mut local_world, world),
                    tick,
                    cmd,
                );
                compare(&p, &host);
                assert!(p.quick().iter().eq(host.actor().quick().iter()));
            }
        }
    }
}

#[test]
fn deferred_equip_preserves_chat_typed_after_the_request() {
    let (_, mut p, _) = setup(7, Some(2), false);
    p.set_mode(Mode::Inventory);
    p.check_action(1);
    p.key(winit::keyboard::KeyCode::Enter, None, false);
    p.key(winit::keyboard::KeyCode::KeyX, Some("x"), false);
    assert_eq!(p.chat.text, "x");
    assert!(p.commit_item_input(1, true, &Player::spawn([0.; 3]), Default::default()));
    assert_eq!(p.selected(), Some(1));
    assert_eq!(p.mode, Mode::Chat);
    assert_eq!(p.chat.text, "x");
}

fn open_card(p: &mut Panel) {
    use winit::event::MouseButton::Right;
    p.layout = Layout::new([3440, 1440], 1., &p.state);
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(1), true);
    show_nearby(p);
    let b = p.layout.item(p.state.item(1).unwrap(), &p.catalog).unwrap();
    p.cursor = Some([b.x + 10., b.y + 10.]);
    p.mouse(Right, true);
    p.mouse(Right, false);
    assert_eq!(p.context.unwrap().0, 1);
}

#[test]
fn rejected_binding_remains_visible_over_card_until_timeout_or_success() {
    for retry in [false, true] {
        let (_, mut p, _) = setup(7, None, false);
        let player = Player::spawn([0.; 3]);
        let world = DropWorld::default();
        p.initialize_ground(&player, world).unwrap();
        open_card(&mut p);
        p.key(Digit3, None, false);
        p.commit_item_input(1, true, &player, world);
        p.prepare_overlay(Instant::now());
        assert_eq!(p.context.unwrap().0, 1);
        assert!(p.quick().key(1).is_none());
        assert!(p.ground.as_ref().unwrap().bodies.get(1).is_some());
        let expiry = p.message.as_ref().expect("error above the card").until;
        p.cursor = Some([55., 100.]);
        p.notice = None;
        p.prepare_overlay(expiry - Duration::from_millis(1));
        assert_eq!(p.overlay_message(false), Some("Cannot bind this item"));
        if retry {
            p.check_action(1);
            p.commit_item_input(2, true, &player, world);
            assert!(p.ground.as_ref().unwrap().bodies.get(1).is_none());
            open_card(&mut p);
            p.key(Digit3, None, false);
            p.commit_item_input(3, true, &player, world);
            assert_eq!(p.quick().key(1), Some("3"));
            assert!(p.context.is_none());
        } else {
            p.prepare_overlay(expiry);
        }
        assert!(p.message.is_none());
    }
}

#[test]
fn deferred_equip_closes_only_its_original_screen() {
    use winit::keyboard::KeyCode::*;
    for (key, page) in [
        (None, 0),
        (Some(KeyY), 1),
        (Some(KeyU), 2),
        (Some(KeyM), 3),
        (Some(Tab), 0),
    ] {
        let (_, mut p, _) = setup(7, Some(2), false);
        p.set_mode(Mode::Inventory);
        p.check_action(1);
        if let Some(k) = key {
            p.key(k, None, false);
            if k == Tab {
                assert!(p.open_key(Tab));
            }
        }
        p.test_tick();
        p.test_tick();
        assert_eq!(p.selected(), Some(1));
        assert_eq!(
            p.mode,
            if key.is_some() {
                Mode::Inventory
            } else {
                Mode::Closed
            },
            "{key:?}"
        );
        assert_eq!(p.motion.selected, page);
    }
}

#[test]
fn binding_receipt_preserves_a_reopened_card_for_the_same_item() {
    let (_, mut p, _) = setup(7, Some(2), false);
    open_card(&mut p);
    p.key(Digit3, None, false);
    p.key(winit::keyboard::KeyCode::Escape, None, false);
    assert!(p.context.is_none());
    open_card(&mut p);
    p.test_tick();
    assert_eq!(p.quick().key(1), Some("3"));
    assert_eq!(p.context.unwrap().0, 1);
}

#[test]
fn two_rejected_keys_share_one_message_but_do_not_hide_the_next_failure() {
    let (_, mut p, _) = setup(7, None, false);
    let player = Player::spawn([0.; 3]);
    let world = DropWorld::default();
    p.initialize_ground(&player, world).unwrap();
    open_card(&mut p);
    p.key(Digit3, None, false);
    p.key(winit::keyboard::KeyCode::Digit4, None, false);
    p.commit_item_input(1, true, &player, world);
    p.prepare_overlay(Instant::now());
    assert_eq!(
        p.actor.last_binding(),
        Some(BindingAck(1, 0, Some(1), Some(Reject::InvalidData)))
    );
    assert_eq!(
        p.overlay_message(false),
        Some("Cannot bind this item. Second action skipped")
    );
    assert!(!p.commit_item_input(2, true, &player, world));
    assert!(p.quick().key(1).is_none());
    assert!(p.ground.as_ref().unwrap().bodies.get(1).is_some());
}

#[test]
fn a_new_inventory_error_replaces_the_previous_ticks_conflict() {
    let (_, mut p, _) = setup(7, Some(2), false);
    p.select_key(Digit3);
    p.select_key(winit::keyboard::KeyCode::Digit4);
    p.test_tick();
    p.prepare_overlay(Instant::now());
    assert_eq!(
        p.overlay_message(false),
        Some("Another item action is pending")
    );
    p.test_tick();
    p.missing_space(Instant::now());
    p.prepare_overlay(Instant::now());
    assert_eq!(p.overlay_message(false), Some("Missing Space"));
}

#[test]
fn unknown_activation_returns_the_same_rejection_in_grid_and_control() {
    let (_, mut p, mut host) = setup(7, Some(2), false);
    let sim = Simulator::new(1).unwrap();
    let before = p.state.clone();
    p.check_action(999);
    p.test_tick();
    let event = host
        .step(
            &sim,
            1,
            Command {
                control: Some((host.snapshot().revision, Control::Activate(999))),
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
    assert_eq!(event.inventory.unwrap().unwrap_err(), Reject::UnknownItem);
    assert_eq!(p.notice, Some(reason(Reject::UnknownItem)));
    assert_eq!(before, p.state);
    assert_eq!(before, host.actor().state);
}
