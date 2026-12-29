use super::{continuity::bind, *};

fn slots(a: &Peer) -> Vec<Option<ItemId>> {
    a.m.local()
        .unwrap()
        .actor()
        .quick()
        .iter()
        .skip(2)
        .collect()
}

#[test]
fn unchanged_inventory_needs_an_explanation_for_a_new_binding() {
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = vec![];
    for case in 0..4 {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, 0);
        assert!(a.sync(&mut r).full);
        let old = slots(&a);
        assert_eq!(&old[..2], &[None, Some(2)]);
        let mut assigned = old.clone();
        assigned.swap(0, 1);
        let cleared = vec![None; 8];
        let (cmd, bad, good) = match case {
            0 => (
                Command {
                    slot: Some(3),
                    ..input(&r, 0)
                },
                &assigned,
                &old,
            ),
            1 => (bind(&r, Some(2)), &old, &assigned),
            2 => (bind(&r, Some(999)), &assigned, &old),
            _ => {
                let assign = bind(&r, Some(2));
                a.play(&mut r, assign);
                r.step(&sim).unwrap();
                a.sync(&mut r);
                assert_eq!(slots(&a), assigned);
                (bind(&r, None), &assigned, &cleared)
            }
        };
        a.play(&mut r, cmd);
        r.step(&sim).unwrap();
        let parts = a.parts(&mut r);
        if accepts_copy(&mut a, &parts, |data| {
            let items = &mut data["personal"]["kit"]["quick"]["items"];
            assert_eq!(items, &json!(good));
            *items = json!(bad);
        }) {
            accepted.push(case);
            continue;
        }
        assert!(!a.sync(&mut r).full);
        assert_eq!(&slots(&a), good);
    }
    assert!(accepted.is_empty(), "accepted hotkey changes: {accepted:?}");
}

#[test]
fn a_newer_refusal_can_hide_a_real_binding_at_an_unseen_turn() {
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    a.sync(&mut r);
    for id in [2, 999] {
        let cmd = bind(&r, Some(id));
        a.play(&mut r, cmd);
        r.step(&sim).unwrap();
    }
    assert_eq!(a.sync(&mut r).tick, 2);
    assert_eq!(&slots(&a)[..2], &[Some(2), None]);
    assert!(
        a.m.local()
            .unwrap()
            .actor()
            .last_binding()
            .unwrap()
            .3
            .is_some()
    );
}

#[test]
fn a_success_after_an_unseen_turn_still_determines_its_target_slot() {
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = vec![];
    for target in [Some(2), None] {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, 0);
        a.sync(&mut r);
        let old = slots(&a);
        let first = if target.is_some() {
            Command {
                slot: Some(3),
                ..input(&r, 0)
            }
        } else {
            bind(&r, Some(2))
        };
        a.play(&mut r, first);
        r.step(&sim).unwrap();
        let second = bind(&r, target);
        a.play(&mut r, second);
        r.step(&sim).unwrap();
        let parts = a.parts(&mut r);
        if accepts_copy(&mut a, &parts, |data| {
            let kit = &mut data["personal"]["kit"];
            assert_eq!(kit["binding"], json!([2, 0, target, null]));
            let mut swapped = old.clone();
            if target.is_none() {
                swapped.swap(0, 1);
            }
            kit["quick"]["items"] = json!(swapped);
        }) {
            accepted.push(target);
            continue;
        }
        assert_eq!(a.sync(&mut r).tick, 2);
        assert_eq!(slots(&a)[0], target);
    }
    assert!(
        accepted.is_empty(),
        "ignored last successful assignment: {accepted:?}"
    );
}

fn reward_rules() -> Vec<u8> {
    overflow::physical(json!({
        "schema":1,"hands":{"page":2,"size":[1,1]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":42,"size":[1,1]},"usable":true,"equip_ticks":6,
            "action":{"consume":{"ticks":12,"effect":{"food":3},"reward":{"flag":{"id":26,"value":true}}}}}],
        "items":[{"id":1,"kind":42,"place":{"page":2,"cell":[0,0]}}],
        "shortcuts":[1,null,null,null,null,null,null,null]
    }))
}

#[test]
fn the_same_reward_twice_advances_the_revision_even_when_the_value_stays_put() {
    consume_twice(false);
}

#[test]
fn the_next_consumption_can_clear_a_flag_with_a_different_definition() {
    consume_twice(true);
}

fn consume_twice(clear: bool) {
    let mut profile: Value = serde_json::from_slice(&reward_rules()).unwrap();
    profile["hands"]["size"] = json!([2, 1]);
    let kind = if clear {
        let mut second = profile["catalog"][0].clone();
        second["definition"]["id"] = json!(43);
        second["action"]["consume"]["reward"]["flag"]["value"] = json!(false);
        profile["catalog"].as_array_mut().unwrap().push(second);
        43
    } else {
        42
    };
    profile["items"].as_array_mut().unwrap().push(json!({
        "id":2,"kind":kind,"place":{"page":2,"cell":[1,0]}
    }));
    profile["shortcuts"][1] = json!(2);
    let source = serde_json::to_vec(&profile).unwrap();
    let mut r = room(&source, 180);
    let sim = Simulator::new(1).unwrap();
    let mut a = Peer::join(&mut r, &source, 0);
    let mut b = Peer::join(&mut r, &source, 1);
    a.sync(&mut r);
    b.sync(&mut r);
    for tick in 1..=96 {
        let mut cmd = input(&r, 0);
        match tick {
            1 => cmd.slot = Some(2),
            40 => cmd.slot = Some(3),
            11 | 65 => {
                let click = cmd.presses.as_mut().unwrap();
                click.primary = true;
                click.primary_released = true;
                assert_eq!(click.hand, Some(if tick == 11 { 1 } else { 2 }));
            }
            _ => {}
        }
        a.play(&mut r, cmd);
        r.step(&sim).unwrap();
        if tick == 96 && clear {
            let parts = a.parts(&mut r);
            assert!(
                !accepts_copy(&mut a, &parts, |data| {
                    let p = &mut data["personal"]["kit"]["flags"];
                    assert_eq!(p["revision"], 2);
                    assert_eq!(p["flags"], json!({"26":0}));
                    p["flags"] = json!({"26":1});
                }),
                "kind 42 was already spent and only 43 can have produced this flag"
            );
            assert_eq!(a.m.local().unwrap().tick, 31);
        }
        if tick == 96 && !clear {
            let parts = a.parts(&mut r);
            for impossible in [
                json!({}),
                json!({"26":0,"27":1}),
                json!({"26":-1}),
                json!({"26":2}),
                json!({"26":0}),
                json!({"26":1,"27":1}),
            ] {
                assert!(
                    !accepts_copy(&mut a, &parts, |data| {
                        let reward = &mut data["personal"]["kit"]["flags"];
                        assert_eq!(reward["revision"], 2);
                        assert_eq!(reward["flags"], json!({"26":1}));
                        reward["flags"] = impossible.clone();
                    }),
                    "assignment unavailable from this profile: {impossible:?}"
                );
                let old = a.m.local().unwrap();
                assert_eq!(old.tick, 31);
                assert_eq!(old.actor().flags.get(26), Some(1));
                assert_eq!(old.actor().flags.revision(), 1);
                assert_eq!(old.actor().state.items().len(), 1);
            }
        }
        if matches!(tick, 31 | 96) {
            assert_eq!(a.sync(&mut r).tick, tick);
            assert_eq!(b.sync(&mut r).tick, tick);
            let owner = a.m.local().unwrap().actor();
            let other = b.m.local().unwrap().actor();
            assert_eq!(owner.flags.get(26), Some(i16::from(tick == 31 || !clear)));
            assert_eq!(owner.flags.revision(), if tick == 31 { 1 } else { 2 });
            assert_eq!(owner.state.items().len(), usize::from(tick == 31));
            // The identical second item replaces the first in both the
            // pocket and the shortcut without any explicit bind request.
            assert_eq!(owner.last_binding(), None);
            let mut keys = vec![None; 8];
            if tick == 31 {
                let next = owner.state.item(2).unwrap().place.unwrap();
                if clear {
                    assert_eq!((next.page, next.cell), (2, [1, 0]));
                    keys[1] = Some(2);
                } else {
                    assert_eq!((next.page, next.cell), (2, [0, 0]));
                    keys[0] = Some(2);
                }
            }
            assert_eq!(slots(&a), keys);
            assert_eq!((other.flags.get(26), other.flags.revision()), (None, 0));
        }
    }
}

#[test]
fn the_flag_table_and_its_own_revision_advance_together_after_a_real_reward() {
    let source = reward_rules();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = vec![];
    for (revision, bad) in [
        (1, json!({"26":0})),
        (1, json!({})),
        (1, json!({"26":1,"27":1})),
        (0, json!({})),
        (2, json!({"26":0})),
        (3, json!({"26":1})),
    ] {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, 0);
        let mut b = Peer::join(&mut r, &source, 1);
        for peer in [&mut a, &mut b] {
            peer.sync(&mut r);
        }
        for tick in 1..=31 {
            let mut cmd = input(&r, 0);
            if tick == 1 {
                cmd.slot = Some(2);
            }
            if tick == 11 {
                let click = cmd.presses.as_mut().unwrap();
                click.primary = true;
                click.primary_released = true;
            }
            a.play(&mut r, cmd);
            r.step(&sim).unwrap();
        }
        a.sync(&mut r);
        b.sync(&mut r);
        let flags = &a.m.local().unwrap().actor().flags;
        assert_eq!((flags.revision(), flags.get(26)), (1, Some(1)));
        assert_eq!(b.m.local().unwrap().actor().flags.get(26), None);
        r.step(&sim).unwrap();
        let parts = a.parts(&mut r);
        if accepts_copy(&mut a, &parts, |data| {
            let reward = &mut data["personal"]["kit"]["flags"];
            assert_eq!(reward["revision"], 1);
            assert_eq!(reward["flags"], json!({"26":1}));
            reward["flags"] = bad.clone();
            reward["revision"] = json!(revision);
        }) {
            accepted.push(bad);
            continue;
        }
        assert_eq!(a.sync(&mut r).tick, 32);
        assert_eq!(a.m.local().unwrap().actor().flags.get(26), Some(1));
    }
    assert!(accepted.is_empty(), "accepted changed flags: {accepted:?}");
}

#[test]
fn an_acknowledged_ground_request_leaves_no_turn_for_a_hidden_binding() {
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = vec![];
    for earlier in [false, true] {
        for target in [Some(999), None] {
            let mut r = room(&source, 60);
            let mut a = Peer::join(&mut r, &source, 0);
            a.sync(&mut r);
            let mut expected = slots(&a);
            if earlier {
                let cmd = bind(&r, Some(2));
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
                expected.swap(0, 1);
            }
            let drop = pick(&r, 0, 999, GroundAction::Drop);
            a.play(&mut r, drop);
            r.step(&sim).unwrap();
            let cmd = bind(&r, target);
            a.play(&mut r, cmd);
            r.step(&sim).unwrap();
            if target.is_none() {
                expected[0] = None;
            }
            let last = if earlier { 3 } else { 2 };
            if !earlier {
                let parts = a.parts(&mut r);
                if accepts_copy(&mut a, &parts, |data| {
                    let p = &mut data["personal"];
                    assert_eq!(p["ack"], json!([1, 999, false]));
                    let kit = &mut p["kit"];
                    assert_eq!(kit["binding"][0], last);
                    assert_eq!(kit["quick"]["items"], json!(expected));
                    let mut bad = expected.clone();
                    if target.is_none() {
                        bad[1] = None;
                    } else {
                        bad.swap(0, 1);
                    }
                    kit["quick"]["items"] = json!(bad);
                }) {
                    accepted.push(target);
                    continue;
                }
            }
            assert_eq!(a.sync(&mut r).tick, last);
            assert_eq!(slots(&a), expected);
            let view = a.m.local().unwrap();
            assert_eq!(view.ack, Some((last - 1, 999, false)));
            assert_eq!(
                view.actor().last_binding().unwrap().3.is_some(),
                target.is_some()
            );
        }
    }
    assert!(
        accepted.is_empty(),
        "spent the same turn twice: {accepted:?}"
    );
}

#[test]
fn reassigning_an_instance_frees_one_key_but_cannot_clear_an_unrelated_key() {
    let mut source: Value = serde_json::from_slice(&rules()).unwrap();
    source["items"].as_array_mut().unwrap().push(json!({
        "id":3,"kind":337,"water":1,"place":{"page":2,"cell":[2,0]}
    }));
    source["shortcuts"][2] = json!(3);
    let source = serde_json::to_vec(&source).unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    a.sync(&mut r);
    assert_eq!(&slots(&a)[..3], &[None, Some(2), Some(3)]);
    for id in [2, 999] {
        let cmd = bind(&r, Some(id));
        a.play(&mut r, cmd);
        r.step(&sim).unwrap();
    }
    let parts = a.parts(&mut r);
    assert!(
        !accepts_copy(&mut a, &parts, |data| {
            let keys = &mut data["personal"]["kit"]["quick"]["items"];
            assert_eq!(keys[0], 2);
            assert!(keys[1].is_null());
            assert_eq!(keys[2], 3);
            keys[2] = Value::Null;
        }),
        "the single free turn cannot move #2 and clear #3"
    );
    assert_eq!(a.sync(&mut r).tick, 2);
    assert_eq!(&slots(&a)[..3], &[Some(2), None, Some(3)]);
}

#[test]
fn the_only_item_was_dropped_not_consumed() {
    let source = reward_rules();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let sim = Simulator::new(1).unwrap();
    a.sync(&mut r);
    let cmd = pick(&r, 0, 1, GroundAction::Drop);
    a.play(&mut r, cmd);
    r.step(&sim).unwrap();
    let parts = a.parts(&mut r);
    assert!(
        !accepts_copy(&mut a, &parts, |data| {
            let p = &mut data["personal"];
            assert_eq!(p["ack"], json!([1, 1, true]));
            assert_eq!(p["kit"]["revision"], 1);
            assert_eq!(p["kit"]["flags"]["revision"], 0);
            p["kit"]["flags"] = json!({"revision":1,"flags":{"26":1}});
            assert_eq!(data["changed"][0]["pose"]["id"], 1);
        }),
        "a drop cannot grant the flag of a consumed instance"
    );
    assert_eq!(a.m.local().unwrap().tick, 0);
    assert_eq!(a.sync(&mut r).changed, [1]);
    assert_eq!(a.m.local().unwrap().actor().flags.revision(), 0);
}

#[test]
fn one_completed_use_can_be_seen_one_step_later_or_after_many_skipped_steps() {
    let source = reward_rules();
    let sim = Simulator::new(1).unwrap();
    for at in [0, 11, 28] {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, 0);
        a.sync(&mut r);
        for tick in 1..=29 {
            let mut cmd = input(&r, 0);
            if tick == 1 {
                cmd.slot = Some(2);
            }
            if tick == 11 {
                let click = cmd.presses.as_mut().unwrap();
                click.primary = true;
                click.primary_released = true;
            }
            a.play(&mut r, cmd);
            r.step(&sim).unwrap();
            if tick == at {
                a.sync(&mut r);
            }
        }
        assert_eq!(a.m.local().unwrap().actor().flags.revision(), 0);
        if at == 28 {
            let parts = a.parts(&mut r);
            let waiting = a.m.local().unwrap().actor().using.as_ref().unwrap();
            assert_eq!(waiting.id(), 1);
            assert!(
                !accepts_copy(&mut a, &parts, |data| {
                    let kit = &mut data["personal"]["kit"];
                    assert_eq!(kit["items"], json!([]));
                    assert_eq!(kit["flags"], json!({"revision":1,"flags":{"26":1}}));
                    kit["flags"] = json!({"revision":0,"flags":{}});
                }),
                "the completed use must grant its flag"
            );
            assert_eq!(a.m.local().unwrap().tick, 28);
        }
        assert_eq!(a.sync(&mut r).tick, 29);
        assert_eq!(a.m.local().unwrap().actor().flags.revision(), 1);
        assert_eq!(a.m.local().unwrap().actor().flags.get(26), Some(1));
    }
}
