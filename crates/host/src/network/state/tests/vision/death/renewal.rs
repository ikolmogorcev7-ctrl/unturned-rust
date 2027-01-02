//! Doses on either side of a respawn, including a known use in progress.
use super::*;

fn short_dose(amount: u8, ticks: u32) -> Vec<u8> {
    let mut profile: Value = serde_json::from_slice(&during_fall(200)).unwrap();
    let effect = &mut profile["catalog"][0]["action"]["consume"];
    effect["ticks"] = json!(ticks);
    effect["effect"]["vision"] = json!(amount);
    serde_json::to_vec(&profile).unwrap()
}

// A use of the other held item can begin at the first input frame
// after Enter. Its completion is the one carried edit in this life.
fn next_dose(
    r: &mut Room,
    seats: &[Peer; 2],
    sim: &Simulator,
    spawn: u64,
    press: u64,
    picture: u64,
) {
    for tick in r.active().game().tick() + 1..=picture {
        if tick == spawn {
            for a in seats {
                a.play(r, enter());
            }
        } else if tick > spawn {
            for (seat, a) in seats.iter().enumerate() {
                let mut cmd = input(r, seat);
                if tick == press {
                    let click = cmd.presses.as_mut().unwrap();
                    assert!(click.hand.is_some());
                    click.primary = true;
                    click.primary_released = true;
                }
                a.play(r, cmd);
            }
        }
        r.step(sim).unwrap();
    }
}

#[test]
fn an_observed_death_leaves_no_room_to_move_a_new_dose_to_an_earlier_life() {
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for (spawn, elapsed, strength, ticks, real, bad) in [
        (223, 9, 1, 1, (1, 1, 2), (0, 0, 0)),
        (223, 9, 1, 1, (1, 1, 2), (2, 1, 2)),
        (223, 71, 1, 1, (0, 2, 15), (0, 0, 0)),
        (223, 71, 1, 1, (0, 2, 15), (2, 1, 15)),
        (232, 9, 1, 1, (1, 1, 2), (0, 0, 0)),
        (232, 71, 3, 1, (2, 1, 15), (0, 2, 15)),
        (232, 71, 3, 1, (2, 1, 15), (1, 1, 15)),
        (223, 19, 3, 12, (3, 1, 4), (3, 1, 3)),
        (223, 19, 3, 12, (3, 1, 4), (3, 1, 2)),
    ] {
        let source = short_dose(strength, ticks);
        let dose = if ticks == 12 { 29 } else { 20 };
        let (mut r, mut seats) = dosed(&sim, &source, 11, dose);
        through(&mut r, &sim, 222, 222);
        for a in &mut seats {
            assert_eq!(unpack(&a.parts(&mut r))["doses"], 1);
            assert_eq!(a.sync(&mut r).tick, 222);
            assert!(!a.m.local().unwrap().life.alive());
        }
        let tick = spawn + elapsed;
        next_dose(&mut r, &seats, &sim, spawn, spawn + 1, tick);
        for a in &mut seats {
            let parts = a.parts(&mut r);
            let image = unpack(&parts);
            assert_eq!(image["respawned_at"], spawn);
            assert_eq!(image["doses"], 2);
            let timers = &image["personal"]["life"]["timers"];
            assert_eq!(timers["vision"]["remaining"], real.0);
            assert_eq!(timers["vision"]["revision"], real.1);
            assert_eq!(timers["last_view"], real.2);
            if validation::accepts_copy(a, &parts, |img| {
                let t = &mut img["personal"]["life"]["timers"];
                t["vision"]["remaining"] = json!(bad.0);
                t["vision"]["revision"] = json!(bad.1);
                t["last_view"] = json!(bad.2);
            }) {
                accepted.push((a.id, tick, bad));
            } else {
                assert_eq!(a.m.local().unwrap().tick, 222);
                assert_eq!(a.sync(&mut r).tick, tick);
                assert_eq!(a.m.local().unwrap().life.vision().remaining, real.0);
            }
        }
    }
    assert!(
        accepted.is_empty(),
        "accepted wrong dose after death: {accepted:?}"
    );
}

#[test]
fn the_same_single_dose_can_be_taken_late_in_the_interval() {
    let sim = Simulator::new(1).unwrap();
    let source = short_dose(1, 1);
    for (press, tick, remaining, rev, last) in [
        (228, 294, 1, 1, 3),
        (228, 299, 0, 2, 16),
        (289, 294, 1, 1, 15),
    ] {
        let (mut r, mut seats) = dosed(&sim, &source, 11, 20);
        through(&mut r, &sim, 222, 222);
        for a in &mut seats {
            assert_eq!(a.sync(&mut r).tick, 222);
        }
        // The snapshots do not say which input frame began the use.
        // The same item can expire at frame 15 or be consumed at frame 15.
        next_dose(&mut r, &seats, &sim, 223, press, tick);
        for a in &mut seats {
            let image = unpack(&a.parts(&mut r));
            assert_eq!(image["respawned_at"], 223);
            assert_eq!(image["doses"], 2);
            let timers = &image["personal"]["life"]["timers"];
            assert_eq!(timers["vision"]["remaining"], remaining);
            assert_eq!(timers["vision"]["revision"], rev);
            assert_eq!(timers["last_view"], last);
            assert_eq!(a.sync(&mut r).tick, tick);
        }
    }
}

#[test]
fn a_new_held_item_can_complete_on_sample_two_and_expire_on_fifteen() {
    let sim = Simulator::new(1).unwrap();
    let source = short_dose(1, 1);
    // Also cross the respawn without any intervening picture. Older
    // consumed items count on this connection, not in this life.
    for pictures in [
        &[227, 232, 293, 294][..],
        &[232],
        &[293],
        &[294],
        &[227, 294],
    ] {
        let (mut r, mut seats) = dosed(&sim, &source, 11, 20);
        through(&mut r, &sim, 222, 222);
        for &t in pictures {
            next_dose(&mut r, &seats, &sim, 223, 224, t);
            for a in &mut seats {
                let parts = a.parts(&mut r);
                let img = unpack(&parts);
                let life = &img["personal"]["life"];
                let timers = &life["timers"];
                let (frame, amount, rev, when) = match t {
                    227 => (1, 0, 0, 0),
                    232 => (2, 1, 1, 2),
                    293 => (14, 1, 1, 2),
                    _ => (15, 0, 2, 15),
                };
                assert_eq!(life["frame"], frame);
                assert_eq!(timers["vision"]["remaining"], amount);
                assert_eq!(timers["vision"]["revision"], rev);
                assert_eq!(timers["last_view"], when);
                assert_eq!(img["doses"], if t < 232 { 1 } else { 2 });
                if t == 294 && !pictures.contains(&293) {
                    assert_eq!(
                        a.m.local().unwrap().tick,
                        if pictures.contains(&227) { 227 } else { 0 }
                    );
                    reject(a, &parts, (1, 1, 2));
                    reject(a, &parts, (0, 2, 14));
                    if pictures.contains(&227) {
                        // This time both pictures are from the new life.
                        // There is exactly one edit and only one possible dose.
                        reject(a, &parts, (2, 1, 15));
                    }
                }
                assert_eq!(a.sync(&mut r).tick, t);
            }
        }
    }
}

#[test]
fn a_weaker_dose_can_renew_a_stronger_one_across_a_gap() {
    let sim = Simulator::new(1).unwrap();
    let mut profile: Value = serde_json::from_slice(&medicine(5)).unwrap();
    let mut weaker = profile["catalog"][0].clone();
    weaker["definition"]["id"] = json!(43);
    weaker["action"]["consume"]["effect"]["vision"] = json!(1);
    profile["catalog"].as_array_mut().unwrap().push(weaker);
    profile["items"][1]["kind"] = json!(43);
    let source = serde_json::to_vec(&profile).unwrap();
    let mut accepted = Vec::new();
    for (seat, bad) in (0..2).flat_map(|i| [3, 5, 6].map(|v| (i, v))) {
        let (mut r, mut seats) = dosed(&sim, &source, 11, 29);
        let a = &mut seats[seat];
        a.sync(&mut r);
        assert_eq!(a.m.local().unwrap().life.vision().remaining, 5);
        for tick in 30..=154 {
            let mut cmd = input(&r, seat);
            if tick == 30 {
                cmd.slot = Some(3);
            }
            if tick == 65 {
                let click = cmd.presses.as_mut().unwrap();
                assert!(click.hand.is_some());
                click.primary = true;
                click.primary_released = true;
            }
            a.play(&mut r, cmd);
            r.step(&sim).unwrap();
            if tick == 82 {
                let current = r.active().game().seat_vision(a.id).unwrap();
                assert_eq!((current.remaining, current.revision), (5, 2));
            }
        }
        let parts = a.parts(&mut r);
        let img = unpack(&parts);
        let t = &img["personal"]["life"]["timers"];
        assert_eq!(img["doses"], 2);
        assert_eq!(t["vision"]["remaining"], 4);
        assert_eq!(t["vision"]["revision"], 2);
        assert_eq!(t["last_view"], 30);
        // The second dose is weaker. With a last update at 30, four
        // remains possible whether the renewal was at 17 or at 30.
        if validation::accepts_copy(a, &parts, |x| {
            x["personal"]["life"]["timers"]["vision"]["remaining"] = json!(bad)
        }) {
            accepted.push((seat, bad));
        } else {
            assert_eq!(a.sync(&mut r).tick, 154);
            assert_eq!(a.m.local().unwrap().life.vision().remaining, 4);
        }
    }
    assert!(
        accepted.is_empty(),
        "accepted impossible renewal: {accepted:?}"
    );
}

#[test]
fn an_already_started_dose_keeps_its_finish_frame_across_a_gap() {
    let source = during_fall(200);
    let sim = Simulator::new(1).unwrap();
    // A three-period use starts on frame one. From either checkpoint,
    // a restarted use would finish later than the real one.
    for seen in [227, 232] {
        let (mut r, mut seats) = dosed(&sim, &source, 11, 29);
        through(&mut r, &sim, 222, 222);
        next_dose(&mut r, &seats, &sim, 223, 224, seen);
        for a in &mut seats {
            assert_eq!(a.sync(&mut r).tick, seen);
            let player = a.m.local().unwrap();
            let active = player.actor().using.as_ref().unwrap();
            assert_eq!(active.finish_frame(), 4);
            assert_eq!(player.life.input_frame(), if seen == 227 { 1 } else { 2 });
            assert_eq!(player.life.vision(), Default::default());
        }
        next_dose(&mut r, &seats, &sim, 223, 224, 242);
        for a in &mut seats {
            let parts = a.parts(&mut r);
            let img = unpack(&parts);
            assert_eq!(img["doses"], 2);
            assert_eq!(img["personal"]["life"]["timers"]["last_view"], 4);
            reject(a, &parts, (3, 1, 3));
            assert_eq!(a.m.local().unwrap().tick, seen);
            assert_eq!(a.sync(&mut r).tick, 242);
            let player = a.m.local().unwrap();
            assert!(player.actor().using.is_none());
            assert_eq!(
                (
                    player.life.vision().remaining,
                    player.life.vision().revision
                ),
                (3, 1)
            );
        }
    }
}

#[test]
fn the_same_press_waiting_or_in_progress_can_renew_on_the_expiry_sample() {
    let source = medicine(1);
    let sim = Simulator::new(1).unwrap();
    // The second press arrives on 76. Only the sample on 77 actually
    // starts the three-frame use. On 92, expiry and renewal coincide.
    for seen in [76, 77] {
        let (mut r, mut seats) = dosed(&sim, &source, 11, 29);
        for tick in 30..=94 {
            for (seat, a) in seats.iter().enumerate() {
                let mut cmd = input(&r, seat);
                if tick == 76 {
                    let click = cmd.presses.as_mut().unwrap();
                    assert!(click.hand.is_some());
                    click.primary = true;
                    click.primary_released = true;
                }
                a.play(&mut r, cmd);
            }
            r.step(&sim).unwrap();
            if tick == seen {
                for a in &mut seats {
                    assert_eq!(a.sync(&mut r).tick, seen);
                    let player = a.m.local().unwrap();
                    assert_eq!(player.life.input_frame(), if seen == 76 { 15 } else { 16 });
                    assert_eq!(
                        player.actor().using.as_ref().map(|u| u.finish_frame()),
                        (seen == 77).then_some(19)
                    );
                }
            }
        }
        for a in &mut seats {
            let parts = a.parts(&mut r);
            reject(a, &parts, (1, 2, 18));
            assert_eq!(a.m.local().unwrap().tick, seen);
            let image = unpack(&parts);
            assert_eq!(image["personal"]["life"]["timers"]["last_view"], 19);
            assert_eq!(image["doses"], 2);
            assert_eq!(a.sync(&mut r).tick, 94);
            let v = a.m.local().unwrap().life.vision();
            assert_eq!((v.remaining, v.revision), (1, 3));
        }
    }
}

// Two applications can either overlap (the second starts a new
// countdown) or run out separately. Observe them on both seats with
// and without a snapshot immediately before the final expiry.
#[test]
fn the_last_expiry_after_two_uses_needs_both_a_notification_and_enough_time() {
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for (second, finish, last, rev, early) in [
        (65, 144, 30, 3, 14),
        (76, 154, 32, 4, 26), // New dose on the exact expiry at sample 19.
        (125, 202, 42, 4, 26),
    ] {
        for (start, continuous) in [(0, false), (0, true), (222, false)] {
            let source = short_dose(1, 12);
            let mut r = room(&source, 500);
            let mut seats = [0, 1].map(|i| Peer::join(&mut r, &source, i));
            if start != 0 {
                through(&mut r, &sim, 222, 222);
            }
            for p in &mut seats {
                assert_eq!(p.sync(&mut r).tick, start);
            }
            for tick in 1..=finish {
                for (i, p) in seats.iter().enumerate() {
                    if start != 0 && tick == 1 {
                        p.play(&mut r, enter());
                        continue;
                    }
                    let mut cmd = input(&r, i);
                    if tick == 2 {
                        cmd.slot = Some(2);
                    }
                    if tick == 11 || tick == second {
                        let click = cmd.presses.as_mut().unwrap();
                        assert!(click.hand.is_some());
                        click.primary = true;
                        click.primary_released = true;
                    }
                    p.play(&mut r, cmd);
                }
                r.step(&sim).unwrap();
                if tick + 1 == finish && continuous {
                    for p in &mut seats {
                        assert_eq!(p.sync(&mut r).tick, start + tick);
                        let v = p.m.local().unwrap().life.vision();
                        assert_eq!((v.remaining, v.revision), (1, rev - 1));
                    }
                }
            }
            for (i, p) in seats.iter_mut().enumerate() {
                let shown = if continuous {
                    start + finish - 1
                } else {
                    start
                };
                let parts = p.parts(&mut r);
                let image = unpack(&parts);
                assert_eq!(image["doses"], 2);
                let timer = &image["personal"]["life"]["timers"];
                assert_eq!(timer["last_view"], last);
                assert_eq!(timer["vision"]["remaining"], 0);
                assert_eq!(timer["vision"]["revision"], rev);
                // One copy omits the expiry. The other preserves its
                // count but leaves too little time even if a new
                // dose can arrive on the previous expiry sample.
                let mut wrong = None;
                for (events, when) in [(2, last), (rev, early + u64::from(start != 0))] {
                    if validation::accepts_copy(p, &parts, |x| {
                        let timers = &mut x["personal"]["life"]["timers"];
                        timers["vision"]["revision"] = json!(events);
                        timers["last_view"] = json!(when);
                    }) {
                        wrong = Some((i, shown, start + finish, events, when));
                        break;
                    }
                    assert_eq!(p.m.local().unwrap().tick, shown);
                }
                if let Some(bad) = wrong {
                    accepted.push(bad);
                    continue;
                }
                assert_eq!(p.sync(&mut r).tick, start + finish);
                let player = p.m.local().unwrap();
                assert!(player.actor().state.items().is_empty());
                assert_eq!(player.life.vision().revision, rev);
                assert_eq!(player.life.vision().remaining, 0);
            }
        }
    }
    assert!(
        accepted.is_empty(),
        "impossible final expiration accepted: {accepted:?}"
    );
}
