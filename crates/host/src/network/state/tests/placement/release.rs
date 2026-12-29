use super::*;

// Capture the request from the last frame actually displayed. A later
// automatic delivery to the same mirror cannot make the gesture fresh.
#[test]
fn the_same_id_returned_by_a_neighbor_is_a_new_world_pickup() {
    for seat in 0..2 {
        for target in [PickupTarget::Cell(RIGHT), PickupTarget::Nearby] {
            for rotated in [1, 2] {
                for deliver in [false, true] {
                    let source = long_item(2);
                    let mut r = room(&source, 60);
                    let sim = Simulator::new(1).unwrap();
                    let mut slow = Peer::join(&mut r, &source, seat);
                    let mut fast = Peer::join(&mut r, &source, 1 - seat);
                    let _ = slow.sync(&mut r);
                    fast.sync(&mut r);
                    let old = request(&slow, 1, target);
                    let base = slow.m.ground()[&1];
                    let grab = request(&fast, rotated, PickupTarget::Nearby);
                    fast.play(&mut r, grab);
                    r.step(&sim).unwrap();
                    assert_eq!(fast.sync(&mut r).removed, [rotated]);
                    let drop = drop_item(&fast, rotated);
                    fast.play(&mut r, drop);
                    r.step(&sim).unwrap();
                    fast.sync(&mut r);
                    assert!(fast.m.ground().contains_key(&rotated));
                    if deliver {
                        slow.sync(&mut r);
                        assert_ne!(slow.m.ground()[&1], base);
                    }
                    slow.play(&mut r, old);
                    r.step(&sim).unwrap();
                    slow.sync(&mut r);
                    let own = slow.m.local().unwrap();
                    if rotated == 1 {
                        assert_eq!(own.ack, Some((3, 1, false)));
                        assert!(own.actor().state.items().is_empty());
                        assert!(slow.m.ground().contains_key(&1));
                        let fresh = request(&slow, 1, target);
                        assert_ne!(fresh.ground, old.ground);
                        slow.play(&mut r, fresh);
                        r.step(&sim).unwrap();
                        assert_eq!(slow.sync(&mut r).removed, [1]);
                        assert_eq!(slow.m.local().unwrap().ack, Some((4, 1, true)));
                    } else {
                        assert_eq!(own.ack, Some((3, 1, true)));
                    }
                    let own = slow.m.local().unwrap();
                    let expected = if target == PickupTarget::Nearby {
                        Place {
                            page: 2,
                            cell: [0, 0],
                            turn: 0,
                        }
                    } else {
                        RIGHT
                    };
                    assert_eq!(own.actor().state.item(1).unwrap().place, Some(expected));
                    assert_eq!(
                        own.actor().state.gameplay_revision(),
                        old.ground.unwrap().revision + 1
                    );
                    assert!(slow.m.ground().contains_key(&2));
                    r.finish().unwrap();
                }
            }
        }
    }
}

use super::super::validation::accepts_copy;

#[test]
fn a_new_release_must_fit_the_history_and_a_fall_cannot_change_contents() {
    let source = long_item(1);
    let sim = Simulator::new(1).unwrap();
    for gap in [1, 3] {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, 0);
        let first = a.parts(&mut r);
        assert!(!accepts_copy(
            &mut a,
            &first,
            |x| x["changed"][0]["appeared"] = json!(1)
        ));
        assert!(a.sync(&mut r).full);
        for _ in 0..gap {
            r.step(&sim).unwrap();
        }
        let actual = a.parts(&mut r);
        assert_eq!(unpack(&actual)["changed"][0]["pose"]["id"], 1);
        for field in ["quality", "fill_percent"] {
            assert!(!accepts_copy(&mut a, &actual, |x| x["changed"][0]["pose"]
                [field] = json!(12)));
        }
        for tick in [1, gap + 1] {
            assert!(!accepts_copy(
                &mut a,
                &actual,
                |x| x["changed"][0]["appeared"] = json!(tick)
            ));
        }
        assert_eq!(a.sync(&mut r).tick, gap);
        assert_eq!(a.m.ground()[&1].appeared, 0);
        let take = request(&a, 1, PickupTarget::Cell(RIGHT));
        a.play(&mut r, take);
        r.step(&sim).unwrap();
        assert_eq!(a.sync(&mut r).removed, [1]);
        let drop = drop_item(&a, 1);
        a.play(&mut r, drop);
        r.step(&sim).unwrap();
        let returned = a.parts(&mut r);
        for tick in [0, gap + 1, gap + 3] {
            assert!(!accepts_copy(
                &mut a,
                &returned,
                |x| x["changed"][0]["appeared"] = json!(tick)
            ));
        }
        a.sync(&mut r);
        let birth = gap + 2;
        assert_eq!(a.m.ground()[&1].appeared, birth);
        let later = request(&a, 1, PickupTarget::Cell(RIGHT));
        for _ in 0..4 {
            r.step(&sim).unwrap();
        }
        let fall = a.parts(&mut r);
        assert!(!accepts_copy(
            &mut a,
            &fall,
            |x| x["changed"][0]["appeared"] = json!(0)
        ));
        assert!(!accepts_copy(
            &mut a,
            &fall,
            |x| x["changed"][0]["appeared"] = json!(birth + 1)
        ));
        a.sync(&mut r);
        assert_eq!(a.m.ground()[&1].appeared, birth);
        a.play(&mut r, later);
        r.step(&sim).unwrap();
        assert_eq!(a.sync(&mut r).removed, [1]);
        r.finish().unwrap();
    }
}

#[test]
fn a_flask_cannot_fill_itself_while_falling() {
    let mut profile: Value = serde_json::from_slice(&scene(1)).unwrap();
    profile["spawns"][0]["kind"] = json!(337);
    let source = serde_json::to_vec(&profile).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    a.sync(&mut r);
    let sim = Simulator::new(1).unwrap();
    r.step(&sim).unwrap();
    let parts = a.parts(&mut r);
    let old = a.m.ground()[&1].pose.water;
    assert!(!accepts_copy(&mut a, &parts, |x| x["changed"][0]["pose"]
        ["water"] = json!(2)));
    a.sync(&mut r);
    assert_eq!(a.m.ground()[&1].pose.water, old);
    r.finish().unwrap();
}

#[test]
fn single_step_transfers_keep_the_condition_and_fill_of_the_same_instance() {
    let mut accepted = Vec::new();
    for target in [1, 2] {
        for field in ["fill_percent", "quality", "water"] {
            let mut profile: serde_json::Value = serde_json::from_slice(&long_item(1)).unwrap();
            if field == "water" {
                profile["spawns"][0]["kind"] = json!(337);
            }
            let source = serde_json::to_vec(&profile).unwrap();
            let sim = Simulator::new(1).unwrap();
            let mut r = room(&source, 60);
            let mut a = Peer::join(&mut r, &source, 0);
            a.sync(&mut r);
            let initial = a.m.ground()[&1].pose;
            let take = request(&a, 1, PickupTarget::Cell(RIGHT));
            a.play(&mut r, take);
            r.step(&sim).unwrap();
            if target == 2 {
                a.sync(&mut r);
                let drop = drop_item(&a, 1);
                a.play(&mut r, drop);
                r.step(&sim).unwrap();
            }
            let data = a.parts(&mut r);
            if accepts_copy(&mut a, &data, |doc| {
                let entry = if target == 1 {
                    &mut doc["personal"]["kit"]["items"][0]
                } else {
                    &mut doc["changed"][0]["pose"]
                };
                assert_eq!(entry["id"], 1);
                entry[field] = match field {
                    "quality" => json!(40),
                    "fill_percent" => json!(80),
                    _ => json!(2),
                }
            }) {
                accepted.push((target, field));
            } else {
                assert_eq!(a.sync(&mut r).tick, target);
                let state = a.m.local().unwrap();
                let (q, f, w) = if target == 1 {
                    let i = state.actor().state.item(1).unwrap();
                    (i.quality, i.fill_percent, i.water)
                } else {
                    let i = a.m.ground()[&1].pose;
                    (i.quality, i.fill_percent, i.water)
                };
                assert_eq!(
                    (q, f, w),
                    (initial.quality, initial.fill_percent, initial.water)
                );
            }
            r.finish().unwrap();
        }
    }
    assert!(accepted.is_empty(), "accepted {accepted:?}");
}
