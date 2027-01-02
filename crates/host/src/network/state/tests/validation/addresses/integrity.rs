use super::*;

#[test]
fn a_reassigned_id_must_also_clear_the_previous_digit_without_altering_other_cells() {
    let src = source();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for index in 0..10 {
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            a.sync(&mut r);
            let mut screen = Display::default();
            let (_, left, _, _, _, rev) = route_keys(&a, First::Clear, false);
            assert_eq!(screen.show(&a, false), [Some(left), None]);
            a.play(&mut r, bind_key(rev, 1, Some(left)));
            r.step(&sim).unwrap();
            let parts = a.parts(&mut r);
            let changes = unpack(&parts)["shortcuts"].clone();
            assert_eq!(changes[0]["tick"], 1);
            assert!(changes[0]["assigned"].is_null());
            assert_eq!(changes[1]["assigned"][0], left);
            assert_eq!(changes[1]["assigned"][1]["cell"], json!([0, 0]));
            let variants = [
                ("/shortcuts", Value::Null),
                ("/shortcuts/1/tick", json!(0)),
                ("/shortcuts/1/tick", json!(2)),
                ("/shortcuts/1/assigned", Value::Null),
                ("/shortcuts/1/assigned/0", json!(999)),
                ("/shortcuts/1/assigned/1/kind", json!(45)),
                ("/shortcuts/1/assigned/1/cell", json!([2, 0])),
                ("/shortcuts/1/assigned/1/page", json!(8)),
                ("/shortcuts/0", Value::Null),
                ("/shortcuts/2", changes[0].clone()),
            ];
            let (path, value) = variants[index].clone();
            if accepts_copy(&mut a, &parts, |data| {
                *data.pointer_mut(path).unwrap() = value
            }) {
                accepted.push((seat, index));
                continue;
            }
            assert_eq!(screen.show(&a, false), [Some(left), None]);
            assert_eq!(a.m.local().unwrap().tick, 0);
            a.sync(&mut r);
            assert_eq!(screen.show(&a, false), [None, Some(left)]);
            // Once it moves, the historical address belongs only to 4.
            a.play(&mut r, slide(rev, left, 1));
            r.step(&sim).unwrap();
            a.play(&mut r, slide(rev + 1, left, 0));
            r.step(&sim).unwrap();
            a.sync(&mut r);
            assert_eq!(screen.show(&a, false), [None, Some(left)]);
            assert_eq!(screen.keys.get(0), None);
        }
    }
    assert!(accepted.is_empty(), "accepted wrong edits {accepted:?}");
}

#[test]
fn two_previously_empty_digits_cannot_both_receive_new_assignments_in_one_turn() {
    let src = source();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for decline in [false, true] {
            for same in [1, 2] {
                let mut r = room(&src, 60);
                let mut a = Peer::join(&mut r, &src, seat);
                a.sync(&mut r);
                let (_, _, b, _, c, rev) = route_keys(&a, First::Reassign, true);
                for cmd in [bind_key(rev, 1, Some(b)), bind_key(rev, 2, Some(c))] {
                    a.play(&mut r, cmd);
                    r.step(&sim).unwrap();
                }
                if decline {
                    a.play(&mut r, bind_key(rev, 1, Some(999)));
                    r.step(&sim).unwrap();
                }
                let parts = a.parts(&mut r);
                if accepts_copy(&mut a, &parts, |data| {
                    assert_eq!(data["shortcuts"][1]["tick"], 1);
                    assert_eq!(data["shortcuts"][2]["tick"], 2);
                    data["shortcuts"][1]["tick"] = json!(same);
                    data["shortcuts"][2]["tick"] = json!(same);
                }) {
                    accepted.push((seat, decline, same));
                    continue;
                }
                assert_eq!(a.m.local().unwrap().tick, 0);
                assert_eq!(a.sync(&mut r).tick, if decline { 3 } else { 2 });
            }
        }
    }
    assert!(accepted.is_empty(), "simultaneous assignments {accepted:?}");
}

#[test]
fn the_current_address_of_an_item_bound_on_the_final_turn_is_known_after_a_move() {
    let src = source();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for (page, x) in [(2, 0), (2, 2), (6, 1)] {
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            a.sync(&mut r);
            let (_, left, _, _, _, rev) = route_keys(&a, First::Clear, false);
            let mut screen = Display::default();
            screen.show(&a, false);
            for cmd in [slide(rev, left, 1), bind_key(rev + 1, 0, Some(left))] {
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            let parts = a.parts(&mut r);
            if accepts_copy(&mut a, &parts, |data| {
                let address = &mut data["shortcuts"][0]["assigned"][1];
                assert_eq!(address["cell"], json!([1, 0]));
                address["page"] = json!(page);
                address["cell"] = json!([x, 0]);
            }) {
                accepted.push((seat, page, x));
                continue;
            }
            assert_eq!(a.sync(&mut r).tick, 2);
            assert_eq!(screen.show(&a, false), [Some(left), None]);
            a.play(&mut r, slide(rev + 1, left, 0));
            r.step(&sim).unwrap();
            a.sync(&mut r);
            assert_eq!(screen.show(&a, false), [None, None]);
            assert_eq!(screen.keys.get(0).unwrap().cell, [1, 0]);
        }
    }
    assert!(
        accepted.is_empty(),
        "wrong address on the final turn {accepted:?}"
    );
}

#[test]
fn even_after_an_idle_turn_a_binding_invalidates_old_cells_on_an_unchanged_layout() {
    let src = bag_source();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for variant in 0..3 {
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            a.sync(&mut r);
            let (_, left, _, _, right, rev) = route_keys(&a, First::Clear, false);
            let mut display = Display::default();
            display.show(&a, false);
            let request = if variant == 0 {
                bind_key(rev, 1, Some(left))
            } else {
                for (tick, cmd) in (1..=3).zip([
                    carry(rev, Action::Transfer(left, 3)),
                    carry(rev + 1, Action::Move(left, place_on(3, 1))),
                    carry(rev + 2, Action::Move(left, place_on(3, 0))),
                ]) {
                    a.play(&mut r, cmd);
                    r.step(&sim).unwrap();
                    if tick != 2 {
                        a.sync(&mut r);
                        display.show(&a, tick == 1);
                    }
                }
                bind_key(rev + 3, 1, Some(right))
            };
            let old = a.m.local().unwrap().tick;
            for cmd in [neutral(), request] {
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            let parts = a.parts(&mut r);
            if accepts_copy(&mut a, &parts, |data| {
                let record = &mut data["shortcuts"][0];
                assert_eq!(record["tick"], old + 2);
                if variant == 2 {
                    assert_eq!(record["keep"][0]["page"], 3);
                    record["keep"][0]["page"] = json!(2);
                } else {
                    *record = Value::Null;
                }
            }) {
                accepted.push((seat, variant));
                continue;
            }
            assert_eq!(a.sync(&mut r).tick, old + 2);
            let expected = if variant == 0 {
                [None, Some(left)]
            } else {
                [Some(left), Some(right)]
            };
            assert_eq!(display.show(&a, false), expected);
            if variant == 0 {
                for cmd in [slide(rev, left, 1), slide(rev + 1, left, 0)] {
                    a.play(&mut r, cmd);
                    r.step(&sim).unwrap();
                }
                a.sync(&mut r);
                assert_eq!(display.show(&a, false), expected);
                assert!(display.keys.get(0).is_none());
            }
        }
    }
    assert!(
        accepted.is_empty(),
        "lost implicit clear or retained a vacant cell {accepted:?}"
    );
}

#[test]
fn an_unseen_previous_location_must_fit_an_available_storage_shape() {
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        // There is a 2 x 2 backpack on page 3 and no garment on page 6.
        let src = bag_source();
        for (page, x, y) in [(6, 0, 0), (3, 2, 0), (3, 0, 2), (2, 5, 0), (2, 0, 3)] {
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            a.sync(&mut r);
            let (_, left, _, _, _, rev) = route_keys(&a, First::Clear, false);
            let mut screen = Display::default();
            screen.show(&a, false);
            for cmd in [
                carry(rev, Action::Move(left, place_on(3, 1))),
                bind_key(rev + 1, 0, Some(left)),
                carry(rev + 1, Action::Move(left, place_on(2, 0))),
            ] {
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            let parts = a.parts(&mut r);
            if accepts_copy(&mut a, &parts, |data| {
                let cell = &mut data["shortcuts"][0]["assigned"][1];
                assert_eq!(cell["page"], 3);
                assert_eq!(cell["cell"], json!([1, 0]));
                cell["page"] = json!(page);
                cell["cell"] = json!([x, y]);
            }) {
                accepted.push((seat, page, x, y));
                continue;
            }
            a.sync(&mut r);
            assert_eq!(screen.show(&a, false), [None, None]);
            assert_eq!(screen.keys.get(0).unwrap().page, 3);
            assert_eq!(screen.keys.get(0).unwrap().cell, [1, 0]);
        }
    }
    assert!(
        accepted.is_empty(),
        "impossible previous storage {accepted:?}"
    );
}

#[test]
fn an_old_cell_can_outlive_its_bag_but_must_fit_one_real_storage_rectangle() {
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        for (size, cell) in [([4, 1], [1, 0]), ([4, 1], [3, 0]), ([1, 4], [0, 3])] {
            let mut profile: Value = serde_json::from_slice(&bag_source()).unwrap();
            let bag = &mut profile["catalog"][1]["definition"];
            assert_eq!(bag["id"], 43);
            bag["storage"]["size"] = json!(size);
            let mut other = bag.clone();
            other["id"] = json!(44);
            other["storage"]["size"] = json!([size[1], size[0]]);
            profile["catalog"].as_array_mut().unwrap().push(json!({
                "definition": other, "usable": false
            }));
            let src = overflow::physical(profile);
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            a.sync(&mut r);
            let (_, left, _, _, _, rev) = route_keys(&a, First::Clear, false);
            let bag =
                a.m.local()
                    .unwrap()
                    .actor()
                    .state
                    .items()
                    .iter()
                    .find(|it| it.kind == 43 && it.place.is_none())
                    .unwrap()
                    .id;
            let mut screen = Display::default();
            screen.show(&a, false);
            let inside = Place {
                cell,
                ..place_on(3, 0)
            };
            for cmd in [
                carry(rev, Action::Move(left, inside)),
                bind_key(rev + 1, 0, Some(left)),
                carry(rev + 1, Action::Move(left, place_on(2, 0))),
                carry(rev + 2, Action::Remove(bag)),
            ] {
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            let parts = a.parts(&mut r);
            assert!(!accepts_copy(&mut a, &parts, |data| {
                let key = &mut data["shortcuts"][0]["assigned"][1];
                assert_eq!(key["cell"], json!(cell));
                key["cell"] = json!([1, 1]);
            }));
            assert_eq!(a.sync(&mut r).tick, 4);
            let current = &a.m.local().unwrap().actor().state;
            assert_eq!(current.gameplay_revision(), rev + 3);
            assert_eq!(current.item(bag).unwrap().place.unwrap().page, 2);
            assert_eq!(screen.show(&a, false), [None, None]);
            let remembered = screen.keys.get(0).unwrap();
            assert_eq!((remembered.page, remembered.cell), (3, cell));
        }
    }
}

#[test]
fn an_unseen_success_requires_an_allocatable_item_even_when_the_last_attempt_failed() {
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        let src = source();
        for bad in [0, u32::MAX] {
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            a.sync(&mut r);
            let (_, left, _, _, _, rev) = route_keys(&a, First::Clear, false);
            let mut screen = Display::default();
            screen.show(&a, false);
            for cmd in [
                slide(rev, left, 1),
                bind_key(rev + 1, 0, Some(left)),
                slide(rev + 1, left, 0),
                bind_key(rev + 2, 1, Some(u32::MAX)),
            ] {
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            let parts = a.parts(&mut r);
            if accepts_copy(&mut a, &parts, |data| {
                let item = &mut data["shortcuts"][0]["assigned"][0];
                assert_eq!(*item, left);
                *item = json!(bad);
            }) {
                accepted.push((seat, bad));
                continue;
            }
            assert_eq!(a.sync(&mut r).tick, 4);
            assert!(matches!(
                a.m.local().unwrap().actor().last_binding(),
                Some(native_engine::simulation::BindingAck(
                    4,
                    1,
                    Some(u32::MAX),
                    Some(_)
                ))
            ));
            assert_eq!(screen.show(&a, false), [None, None]);
            assert_eq!(screen.keys.get(0).unwrap().cell, [1, 0]);
        }
    }
    assert!(
        accepted.is_empty(),
        "impossible successful assignment {accepted:?}"
    );
}
