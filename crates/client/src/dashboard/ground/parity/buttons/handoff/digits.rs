//! PlayerEquipment.cs 269–275, 1981–1984, 3018–3051. The digit
//! is sampled before that tick's equipment update. Do not retry it on
//! the turn where the hand becomes ready.
use super::*;

mod moved;

fn exercise(press: u64, same: bool, repeat: bool) -> bool {
    let sim = Simulator::new(1).unwrap();
    let case = Handoff {
        button: Button::Primary,
        switch: 30,
        mouse_first: false,
        input: Input::Tap,
    };
    let (_, mut p) = pair(case);
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut world = empty_world();
    let sight = DropWorld::default();
    p.initialize_ground(&player, sight).unwrap();
    let mut chosen = true;
    for tick in 1..=72 {
        if tick <= 3 {
            case.panel_input(&mut p, &life, tick);
        }
        if tick == press {
            assert_eq!(p.actor.held(), Some(1));
            assert_eq!(p.actor.ready_target(&life), (tick >= 30).then_some(1));
            assert!(p.select_key(if same { Digit3 } else { Digit4 }));
        }
        // A second, real input is allowed on the first ready tick.
        if repeat && tick == 30 && press < 30 {
            if p.actor.selected() != Some(1) {
                return false;
            }
            assert_eq!(p.actor.ready_target(&life), Some(1));
            assert!(p.select_key(if same { Digit3 } else { Digit4 }));
        }
        if repeat && tick == 42 && press == 30 {
            // Reselect while the old hand is finishing its release.
            assert!(p.actor.changing);
            assert!(p.select_key(Digit3));
        }
        p.commit_item_input(tick, true, &player, sight);
        move_local(
            &mut p,
            &mut player,
            &mut life,
            &mut gestures,
            (&sim, &mut world, sight),
            tick,
            Command::default(),
        );
        let target = if tick < 3 {
            None
        } else if tick < 30 || (press < 30 && !repeat) || (repeat && press == 30 && tick >= 42) {
            Some(1)
        } else {
            (!same).then_some(2)
        };
        let held = if (3..42).contains(&tick) {
            Some(1)
        } else {
            target
        };
        chosen &= p.actor.selected() == target && p.actor.held() == held;
        assert_eq!(p.state.gameplay_revision(), 0);
        assert!(p.actor.using.is_none());
        assert_eq!(p.state.item(1).unwrap().quality, 73);
        assert_eq!(p.state.item(2).unwrap().quality, 41);
    }
    chosen
}

#[test]
fn an_assigned_digit_is_ignored_before_the_draw_and_can_be_pressed_again() {
    let mut wrong = vec![];
    for press in [28, 29, 30] {
        for same in [false, true] {
            for repeat in [false, true] {
                if !exercise(press, same, repeat) {
                    wrong.push((press, same, repeat));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

fn weapons() -> serde_json::Value {
    let weapon = |id: u16, slot: &str| {
        json!({
            "definition":{"id":id,"size":[1,1],"slot":slot},"usable":true,"equip_ticks":28,
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"height":0.18,"pivot":[0,0,0]}
        })
    };
    json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[weapon(22,"primary"),weapon(23,"secondary")],
        "loot_seed":73, "spawns":[],
        "items":[{"kind":22,"id":1,"place":{"page":0,"cell":[0,0]}},
                 {"kind":23,"id":2,"place":{"page":1,"cell":[0,0]}}],
        "shortcuts":[null,null,null,null,null,null,null,null]
    })
}

#[test]
fn the_draw_also_blocks_both_occupied_weapon_numbers() {
    use winit::keyboard::KeyCode::{Digit1, Digit2};
    let profile = weapons();
    let sim = Simulator::new(1).unwrap();
    let mut wrong = vec![];
    for (first, id) in [(Digit1, 1), (Digit2, 2)] {
        for (next, other) in [(Digit1, 1), (Digit2, 2)] {
            let (_, mut p, _) = from_ground_profile(profile.clone());
            let mut player = Player::spawn([0.; 3]);
            let mut life = Life::default();
            let mut gestures = Default::default();
            let mut world = empty_world();
            let sight = DropWorld::default();
            p.initialize_ground(&player, sight).unwrap();
            let mut early = false;
            for t in 1..=42 {
                if t == 1 {
                    assert!(p.select_key(first));
                }
                if t == 29 || t == 30 {
                    assert!(p.select_key(next));
                }
                p.commit_item_input(t, true, &player, sight);
                move_local(
                    &mut p,
                    &mut player,
                    &mut life,
                    &mut gestures,
                    (&sim, &mut world, sight),
                    t,
                    Command::default(),
                );
                if t == 28 {
                    assert!(p.actor.ready_target(&life).is_none());
                }
                if t == 29 {
                    early = p.actor.ready_target(&life) != Some(id);
                }
            }
            if early || p.actor.held() != (id != other).then_some(other) {
                wrong.push((id, other));
            }
            assert_eq!(p.state.gameplay_revision(), 0);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

// Without equipment data the legacy UI has no draw clock. Selecting
// another item is still allowed but no ready action is manufactured.
#[test]
fn the_legacy_panel_without_equip_clips_can_still_choose_another_item() {
    let mut plain = crate::dashboard::tests::panel();
    for kind in [21, 22] {
        plain.catalog.get_mut(&kind).unwrap().details.usable = true;
    }
    let mut p = Panel::new(plain.state.clone(), plain.catalog);
    assert!(p.actor.inventory.bind_slot(0, Some(1)));
    assert!(p.actor.inventory.bind_slot(1, Some(2)));
    let sim = Simulator::new(1).unwrap();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut world = empty_world();
    let sight = DropWorld::default();
    for tick in 1..=213 {
        match tick {
            1 | 201 => assert!(p.select_key(Digit3)),
            101 => assert!(p.select_key(Digit4)),
            76 | 175 => assert!(p.select_key(winit::keyboard::KeyCode::Digit1)),
            _ => {}
        }
        p.commit_item_input(tick, true, &player, sight);
        move_local(
            &mut p,
            &mut player,
            &mut life,
            &mut gestures,
            (&sim, &mut world, sight),
            tick,
            Command::default(),
        );
        let target = if (101..201).contains(&tick) { 2 } else { 1 };
        let hand = if (113..213).contains(&tick) { 2 } else { 1 };
        assert_eq!(p.selected(), Some(target), "tick {tick}");
        assert_eq!(p.held(), Some(hand), "tick {tick}");
        assert!(p.actor.holster_target().is_none());
        assert!(p.actor.ready_target(&life).is_none());
        assert!(p.actor.using.is_none());
    }
}

// PlayerDashboardInventoryUI.cs:367–373,978–989. The card closes
// even when equip() refuses a switch during a draw. Reopening the
// inventory and clicking again after readiness is a new request.
#[test]
fn the_equip_card_closes_on_an_early_click_without_scheduling_a_later_switch() {
    use super::super::super::consumables::equip_from_card;
    let sim = Simulator::new(1).unwrap();
    let case = Handoff {
        button: Button::Primary,
        switch: 30,
        mouse_first: false,
        input: Input::Tap,
    };
    let mut wrong = vec![];
    for (first, retry) in [(28, false), (29, false), (29, true), (30, false)] {
        let (_, mut p) = pair(case);
        p.layout = Layout::new([1440, 810], 1., &p.state);
        let mut player = Player::spawn([0.; 3]);
        let mut life = Life::default();
        let mut gestures = Default::default();
        let mut world = empty_world();
        let sight = DropWorld::default();
        p.initialize_ground(&player, sight).unwrap();
        for t in 1..=54 {
            if t <= 3 {
                case.panel_input(&mut p, &life, t);
            }
            let clicked = t == first || retry && t == 30;
            if clicked {
                if p.selected() != Some(1) {
                    wrong.push((first, retry, t, p.selected()));
                    break;
                }
                assert_eq!(p.actor.ready_target(&life), (t == 30).then_some(1));
                equip_from_card(&mut p, 2);
                assert_eq!(p.mode, Mode::Inventory);
            }
            p.commit_item_input(t, true, &player, sight);
            if clicked {
                assert_eq!(p.mode, Mode::Closed);
                assert!(p.context.is_none());
            }
            move_local(
                &mut p,
                &mut player,
                &mut life,
                &mut gestures,
                (&sim, &mut world, sight),
                t,
                Command::default(),
            );
            if t >= 3 {
                let allowed = retry || first == 30;
                let selected = Some(if allowed && t >= 30 { 2 } else { 1 });
                let hand = Some(if allowed && t >= 42 { 2 } else { 1 });
                if p.selected() != selected || p.held() != hand {
                    wrong.push((first, retry, t, p.selected()));
                    break;
                }
            }
            assert!(p.actor.using.is_none());
            assert_eq!(p.state.gameplay_revision(), 0);
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

// The second flask cannot be selected at 28. Holding the button into
// the last draw step can still queue the original hand at 29.
#[test]
fn an_early_digit_keeps_the_first_flask_for_the_physical_press() {
    let sim = Simulator::new(1).unwrap();
    let case = Handoff {
        button: Button::Primary,
        switch: 30,
        mouse_first: false,
        input: Input::Tap,
    };
    for up in [29, 31] {
        for mouse_first in [false, true] {
            let (_, mut p) = pair(case);
            let mut player = Player::spawn([0.; 3]);
            let mut life = Life::default();
            let mut gestures = Default::default();
            let mut world = empty_world();
            let sight = DropWorld::default();
            p.initialize_ground(&player, sight).unwrap();
            let mut starts = Vec::new();
            for t in 1..=180 {
                if t <= 3 {
                    case.panel_input(&mut p, &life, t);
                }
                if t == 28 {
                    if mouse_first {
                        p.button(Button::Primary, true, &life);
                    }
                    assert!(p.select_key(Digit4));
                    if !mouse_first {
                        p.button(Button::Primary, true, &life);
                    }
                } else if t == up {
                    p.button(Button::Primary, false, &life);
                }
                let active = p.using.is_some();
                p.commit_item_input(t, true, &player, sight);
                move_local(
                    &mut p,
                    &mut player,
                    &mut life,
                    &mut gestures,
                    (&sim, &mut world, sight),
                    t,
                    Command::default(),
                );
                if (28..=34).contains(&t) {
                    let view = gameplay(p.completed(&world, &player, &life, &gestures).unwrap());
                    assert_eq!(
                        view["buttons"].get("pending"),
                        Some(&json!((up == 31 && (29..34).contains(&t)).then_some(1))),
                        "{up} {mouse_first} {t}"
                    );
                }
                if !active && p.using.is_some() {
                    starts.push(t);
                }
                assert_eq!(p.held(), (t >= 3).then_some(1));
                let drank = up == 31 && t >= 34;
                assert_eq!(
                    p.using.as_ref().map(|u| u.id()),
                    (drank && t < 173).then_some(1),
                    "{up} {t}"
                );
                assert_eq!(p.state.gameplay_revision(), u64::from(drank));
                assert_eq!(p.state.item(2).unwrap().water, WaterKind::Salty);
                assert_eq!(
                    p.state.item(1).unwrap().water,
                    if drank {
                        WaterKind::Empty
                    } else {
                        WaterKind::Clean
                    }
                );
            }
            assert_eq!(starts, if up == 31 { vec![34] } else { vec![] });
        }
    }
}

// Placing an off-hand weapon is independent of the follow-up equip.
// Ctrl+RMB uses checkSlot, dragging to the empty slot uses equip and
// exchanging with another weapon goes through ClientEquipAfterItemDrag.
#[test]
fn the_second_weapon_moves_even_if_the_hand_cannot_draw_it_yet() {
    use std::time::{Duration, Instant};
    use winit::{
        event::MouseButton::{Left, Right},
        keyboard::KeyCode,
    };
    let sim = Simulator::new(1).unwrap();
    let mut wrong = vec![];
    for (occupied, any) in [(false, false), (true, false), (true, true)] {
        let mut profile = weapons();
        profile["items"][1]["place"] = json!({"page":2,"cell":[2,0]});
        if occupied {
            if any {
                let mut other = profile["catalog"][1].clone();
                other["definition"]["id"] = json!(24);
                other["definition"]["slot"] = json!("any");
                profile["catalog"].as_array_mut().unwrap().push(other);
            }
            profile["items"]
                .as_array_mut()
                .unwrap()
                .push(json!({"kind":if any {24}else{23},"id":3,"place":{"page":1,"cell":[0,0]}}));
        }
        for first in [1, 2] {
            if first == 2 && !occupied {
                continue;
            }
            for drag in [false, true] {
                for at in [28, 29, 30] {
                    let (_, mut p, _) = from_ground_profile(profile.clone());
                    p.layout = Layout::new([3440, 1440], 1., &p.state);
                    let mut player = Player::spawn([0.; 3]);
                    let mut life = Life::default();
                    let mut gestures = Default::default();
                    let mut world = empty_world();
                    let sight = DropWorld::default();
                    p.initialize_ground(&player, sight).unwrap();
                    let old = if first == 1 { 1 } else { 3 };
                    let next = if at == 30 || first == 2 { 2 } else { 1 };
                    let mut switched = None;
                    for t in 1..=90 {
                        if t == 1 {
                            assert!(p.select_key(if first == 1 {
                                KeyCode::Digit1
                            } else {
                                KeyCode::Digit2
                            }));
                        }
                        if t == at {
                            assert_eq!(p.actor.held(), Some(old));
                            assert_eq!(p.actor.ready_target(&life), (at == 30).then_some(old));
                            assert!(p.open_key(KeyCode::KeyG));
                            p.motion
                                .advance(Instant::now() + Duration::from_secs(1), true);
                            let r = p.layout.item(p.state.item(2).unwrap(), &p.catalog).unwrap();
                            p.cursor = Some([r.x + r.width * 0.5, r.y + r.height * 0.5]);
                            assert_eq!(p.hover(), Some(2));
                            if drag {
                                p.mouse(Left, true);
                                p.mouse(Left, false);
                                assert_eq!(p.drag.unwrap().id, 2);
                                let to = p.layout.slots()[1];
                                p.cursor = Some([to.x + 10., to.y + 10.]);
                                p.mouse(Left, true);
                                p.mouse(Left, false);
                                assert!(p.drag.is_none());
                            } else {
                                p.control = true;
                                p.mouse(Right, true);
                                p.mouse(Right, false);
                                p.control = false;
                            }
                        }
                        if t == 65 && next == 1 {
                            assert!(p.select_key(KeyCode::Digit2));
                        }
                        p.commit_item_input(t, true, &player, sight);
                        if t == at {
                            assert_eq!(p.mode, Mode::Closed);
                            assert_eq!(p.state.weapon(0).unwrap().id, 1);
                            assert_eq!(p.state.weapon(1).unwrap().id, 2);
                            assert_eq!(p.state.gameplay_revision(), 1);
                            if occupied {
                                let place = p.state.item(3).unwrap().place.unwrap();
                                assert_eq!((place.page, place.cell), (2, [2, 0]));
                            }
                        }
                        move_local(
                            &mut p,
                            &mut player,
                            &mut life,
                            &mut gestures,
                            (&sim, &mut world, sight),
                            t,
                            Command::default(),
                        );
                        if t >= at && switched.is_none() {
                            let wanted = if t < 65 { next } else { 2 };
                            if p.selected() != Some(wanted)
                                || (t == 64 || t == 90) && p.held() != Some(wanted)
                            {
                                switched = Some((t, p.selected(), p.held()));
                            }
                        }
                    }
                    if let Some(bad) = switched {
                        wrong.push((occupied, any, first, drag, at, bad));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
