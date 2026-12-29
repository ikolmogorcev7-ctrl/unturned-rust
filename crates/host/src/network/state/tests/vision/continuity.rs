use super::*;

#[test]
fn an_expiry_and_renewal_in_one_turn_use_one_new_mapping() {
    let source = medicine(1);
    let mut r = room(&source, 240);
    let sim = Simulator::new(1).unwrap();
    let mut a = Peer::join(&mut r, &source, 0);
    a_fresh_seat(&mut a, &mut r);
    let seq = VisionSequence::new(Some(2));
    for tick in 1..=92 {
        play(&mut r, &a, tick, 76, &sim);
        if tick == 2 {
            let parts = a.parts(&mut r);
            assert!(!validation::accepts_copy(&mut a, &parts, |data| {
                assert!(data.get("doses").is_none());
                data["doses"] = json!(1);
            }));
            a.sync(&mut r);
        }
        if tick == 91 {
            a.sync(&mut r);
            let image = a.m.snapshot().unwrap();
            let vision = image.local().life.vision();
            assert_eq!((vision.remaining, vision.revision), (1, 1));
            let ctrl = image.vision(&seq).controls;
            assert_eq!((ctrl.yaw, ctrl.swap), (1., false));
        }
    }
    let parts = a.parts(&mut r);
    for wrong in [1, 3] {
        assert!(!validation::accepts_copy(&mut a, &parts, |data| {
            assert_eq!(data["doses"], 2);
            data["doses"] = json!(wrong);
        }));
        assert_eq!(a.m.local().unwrap().tick, 91);
    }
    assert_eq!(a.sync(&mut r).tick, 92);
    let image = a.m.snapshot().unwrap();
    let vision = image.local().life.vision();
    assert_eq!((vision.remaining, vision.revision), (1, 3));
    let ctrl = image.vision(&seq).controls;
    assert_eq!((ctrl.yaw, ctrl.swap), (-1., true));
}

#[test]
fn the_next_life_can_reuse_a_revision_on_the_same_link_without_reusing_a_dose() {
    // Illness and bleeding while the controls are altered. The next life
    // starts from the same spawn, with the remaining copy in the same slot.
    let mut profile: Value = serde_json::from_slice(&medicine(255)).unwrap();
    let effect = &mut profile["catalog"][0]["action"]["consume"]["effect"];
    effect["virus"] = json!(100);
    effect["bleeding"] = json!(true);
    let source = serde_json::to_vec(&profile).unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 20_000);
    let mut a = Peer::join(&mut r, &source, 0);
    a_fresh_seat(&mut a, &mut r);
    let seq = VisionSequence::new(Some(2));
    for tick in 1..=35 {
        play(&mut r, &a, tick, 0, &sim);
    }
    a.sync(&mut r);
    let first = a.m.snapshot().unwrap();
    assert_eq!(first.local().life.vision().revision, 1);
    assert!(!first.vision(&seq).controls.swap);
    for _ in 0..250 {
        if r.active().game().snapshot(0).unwrap().vitals.health == 0 {
            break;
        }
        for _ in 0..60 {
            r.step(&sim).unwrap();
        }
    }
    assert_eq!(r.active().game().snapshot(0).unwrap().vitals.health, 0);
    let dead = r.active().game().seat_vision(a.id).unwrap();
    let checkpoint = r.active().game().tick();
    eprintln!(
        "checked death at {checkpoint}, remaining={}",
        dead.remaining
    );
    assert_eq!((checkpoint, dead.remaining), (4415, 186));
    a.play(
        &mut r,
        Command {
            respawn: true,
            ..Default::default()
        },
    );
    r.step(&sim).unwrap();
    assert_eq!(
        r.active().game().seat_vision(a.id),
        Some(Default::default())
    );
    assert_eq!(r.active().game().snapshot(0).unwrap().held, Some(2));
    for tick in 1..=50 {
        let mut cmd = input(&r, 0);
        if tick == 19 {
            let press = cmd.presses.as_mut().unwrap();
            assert_eq!(press.hand, Some(2));
            press.primary = true;
            press.primary_released = true;
        }
        a.play(&mut r, cmd);
        r.step(&sim).unwrap();
    }
    let parts = a.parts(&mut r);
    assert!(!validation::accepts_copy(&mut a, &parts, |data| {
        assert_eq!(data["doses"], 2);
        data["doses"] = json!(1);
    }));
    assert_eq!(a.m.snapshot().unwrap().local().tick, 35);
    a.sync(&mut r);
    let latest = a.m.snapshot().unwrap();
    assert_eq!(latest.link(), first.link());
    assert_eq!(latest.local().tick, 4466);
    assert_eq!(latest.local().life.vision().revision, 1);
    assert!(latest.local().life.vision().remaining > 0);
    assert!(latest.vision(&seq).controls.swap);
    assert!(!first.vision(&seq).controls.swap);
    assert!(latest.local().actor().state.items().is_empty());
}

#[test]
fn the_only_edit_was_a_drop_and_cannot_advance_the_vision_stream() {
    let source = medicine(12);
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    a_fresh_seat(&mut a, &mut r);
    let drop_item = pick(&r, 0, 1, GroundAction::Drop);
    a.play(&mut r, drop_item);
    r.step(&sim).unwrap();
    r.step(&sim).unwrap();
    let parts = a.parts(&mut r);
    assert!(!validation::accepts_copy(&mut a, &parts, |data| {
        assert!(data.get("doses").is_none());
        data["doses"] = json!(1);
    }));
    assert_eq!(a.m.local().unwrap().tick, 0);
    a.sync(&mut r);
    assert_eq!(a.m.local().unwrap().ack, Some((1, 1, true)));
}

#[test]
fn active_use_finishing_on_the_next_turn_cannot_lose_or_change_its_vision_effect() {
    let source = medicine(12);
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    for tick in 1..=28 {
        play(&mut r, &a, tick, 0, &sim);
    }
    a.sync(&mut r);
    let old = a.m.snapshot().unwrap();
    assert_eq!(old.local().actor().using.as_ref().unwrap().id(), 1);
    play(&mut r, &a, 29, 0, &sim);
    let parts = a.parts(&mut r);
    for (count, rev, amount) in [(0, 0, 0), (1, 1, 1), (1, 1, 13)] {
        assert!(!validation::accepts_copy(&mut a, &parts, |data| {
            assert_eq!(data["doses"], 1);
            let v = &mut data["personal"]["life"]["timers"]["vision"];
            assert_eq!(v["remaining"], 12);
            v["revision"] = json!(rev);
            v["remaining"] = json!(amount);
            if count == 0 {
                data.as_object_mut().unwrap().remove("doses");
            }
        }));
        assert_eq!(a.m.local().unwrap().tick, 28);
    }
    a.sync(&mut r);
    let v = a.m.local().unwrap().life.vision();
    assert_eq!((v.revision, v.remaining), (1, 12));
    assert_eq!(old.local().life.vision().revision, 0);
}

#[test]
fn the_weaker_second_dose_follows_the_countdown_and_still_renews_the_mapping() {
    let mut profile: Value = serde_json::from_slice(&medicine(12)).unwrap();
    let mut weak = profile["catalog"][0].clone();
    weak["definition"]["id"] = json!(43);
    weak["action"]["consume"]["effect"]["vision"] = json!(1);
    profile["catalog"].as_array_mut().unwrap().push(weak);
    profile["items"][1]["kind"] = json!(43);
    let source = serde_json::to_vec(&profile).unwrap();
    let seq = VisionSequence::new(Some(2));
    let sim = Simulator::new(1).unwrap();
    for dense in [true, false] {
        let mut r = room(&source, 240);
        let mut a = Peer::join(&mut r, &source, 0);
        a_fresh_seat(&mut a, &mut r);
        for tick in 1..=155 {
            if tick == 40 {
                let cmd = Command {
                    slot: Some(3),
                    ..input(&r, 0)
                };
                a.play(&mut r, cmd);
                r.step(&sim).unwrap();
            } else {
                play(&mut r, &a, tick, 76, &sim);
            }
            if dense || matches!(tick, 91 | 92 | 153..=155) {
                if tick == 92 {
                    let parts = a.parts(&mut r);
                    assert_eq!(unpack(&parts)["doses"], 2);
                    for amount in [1, 12] {
                        assert!(!validation::accepts_copy(&mut a, &parts, |data| {
                            data["personal"]["life"]["timers"]["vision"]["remaining"] =
                                json!(amount);
                        }));
                    }
                }
                assert_eq!(a.sync(&mut r).tick, tick);
                let state = a.m.snapshot().unwrap();
                let v = state.local().life.vision();
                let ctrl = state.vision(&seq).controls;
                let wanted = match tick {
                    1..=28 => (0, 0, false),
                    29..=91 => (1, 12, false),
                    92..=153 => (2, 11, true),
                    _ => (2, 10, true),
                };
                assert_eq!(
                    (v.revision, v.remaining, ctrl.swap),
                    wanted,
                    "dense {dense} tick {tick}"
                );
            }
        }
    }
}

#[test]
fn skipped_turns_without_a_dose_use_the_real_countdown_including_expiry() {
    let sim = Simulator::new(1).unwrap();
    let mut invalid = Vec::new();
    for (amount, from, to, wrong, expected) in [
        (12, 29, 31, (0, 2, 6), (12, 1, 6)),
        (12, 29, 31, (1, 1, 6), (12, 1, 6)),
        (1, 90, 92, (1, 1, 6), (0, 2, 19)),
        (12, 29, 153, (11, 1, 18), (11, 1, 19)),
        (12, 31, 820, (0, 2, 161), (0, 2, 162)),
    ] {
        let source = medicine(amount);
        let mut r = room(&source, 1000);
        let mut a = Peer::join(&mut r, &source, 0);
        for tick in 1..=from {
            play(&mut r, &a, tick, 0, &sim);
        }
        a.sync(&mut r);
        let old = a.m.snapshot().unwrap();
        let initial = old.local().life.vision();
        assert_eq!(initial.remaining, amount);
        for _ in from + 1..=to {
            r.step(&sim).unwrap();
        }
        let parts = a.parts(&mut r);
        if validation::accepts_copy(&mut a, &parts, |data| {
            assert_eq!(data["doses"], 1);
            let timers = &mut data["personal"]["life"]["timers"];
            assert_eq!(timers["vision"]["remaining"], expected.0);
            assert_eq!(timers["vision"]["revision"], expected.1);
            assert_eq!(timers["last_view"], expected.2);
            timers["vision"]["remaining"] = json!(wrong.0);
            timers["vision"]["revision"] = json!(wrong.1);
            timers["last_view"] = json!(wrong.2);
        }) {
            invalid.push((from, to, wrong));
            continue;
        }
        assert_eq!(a.m.local().unwrap().tick, from);
        assert_eq!(a.sync(&mut r).tick, to);
        assert_eq!(old.local().life.vision(), initial);
        assert_eq!(old.local().tick, from);
        r.step(&sim).unwrap();
        assert_eq!(a.sync(&mut r).tick, to + 1);
    }
    assert!(
        invalid.is_empty(),
        "incorrect countdown accepted {invalid:?}"
    );
}

#[test]
fn one_equipment_sample_can_finish_a_dose_between_two_replicas() {
    let sim = Simulator::new(1).unwrap();
    let mut invalid = Vec::new();
    for (amount, from, to, wrong, expected) in [
        (12, 28, 30, (0, 2), (12, 1)),
        (12, 28, 30, (1, 1), (12, 1)),
        (12, 28, 30, (13, 1), (12, 1)),
        (1, 91, 93, (0, 3), (1, 3)),
        (1, 91, 93, (2, 3), (1, 3)),
        (1, 91, 93, (1, 2), (1, 3)),
    ] {
        let source = medicine(amount);
        let mut r = room(&source, 180);
        let mut a = Peer::join(&mut r, &source, 0);
        for tick in 1..=from {
            play(&mut r, &a, tick, 76, &sim);
        }
        a.sync(&mut r);
        let old = a.m.snapshot().unwrap();
        let frame = old.local().life.input_frame();
        let active = old.local().actor().using.as_ref().unwrap();
        assert_eq!(active.finish_frame(), frame + 1);
        for tick in from + 1..=to {
            play(&mut r, &a, tick, 76, &sim);
        }
        let parts = a.parts(&mut r);
        if validation::accepts_copy(&mut a, &parts, |data| {
            assert_eq!(data["doses"], if from == 28 { 1 } else { 2 });
            let timers = &mut data["personal"]["life"]["timers"];
            assert_eq!(timers["vision"]["remaining"], expected.0);
            assert_eq!(timers["vision"]["revision"], expected.1);
            assert_eq!(timers["last_view"], frame + 1);
            timers["vision"]["remaining"] = json!(wrong.0);
            timers["vision"]["revision"] = json!(wrong.1);
        }) {
            invalid.push((from, to, wrong));
            continue;
        }
        assert_eq!(a.m.local().unwrap().tick, from);
        assert_eq!(a.sync(&mut r).tick, to);
        let seat = a.m.local().unwrap();
        assert_eq!(seat.life.input_frame(), frame + 1);
        assert!(seat.actor().state.item(active.id()).is_none());
        assert_eq!(old.local().tick, from);
    }
    assert!(invalid.is_empty(), "wrong dose over one sample {invalid:?}");
}
