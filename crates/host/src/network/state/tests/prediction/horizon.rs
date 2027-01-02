use super::*;

#[test]
fn overdue_or_overflowed_motion_waits_for_a_complete_replacement_before_replay() {
    let source = rules();
    let mut r = room(&source, 300);
    let mut a = Peer::join(&mut r, &source, 0);
    let sim = Simulator::new(1).unwrap();
    let mut p = Prediction::new(&a.c, &a.m, None).unwrap();
    assert!(a.sync(&mut r).full);
    assert_eq!(p.update(&a.c, &a.m, 0).unwrap().through, 0);
    let go = Command {
        yaw: 1300,
        axes: [0, 1000],
        ..neutral()
    };
    for tick in 1..=128 {
        let request = a.c.play(tick, go).unwrap();
        p.record(&a.c, request).unwrap();
        a.play(&mut r, go);
        r.step(&sim).unwrap();
    }
    let valid = p.update(&a.c, &a.m, 128).unwrap();
    assert_eq!(
        (valid.simulated, valid.through, valid.waiting),
        (128, 128, false)
    );
    matches_owner(&p, &a, &r, &source);
    let before = p.shown(&a.c).unwrap().player().position;
    for tick in [129, 100_000] {
        let late = p.update(&a.c, &a.m, tick).unwrap();
        assert_eq!(
            (late.simulated, late.waiting, late.displacement),
            (0, true, None)
        );
        let unchanged = p.shown(&a.c).unwrap();
        assert_eq!(
            (unchanged.tick(), unchanged.player().position),
            (128, before)
        );
    }
    let req = a.c.play(129, go).unwrap();
    assert!(p.record(&a.c, req).unwrap());
    assert_eq!(p.pending_ticks().count(), 128);
    assert_eq!(p.pending_ticks().next(), Some(2));
    assert!(!p.record(&a.c, a.c.play(1, go).unwrap()).unwrap());
    assert!(p.update(&a.c, &a.m, 128).unwrap().waiting);
    assert!(p.update(&a.c, &a.m, 127).is_err());
    assert_eq!(a.sync(&mut r).tick, 128);
    a.play(&mut r, go);
    r.step(&sim).unwrap();
    let recovered = p.update(&a.c, &a.m, 129).unwrap();
    assert_eq!(
        (recovered.installed, recovered.simulated, recovered.waiting),
        (128, 1, false)
    );
    assert_eq!(p.pending_ticks().collect::<Vec<_>>(), [129]);
    matches_owner(&p, &a, &r, &source);
}

#[test]
fn a_new_late_input_rebuilds_the_affected_history_without_duplicate_jumps() {
    let source = rules();
    let mut r = room(&source, 300);
    let mut a = Peer::join(&mut r, &source, 0);
    let sim = Simulator::new(1).unwrap();
    a.sync(&mut r);
    let mut p = Prediction::new(&a.c, &a.m, None).unwrap();
    let turn = Command {
        axes: [0, 1000],
        yaw: 9000,
        ..neutral()
    };
    let jump = Command {
        jump: true,
        sprint: true,
        ..turn
    };
    let second = a.c.play(2, turn).unwrap();
    let first = a.c.play(1, jump).unwrap();
    p.record(&a.c, second).unwrap();
    send(&mut a, &mut r, second, 2);
    p.update(&a.c, &a.m, 3).unwrap();
    let height = p.shown(&a.c).unwrap().player().position[1];
    send(&mut a, &mut r, first, 1);
    p.record(&a.c, first).unwrap();
    for _ in 1..=3 {
        r.step(&sim).unwrap();
    }
    let fixed = p.update(&a.c, &a.m, 3).unwrap();
    assert_eq!(fixed.simulated, 3);
    assert!(fixed.displacement.unwrap()[1] > 0.);
    assert!(p.shown(&a.c).unwrap().player().position[1] > height);
    matches_owner(&p, &a, &r, &source);
    assert!(!p.record(&a.c, first).unwrap());
    assert_eq!(p.update(&a.c, &a.m, 3).unwrap().simulated, 0);
    for tick in 4..=36 {
        r.step(&sim).unwrap();
        assert_eq!(p.update(&a.c, &a.m, tick).unwrap().simulated, 1);
        matches_owner(&p, &a, &r, &source);
    }
}

#[test]
fn the_first_fresh_snapshot_after_a_long_download_replays_a_future_jump_once() {
    let source = rules();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let sim = Simulator::new(1).unwrap();
    let mut p = Prediction::new(&a.c, &a.m, None).unwrap();
    let parts = a.parts(&mut r);
    for piece in &parts[1..] {
        assert_eq!(a.receive(piece), Progress::Unchanged);
    }
    for tick in 1..=125 {
        r.step(&sim).unwrap();
        if tick % 35 == 0 {
            let _lost = a.pull(&mut r, 0);
        }
    }
    let missing = a.pull(&mut r, 0);
    assert_eq!(a.installed(&missing).tick, 0);
    assert_eq!(a.c.host_tick(), Some(125));
    let request =
        a.c.play(
            130,
            Command {
                jump: true,
                axes: [0, 1000],
                ..neutral()
            },
        )
        .unwrap();
    assert!(p.record(&a.c, request).unwrap());
    send(&mut a, &mut r, request, 130);
    let last = p.update(&a.c, &a.m, 128).unwrap();
    assert_eq!(
        (last.installed, last.through, last.waiting),
        (0, 128, false)
    );
    for tick in 129..=130 {
        let stalled = p.update(&a.c, &a.m, tick).unwrap();
        assert_eq!((stalled.simulated, stalled.waiting), (0, true));
        assert_eq!(p.shown(&a.c).unwrap().tick(), 128);
        assert_eq!(p.pending_ticks().collect::<Vec<_>>(), [130]);
    }
    let new = a.sync(&mut r);
    assert_eq!((new.tick, new.full), (125, false));
    let replay = p.update(&a.c, &a.m, 130).unwrap();
    assert_eq!(
        (replay.through, replay.simulated, replay.waiting),
        (130, 5, false)
    );
    assert_eq!(p.shown(&a.c).unwrap().tick(), 130);
    assert!(p.shown(&a.c).unwrap().player().position[1] > 0.);
    assert_eq!(p.pending_ticks().collect::<Vec<_>>(), [130]);
    for _ in 126..=130 {
        r.step(&sim).unwrap();
    }
    matches_owner(&p, &a, &r, &source);
    a.sync(&mut r);
    assert_eq!(
        p.update(&a.c, &a.m, 130).unwrap().displacement,
        Some([0.; 3])
    );
    assert_eq!(p.pending_ticks().count(), 0);
    assert!(!p.record(&a.c, request).unwrap());
    for tick in 131..=149 {
        r.step(&sim).unwrap();
        p.update(&a.c, &a.m, tick).unwrap();
        matches_owner(&p, &a, &r, &source);
    }
}

#[test]
fn an_overdue_target_still_corrects_a_common_turn_once_without_comparing_different_times() {
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    // In all three cases the local jump at 2 gets lost. Only S(2)
    // can supply the correction at the last displayed position.
    for seen in [3, 2, 1] {
        let mut r = room(&source, 300);
        let mut a = Peer::join(&mut r, &source, 0);
        let mut p = Prediction::new(&a.c, &a.m, None).unwrap();
        assert_eq!(a.sync(&mut r).tick, 0);
        let cmd = Command {
            jump: true,
            axes: [1000, 0],
            ..neutral()
        };
        assert!(p.record(&a.c, a.c.play(2, cmd).unwrap()).unwrap());
        assert_eq!(p.update(&a.c, &a.m, 2).unwrap().through, 2);
        let before = p.shown(&a.c).unwrap().player().position;
        assert!(before[1] > 0.);
        for _ in 1..=seen {
            r.step(&sim).unwrap();
        }
        assert_eq!(a.sync(&mut r).tick, seen);
        let confirmed = a.m.local().unwrap().player.position;
        assert_eq!(confirmed[1], 0.);
        let delayed = p.update(&a.c, &a.m, seen + 129).unwrap();
        assert_eq!(
            (
                delayed.waiting,
                delayed.through,
                delayed.displayed,
                delayed.simulated
            ),
            (true, seen, seen.max(2), 0)
        );
        assert_eq!(
            p.shown(&a.c).unwrap().player().position,
            if seen < 2 { before } else { confirmed }
        );
        let expected = (seen == 2).then(|| std::array::from_fn(|i| confirmed[i] - before[i]));
        assert_eq!(
            delayed.displacement, expected,
            "received {seen} while showing 2"
        );
        for request in [seen + 129, seen + 130] {
            let again = p.update(&a.c, &a.m, request).unwrap();
            assert!(again.waiting);
            assert_eq!(again.displacement, None);
            assert_eq!(again.simulated, 0);
            assert_eq!(again.displayed, seen.max(2));
        }
        if seen < 2 {
            assert_eq!(p.pending_ticks().collect::<Vec<_>>(), [2]);
            r.step(&sim).unwrap();
            assert_eq!(a.sync(&mut r).tick, 2);
            let final_fix = p.update(&a.c, &a.m, 131).unwrap();
            assert_eq!(
                final_fix.displacement,
                Some(std::array::from_fn(|i| a
                    .m
                    .local()
                    .unwrap()
                    .player
                    .position[i]
                    - before[i]))
            );
        }
        assert_eq!(p.pending_ticks().count(), 0);
        matches_owner(&p, &a, &r, &source);
    }
}
