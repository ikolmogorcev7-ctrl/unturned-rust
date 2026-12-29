use super::*;

mod completion;

fn supplied(count: usize) -> Vec<u8> {
    let mut profile: Value = serde_json::from_slice(&scene(count)).unwrap();
    let item = &mut profile["catalog"][1];
    item["usable"] = json!(true);
    item["equip_ticks"] = json!(6);
    item["action"] = json!({"consume":{"ticks":12,"effect":{"vision":2},"reward":{"flag":{"id":26,"value":true}}}});
    for (i, p) in profile["spawns"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        p["quality"] = json!(50 + i + 1);
    }
    serde_json::to_vec(&profile).unwrap()
}

fn step(p: &mut Peer, r: &mut Room, sim: &Simulator, cmd: Command) {
    p.play(r, cmd);
    r.step(sim).unwrap();
    p.sync(r);
}

fn take_in_order(p: &mut Peer, r: &mut Room, sim: &Simulator, ids: &[u32]) {
    p.sync(r);
    for (i, &id) in ids.iter().enumerate() {
        let place = Place {
            page: 2,
            cell: [i as u32, 0],
            turn: i as u8,
        };
        let cmd = request(p, id, PickupTarget::Cell(place));
        step(p, r, sim, cmd);
        let x = p.m.local().unwrap().actor().state.item(id).unwrap();
        assert_eq!((x.place, x.quality), (Some(place), 50 + id as u8));
    }
    assert_eq!(ordered(p), ids);
}

fn ordered(p: &Peer) -> Vec<u32> {
    p.m.local()
        .unwrap()
        .actor()
        .state
        .items()
        .iter()
        .map(|i| i.id)
        .collect()
}

fn control(p: &Peer, action: Control) -> Command {
    let shown = p.m.local().unwrap().actor();
    let mut cmd = neutral();
    cmd.presses.as_mut().unwrap().hand = shown.held();
    cmd.control = Some((shown.state.gameplay_revision(), action));
    cmd
}

fn consume(p: &mut Peer, r: &mut Room, sim: &Simulator, id: u32) {
    let before = p.m.local().unwrap().actor().state.gameplay_revision();
    let activate = control(p, Control::Activate(id));
    step(p, r, sim, activate);
    assert_eq!(p.m.local().unwrap().actor().selected(), Some(id));
    for n in 1..=65 {
        let item = p.m.local().unwrap().actor();
        let mut cmd = neutral();
        let buttons = cmd.presses.as_mut().unwrap();
        buttons.hand = item.held();
        if n == 32 {
            assert_eq!(item.ready_target(&p.m.local().unwrap().life), Some(id));
            assert_eq!(buttons.hand, Some(id));
            buttons.primary = true;
            buttons.primary_released = true;
        }
        step(p, r, sim, cmd);
    }
    let actor = p.m.local().unwrap().actor();
    assert!(
        actor.state.item(id).is_none(),
        "id {id} at {}",
        p.m.local().unwrap().tick
    );
    assert_eq!(actor.state.gameplay_revision(), before + 1);
}

#[test]
fn the_replacement_is_appended_and_the_next_use_picks_the_first_remaining_copy() {
    let source = supplied(4);
    let sim = Simulator::new(1).unwrap();
    let mut observed = vec![];
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut p = Peer::join(&mut r, &source, seat);
        take_in_order(&mut p, &mut r, &sim, &[1, 3, 2, 4]);
        consume(&mut p, &mut r, &sim, 1);
        let first = p.m.local().unwrap().actor();
        assert_eq!(first.selected(), Some(3));
        assert_eq!(first.flags.revision(), 1);
        assert_eq!(first.state.item(3).unwrap().place.unwrap().cell, [0, 0]);
        let order = ordered(&p);
        let mut loaded = restore(&r, &source);
        let mut resumed = Peer::join(&mut loaded, &source, seat);
        resumed.sync(&mut loaded);
        assert_eq!(ordered(&resumed), order);
        for (peer, room) in [(&mut p, &mut r), (&mut resumed, &mut loaded)] {
            consume(peer, room, &sim, 4);
            let actor = peer.m.local().unwrap().actor();
            assert_eq!(actor.flags.revision(), 2);
            let id = actor.selected().unwrap();
            let next = actor.state.item(id).unwrap();
            assert_eq!(
                next.place.unwrap(),
                Place {
                    page: 2,
                    cell: [3, 0],
                    turn: 3
                }
            );
            observed.push((order.clone(), ordered(peer), id, next.quality));
        }
        assert!(frozen(&r) == frozen(&loaded));
        r.finish().unwrap();
        loaded.finish().unwrap();
    }
    assert_eq!(observed, vec![(vec![2, 4, 3], vec![3, 2], 2, 52); 4]);
}

fn keys(p: &Peer) -> Vec<Option<u32>> {
    p.m.local()
        .unwrap()
        .actor()
        .quick()
        .iter()
        .skip(2)
        .take(2)
        .collect()
}

#[test]
fn only_the_key_at_the_consumed_cell_can_follow_a_spare_copy() {
    let source = supplied(2);
    let sim = Simulator::new(1).unwrap();
    let mut mismatches = Vec::new();
    for seat in 0..2 {
        for first in [false, true] {
            for second in [false, true] {
                let mut r = room(&source, 60);
                let mut p = Peer::join(&mut r, &source, seat);
                take_in_order(&mut p, &mut r, &sim, &[1, 2]);
                let spare_key = u8::from(first);
                for (enabled, index, id) in [(first, 0, 1), (second, spare_key, 2)] {
                    if enabled {
                        let bind = control(
                            &p,
                            Control::Bind {
                                index,
                                item: Some(id),
                            },
                        );
                        step(&mut p, &mut r, &sim, bind);
                        assert_eq!(keys(&p)[index as usize], Some(id));
                    }
                }
                consume(&mut p, &mut r, &sim, 1);
                assert_eq!(p.m.local().unwrap().actor().selected(), Some(2));
                let expected = [first.then_some(2), None];
                if keys(&p) != expected {
                    mismatches.push((seat, first, second, keys(&p)));
                }
                let mut loaded = restore(&r, &source);
                let mut resumed = Peer::join(&mut loaded, &source, seat);
                resumed.sync(&mut loaded);
                assert_eq!(keys(&resumed), keys(&p));
                let stow = control(&resumed, Control::Activate(2));
                step(&mut resumed, &mut loaded, &sim, stow);
                assert_eq!(resumed.m.local().unwrap().actor().selected(), None);
                for _ in 0..16 {
                    step(&mut resumed, &mut loaded, &sim, neutral());
                }
                let mut key = neutral();
                key.slot = Some(2);
                step(&mut resumed, &mut loaded, &sim, key);
                let selected = resumed.m.local().unwrap().actor().selected();
                if selected != expected[0] {
                    mismatches.push((seat, first, second, vec![selected]));
                }
                loaded.finish().unwrap();
                r.finish().unwrap();
            }
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:?}");
}

#[test]
fn the_spent_id_can_follow_the_spare_in_the_old_order_with_either_kind_of_reward() {
    let sim = Simulator::new(1).unwrap();
    for flag in [true, false] {
        let mut profile: Value = serde_json::from_slice(&supplied(3)).unwrap();
        if flag {
            profile["catalog"][1]["action"]["consume"]["effect"] = json!({"food":3});
        } else {
            profile["catalog"][1]["action"]["consume"]["reward"] = json!({"item":45});
            let mut can = serde_json::from_slice::<Value>(&scene(0)).unwrap()["catalog"][1].clone();
            can["definition"]["id"] = json!(45);
            profile["catalog"].as_array_mut().unwrap().push(can);
        }
        let source = serde_json::to_vec(&profile).unwrap();
        for seat in 0..2 {
            let mut r = room(&source, 120);
            let mut peer = Peer::join(&mut r, &source, seat);
            take_in_order(&mut peer, &mut r, &sim, &[1, 2, 3]);
            consume(&mut peer, &mut r, &sim, 2);
            let state = peer.m.local().unwrap();
            let actor = state.actor();
            assert_eq!(actor.selected(), Some(1));
            assert_eq!(
                actor.state.item(1).unwrap().place,
                Some(Place {
                    page: 2,
                    cell: [1, 0],
                    turn: 1
                })
            );
            assert_eq!(actor.flags.revision(), u64::from(flag));
            if flag {
                assert_eq!(ordered(&peer), [3, 1]);
                assert_eq!(state.life.vision().remaining, 0);
            } else {
                assert_eq!(ordered(&peer), [3, 4, 1]);
                assert_eq!(actor.state.item(4).unwrap().kind, 45);
                assert_eq!(state.life.vision().remaining, 2);
            }
            r.finish().unwrap();
        }
    }
}
