use super::*;

#[test]
fn one_take_and_two_refusals_do_not_become_three_world_sounds() {
    use native_engine::inventory::Reject;
    let sim = Simulator::new(1).unwrap();
    for full in [false, true] {
        let mut profile: Value = serde_json::from_slice(&two_items()).unwrap();
        if full {
            profile["hands"]["size"] = json!([1, 1]);
        }
        let source = serde_json::to_vec(&profile).unwrap();
        for seat in 0..2 {
            let mut r = room(&source, 120);
            let mut p = Peer::join(&mut r, &source, seat);
            let mut feed = PanelFeed::default();
            p.sync(&mut r);
            show(&mut feed, &p);
            let old = pick(&r, seat, X, GroundAction::Nearby);
            for tick in 1..=3 {
                let c = if tick == 1 || tick == 2 {
                    old
                } else {
                    pick(&r, seat, if full { Y } else { X }, GroundAction::Nearby)
                };
                p.play(&mut r, c);
                r.step(&sim).unwrap();
            }
            let parts = p.parts(&mut r);
            // At turn 2 the input is stale. Its ID is not in the last
            // receipt, but it is still an input that had to be legal.
            assert!(!crate::network::state::tests::validation::accepts_copy(
                &mut p,
                &parts,
                |data| {
                    let id = data
                        .pointer_mut("/effects/entries/1/effect/ground/id")
                        .unwrap();
                    assert_eq!(*id, json!(X));
                    *id = json!(0);
                }
            ));
            assert_eq!(show(&mut feed, &p).notices().len(), 0);
            p.sync(&mut r);
            let shown = show(&mut feed, &p);
            let result = |tick, id, result| Notice {
                tick,
                effect: Effect::Ground { id, result },
            };
            assert_eq!(
                shown.notices().copied().collect::<Vec<_>>(),
                [
                    result(
                        1,
                        X,
                        Transfer::Pickup {
                            kind: 13,
                            appeared: 0,
                            anchor: [0., 0., -1.5],
                            gesture: true,
                            worn: false
                        }
                    ),
                    result(2, X, Transfer::Rejected(Reject::Stale)),
                    result(
                        3,
                        if full { Y } else { X },
                        Transfer::Rejected(if full {
                            Reject::Full
                        } else {
                            Reject::UnknownItem
                        })
                    ),
                ]
            );
            assert_eq!(show(&mut feed, &p).notices().len(), 0);
        }
    }
}

#[test]
fn an_inconsistent_item_result_leaves_the_previous_frame_and_sound_queue_intact() {
    use crate::network::state::tests::validation::accepts_copy;
    let sim = Simulator::new(1).unwrap();
    let source = two_items();
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut p = Peer::join(&mut r, &source, seat);
        let mut screen = PanelFeed::default();
        p.sync(&mut r);
        show(&mut screen, &p);
        for tick in 1..=2 {
            let c = pick(
                &r,
                seat,
                X,
                if tick == 1 {
                    GroundAction::Nearby
                } else {
                    GroundAction::Drop
                },
            );
            p.play(&mut r, c);
            r.step(&sim).unwrap();
            let parts = p.parts(&mut r);
            let name = if tick == 1 { "pickup" } else { "drop" };
            let base = "/effects/entries/0/effect/ground";
            let editor = |path: &str, val: Value, image: &mut Value| {
                *image.pointer_mut(path).expect(path) = val;
            };
            for (path, val) in [
                ("/effects/total".to_owned(), json!(tick + 1)),
                ("/effects/entries".to_owned(), json!([])),
                ("/effects/entries/0/tick".to_owned(), json!(tick - 1)),
                (format!("{base}/id"), json!(Y)),
                (format!("{base}/result"), json!({"rejected":"Full"})),
                (format!("{base}/result/{name}/kind"), json!(45)),
                (format!("{base}/result/{name}/anchor/0"), json!(0.5)),
            ] {
                assert!(
                    !accepts_copy(&mut p, &parts, |data| editor(&path, val, data)),
                    "{path}"
                );
            }
            if tick == 1 {
                for field in ["appeared", "worn"] {
                    let path = format!("{base}/result/pickup/{field}");
                    assert!(!accepts_copy(&mut p, &parts, |v| editor(
                        &path,
                        if field == "worn" {
                            json!(true)
                        } else {
                            json!(1)
                        },
                        v
                    )));
                }
            }
            assert!(!accepts_copy(&mut p, &parts, |v| {
                v.as_object_mut().unwrap().remove("effects");
            }));
            assert_eq!(show(&mut screen, &p).notices().len(), 0);
            p.sync(&mut r);
            assert_eq!(
                show(&mut screen, &p)
                    .notices()
                    .map(|n| n.tick)
                    .collect::<Vec<_>>(),
                [tick]
            );
            assert_eq!(show(&mut screen, &p).notices().len(), 0);
        }
    }
}

#[test]
fn automatic_wear_and_a_pickup_with_free_hands_keep_the_gesture_from_that_turn() {
    let sim = Simulator::new(1).unwrap();
    let mut v: Value = serde_json::from_slice(&two_items()).unwrap();
    v["catalog"][0]["definition"]["storage"] = json!({"page":3,"size":[2,2]});
    v["catalog"][1]["usable"] = json!(true);
    v["catalog"][1]["equip_ticks"] = json!(6);
    let source = serde_json::to_vec(&v).unwrap();
    for exact in [true, false] {
        for seat in 0..2 {
            let mut r = room(&source, 120);
            let mut p = Peer::join(&mut r, &source, seat);
            let mut feed = PanelFeed::default();
            p.sync(&mut r);
            show(&mut feed, &p);
            for id in [X, Y] {
                let action = if exact && id == Y {
                    GroundAction::Take {
                        appeared: p.m.ground()[&id].appeared,
                        target: native_engine::ground::PickupTarget::Cell(
                            native_engine::inventory::Place {
                                page: 2,
                                cell: [0, 0],
                                turn: 0,
                            },
                        ),
                    }
                } else {
                    GroundAction::Nearby
                };
                let cmd = pick(&r, seat, id, action);
                p.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            assert_eq!(
                r.active().game().seat_inventory(p.id).unwrap().hands_busy(),
                !exact
            );
            let rev = r.active().game().snapshot(seat).unwrap().revision;
            p.play(
                &mut r,
                Command {
                    control: Some((rev, native_engine::inventory::actor::Control::Draw(Y))),
                    ..neutral()
                },
            );
            r.step(&sim).unwrap();
            p.sync(&mut r);
            let shown = show(&mut feed, &p);
            assert!(p.m.local().unwrap().actor().hands_busy());
            let mut it = shown.notices();
            for (tick, id, worn) in [(1, X, true), (2, Y, false)] {
                let n = it.next().unwrap();
                assert_eq!(n.tick, tick);
                assert!(
                    matches!(n.effect,Effect::Ground{id:i,result:Transfer::Pickup{gesture,worn:w,..}} if id==i && w==worn && gesture==(id==X||exact)),
                    "{n:?}"
                );
            }
            assert_eq!(
                it.next().copied(),
                exact.then_some(Notice {
                    tick: 3,
                    effect: Effect::Draw(Y)
                })
            );
            assert_eq!(it.len(), 0);
        }
    }
}

#[test]
fn a_pickup_that_equips_the_hand_cannot_also_start_the_gesture_on_its_last_turn() {
    use crate::network::state::tests::validation::accepts_copy;
    let sim = Simulator::new(1).unwrap();
    let mut profile: Value = serde_json::from_slice(&two_items()).unwrap();
    profile["catalog"][1]["usable"] = json!(true);
    profile["catalog"][1]["equip_ticks"] = json!(6);
    let source = serde_json::to_vec(&profile).unwrap();
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut p = Peer::join(&mut r, &source, seat);
        let mut feed = PanelFeed::default();
        p.sync(&mut r);
        show(&mut feed, &p);
        let c = pick(&r, seat, Y, GroundAction::Nearby);
        p.play(&mut r, c);
        r.step(&sim).unwrap();
        let parts = p.parts(&mut r);
        assert!(!accepts_copy(&mut p, &parts, |v| {
            let g = v
                .pointer_mut("/effects/entries/0/effect/ground/result/pickup/gesture")
                .unwrap();
            assert_eq!(*g, json!(false));
            *g = json!(true);
        }));
        assert_eq!(show(&mut feed, &p).notices().len(), 0);
        p.sync(&mut r);
        assert!(p.m.local().unwrap().actor().hands_busy());
        let shown = show(&mut feed, &p);
        assert_eq!(shown.notices().len(), 1);
        assert!(matches!(
            shown.notices().next().unwrap().effect,
            Effect::Ground {
                id: Y,
                result: Transfer::Pickup { gesture: false, .. }
            }
        ));
        assert_eq!(show(&mut feed, &p).notices().len(), 0);
        let cmd = pick(&r, seat, u32::MAX, GroundAction::Nearby);
        p.play(&mut r, cmd);
        r.step(&sim).unwrap();
        p.sync(&mut r);
        let after = show(&mut feed, &p);
        assert_eq!(after.notices().len(), 1);
        assert!(matches!(
            after.notices().next().unwrap().effect,
            Effect::Ground {
                id: u32::MAX,
                result: Transfer::Rejected(native_engine::inventory::Reject::UnknownItem)
            }
        ));
    }
}
