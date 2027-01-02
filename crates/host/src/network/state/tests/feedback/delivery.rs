use super::*;

// Publisher lag and display lag are independent. Compare all four
// combinations with the same successful and unsuccessful commands.
#[test]
fn the_bounded_history_counts_only_results_missing_from_this_display() {
    use crate::network::state::feedback::HISTORY;
    use native_engine::inventory::{Reject, actor::Control};
    let limit = HISTORY as u64;
    let source = two_items();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        for batch in [1, 11, limit - 1, limit, limit + 1, limit + 7] {
            let mut r = room(&source, 600);
            let mut p = Peer::join(&mut r, &source, seat);
            let mut other = Peer::join(&mut r, &source, 1 - seat);
            let mut screen = PanelFeed::default();
            let mut interested = PanelFeed::default();
            let mut outside = PanelFeed::default();
            p.sync(&mut r);
            other.sync(&mut r);
            show(&mut screen, &p);
            show(&mut interested, &p);
            show(&mut outside, &other);
            let revision = p.m.local().unwrap().actor().state.gameplay_revision();
            let mut earlier = 0;
            let mut counts = [0u64; 2];
            for tick in 1..=limit + 7 {
                let item = (tick % 3 == 0).then_some(999);
                p.play(
                    &mut r,
                    Command {
                        control: Some((revision, Control::Bind { index: 0, item })),
                        ..neutral()
                    },
                );
                r.step(&sim).unwrap();
                if tick % batch == 0 || tick == limit + 7 {
                    if tick == 11 && batch == 11 {
                        let parts = p.parts(&mut r);
                        assert!(!crate::network::state::tests::validation::accepts_copy(
                            &mut p,
                            &parts,
                            |data| {
                                let error = data
                                    .pointer_mut("/effects/entries/2/effect/binding/error")
                                    .unwrap();
                                assert_eq!(*error, json!("UnknownItem"));
                                *error = Value::Null;
                            }
                        ));
                        assert_eq!(show(&mut interested, &p).notices().len(), 0);
                    }
                    p.sync(&mut r);
                    let shown = show(&mut interested, &p);
                    assert_eq!(shown.missed(), (tick - earlier).saturating_sub(limit));
                    assert_eq!(shown.notices().len() as u64, (tick - earlier).min(limit));
                    assert_eq!(shown.suppressed(), 0);
                    for (n, t) in shown.notices().zip(earlier + 1 + shown.missed()..=tick) {
                        let item = (t % 3 == 0).then_some(999);
                        assert_eq!(
                            *n,
                            Notice {
                                tick: t,
                                effect: Effect::Binding {
                                    index: 0,
                                    item,
                                    error: item.map(|_| Reject::UnknownItem)
                                }
                            }
                        );
                    }
                    counts[0] += shown.notices().len() as u64;
                    counts[1] += shown.missed();
                    assert_eq!(show(&mut interested, &p).notices().len(), 0);
                    earlier = tick;
                }
            }
            // Every tested interval over the cap contains one full batch
            // and at most six more turns. A lost item at 129 does not
            // suppress the six results in the subsequent delivery.
            let lost = batch.saturating_sub(limit);
            assert_eq!(counts, [limit + 7 - lost, lost]);
            let shown = show(&mut screen, &p);
            assert_eq!(
                shown.notices().map(|n| n.tick).collect::<Vec<_>>(),
                (8..=limit + 7).collect::<Vec<_>>()
            );
            assert_eq!((shown.missed(), shown.suppressed()), (7, 0));
            let again = show(&mut screen, &p);
            assert_eq!(
                (again.notices().len(), again.missed(), again.suppressed()),
                (0, 0, 0)
            );
            other.sync(&mut r);
            let alone = show(&mut outside, &other);
            assert_eq!(
                (alone.notices().len(), alone.missed(), alone.suppressed()),
                (0, 0, 0)
            );

            // A new presentation deliberately suppresses everything that
            // predates its first frame, even when the tail has wrapped.
            let newborn = show(&mut PanelFeed::default(), &p);
            assert_eq!(
                (
                    newborn.notices().len(),
                    newborn.missed(),
                    newborn.suppressed()
                ),
                (0, 0, limit + 7)
            );
        }
    }
}

#[test]
fn the_next_life_may_begin_and_end_between_two_dead_pictures() {
    use native_engine::inventory::actor::Control;
    let sim = Simulator::new(1).unwrap();
    let mut profile: Value = serde_json::from_slice(&two_items()).unwrap();
    // Distinct kinds avoid automatically selecting the second dose.
    for (i, id) in [42, 43].into_iter().enumerate() {
        profile["catalog"].as_array_mut().unwrap().push(json!({
            "definition":{"id":id,"size":[1,1]},"usable":true,"equip_ticks":6,
            "action":{"consume":{"ticks":12,"effect":{"virus":100,"bleeding":true}}}
        }));
        profile["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":i+1,"kind":id,"place":{"page":2,"cell":[4,i]}}));
        profile["shortcuts"][i] = json!(i + 1);
    }
    let source = overflow::physical(profile);
    for seat in 0..2 {
        let mut r = room(&source, 20_000);
        let mut p = Peer::join(&mut r, &source, seat);
        let mut fast = PanelFeed::default();
        let mut slow = PanelFeed::default();
        p.sync(&mut r);
        let x =
            *p.m.ground()
                .iter()
                .find(|(_, body)| body.pose.kind == 13)
                .unwrap()
                .0;
        show(&mut fast, &p);
        show(&mut slow, &p);
        for tick in 1..=8832 {
            match tick {
                1 | 4417 => p.play(
                    &mut r,
                    Command {
                        slot: Some(if tick == 1 { 2 } else { 3 }),
                        ..neutral()
                    },
                ),
                11 | 4427 => {
                    let mut tap = input(&r, seat);
                    let edge = tap.presses.as_mut().unwrap();
                    assert!(edge.hand.is_some());
                    edge.primary = true;
                    edge.primary_released = true;
                    p.play(&mut r, tap);
                }
                4416 | 8832 => p.play(
                    &mut r,
                    Command {
                        respawn: true,
                        ..Default::default()
                    },
                ),
                4420 => {
                    let rev = r.active().game().snapshot(seat).unwrap().revision;
                    p.play(
                        &mut r,
                        Command {
                            control: Some((
                                rev,
                                Control::Bind {
                                    index: 0,
                                    item: None,
                                },
                            )),
                            ..neutral()
                        },
                    );
                }
                4421 => {
                    let take = pick(&r, seat, x, GroundAction::Nearby);
                    p.play(&mut r, take);
                }
                _ => {}
            }
            r.step(&sim).unwrap();
            if !matches!(tick, 4415 | 4416 | 4421 | 8831 | 8832) {
                continue;
            }
            assert_eq!(p.sync(&mut r).tick, tick);
            let alive = !matches!(tick, 4415 | 8831);
            assert_eq!(
                p.m.local().unwrap().life.alive(),
                alive,
                "seat {seat} tick {tick}"
            );
            let now = show(&mut fast, &p);
            if tick == 4421 {
                let mut it = now.notices();
                assert_eq!(it.len(), 2);
                assert!(matches!(
                    it.next().unwrap().effect,
                    Effect::Binding { error: None, .. }
                ));
                assert!(
                    matches!(it.next().unwrap().effect,Effect::Ground{id,result:Transfer::Pickup{gesture:false,..}} if id==x)
                );
            } else {
                assert_eq!(
                    (now.notices().len(), now.missed(), now.suppressed()),
                    (0, 0, 0)
                );
            }
            if matches!(tick, 4415 | 8831 | 8832) {
                let delayed = show(&mut slow, &p);
                assert!(delayed.reset);
                assert_eq!(
                    (
                        delayed.notices().len(),
                        delayed.missed(),
                        delayed.suppressed()
                    ),
                    (0, 0, if tick == 8831 { 2 } else { 0 })
                );
                let again = show(&mut slow, &p);
                assert_eq!((again.notices().len(), again.suppressed()), (0, 0));
            }
        }
    }
}

#[test]
fn the_first_drop_in_a_truncated_history_can_follow_an_omitted_pickup() {
    use crate::network::state::feedback::HISTORY;
    use native_engine::inventory::actor::Control;
    let sim = Simulator::new(1).unwrap();
    let source = two_items();
    let end = HISTORY as u64 + 1;
    for seat in 0..2 {
        let mut r = room(&source, 600);
        let mut p = Peer::join(&mut r, &source, seat);
        let mut feed = PanelFeed::default();
        p.sync(&mut r);
        show(&mut feed, &p);
        assert!(p.m.ground().contains_key(&X));
        for tick in 1..=end {
            let cmd = if tick == 1 {
                pick(&r, seat, X, GroundAction::Nearby)
            } else if tick == end {
                pick(&r, seat, X, GroundAction::Drop)
            } else {
                Command {
                    control: Some((
                        r.active().game().snapshot(seat).unwrap().revision,
                        Control::Bind {
                            index: 0,
                            item: None,
                        },
                    )),
                    ..neutral()
                }
            };
            p.play(&mut r, cmd);
            r.step(&sim).unwrap();
        }
        p.sync(&mut r);
        let current = show(&mut feed, &p);
        assert_eq!((current.missed(), current.notices().len()), (1, HISTORY));
        assert_eq!(p.m.ground()[&X].appeared, end);
        assert!(
            matches!(current.notices().last(),Some(Notice{tick,effect:Effect::Ground{id:X,result:Transfer::Drop{..}}}) if *tick==end)
        );
        assert_eq!(show(&mut feed, &p).notices().len(), 0);
    }
}
