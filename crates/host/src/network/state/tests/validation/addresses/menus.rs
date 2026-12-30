use super::*;

#[test]
fn an_unrelated_binding_must_check_the_address_each_menu_remembered() {
    let src = bag_source();
    let sim = Simulator::new(1).unwrap();
    let mut incorrect = Vec::new();
    for seat in 0..2 {
        for cadence in [Cadence::Every, Cadence::SkipDraw, Cadence::SkipWire] {
            for destination in [2, 3] {
                let mut r = room(&src, 60);
                let mut a = Peer::join(&mut r, &src, seat);
                a.sync(&mut r);
                let (_, left, _, _, right, rev) = route_keys(&a, First::Clear, false);
                let mut screens = [Display::default(), Display::default()];
                for screen in &mut screens {
                    assert_eq!(screen.show(&a, false), [Some(left), None]);
                }
                a.play(&mut r, carry(rev, Action::Transfer(left, 3)));
                r.step(&sim).unwrap();
                a.sync(&mut r);
                let state = a.m.local().unwrap().actor();
                assert_eq!(state.state.item(left).unwrap().place, Some(place_on(3, 0)));
                assert_eq!(state.quick().iter().nth(2), Some(Some(left)));
                for (i, screen) in screens.iter_mut().enumerate() {
                    assert_eq!(screen.show(&a, i == 1), [Some(left), None]);
                    assert_eq!(screen.keys.get(0).unwrap().page, 2 + i as u8);
                }
                for (tick, cmd) in (2..=4).zip([
                    carry(rev + 1, Action::Move(left, place_on(3, 1))),
                    carry(rev + 2, Action::Move(left, place_on(destination, 0))),
                    bind_key(rev + 3, 1, Some(right)),
                ]) {
                    a.play(&mut r, cmd);
                    r.step(&sim).unwrap();
                    if tick == 4 || cadence != Cadence::SkipWire {
                        a.sync(&mut r);
                    }
                    if tick < 4 && cadence == Cadence::Every {
                        for screen in &mut screens {
                            screen.show(&a, false);
                        }
                    }
                }
                let state = a.m.local().unwrap().actor();
                assert_eq!(
                    state.state.item(left).unwrap().place,
                    Some(place_on(destination, 0))
                );
                assert_eq!(state.quick().iter().nth(2), Some(None));
                for (i, screen) in screens.iter_mut().enumerate() {
                    let page = 2 + i as u8;
                    let wanted = if page == destination {
                        Some(left)
                    } else {
                        None
                    };
                    let got = screen.show(&a, false);
                    let actual = screen
                        .keys
                        .get(0)
                        .and_then(|cell| cell.occupant(state))
                        .map(|item| item.id);
                    if got != [wanted, Some(right)]
                        || actual != wanted
                        || screen.keys.get(0).map(|a| a.page) != wanted.map(|_| page)
                    {
                        incorrect.push((seat, cadence, destination, page, got, screen.keys.get(0)));
                    }
                }
            }
        }
    }
    assert!(incorrect.is_empty(), "wrong menu histories {incorrect:?}");
}

#[test]
fn a_new_occupant_does_not_revive_a_cell_cleared_between_two_views() {
    let src = bag_source();
    let sim = Simulator::new(1).unwrap();
    // Two displays of the same delivered stream can have different Tab
    // histories. An extra successful binding with the cell empty erases
    // only the remembered address which just vanished.
    for seat in 0..2 {
        for interim in [true, false] {
            for cadence in [Cadence::Every, Cadence::SkipDraw, Cadence::SkipWire] {
                for tab in [false, true] {
                    let mut r = room(&src, 60);
                    let mut a = Peer::join(&mut r, &src, seat);
                    a.sync(&mut r);
                    let (_, left, _, _, right, rev) = route_keys(&a, First::Clear, false);
                    let (_, _, _, _, third, _) = route_keys(&a, First::Reassign, true);
                    let mut screen = Display::default();
                    screen.show(&a, false);
                    a.play(&mut r, carry(rev, Action::Transfer(left, 3)));
                    r.step(&sim).unwrap();
                    a.sync(&mut r);
                    assert_eq!(screen.show(&a, tab), [Some(left), None]);
                    let (empty, occupied) = if tab { (3, 2) } else { (2, 3) };
                    for (tick, cmd) in (2..=6).zip([
                        carry(rev + 1, Action::Move(left, place_on(3, 1))),
                        carry(rev + 2, Action::Move(left, place_on(occupied, 0))),
                        if interim {
                            bind_key(rev + 3, 1, Some(right))
                        } else {
                            neutral()
                        },
                        carry(rev + 3, Action::Move(third, place_on(empty, 0))),
                        bind_key(rev + 4, 1, Some(right)),
                    ]) {
                        a.play(&mut r, cmd);
                        r.step(&sim).unwrap();
                        if tick == 6 || cadence != Cadence::SkipWire {
                            a.sync(&mut r);
                        }
                        if tick < 6 && cadence == Cadence::Every {
                            screen.show(&a, false);
                        }
                    }
                    let target = (!interim).then_some(third);
                    assert_eq!(
                        screen.show(&a, false),
                        [target, Some(right)],
                        "seat {seat} tab {tab} {cadence:?} interim {interim}"
                    );
                    let key = screen.keys.get(0);
                    let actor = a.m.local().unwrap().actor();
                    assert_eq!(actor.quick().iter().nth(2), Some(None));
                    assert_eq!(
                        actor.state.item(third).unwrap().place,
                        Some(place_on(empty, 0))
                    );
                    let active = key.and_then(|k| k.occupant(actor)).map(|it| it.id);
                    assert_eq!(active, target);
                    // The same lookup used for the HUD drives a real control only
                    // when the remembered address survives.
                    let cmd = active.map_or_else(neutral, |id| Command {
                        control: Some((rev + 4, Control::Activate(id))),
                        ..neutral()
                    });
                    a.play(&mut r, cmd);
                    r.step(&sim).unwrap();
                    a.sync(&mut r);
                    assert_eq!(a.m.local().unwrap().actor().selected(), target);
                }
            }
        }
    }
}

#[test]
fn an_unseen_assignment_and_a_later_partial_filter_compose_between_displays() {
    let src = bag_source();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&src, 60);
        let mut a = Peer::join(&mut r, &src, seat);
        a.sync(&mut r);
        let (_, _, b, _, c, rev) = route_keys(&a, First::Reassign, true);
        let mut screens = [Display::default(), Display::default()];
        for screen in &mut screens {
            screen.show(&a, false);
        }
        for (tick, cmd) in (1..=5).zip([
            bind_key(rev, 0, Some(b)),
            carry(rev, Action::Transfer(b, 3)),
            carry(rev + 1, Action::Move(b, place_on(3, 1))),
            carry(rev + 2, Action::Move(b, place_on(2, 2))),
            bind_key(rev + 3, 1, Some(c)),
        ]) {
            a.play(&mut r, cmd);
            r.step(&sim).unwrap();
            if tick == 5 {
                let parts = a.parts(&mut r);
                let edit = unpack(&parts)["shortcuts"][0].clone();
                assert_eq!(edit["keep"].as_array().unwrap().len(), 1);
                assert_eq!(edit["keep"][0]["page"], 2);
                for bad in [
                    Value::Null,
                    json!({"tick":5,"assigned":null}),
                    json!({"tick":5,"assigned":null,"keep":[{"kind":337,"page":3,"cell":[0,0]}]}),
                ] {
                    assert!(!accepts_copy(&mut a, &parts, |data| data["shortcuts"][0] = bad));
                }
            }
            a.sync(&mut r);
            if tick == 2 {
                assert_eq!(screens[1].show(&a, true), [Some(b), None]);
                assert_eq!(screens[1].keys.get(0).unwrap().page, 3);
            }
        }
        // No opening: the unseen assignment at 1 points to 2[2,0].
        assert_eq!(screens[0].show(&a, false), [Some(b), Some(c)]);
        assert_eq!(screens[1].show(&a, false), [None, Some(c)]);
        assert_eq!(screens[1].keys.get(0), None);
    }
}

#[test]
fn a_delayed_transfer_makes_only_the_cells_in_its_actual_picture_available_to_tab() {
    let src = bag_source();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        for issue in [false, true] {
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            a.sync(&mut r);
            let (_, _, b, _, c, rev) = route_keys(&a, First::Reassign, true);
            let mut screens = [Display::default(), Display::default()];
            for screen in &mut screens {
                screen.show(&a, false);
            }
            let mut held = None;
            for (tick, cmd) in (1..=5).zip([
                bind_key(rev, 0, Some(b)),
                carry(rev, Action::Transfer(b, 3)),
                carry(rev + 1, Action::Move(b, place_on(3, 1))),
                carry(rev + 2, Action::Move(b, place_on(2, 2))),
                bind_key(rev + 3, 1, Some(c)),
            ]) {
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
                if tick == 2 && issue {
                    held = Some(a.parts(&mut r));
                }
            }
            if let Some(parts) = held {
                for p in &parts[1..] {
                    assert_eq!(a.receive(p), Progress::Unchanged);
                }
                assert_eq!(a.installed(&parts[0]).tick, 2);
                assert_eq!(screens[1].show(&a, true), [Some(b), None]);
                assert_eq!(screens[1].keys.get(0).unwrap().page, 3);
            }
            let data = unpack(&a.parts(&mut r));
            let edit = &data["shortcuts"][0];
            if issue {
                assert_eq!(edit["tick"], 5);
                assert_eq!(edit["keep"].as_array().unwrap().len(), 1);
            } else {
                assert_eq!(edit["tick"], 1);
                assert!(edit.get("keep").is_none());
            }
            assert_eq!(a.sync(&mut r).tick, 5);
            assert_eq!(screens[0].show(&a, false), [Some(b), Some(c)]);
            assert_eq!(screens[1].show(&a, false), [(!issue).then_some(b), Some(c)]);
        }
    }
}
