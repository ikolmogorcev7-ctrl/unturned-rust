use super::*;

pub(super) fn bind(r: &Room, item: Option<ItemId>) -> Command {
    use native_engine::inventory::actor::Control;
    Command {
        control: Some((
            r.active().game().snapshot(0).unwrap().revision,
            Control::Bind { index: 0, item },
        )),
        ..input(r, 0)
    }
}

#[test]
fn a_private_state_cannot_install_inconsistent_binding_or_ground_receipts() {
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    // Try all contradictions on fresh full and incremental deliveries.
    // The test fixture recomputes each complete stamp after editing the copy.
    let mut accepted = Vec::new();
    for full in [true, false] {
        for (binding, ack) in [
            (json!([0, 0, null, null]), Value::Null),
            (json!([1, 0, 0, null]), Value::Null),
            (json!([1, 0, ItemId::MAX, null]), Value::Null),
            (json!([1, 0, null, null]), json!([1, 999, false])),
            (Value::Null, json!([1, ItemId::MAX, true])),
        ] {
            let mut r = room(&source, 60);
            let mut a = Peer::join(&mut r, &source, 0);
            if !full {
                assert!(a.sync(&mut r).full);
            }
            let clear = bind(&r, None);
            let mut both = clear;
            both.ground = pick(&r, 0, 2, GroundAction::Drop).ground;
            assert!(a.c.play(1, both).is_none());
            a.play(&mut r, clear);
            r.step(&sim).unwrap();
            let parts = a.parts(&mut r);
            if accepts_copy(&mut a, &parts, |data| {
                assert_eq!(
                    data["personal"]["kit"]["binding"],
                    json!([1, 0, null, null])
                );
                data["personal"]["kit"]["binding"] = binding.clone();
                data["personal"]["ack"] = ack.clone();
            }) {
                accepted.push((full, binding, ack));
                continue;
            }
            assert_eq!(a.sync(&mut r).full, full);
            assert_eq!(
                a.m.local().unwrap().actor().last_binding(),
                r.active().game().snapshot(0).unwrap().binding
            );
        }
    }
    assert!(
        accepted.is_empty(),
        "accepted malformed receipts {accepted:?}"
    );
}

#[test]
fn a_rejected_binding_can_name_an_unknown_id_and_success_survives_a_later_drop() {
    use native_engine::inventory::Reject;
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    for id in [0, 999, ItemId::MAX, 2] {
        let request = bind(&r, Some(id));
        a.play(&mut r, request);
        r.step(&sim).unwrap();
        let tick = a.sync(&mut r).tick;
        let receipt = a.m.local().unwrap().actor().last_binding().unwrap();
        assert_eq!((receipt.0, receipt.1, receipt.2), (tick, 0, Some(id)));
        assert_eq!(receipt.3, (id != 2).then_some(Reject::UnknownItem));
    }
    let prior = a.m.local().unwrap().actor().last_binding();
    let drop = pick(&r, 0, 2, GroundAction::Drop);
    a.play(&mut r, drop);
    r.step(&sim).unwrap();
    assert_eq!(a.sync(&mut r).changed, [2]);
    let local = a.m.local().unwrap();
    assert!(local.actor().state.item(2).is_none());
    assert_eq!(local.actor().last_binding(), prior);
    assert_eq!(local.ack, Some((5, 2, true)));
    let miss = pick(&r, 0, ItemId::MAX, GroundAction::Nearby);
    a.play(&mut r, miss);
    r.step(&sim).unwrap();
    a.sync(&mut r);
    assert_eq!(a.m.local().unwrap().ack, Some((6, ItemId::MAX, false)));
}

fn transfer(r: &mut Room, a: &Peer, sim: &Simulator, tick: u64) {
    let cmd = match tick {
        1 => bind(r, None),
        2 => pick(r, 0, 1, GroundAction::Nearby),
        4 => pick(r, 0, 1, GroundAction::Drop),
        _ => input(r, 0),
    };
    a.play(r, cmd);
    r.step(sim).unwrap();
    assert_eq!(r.active().game().tick(), tick);
}

#[test]
fn the_same_instance_keeps_its_kind_across_the_visible_set_pickup_and_drop() {
    let source = scene(1);
    let sim = Simulator::new(1).unwrap();
    let mut accepted = vec![];
    for target in 1..=4 {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, 0);
        assert!(a.sync(&mut r).full);
        for tick in 1..=target {
            transfer(&mut r, &a, &sim, tick);
            if tick == target {
                let parts = a.parts(&mut r);
                let changed = accepts_copy(&mut a, &parts, |data| {
                    let item = if matches!(tick, 1 | 4) {
                        &mut data["changed"][0]["pose"]
                    } else {
                        &mut data["personal"]["kit"]["items"][0]
                    };
                    assert_eq!(item["id"], 1);
                    assert_eq!(item["kind"], 13);
                    item["kind"] = json!(337);
                });
                if changed {
                    accepted.push(tick);
                    break;
                }
            }
            assert_eq!(a.sync(&mut r).tick, tick);
            if matches!(tick, 1 | 4) {
                assert_eq!(a.m.ground()[&1].pose.kind, 13);
            } else {
                assert_eq!(a.m.local().unwrap().actor().state.item(1).unwrap().kind, 13);
            }
        }
    }
    assert!(
        accepted.is_empty(),
        "accepted a changed kind on {accepted:?}"
    );
}

#[test]
fn gameplay_revision_cannot_recede_and_receipts_can_only_change_on_an_unseen_turn() {
    let source = scene(1);
    let sim = Simulator::new(1).unwrap();
    let mut accepted = vec![];
    for (path, bad) in [
        ("/personal/kit/revision", json!(0)),
        ("/personal/kit/revision", json!("same")),
        ("/personal/kit/binding", Value::Null),
        ("/personal/kit/binding", json!([1, 1, null, null])),
        ("/personal/kit/binding", json!([3, 0, null, null])),
        ("/personal/ack", Value::Null),
        ("/personal/ack", json!([2, 1, false])),
        ("/personal/ack", json!([3, 1, true])),
    ] {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, 0);
        for tick in 1..=3 {
            transfer(&mut r, &a, &sim, tick);
        }
        let first = a.sync(&mut r);
        assert_eq!((first.tick, first.full), (3, true));
        let local = a.m.local().unwrap();
        assert_eq!(local.ack, Some((2, 1, true)));
        assert_eq!(local.actor().last_binding().unwrap().0, 1);
        assert!(local.actor().state.gameplay_revision() > 0);
        let bad = if bad == json!("same") {
            json!(local.actor().state.gameplay_revision())
        } else {
            bad
        };
        transfer(&mut r, &a, &sim, 4);
        let parts = a.parts(&mut r);
        if accepts_copy(&mut a, &parts, |data| {
            // Keep the within-snapshot selection consistent. Its revision
            // already protects a single edited field even without a prior image.
            if path == "/personal/kit/revision" {
                let applied = data
                    .pointer_mut("/personal/kit/selection/applied/0")
                    .unwrap();
                *applied = bad.clone();
            }
            *data.pointer_mut(path).unwrap() = bad.clone()
        }) {
            accepted.push((path, bad));
            continue;
        }
        // Accept the untouched update. A subsequent command can change
        // the other receipt even when more than one tick was skipped.
        assert_eq!(a.sync(&mut r).changed, [1]);
        assert_eq!(a.m.local().unwrap().ack, Some((4, 1, true)));
        let failure = bind(&r, Some(999));
        a.play(&mut r, failure);
        r.step(&sim).unwrap();
        r.step(&sim).unwrap();
        assert_eq!(a.sync(&mut r).tick, 6);
        assert_eq!(a.m.local().unwrap().actor().last_binding().unwrap().0, 5);
    }
    assert!(
        accepted.is_empty(),
        "accepted stale revision or rewritten receipt {accepted:?}"
    );
}

#[test]
fn the_same_revision_allows_selection_and_neighbor_pickups_but_preserves_carried_cells() {
    let source = rules();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let b = Peer::join(&mut r, &source, 1);
    let sim = Simulator::new(1).unwrap();
    a.sync(&mut r);
    let initial = a.m.local().unwrap().actor();
    let carried = initial.state.items().to_vec();
    let base = initial.state.gameplay_revision();
    for tick in 1..=3 {
        let cmd = if tick == 1 {
            Command {
                slot: Some(3),
                ..neutral()
            }
        } else {
            input(&r, 0)
        };
        let other = match tick {
            1 => pick(&r, 1, 3, GroundAction::Drop),
            2 => pick(&r, 1, 3, GroundAction::Nearby),
            _ => input(&r, 1),
        };
        a.play(&mut r, cmd);
        b.play(&mut r, other);
        r.step(&sim).unwrap();
        let parts = a.parts(&mut r);
        for (path, bad) in [
            ("/personal/kit/items/0/quality", json!(71)),
            ("/personal/kit/items/0/place/cell", json!([2, 0])),
        ] {
            assert!(
                !accepts_copy(&mut a, &parts, |data| {
                    *data.pointer_mut(path).expect(path) = bad;
                }),
                "{path} at {tick}"
            );
        }
        let app = a.sync(&mut r);
        if tick == 1 {
            assert_eq!(app.changed, [3]);
        }
        if tick == 2 {
            assert_eq!(app.removed, [3]);
        }
        let owner = a.m.local().unwrap().actor();
        assert_eq!(owner.state.items(), carried);
        assert_eq!(owner.state.gameplay_revision(), base);
    }
    assert_eq!(
        r.active()
            .game()
            .snapshot(1)
            .unwrap()
            .ground
            .unwrap()
            .last_request,
        Some((2, 3, true))
    );
}
