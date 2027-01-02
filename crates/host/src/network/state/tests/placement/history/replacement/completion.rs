use super::*;
use crate::network::state::tests::validation::accepts_copy;

fn start_meal(peer: &mut Peer, r: &mut Room, sim: &Simulator) {
    for tick in 1..=28 {
        let mut cmd = match tick {
            1 => control(peer, Control::Activate(1)),
            _ => neutral(),
        };
        let buttons = cmd.presses.as_mut().unwrap();
        buttons.hand = peer.m.local().unwrap().actor().held();
        if tick == 11 {
            assert_eq!(buttons.hand, Some(1));
            buttons.primary = true;
            buttons.primary_released = true;
        }
        step(peer, r, sim, cmd);
    }
    assert_eq!(
        peer.m.local().unwrap().actor().using.as_ref().unwrap().id(),
        1
    );
}

fn paired_keys(id: u32) -> Vec<u8> {
    let mut profile: Value = serde_json::from_slice(&overflow::meal()).unwrap();
    profile["hands"]["size"] = json!([2, 1]);
    profile["catalog"][0]["action"]["consume"]
        .as_object_mut()
        .unwrap()
        .remove("reward");
    profile["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":2,"kind":42,"place":{"page":2,"cell":[1,0]}}));
    profile["shortcuts"][0] = json!(id);
    serde_json::to_vec(&profile).unwrap()
}

#[test]
fn the_ending_tick_uses_the_bound_cell_even_for_a_new_binding_before_consumption() {
    let sim = Simulator::new(1).unwrap();
    let mut wrongly_accepted = vec![];
    for initial in [1, 2] {
        let source = paired_keys(initial);
        for last in [
            None,
            Some(None),
            Some(Some(1)),
            Some(Some(2)),
            Some(Some(99)),
        ] {
            let mut r = room(&source, 60);
            let mut peer = Peer::join(&mut r, &source, 0);
            peer.sync(&mut r);
            start_meal(&mut peer, &mut r, &sim);
            let expected = match last {
                Some(Some(1)) => Some(2),
                Some(Some(2)) | Some(None) => None,
                _ => (initial == 1).then_some(2),
            };
            let mut cmd = last.map_or_else(neutral, |item| {
                control(&peer, Control::Bind { index: 0, item })
            });
            cmd.presses.as_mut().unwrap().hand = Some(1);
            peer.play(&mut r, cmd);
            r.step(&sim).unwrap();
            let parts = peer.parts(&mut r);
            let true_key = unpack(&parts)["personal"]["kit"]["quick"]["items"][0].clone();
            if true_key != json!(expected) {
                wrongly_accepted.push((initial, last, "wrong source"));
            } else if accepts_copy(&mut peer, &parts, |x| {
                x["personal"]["kit"]["quick"]["items"][0] = json!(expected.is_none().then_some(2));
            }) {
                wrongly_accepted.push((initial, last, "accepted copy"));
            } else {
                assert_eq!(peer.m.local().unwrap().tick, 28);
                assert_eq!(peer.sync(&mut r).tick, 29);
                assert_eq!(keys(&peer), [expected, None]);
                let end = peer.m.local().unwrap().actor();
                assert_eq!(end.selected(), Some(2));
                assert!(end.state.item(1).is_none());
                assert_eq!(
                    end.last_binding().map(|b| (b.0, b.1, b.2, b.3.is_none())),
                    last.map(|value| (29, 0, value, value != Some(99)))
                );
            }
            r.finish().unwrap();
        }
    }
    assert!(wrongly_accepted.is_empty(), "{wrongly_accepted:?}");
}

#[test]
fn the_received_layout_cannot_determine_the_spare_and_its_own_key() {
    let sim = Simulator::new(1).unwrap();
    let mut accepted = vec![];
    for initial in [1, 2] {
        let source = paired_keys(initial);
        for case in ["old cell and matching key", "turn", "quality"] {
            let mut r = room(&source, 60);
            let mut peer = Peer::join(&mut r, &source, 0);
            peer.sync(&mut r);
            start_meal(&mut peer, &mut r, &sim);
            r.step(&sim).unwrap();
            let parts = peer.parts(&mut r);
            if accepts_copy(&mut peer, &parts, |x| {
                let kit = &mut x["personal"]["kit"];
                assert_eq!(kit["items"][0]["id"], 2);
                match case {
                    "turn" => kit["items"][0]["place"]["turn"] = json!(1),
                    "quality" => kit["items"][0]["quality"] = json!(97),
                    _ => {
                        kit["items"][0]["place"]["cell"] = json!([1, 0]);
                        kit["quick"]["items"][0] = json!((initial == 2).then_some(2));
                    }
                }
            }) {
                accepted.push((initial, case));
            } else {
                assert_eq!(peer.m.local().unwrap().tick, 28);
                assert_eq!(peer.sync(&mut r).tick, 29);
                assert_eq!(keys(&peer), [(initial == 1).then_some(2), None]);
            }
            r.finish().unwrap();
        }
    }
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[test]
fn a_new_container_can_have_a_higher_number_than_the_private_next_item() {
    let mut data: Value = serde_json::from_slice(&overflow::meal()).unwrap();
    data["hands"]["size"] = json!([4, 1]);
    data["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":2,"kind":42,"place":{"page":2,"cell":[1,0]}}));
    let source = serde_json::to_vec(&data).unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut peer = Peer::join(&mut r, &source, 0);
    peer.sync(&mut r);
    start_meal(&mut peer, &mut r, &sim);
    r.step(&sim).unwrap();
    let parts = peer.parts(&mut r);
    let real = unpack(&parts);
    let items = real["personal"]["kit"]["items"].as_array().unwrap();
    assert_eq!(
        (items[0]["id"].as_u64(), items[1]["id"].as_u64()),
        (Some(5), Some(2))
    );
    for change in ["reordered", "quality", "rotated", "old spot"] {
        assert!(
            !accepts_copy(&mut peer, &parts, |x| {
                let items = x["personal"]["kit"]["items"].as_array_mut().unwrap();
                match change {
                    "reordered" => items.swap(0, 1),
                    "quality" => items[0]["quality"] = json!(47),
                    "rotated" => items[1]["place"]["turn"] = json!(1),
                    _ => items[1]["place"]["cell"] = json!([1, 0]),
                }
            }),
            "{change}"
        );
        assert_eq!(peer.m.local().unwrap().tick, 28);
    }
    assert_eq!(peer.sync(&mut r).tick, 29);
    assert_eq!(ordered(&peer), [5, 2]);
    assert_eq!(keys(&peer), [Some(2), None]);
    r.finish().unwrap();
}

#[test]
fn the_last_refusal_can_hide_a_real_binding_during_a_gap_in_the_display() {
    let sim = Simulator::new(1).unwrap();
    let mut profile: Value = serde_json::from_slice(&paired_keys(1)).unwrap();
    profile["catalog"][0]["action"]["consume"]["reward"] = json!({"flag":{"id":26,"value":true}});
    let source = serde_json::to_vec(&profile).unwrap();
    for rebind in [false, true] {
        let mut r = room(&source, 60);
        let mut peer = Peer::join(&mut r, &source, 0);
        peer.sync(&mut r);
        start_meal(&mut peer, &mut r, &sim);
        if rebind {
            let swap = control(
                &peer,
                Control::Bind {
                    index: 1,
                    item: Some(1),
                },
            );
            peer.play(&mut r, swap);
        }
        r.step(&sim).unwrap();
        // Keep displaying tick 28. A second request against that old
        // revision is rejected, replacing only the visible receipt.
        if rebind {
            let stale = control(
                &peer,
                Control::Bind {
                    index: 0,
                    item: Some(1),
                },
            );
            peer.play(&mut r, stale);
        }
        r.step(&sim).unwrap();
        let parts = peer.parts(&mut r);
        if !rebind {
            assert!(!accepts_copy(&mut peer, &parts, |x| {
                x["personal"]["kit"]["quick"]["items"][0] = Value::Null;
            }));
        }
        assert!(!accepts_copy(&mut peer, &parts, |x| {
            x["personal"]["kit"]["items"][0]["quality"] = json!(37);
        }));
        assert_eq!(peer.m.local().unwrap().tick, 28);
        assert_eq!(peer.sync(&mut r).tick, 30);
        let actor = peer.m.local().unwrap().actor();
        assert_eq!(actor.flags.revision(), 1);
        assert_eq!(
            actor.last_binding().map(|b| (b.0, b.1, b.3.is_some())),
            rebind.then_some((30, 0, true))
        );
        assert_eq!(
            keys(&peer),
            if rebind {
                [None, Some(2)]
            } else {
                [Some(2), None]
            }
        );
        r.finish().unwrap();
    }
}

#[test]
fn a_new_return_does_not_reuse_an_item_already_known_on_the_ground() {
    let sim = Simulator::new(1).unwrap();
    let mut data: Value = serde_json::from_slice(&overflow::meal()).unwrap();
    data["hands"]["size"] = json!([2, 1]);
    data["spawns"] =
        json!([{"kind":45,"position":[0.,0.,-1.],"yaw":0.,"quality":100,"fill_percent":100}]);
    let source = serde_json::to_vec(&data).unwrap();
    let mut r = room(&source, 60);
    let mut peer = Peer::join(&mut r, &source, 0);
    peer.sync(&mut r);
    start_meal(&mut peer, &mut r, &sim);
    let id = *peer.m.ground().first_key_value().unwrap().0;
    assert!(id > 1);
    r.step(&sim).unwrap();
    let parts = peer.parts(&mut r);
    let data = unpack(&parts);
    let issued = data["personal"]["kit"]["items"][0]["id"].as_u64().unwrap() as u32;
    assert!(issued > id);
    assert!(!accepts_copy(&mut peer, &parts, |x| {
        x["personal"]["kit"]["items"][0]["id"] = json!(id);
        x["personal"]["kit"]["next_id"] = json!(id + 1);
        x["changed"] = json!([]);
        x["removed"] = json!([id]);
    }));
    assert_eq!(peer.m.local().unwrap().tick, 28);
    assert!(peer.m.ground().contains_key(&id));
    assert_eq!(peer.sync(&mut r).tick, 29);
    assert_eq!(ordered(&peer), [issued]);
    assert!(peer.m.ground().contains_key(&id));
    r.finish().unwrap();
}

#[test]
fn the_return_must_be_present_on_its_first_tick_even_on_a_full_page() {
    let source = overflow::meal();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = vec![];
    for field in [
        "missing",
        "quality",
        "fill_percent",
        "appeared",
        "kind",
        "dropped instead",
        "dropped too",
        "drop delivered later",
    ] {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, 0);
        a.sync(&mut r);
        start_meal(&mut a, &mut r, &sim);
        assert!(a.m.ground().is_empty());
        r.step(&sim).unwrap();
        if field == "drop delivered later" {
            r.step(&sim).unwrap();
        }
        let parts = a.parts(&mut r);
        let frame = unpack(&parts);
        let ground = frame["changed"].as_array().unwrap();
        assert_eq!(ground.len(), 1);
        assert_eq!(ground[0]["appeared"], 29);
        assert_eq!(ground[0]["pose"]["kind"], 45);
        if accepts_copy(&mut a, &parts, |x| match field {
            "dropped instead" | "dropped too" | "drop delivered later" => {
                let mut meal = x["changed"][0].clone();
                meal["pose"]["id"] = json!(1);
                meal["pose"]["kind"] = json!(42);
                let items = x["changed"].as_array_mut().unwrap();
                if field != "dropped too" {
                    items.clear();
                }
                items.insert(0, meal);
            }
            "missing" => x["changed"] = json!([]),
            "appeared" => x["changed"][0]["appeared"] = json!(0),
            "kind" => x["changed"][0]["pose"]["kind"] = json!(42),
            _ => x["changed"][0]["pose"][field] = json!(59),
        }) {
            accepted.push(field);
        } else {
            assert_eq!(a.m.local().unwrap().tick, 28);
            assert!(a.m.ground().is_empty());
            assert_eq!(ordered(&a), [1]);
            assert_eq!(a.sync(&mut r).changed, [3]);
            let ret = &a.m.ground()[&3];
            assert_eq!(
                (
                    ret.appeared,
                    ret.pose.kind,
                    ret.pose.quality,
                    ret.pose.fill_percent
                ),
                (29, 45, 100, 100)
            );
            assert!(ordered(&a).is_empty());
        }
        r.finish().unwrap();
    }
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[test]
fn a_neighbour_can_take_the_return_before_the_next_image_after_a_gap() {
    let source = overflow::meal();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let mut b = Peer::join(&mut r, &source, 1);
    a.sync(&mut r);
    b.sync(&mut r);
    let drop = pick(&r, 1, 2, GroundAction::Drop);
    b.play(&mut r, drop);
    start_meal(&mut a, &mut r, &sim);
    r.step(&sim).unwrap();
    assert_eq!(b.sync(&mut r).tick, 29);
    assert_eq!(b.m.ground()[&3].appeared, 29);
    let take = request(&b, 3, PickupTarget::Nearby);
    b.play(&mut r, take);
    r.step(&sim).unwrap();
    assert_eq!(b.sync(&mut r).removed, [3]);
    assert_eq!(ordered(&b), [3]);
    assert_eq!(a.m.local().unwrap().tick, 28);
    assert_eq!(a.sync(&mut r).tick, 30);
    assert!(ordered(&a).is_empty());
    assert!(!a.m.ground().contains_key(&3));
    r.finish().unwrap();
}

#[test]
fn two_indistinguishable_returns_on_one_tick_satisfy_both_owners() {
    let source = overflow::meal();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut seats = [
        Peer::join(&mut r, &source, 0),
        Peer::join(&mut r, &source, 1),
    ];
    for p in &mut seats {
        p.sync(&mut r);
    }
    for tick in 1..=29 {
        for p in &seats {
            let mut c = neutral();
            if tick == 1 {
                c.slot = Some(2);
            }
            let press = c.presses.as_mut().unwrap();
            press.hand = p.m.local().unwrap().actor().held();
            if tick == 11 {
                press.primary = true;
                press.primary_released = true;
            }
            p.play(&mut r, c);
        }
        r.step(&sim).unwrap();
        for p in &mut seats {
            let app = p.sync(&mut r);
            if tick == 29 {
                assert_eq!(app.changed, [3, 4]);
                assert!(ordered(p).is_empty());
                assert!(
                    p.m.ground()
                        .values()
                        .all(|i| i.appeared == 29 && i.pose.kind == 45)
                );
            }
        }
    }
    r.finish().unwrap();
}

#[test]
fn the_first_turn_after_finishing_a_drink_can_drop_the_flask_between_updates() {
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut p = Peer::join(&mut r, &source, seat);
        p.sync(&mut r);
        let id = p.m.local().unwrap().actor().state.items()[0].id;
        for tick in 1..=177 {
            let mut cmd = neutral();
            if tick == 1 {
                cmd.slot = Some(3);
            }
            let b = cmd.presses.as_mut().unwrap();
            b.hand = p.m.local().unwrap().actor().held();
            if tick == 35 {
                b.primary = true;
                b.primary_released = true;
            }
            p.play(&mut r, cmd);
            r.step(&sim).unwrap();
            if matches!(tick, 29 | 39 | 177) {
                p.sync(&mut r);
            }
        }
        let prior = p.m.local().unwrap();
        assert_eq!(prior.tick, 177);
        assert_eq!(prior.actor().using.as_ref().unwrap().id(), id);
        r.step(&sim).unwrap();
        assert_eq!(r.active().game().snapshot(seat).unwrap().using, None);
        let drop = pick(&r, seat, id, GroundAction::Drop);
        p.play(&mut r, drop);
        r.step(&sim).unwrap();
        let parts = p.parts(&mut r);
        assert!(!accepts_copy(
            &mut p,
            &parts,
            |x| x["changed"][0]["appeared"] = json!(178)
        ));
        assert_eq!(p.m.local().unwrap().tick, 177);
        assert!(p.m.ground().is_empty());
        assert_eq!(p.sync(&mut r).changed, [id]);
        assert_eq!(p.m.ground()[&id].appeared, 179);
        assert_eq!(p.m.local().unwrap().ack, Some((179, id, true)));
        r.finish().unwrap();
    }
}
