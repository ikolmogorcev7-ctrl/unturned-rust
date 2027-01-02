use super::*;

// A successful assignment refreshes *all* the addresses, even if an
// earlier move changed the kit revision. No consumption is possible
// on turn 2. On turn 5 the three usable items are all refillable flasks.
#[test]
fn the_final_refresh_cannot_assign_a_third_flask_or_keep_the_old_vacant_address() {
    let sim = Simulator::new(1).unwrap();
    let src = source();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for last in [2, 5, 10] {
            for variant in 0..3 {
                let mut r = room(&src, 60);
                let mut a = Peer::join(&mut r, &src, seat);
                a.sync(&mut r);
                let (_, left, _, _, right, rev) = route_keys(&a, First::Clear, false);
                let third =
                    a.m.local()
                        .unwrap()
                        .actor()
                        .state
                        .items()
                        .iter()
                        .find(|it| it.place == Some(place_on(2, 3)))
                        .unwrap()
                        .id;
                let mut screen = Display::default();
                assert_eq!(screen.show(&a, false), [Some(left), None]);
                a.play(&mut r, slide(rev, left, 1));
                r.step(&sim).unwrap();
                for _ in 2..last {
                    r.step(&sim).unwrap();
                }
                a.play(&mut r, bind_key(rev + 1, 1, Some(right)));
                r.step(&sim).unwrap();
                let parts = a.parts(&mut r);
                if accepts_copy(&mut a, &parts, |image| {
                    let keys = &mut image["shortcuts"];
                    assert_eq!(keys[0]["tick"], last);
                    assert!(keys[0]["assigned"].is_null());
                    assert!(keys[2].is_null());
                    if variant == 0 {
                        keys[0] = Value::Null;
                    } else {
                        let index = if variant == 1 { 0 } else { 2 };
                        keys[index] = json!({"tick":last,"assigned":[third,{"kind":337,"page":2,"cell":[3,0]}]});
                    }
                }) {
                    accepted.push((seat, last, variant));
                    continue;
                }
                assert_eq!(a.sync(&mut r).tick, last);
                assert_eq!(screen.show(&a, false), [None, Some(right)]);
                assert_eq!(screen.keys.get(0), None);
                assert_eq!(screen.keys.get(2), None);
                a.play(&mut r, slide(rev + 1, left, 0));
                r.step(&sim).unwrap();
                a.sync(&mut r);
                assert_eq!(screen.show(&a, false), [None, Some(right)]);
            }
        }
    }
    assert!(accepted.is_empty(), "invalid final refresh {accepted:?}");
}

#[test]
fn a_ground_attempt_uses_the_only_slot_for_an_earlier_explicit_clear() {
    let sim = Simulator::new(1).unwrap();
    let src = source();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for clear in [true, false] {
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            a.sync(&mut r);
            let (_, left, _, _, right, rev) = route_keys(&a, First::Clear, false);
            let mut screen = Display::default();
            screen.show(&a, false);
            for cmd in [slide(rev, left, 1), slide(rev + 1, left, 0)] {
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            assert_eq!(a.sync(&mut r).tick, 2);
            assert_eq!(
                a.m.local().unwrap().actor().quick().iter().nth(2),
                Some(None)
            );
            assert_eq!(screen.show(&a, false), [Some(left), None]);
            let third = if clear {
                bind_key(rev + 2, 0, None)
            } else {
                pick(&r, seat, 999, GroundAction::Drop)
            };
            for cmd in [third, bind_key(rev + 2, 1, Some(right))] {
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            if !clear {
                let parts = a.parts(&mut r);
                if accepts_copy(&mut a, &parts, |image| {
                    assert!(image["shortcuts"][0].is_null());
                    image["shortcuts"][0] = json!({"tick":4,"assigned":null});
                }) {
                    accepted.push(seat);
                    continue;
                }
            }
            assert_eq!(a.sync(&mut r).tick, 4);
            assert_eq!(
                a.m.local().unwrap().ack,
                (!clear).then_some((3, 999, false))
            );
            assert_eq!(
                screen.show(&a, false),
                [(!clear).then_some(left), Some(right)]
            );
        }
    }
    assert!(accepted.is_empty(), "invented earlier clear {accepted:?}");
}

#[test]
fn the_last_refresh_still_precedes_a_real_replacement_when_a_picture_was_skipped() {
    let sim = Simulator::new(1).unwrap();
    let mut profile: Value = serde_json::from_slice(&overflow::meal()).unwrap();
    profile["hands"]["size"] = json!([2, 1]);
    profile["catalog"][0]["action"]["consume"]
        .as_object_mut()
        .unwrap()
        .remove("reward");
    profile["items"].as_array_mut().unwrap().push(json!({
        "id":2,"kind":42,"place":{"page":2,"cell":[1,0]}
    }));
    let src = serde_json::to_vec(&profile).unwrap();
    for seat in 0..2 {
        for choose_spare in [false, true] {
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            a.sync(&mut r);
            let mut screen = Display::default();
            let [Some(spent), None] = screen.show(&a, false) else {
                panic!("initial assignment")
            };
            let old = a.m.local().unwrap().actor();
            let rev = old.state.gameplay_revision();
            let spare = old
                .state
                .items()
                .iter()
                .find(|it| it.place == Some(place_on(2, 1)))
                .unwrap()
                .id;
            let chosen = if choose_spare { spare } else { spent };
            for t in 1..=29 {
                let mut cmd = input(&r, seat);
                match t {
                    1 => cmd.slot = Some(2),
                    11 => {
                        let p = cmd.presses.as_mut().unwrap();
                        assert_eq!(p.hand, Some(spent));
                        p.primary = true;
                        p.primary_released = true;
                    }
                    29 => cmd.control = bind_key(rev, 0, Some(chosen)).control,
                    _ => {}
                }
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
                if t == 27 {
                    a.sync(&mut r);
                    assert_eq!(
                        a.m.local().unwrap().actor().using.as_ref().unwrap().id(),
                        spent
                    );
                    assert_eq!(screen.show(&a, false), [Some(spent), None]);
                }
            }
            assert_eq!(a.sync(&mut r).tick, 29);
            let end = a.m.local().unwrap().actor();
            assert!(end.state.item(spent).is_none());
            assert_eq!(end.state.item(spare).unwrap().place, Some(place_on(2, 0)));
            assert_eq!(
                end.last_binding(),
                Some(native_engine::simulation::BindingAck(
                    29,
                    0,
                    Some(chosen),
                    None
                ))
            );
            assert_eq!(
                screen.show(&a, false),
                [(!choose_spare).then_some(spare), None]
            );
            assert_eq!(
                screen.keys.get(0).unwrap().cell,
                [u32::from(choose_spare), 0]
            );
        }
    }
}
