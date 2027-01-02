use super::*;

#[test]
fn dropping_a_garments_contents_does_not_invent_manual_drops() {
    use native_engine::inventory::{Action, actor::Edit};
    let sim = Simulator::new(1).unwrap();
    for swap in [false, true] {
        let source = overflow::garment(swap);
        for seat in 0..2 {
            let mut r = room(&source, 200);
            let mut p = Peer::join(&mut r, &source, seat);
            let mut feed = PanelFeed::default();
            p.sync(&mut r);
            show(&mut feed, &p);
            let kit = &p.m.local().unwrap().actor().state;
            let id = kit
                .items()
                .iter()
                .find(|i| i.kind == if swap { 44 } else { 43 })
                .unwrap()
                .id;
            let action = if swap {
                Action::Wear(id)
            } else {
                Action::Remove(id)
            };
            p.play(
                &mut r,
                Command {
                    inventory: Some(Edit {
                        revision: kit.gameplay_revision(),
                        action,
                    }),
                    ..neutral()
                },
            );
            r.step(&sim).unwrap();
            p.sync(&mut r);
            assert_eq!(p.m.ground().len(), 2);
            let outcome = show(&mut feed, &p);
            assert_eq!(
                outcome.notices().copied().collect::<Vec<_>>(),
                [Notice {
                    tick: 1,
                    effect: Effect::Changed {
                        id,
                        wear: swap.then_some(44),
                        draw_requested: false
                    }
                }]
            );
            assert_eq!(show(&mut feed, &p).notices().len(), 0);
        }
    }
}

#[test]
fn picking_up_overflow_twice_does_not_require_a_manual_drop() {
    use native_engine::inventory::{Action, Place, actor::Edit};
    let sim = Simulator::new(1).unwrap();
    let mut v: Value = serde_json::from_slice(&two_items()).unwrap();
    v["catalog"][0]["definition"]["storage"] = json!({"page":3,"size":[2,2]});
    let source = serde_json::to_vec(&v).unwrap();
    for seat in 0..2 {
        let mut r = room(&source, 120);
        let mut p = Peer::join(&mut r, &source, seat);
        let mut feed = PanelFeed::default();
        p.sync(&mut r);
        show(&mut feed, &p);
        for tick in 1..=4 {
            let cmd = match tick {
                1 => pick(&r, seat, X, GroundAction::Nearby),
                2 => pick(
                    &r,
                    seat,
                    Y,
                    GroundAction::Take {
                        appeared: 0,
                        target: native_engine::ground::PickupTarget::Cell(Place {
                            page: 3,
                            cell: [0, 0],
                            turn: 0,
                        }),
                    },
                ),
                3 => Command {
                    inventory: Some(Edit {
                        revision: r.active().game().snapshot(seat).unwrap().revision,
                        action: Action::Remove(X),
                    }),
                    ..neutral()
                },
                4 => {
                    assert_eq!(
                        r.active().game().observation(p.id).unwrap().ground[&Y].appeared,
                        3
                    );
                    pick(&r, seat, Y, GroundAction::Nearby)
                }
                _ => unreachable!(),
            };
            p.play(&mut r, cmd);
            r.step(&sim).unwrap();
        }
        p.sync(&mut r);
        let current = show(&mut feed, &p);
        let mut all = current.notices();
        for (tick, id, release) in [
            (1, X, Some(0)),
            (2, Y, Some(0)),
            (3, X, None),
            (4, Y, Some(3)),
        ] {
            let n = all.next().unwrap();
            assert_eq!(n.tick, tick);
            if let Some(at) = release {
                assert!(
                    matches!(n.effect,Effect::Ground{id:i,result:Transfer::Pickup{appeared,..}} if id==i && at==appeared),
                    "{n:?}"
                );
            } else {
                assert_eq!(
                    n.effect,
                    Effect::Changed {
                        id,
                        wear: None,
                        draw_requested: false
                    }
                );
            }
        }
        assert!(all.next().is_none());
        assert_eq!(show(&mut feed, &p).notices().len(), 0);
    }
}

#[test]
fn the_last_edit_names_what_is_worn_and_a_repeated_wear_does_not_make_a_sound() {
    use native_engine::inventory::{Action, actor::Edit};
    let sim = Simulator::new(1).unwrap();
    let mut unexpected = Vec::new();
    for seat in 0..2 {
        for (swap, change) in [
            (false, Some(Some(43))),
            (true, Some(None)),
            (true, Some(Some(43))),
            (false, None),
            (true, None),
        ] {
            let source = overflow::garment(swap);
            let mut r = room(&source, 60);
            let mut p = Peer::join(&mut r, &source, seat);
            let mut feed = PanelFeed::default();
            p.sync(&mut r);
            show(&mut feed, &p);
            let inv = &p.m.local().unwrap().actor().state;
            let rev = inv.gameplay_revision();
            let id = inv
                .items()
                .iter()
                .find(|it| it.kind == if swap { 44 } else { 43 })
                .unwrap()
                .id;
            let cmd = |revision, action| Command {
                inventory: Some(Edit { revision, action }),
                ..neutral()
            };
            if swap {
                p.play(&mut r, cmd(rev, Action::Wear(id)));
            } else {
                p.play(&mut r, cmd(rev, Action::Remove(id)));
            }
            r.step(&sim).unwrap();
            let parts = p.parts(&mut r);
            if let Some(wrong) = change
                && crate::network::state::tests::validation::accepts_copy(&mut p, &parts, |v| {
                    let wear = v
                        .pointer_mut("/effects/entries/0/effect/changed/wear")
                        .unwrap();
                    assert_eq!(*wear, json!(swap.then_some(44)));
                    *wear = json!(wrong);
                })
            {
                unexpected.push((seat, swap, format!("claimed wear {wrong:?}")));
                continue;
            }
            p.sync(&mut r);
            let first = show(&mut feed, &p);
            assert_eq!(first.notices().len(), 1);
            if swap {
                p.play(&mut r, cmd(rev + 1, Action::Wear(id)));
                r.step(&sim).unwrap();
                p.sync(&mut r);
                let repeated = show(&mut feed, &p);
                assert_eq!(repeated.actor.state.gameplay_revision(), rev + 1);
                assert_eq!(
                    repeated.notices().map(|n| n.effect).collect::<Vec<_>>(),
                    [Effect::Unchanged(id)]
                );
                // The first wear of a different garment is real, even if
                // our next picture already has both garments off.
                p.play(&mut r, cmd(rev + 1, Action::Remove(id)));
                r.step(&sim).unwrap();
                let other =
                    p.m.local()
                        .unwrap()
                        .actor()
                        .state
                        .items()
                        .iter()
                        .find(|it| it.kind == 43)
                        .unwrap()
                        .id;
                p.play(&mut r, cmd(rev + 2, Action::Wear(other)));
                r.step(&sim).unwrap();
                p.play(&mut r, cmd(rev + 3, Action::Remove(other)));
                r.step(&sim).unwrap();
                p.sync(&mut r);
                let last = show(&mut feed, &p);
                assert_eq!(
                    last.notices()
                        .map(|n| (n.tick, n.effect))
                        .collect::<Vec<_>>(),
                    [
                        (
                            3,
                            Effect::Changed {
                                id,
                                wear: None,
                                draw_requested: false
                            }
                        ),
                        (
                            4,
                            Effect::Changed {
                                id: other,
                                wear: Some(43),
                                draw_requested: false
                            }
                        ),
                        (
                            5,
                            Effect::Changed {
                                id: other,
                                wear: None,
                                draw_requested: false
                            }
                        ),
                    ]
                );
            }
        }
    }
    assert!(unexpected.is_empty(), "{unexpected:?}");
}

#[test]
fn a_meal_finishing_now_cannot_turn_a_repeated_wear_into_a_new_equipment_sound() {
    use native_engine::inventory::{Action, actor::Edit};
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        for inside in [false, true] {
            let mut scene: Value = serde_json::from_slice(&overflow::garment(false)).unwrap();
            if !inside {
                let meal = scene["items"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|it| it["id"] == 1)
                    .unwrap();
                meal["place"] = json!({"page":2,"cell":[4,2]});
            }
            let source = serde_json::to_vec(&scene).unwrap();
            let mut r = room(&source, 60);
            let mut p = Peer::join(&mut r, &source, seat);
            let mut feed = PanelFeed::default();
            p.sync(&mut r);
            let initial = show(&mut feed, &p);
            let bag = initial
                .actor
                .state
                .items()
                .iter()
                .find(|it| it.kind == 43)
                .unwrap()
                .id;
            for tick in 1..=28 {
                let mut cmd = input(&r, seat);
                if tick == 1 {
                    cmd.slot = Some(2);
                }
                if tick == 11 {
                    let button = cmd.presses.as_mut().unwrap();
                    assert!(button.hand.is_some());
                    button.primary = true;
                    button.primary_released = true;
                }
                p.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            p.sync(&mut r);
            let before = show(&mut feed, &p);
            let held = before.actor.using.as_ref().unwrap().id();
            assert_eq!(
                before.actor.state.item(held).unwrap().place.unwrap().page,
                if inside { 3 } else { 2 }
            );
            let rev = before.actor.state.gameplay_revision();
            let cmd = Command {
                inventory: Some(Edit {
                    revision: rev,
                    action: Action::Wear(bag),
                }),
                ..input(&r, seat)
            };
            p.play(&mut r, cmd);
            r.step(&sim).unwrap();
            p.sync(&mut r);
            let next = show(&mut feed, &p);
            assert!(next.actor.using.is_none());
            assert!(next.actor.state.item(held).is_none());
            assert_eq!(next.actor.state.item(bag).unwrap().place, None);
            assert_eq!(next.actor.state.gameplay_revision(), rev + 1);
            // The garment containing the active item is locked. The other
            // request succeeded without changing what the player wore.
            assert_eq!(
                next.notices().copied().collect::<Vec<_>>(),
                if inside {
                    vec![]
                } else {
                    vec![Notice {
                        tick: 29,
                        effect: Effect::Unchanged(bag),
                    }]
                }
            );
        }
    }
}
