use super::*;

#[test]
fn skipped_updates_and_skipped_displays_keep_explicit_edits_and_respect_a_local_open() {
    use Cadence::*;
    let src = source();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        for rate in [Every, SkipDraw, SkipWire, OpenHalfway, ClosedHalfway] {
            for (first, reassign) in [
                (First::Clear, false),
                (First::Refuse, false),
                (First::Idle, false),
                (First::Reassign, true),
                (First::Clear, true),
            ] {
                let mut r = room(&src, 60);
                let mut a = Peer::join(&mut r, &src, seat);
                a.sync(&mut r);
                let mut screen = Display::default();
                let (commands, left, moving, x, last, rev) = route_keys(&a, first, reassign);
                assert_eq!(screen.show(&a, false), [Some(left), None]);
                for (tick, cmd) in (1..=4).zip(commands) {
                    a.play(&mut r, cmd);
                    r.step(&sim).unwrap();
                    let half = tick == 2 && matches!(rate, OpenHalfway | ClosedHalfway);
                    if tick == 4 || half || matches!(rate, Every | SkipDraw) {
                        assert_eq!(a.sync(&mut r).tick, tick);
                    }
                    if tick < 4 && (half || rate == Every) {
                        let now = screen.show(&a, half && rate == OpenHalfway);
                        if tick == 2 {
                            assert_eq!(now, [None, None]);
                            assert_eq!(screen.show(&a, false), now);
                        }
                    }
                }
                let remembers = first != First::Clear && rate != OpenHalfway;
                let wanted = [remembers.then_some(moving), Some(last)];
                assert_eq!(screen.show(&a, false), wanted, "{seat} {rate:?} {first:?}");
                assert_eq!(screen.show(&a, false), wanted);
                if remembers {
                    assert_eq!(screen.keys.get(0).unwrap().cell, [x, 0]);
                } else {
                    assert!(screen.keys.get(0).is_none());
                }
                // The next actual assignment, unlike a repeat of S4,
                // can restore an address discarded at a prior opening.
                a.play(&mut r, bind_key(rev + 2, 0, Some(moving)));
                r.step(&sim).unwrap();
                a.sync(&mut r);
                assert_eq!(screen.show(&a, false), [Some(moving), Some(last)]);
                assert_eq!(screen.show(&a, true), [Some(moving), Some(last)]);
            }
        }
    }
}

#[test]
fn an_unread_clear_survives_more_than_eight_other_edits_and_a_later_rejection() {
    let src = source();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        for intermediate in [true, false] {
            let mut r = room(&src, 60);
            let mut a = Peer::join(&mut r, &src, seat);
            let mut b = Peer::join(&mut r, &src, 1 - seat);
            a.sync(&mut r);
            b.sync(&mut r);
            let mut screen = Display::default();
            let (_, left, _, _, right, rev) = route_keys(&a, First::Clear, false);
            assert_eq!(screen.show(&a, false), [Some(left), None]);
            for tick in 1..=13 {
                let cmd = match tick {
                    1 => bind_key(rev, 0, None),
                    13 => bind_key(rev, 0, Some(999)),
                    _ => bind_key(rev, 1, (tick % 2 == 0).then_some(right)),
                };
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
                if intermediate && tick < 13 {
                    a.sync(&mut r);
                }
            }
            let parts = a.parts(&mut r);
            let data = unpack(&parts);
            if intermediate {
                assert!(data.get("shortcuts").is_none());
            } else {
                assert_eq!(data["shortcuts"][0]["tick"], 1);
                assert_eq!(data["shortcuts"][1]["tick"], 12);
                assert_eq!(data["shortcuts"].as_array().unwrap().len(), 8);
            }
            a.sync(&mut r);
            assert_eq!(screen.show(&a, false), [None, Some(right)]);
            assert!(screen.keys.get(0).is_none());
            assert!(unpack(&b.parts(&mut r)).get("shortcuts").is_none());
            b.sync(&mut r);
            assert!(b.m.local().unwrap().actor().last_binding().is_none());
            let next = message(&mut r, a.id, a.c.leave().unwrap());
            assert_eq!(a.receive(&next), Progress::Control(Change::Closed));
            let mut fresh = Peer::join(&mut r, &src, seat);
            assert!(unpack(&fresh.parts(&mut r)).get("shortcuts").is_none());
            assert!(fresh.sync(&mut r).full);
            assert!(
                screen
                    .feed
                    .present(&fresh.m.snapshot().unwrap(), None, |_, _| true)
                    .is_err()
            );
            assert_eq!(Display::default().show(&fresh, false), [None, Some(right)]);
        }
    }
}

#[test]
fn partial_delivery_does_not_consume_a_later_clear_or_overwrite_a_frozen_picture() {
    let src = source();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&src, 60);
        let mut a = Peer::join(&mut r, &src, seat);
        a.sync(&mut r);
        let mut screen = Display::default();
        let (_, left, _, _, right, rev) = route_keys(&a, First::Clear, false);
        assert_eq!(screen.show(&a, false), [Some(left), None]);
        a.play(&mut r, bind_key(rev, 0, Some(right)));
        r.step(&sim).unwrap();
        let parts = a.parts(&mut r);
        for p in &parts[1..] {
            assert_eq!(a.receive(p), Progress::Unchanged);
        }
        assert_eq!(screen.show(&a, false), [Some(left), None]);
        a.play(&mut r, bind_key(rev, 0, None));
        r.step(&sim).unwrap();
        a.play(&mut r, bind_key(rev, 1, Some(left)));
        r.step(&sim).unwrap();
        let repeat = a.parts(&mut r);
        assert_eq!(parts.len(), repeat.len());
        for (now, first) in repeat.iter().zip(&parts) {
            let (h, data) = Header::parse(first).unwrap();
            let (h2, data2) = Header::parse(now).unwrap();
            assert_eq!(h.host_tick, 1);
            assert_eq!(h2, Header { host_tick: 3, ..h });
            assert_eq!(data, data2);
        }
        assert_eq!(a.installed(&parts[0]).tick, 1);
        assert_eq!(screen.show(&a, false), [Some(right), None]);
        let frozen = a.m.snapshot().unwrap();
        let mut delayed = Display::default();
        assert_eq!(delayed.show(&a, false), [Some(right), None]);
        a.sync(&mut r);
        let original = delayed.feed.present(&frozen, None, |_, _| true).unwrap();
        original.update_shortcuts(&mut delayed.keys);
        assert_eq!(delayed.keys.get(0).unwrap().cell, [2, 0]);
        for p in &parts {
            assert_eq!(a.receive(p), Progress::Unchanged);
        }
        assert_eq!(delayed.show(&a, false), [None, Some(left)]);
        assert_eq!(screen.show(&a, false), [None, Some(left)]);
        assert_eq!(screen.keys.get(0), None);
        assert!(screen.feed.present(&frozen, None, |_, _| true).is_err());
    }
}

#[test]
fn the_next_life_on_the_same_link_starts_with_the_actual_keys_only() {
    let mut profile: Value = serde_json::from_slice(&source()).unwrap();
    profile["catalog"].as_array_mut().unwrap().push(json!({
        "definition":{"id":42,"size":[1,1]},"usable":true,"equip_ticks":6,
        "action":{"consume":{"ticks":12,"effect":{"virus":100,"bleeding":true}}}
    }));
    profile["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":4,"kind":42,"place":{"page":2,"cell":[4,0]}}));
    profile["shortcuts"][2] = json!(4);
    let src = overflow::physical(profile);
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&src, 20_000);
        let mut a = Peer::join(&mut r, &src, seat);
        a.sync(&mut r);
        let (_, left, _, _, right, rev) = route_keys(&a, First::Clear, false);
        let mut screens = [Display::default(), Display::default()];
        for display in &mut screens {
            display.show(&a, false);
        }
        for tick in 1..=35 {
            let mut cmd = input(&r, seat);
            match tick {
                1 => cmd.slot = Some(4),
                2 => cmd.control = bind_key(rev, 0, Some(right)).control,
                3 => cmd.inventory = slide(rev, right, 1).inventory,
                4 => cmd.inventory = slide(rev + 1, right, 2).inventory,
                11 => {
                    let keys = cmd.presses.as_mut().unwrap();
                    assert!(keys.hand.is_some());
                    keys.primary = true;
                    keys.primary_released = true;
                }
                _ => {}
            }
            a.play(&mut r, cmd);
            r.step(&sim).unwrap();
        }
        a.sync(&mut r);
        let old = a.m.snapshot().unwrap();
        assert_eq!(old.local().actor().state.items().len(), 3);
        assert!(old.local().actor().quick().iter().all(|key| key.is_none()));
        for display in &mut screens {
            assert_eq!(display.show(&a, false), [Some(right), None]);
        }
        for _ in 35..4415 {
            r.step(&sim).unwrap();
        }
        assert_eq!(r.active().game().snapshot(seat).unwrap().vitals.health, 0);
        a.sync(&mut r);
        assert_eq!(screens[0].show(&a, false), [None, None]);
        a.play(
            &mut r,
            Command {
                respawn: true,
                ..Default::default()
            },
        );
        r.step(&sim).unwrap();
        assert_eq!(a.sync(&mut r).tick, 4416);
        let fresh = a.m.snapshot().unwrap();
        assert_eq!(old.link(), fresh.link());
        assert!(fresh.local().life.alive());
        for display in &mut screens {
            assert_eq!(display.show(&a, false), [None, None]);
            assert_eq!(display.keys.get(0), None);
        }
        let rev = fresh.local().actor().state.gameplay_revision();
        for (index, id, result) in [
            (1, left, [None, Some(left)]),
            (0, right, [Some(right), Some(left)]),
        ] {
            a.play(&mut r, bind_key(rev, index, Some(id)));
            r.step(&sim).unwrap();
            a.sync(&mut r);
            for display in &mut screens {
                assert_eq!(display.show(&a, false), result);
            }
        }
    }
}
