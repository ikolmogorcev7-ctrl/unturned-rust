use super::*;
use crate::save::Writer;
use native_engine::inventory::actor::Control;

mod replacement;

fn pickups() -> Vec<u8> {
    let mut profile: Value = serde_json::from_slice(&long_item(3)).unwrap();
    let item = &mut profile["catalog"][1];
    item["usable"] = json!(true);
    item["equip_ticks"] = json!(6);
    item["action"] = json!({"consume":{"ticks":12,"effect":{"food":3}}});
    profile["spawns"][2]["quality"] = json!(33);
    serde_json::to_vec(&profile).unwrap()
}

pub(super) fn restore(r: &Room, source: &[u8]) -> Room {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("placement.json");
    let binding = Binding::new(source).unwrap();
    let mut writer = Writer::default();
    r.active()
        .submit(&binding, &mut writer, path.clone())
        .unwrap();
    writer.finish().unwrap();
    let loaded = Room::new(
        binding.open_in(&path, None).unwrap(),
        60.try_into().unwrap(),
    )
    .unwrap();
    assert!(frozen(&loaded) == frozen(r));
    loaded
}

#[test]
fn pick_order_controls_the_replacement_before_and_after_a_group_save() {
    let sim = Simulator::new(1).unwrap();
    let source = pickups();
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, seat);
        assert_eq!(a.sync(&mut r).changed, [1, 2, 3]);
        let rev = a.m.local().unwrap().actor().state.gameplay_revision();
        for (i, (id, to)) in [
            (1, RIGHT),
            (
                3,
                Place {
                    page: 2,
                    cell: [0, 1],
                    turn: 2,
                },
            ),
            (
                2,
                Place {
                    page: 2,
                    cell: [0, 0],
                    turn: 0,
                },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let take = request(&a, id, PickupTarget::Cell(to));
            a.play(&mut r, take);
            r.step(&sim).unwrap();
            assert_eq!(a.sync(&mut r).removed, [id]);
            let state = &a.m.local().unwrap().actor().state;
            assert_eq!(state.gameplay_revision(), rev + i as u64 + 1);
            assert_eq!(state.item(id).unwrap().place, Some(to));
        }
        let mut again = restore(&r, &source);
        let mut other = Peer::join(&mut again, &source, seat);
        assert!(other.sync(&mut again).changed.is_empty());
        for peer in [&a, &other] {
            let actor = peer.m.local().unwrap().actor();
            assert_eq!(
                actor
                    .state
                    .items()
                    .iter()
                    .map(|item| item.id)
                    .collect::<Vec<_>>(),
                [1, 3, 2]
            );
            assert_eq!(actor.selected(), None);
        }
        for tick in 4..=46 {
            for (p, g) in [(&mut a, &mut r), (&mut other, &mut again)] {
                let shown = p.m.local().unwrap().actor();
                let mut cmd = neutral();
                let press = cmd.presses.as_mut().unwrap();
                press.hand = shown.held();
                match tick {
                    4 => {
                        cmd.control = Some((
                            shown.state.gameplay_revision(),
                            Control::Bind {
                                index: 0,
                                item: Some(1),
                            },
                        ))
                    }
                    5 => cmd.slot = Some(2),
                    16 => {
                        assert_eq!(press.hand, Some(1));
                        press.primary = true;
                        press.primary_released = true;
                    }
                    _ => {}
                }
                p.play(g, cmd);
                g.step(&sim).unwrap();
                p.sync(g);
            }
            assert!(frozen(&r) == frozen(&again), "at {tick}");
        }
        let actor = a.m.local().unwrap().actor();
        assert_eq!(actor.state.gameplay_revision(), rev + 4);
        assert_eq!(actor.state.item(1), None);
        let chosen = actor.state.item(3).unwrap();
        assert_eq!(
            (chosen.place, chosen.quality, chosen.fill_percent),
            (Some(RIGHT), 33, 62)
        );
        assert_eq!(actor.selected(), Some(3));
        assert_eq!(actor.state.item(2).unwrap().place.unwrap().cell, [0, 0]);
        r.finish().unwrap();
        again.finish().unwrap();
    }
}

fn special(weapon: bool, action: PickupTarget) -> (Option<Place>, Option<u32>) {
    let mut profile: Value = serde_json::from_slice(&long_item(1)).unwrap();
    let item = &mut profile["catalog"][1];
    if weapon {
        item["definition"]["slot"] = json!("secondary");
        item["usable"] = json!(true);
        item["equip_ticks"] = json!(10);
    } else {
        item["definition"]["storage"] = json!({"page":3,"size":[3,2]});
    }
    let source = serde_json::to_vec(&profile).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let sim = Simulator::new(1).unwrap();
    a.sync(&mut r);
    let take = request(&a, 1, action);
    a.play(&mut r, take);
    r.step(&sim).unwrap();
    assert_eq!(a.sync(&mut r).removed, [1]);
    let actor = a.m.local().unwrap().actor();
    let held = actor.selected();
    if held.is_none() {
        assert!(actor.held().is_none() && !actor.hands_busy());
    }
    let item = actor.state.item(1).unwrap();
    r.finish().unwrap();
    (item.place, held)
}

#[test]
fn only_automatic_pickup_can_wear_a_bag_or_select_a_weapon() {
    for weapon in [false, true] {
        assert_eq!(
            special(weapon, PickupTarget::Cell(RIGHT)),
            (Some(RIGHT), None)
        );
    }
    assert_eq!(special(false, PickupTarget::Nearby), (None, None));
    let slot = |page| Place {
        page,
        cell: [0, 0],
        turn: 0,
    };
    assert_eq!(
        special(true, PickupTarget::Nearby),
        (Some(slot(1)), Some(1))
    );
    for page in [0, 1] {
        let request = PickupTarget::Cell(Place {
            turn: 3,
            ..slot(page)
        });
        assert_eq!(special(true, request), (Some(slot(page)), None));
    }
}

#[test]
fn restored_ground_starts_a_new_release_history_and_rejects_the_old_link() {
    let source = long_item(1);
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut old = Peer::join(&mut r, &source, seat);
        old.sync(&mut r);
        old.play(&mut r, request(&old, 1, PickupTarget::Cell(RIGHT)));
        r.step(&sim).unwrap();
        assert_eq!(old.sync(&mut r).removed, [1]);
        old.play(&mut r, drop_item(&old, 1));
        r.step(&sim).unwrap();
        old.sync(&mut r);
        let released = old.m.ground()[&1];
        assert_eq!(released.appeared, 2);
        let previous = request(&old, 1, PickupTarget::Cell(RIGHT));
        let queued = old.c.play(3, previous).unwrap();
        let mut loaded = restore(&r, &source);
        r.finish().unwrap();
        let mut fresh = Peer::join(&mut loaded, &source, seat);
        let link = old.c.link().unwrap();
        assert_ne!(fresh.c.link().unwrap(), link);
        assert_eq!(fresh.sync(&mut loaded).tick, 2);
        let restored = fresh.m.ground()[&1];
        assert_eq!(restored.appeared, 0);
        assert_eq!(restored.pose, released.pose);
        assert_eq!(restored.anchor, released.anchor);
        let reply = message(&mut loaded, old.id, queued);
        assert_eq!(Reply::decode(&reply), Some(Reply::Closed { link }));

        // Even if a caller copies the old command onto the current link,
        // its old release number is inconsistent with the new image.
        fresh.play(&mut loaded, previous);
        loaded.step(&sim).unwrap();
        assert!(fresh.sync(&mut loaded).removed.is_empty());
        assert_eq!(fresh.m.local().unwrap().ack, Some((3, 1, false)));
        fresh.play(&mut loaded, request(&fresh, 1, PickupTarget::Cell(RIGHT)));
        loaded.step(&sim).unwrap();
        assert_eq!(fresh.sync(&mut loaded).removed, [1]);
        let s = fresh.m.local().unwrap();
        assert_eq!(s.ack, Some((4, 1, true)));
        assert_eq!(s.actor().state.item(1).unwrap().place, Some(RIGHT));
        loaded.finish().unwrap();
    }
}

#[test]
fn an_unassigned_digit_stows_only_a_ready_item_on_either_seat() {
    let source = overflow::meal();
    let sim = Simulator::new(1).unwrap();
    let mut wrong = vec![];
    for seat in 0..2 {
        for wrong_hand in [false, true] {
            for busy in [true, false] {
                let mut r = room(&source, 60);
                let mut p = Peer::join(&mut r, &source, seat);
                p.sync(&mut r);
                let first =
                    p.m.local()
                        .unwrap()
                        .actor()
                        .quick()
                        .iter()
                        .nth(2)
                        .unwrap()
                        .unwrap();
                for tick in 1..=28 {
                    let mut cmd = neutral();
                    if tick == 1 {
                        cmd.slot = Some(2);
                    }
                    if tick == 2 || tick == 16 {
                        let id = if wrong_hand { first + 1 } else { first };
                        cmd.control = Some((0, Control::Holster(id)));
                    }
                    let b = cmd.presses.as_mut().unwrap();
                    b.hand = p.m.local().unwrap().actor().held();
                    if tick == 11 && busy {
                        b.primary = true;
                        b.primary_released = true;
                    }
                    p.play(&mut r, cmd);
                    r.step(&sim).unwrap();
                    p.sync(&mut r);
                    let local = p.m.local().unwrap();
                    let a = local.actor();
                    if tick == 2 {
                        assert_eq!(a.ready_target(&local.life), None);
                        assert_eq!(a.selected(), Some(first));
                    }
                    if tick == 15 {
                        assert_eq!(a.ready_target(&local.life), Some(first));
                        assert_eq!(a.using.is_some(), busy);
                    }
                    if tick >= 16 {
                        let expect = (busy || wrong_hand).then_some(first);
                        if a.selected() != expect
                            || a.held() != (busy || wrong_hand || tick < 28).then_some(first)
                        {
                            wrong.push((seat, wrong_hand, busy, tick));
                            break;
                        }
                        assert_eq!(a.using.is_some(), busy);
                    }
                }
                r.finish().unwrap();
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn the_rendered_ground_can_skip_private_changes_but_not_an_intermediate_release() {
    use crate::network::GroundChanges;
    let sim = Simulator::new(1).unwrap();
    let source = long_item(1);
    let unchanged = Some(GroundChanges {
        changed: &[],
        removed: &[],
    });
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, seat);
        let mut b = Peer::join(&mut r, &source, 1 - seat);
        a.sync(&mut r);
        b.sync(&mut r);
        let old = a.m.snapshot().unwrap();
        assert_eq!(old.ground_changes_since(&old.clone()), unchanged);
        assert!(old.ground_changes_since(&b.m.snapshot().unwrap()).is_none());
        let target = request(&a, 1, PickupTarget::Cell(RIGHT));
        a.play(&mut r, target);
        r.step(&sim).unwrap();
        let take = a.sync(&mut r);
        assert_eq!(take.removed, [1]);
        let held = a.m.snapshot().unwrap();
        let gone = Some(GroundChanges {
            changed: &[],
            removed: &[1],
        });
        assert_eq!(held.ground_changes_since(&old), gone);
        for _ in 2..=3 {
            r.step(&sim).unwrap();
            let applied = a.sync(&mut r);
            assert!(applied.changed.is_empty() && applied.removed.is_empty());
            let later = a.m.snapshot().unwrap();
            assert_eq!(later.ground_changes_since(&old), gone);
            assert_eq!(later.ground_changes_since(&held), unchanged);
            assert_eq!(held.ground_changes_since(&later), None);
        }
        let release = drop_item(&a, 1);
        a.play(&mut r, release);
        r.step(&sim).unwrap();
        let put = a.sync(&mut r);
        assert_eq!(put.changed, [1]);
        let back = a.m.snapshot().unwrap();
        assert_eq!(back.ground_changes_since(&old), None);
        assert_eq!(
            back.ground_changes_since(&held),
            Some(GroundChanges {
                changed: &[1],
                removed: &[]
            })
        );
        assert_eq!(old.ground()[&1].appeared, 0);
        assert!(held.ground().is_empty());
        assert_eq!(back.ground()[&1].appeared, 4);
        // B saw neither the pickup nor the release. Its acknowledged
        // ground still describes 0, so its own delta describes 0 to 4.
        let was = b.m.snapshot().unwrap();
        assert_eq!(b.sync(&mut r).changed, [1]);
        let visible = b.m.snapshot().unwrap();
        assert_eq!(
            visible.ground_changes_since(&was),
            Some(GroundChanges {
                changed: &[1],
                removed: &[]
            })
        );
        assert_eq!(visible.ground(), back.ground());
        let mut reopened = restore(&r, &source);
        let mut next = Peer::join(&mut reopened, &source, seat);
        next.sync(&mut reopened);
        let loaded = next.m.snapshot().unwrap();
        assert_eq!(loaded.ground_changes_since(&back), None);
        assert_eq!(loaded.ground()[&1].appeared, 0);
        assert_eq!(back.ground()[&1].appeared, 4);
        r.finish().unwrap();
        reopened.finish().unwrap();
    }
}
