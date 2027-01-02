use super::*;
use crate::network::tests::high_spawn;

#[test]
fn the_same_frozen_clock_can_belong_to_different_lives() {
    let source = high_spawn();
    let sim = Simulator::new(1).unwrap();
    let mut resets = Vec::new();
    for seat in 0..2 {
        for respawn in [false, true] {
            let mut r = room(&source, 900);
            let mut a = Peer::join(&mut r, &source, seat);
            a.sync(&mut r);
            let mut panel = PanelFeed::default();
            let show = |p: &mut PanelFeed, img: &SeatImage| {
                p.present(img, None, |_, _| panic!("closed inventory"))
                    .unwrap()
                    .reset
            };
            for tick in 1..=222 {
                r.step(&sim).unwrap();
                if tick == 221 {
                    let s = r.active().game().snapshot(seat).unwrap();
                    assert!(s.vitals.health > 0);
                    assert!((s.position[1] - 0.72824).abs() < 0.005, "{}", s.position[1]);
                    assert_eq!(s.velocity[1], -100.);
                }
            }
            a.sync(&mut r);
            let first = a.m.snapshot().unwrap();
            assert_eq!(first.local().tick, 222);
            assert!(!first.local().life.alive());
            assert!(show(&mut panel, &first));
            assert!(!show(&mut panel, &first));
            if respawn {
                a.play(
                    &mut r,
                    Command {
                        respawn: true,
                        ..Default::default()
                    },
                );
            }
            for tick in 223..=444 {
                r.step(&sim).unwrap();
                if tick == 223 || tick == 443 {
                    assert_eq!(
                        r.active().game().snapshot(seat).unwrap().vitals.health > 0,
                        respawn
                    );
                }
            }
            a.sync(&mut r);
            let second = a.m.snapshot().unwrap();
            assert_eq!(second.local().tick, 444);
            assert_eq!(first.local().life, second.local().life);
            assert_eq!(first.link(), second.link());
            let reset = show(&mut panel, &second);
            assert!(!show(&mut panel, &second));
            resets.push((seat, respawn, reset));
            r.finish().unwrap();
        }
    }
    assert_eq!(
        resets,
        [
            (0, false, false),
            (0, true, true),
            (1, false, false),
            (1, true, true)
        ]
    );
}

fn enter() -> Command {
    Command {
        respawn: true,
        ..Default::default()
    }
}

#[test]
fn the_input_phase_disambiguates_respawns_even_within_the_same_input_frame() {
    let sim = Simulator::new(1).unwrap();
    let source = high_spawn();
    for seat in 0..2 {
        let mut r = room(&source, 900);
        let mut p = Peer::join(&mut r, &source, seat);
        for _ in 1..=220 {
            r.step(&sim).unwrap();
        }
        p.sync(&mut r);
        assert!(p.m.local().unwrap().life.alive());
        for _ in 221..=222 {
            r.step(&sim).unwrap();
        }
        assert_eq!(r.active().game().snapshot(seat).unwrap().vitals.health, 0);
        p.play(&mut r, enter());
        for _ in 223..=225 {
            r.step(&sim).unwrap();
        }
        let parts = p.parts(&mut r);
        for wrong in [json!(222), json!(224), json!(226), json!(0), Value::Null] {
            assert!(!validation::accepts_copy(&mut p, &parts, |v| {
                assert_eq!(v["respawned_at"], 223);
                v["respawned_at"] = wrong;
            }));
            assert_eq!(p.m.local().unwrap().tick, 220);
            assert!(p.c.respawned_at.is_none());
        }
        p.sync(&mut r);
        assert_eq!(p.m.local().unwrap().life.input_frame(), 0);
        assert_eq!(p.m.respawned_at().unwrap().get(), 223);
        assert_eq!(p.m.respawned_at(), p.c.respawned_at);
        r.step(&sim).unwrap();
        let parts = p.parts(&mut r);
        assert!(!validation::accepts_copy(&mut p, &parts, |v| {
            v.as_object_mut().unwrap().remove("respawned_at");
        }));
        p.sync(&mut r);
        assert_eq!(p.m.respawned_at(), p.c.respawned_at);
        r.finish().unwrap();
    }
}

#[test]
fn an_enter_survives_a_failed_region_step_and_a_frozen_image_keeps_its_old_lifetime() {
    use sha2::{Digest, Sha256};
    use std::fs;
    let sim = Simulator::new(2).unwrap();
    let mut profile: Value = serde_json::from_slice(&high_spawn()).unwrap();
    profile["geometry"]["spawn"] = json!([127., 200., 1.]);
    profile["geometry"]["terrain"] =
        json!({"origin":[0.,0.],"spacing":64.,"dimensions":[9,3],"heights":vec![0.;27]});
    let source = serde_json::to_vec(&profile).unwrap();
    let key = json!({"x":35,"y":32});
    let region = serde_json::to_vec(&json!({"schema":1,"key":key,"colliders":[]})).unwrap();
    let manifest = serde_json::to_vec(
        &json!({"schema":1,"regions":[{"key":key,"sha256":Sha256::digest(&region).to_vec()}]}),
    )
    .unwrap();
    for seat in 0..2 {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index.json");
        fs::write(&index, &manifest).unwrap();
        let game = Binding::new(&source)
            .unwrap()
            .start_in(&ids(), 2, Some(&index))
            .unwrap();
        let mut r = Room::new(game, 1000.try_into().unwrap()).unwrap();
        let mut p = Peer::join_in(&mut r, &source, seat, Some(&manifest));
        let mut other = Peer::join_in(&mut r, &source, 1 - seat, Some(&manifest));
        for _ in 1..=222 {
            r.step(&sim).unwrap();
        }
        p.sync(&mut r);
        other.sync(&mut r);
        assert!(!p.m.local().unwrap().life.alive());
        other.play(&mut r, enter());
        r.step(&sim).unwrap();
        other.sync(&mut r);
        assert_eq!(other.m.respawned_at().unwrap().get(), 223);
        // The other occupant reaches the missing strip on the next step.
        while r.active().game().snapshot(1 - seat).unwrap().position[0] < 128. {
            assert!(r.active().game().tick() < 270);
            other.play(
                &mut r,
                Command {
                    axes: [1000, 0],
                    ..neutral()
                },
            );
            r.step(&sim).unwrap();
        }
        let tick = r.active().game().tick() + 1;
        let old = p.parts(&mut r);
        let id = p.id;
        let trigger = p.c.play(tick, enter()).unwrap();
        let retry = p.c.play(tick + 1, enter()).unwrap();
        let receipt = |r: &mut Room, req| {
            let Reply::Received { result, .. } = r.receive(id, req).unwrap() else {
                panic!("missing receipt")
            };
            result
        };
        assert_eq!(receipt(&mut r, trigger), Receipt::Accepted);
        assert_eq!(receipt(&mut r, retry), Receipt::Accepted);
        let error = r.step(&sim).unwrap_err();
        assert!(error.to_string().contains("35-32"), "{error}");
        assert_eq!(r.active().game().tick(), tick - 1);
        assert_eq!(r.active().game().snapshot(seat).unwrap().vitals.health, 0);
        assert!(r.seats[seat].publisher.respawned_at.is_none());
        assert_eq!(receipt(&mut r, trigger), Receipt::Duplicate);
        fs::write(dir.path().join("35-32.json"), region.as_slice()).unwrap();
        r.step(&sim).unwrap();
        assert_eq!(r.seats[seat].publisher.respawned_at.unwrap().get(), tick);
        assert_eq!(receipt(&mut r, trigger), Receipt::Late);
        assert_eq!(receipt(&mut r, retry), Receipt::Duplicate);
        let link = p.c.link().unwrap();
        assert!(matches!(
            r.receive(id, Request::Confirm { link }).unwrap(),
            Reply::Joined { .. }
        ));
        let frozen = p.parts(&mut r);
        assert_eq!(unpack(&old), unpack(&frozen));
        for b in &frozen[1..] {
            assert_eq!(p.receive(b), Progress::Unchanged);
        }
        p.installed(&old[0]);
        assert_eq!(p.m.local().unwrap().tick, tick - 1);
        assert!(p.m.respawned_at().is_none());
        assert_eq!(p.c.play(tick + 1, enter()), Some(retry));
        p.sync(&mut r);
        assert_eq!(p.m.respawned_at().unwrap().get(), tick);
        assert!(p.m.local().unwrap().life.alive());
        assert_ne!(p.c.play(tick + 1, enter()), Some(retry));
        assert_eq!(receipt(&mut r, retry), Receipt::Duplicate);
        r.step(&sim).unwrap();
        p.sync(&mut r);
        assert_eq!(p.m.respawned_at().unwrap().get(), tick);
        assert_eq!(r.active().game().tick(), tick + 1);
        eprintln!("seat {seat} regional retry respawned at {tick}");
        r.finish().unwrap();
    }
}

#[test]
fn the_life_marker_is_local_to_the_link_when_v5_is_saved_before_or_after_enter() {
    use crate::save::Writer;
    let source = high_spawn();
    let binding = Binding::new(&source).unwrap();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let dir = tempfile::tempdir().unwrap();
        let mut r = room(&source, 900);
        let mut old = Peer::join(&mut r, &source, seat);
        for _ in 1..=222 {
            r.step(&sim).unwrap();
        }
        for tick in [222, 223] {
            old.sync(&mut r);
            let image = old.m.snapshot().unwrap();
            assert_eq!(image.respawned_at().is_some(), tick == 223);
            let path = dir.path().join(format!("saved-{tick}.json"));
            let mut writer = Writer::default();
            r.active()
                .submit(&binding, &mut writer, path.clone())
                .unwrap();
            writer.finish().unwrap();
            assert!(
                !std::fs::read_to_string(&path)
                    .unwrap()
                    .contains("respawned_at")
            );
            let mut reopened = Room::new(
                binding.open_in(&path, None).unwrap(),
                900.try_into().unwrap(),
            )
            .unwrap();
            let mut fresh = Peer::join(&mut reopened, &source, seat);
            let initial = fresh.parts(&mut reopened);
            assert!(!validation::accepts_copy(&mut fresh, &initial, |v| {
                assert!(v.get("respawned_at").is_none());
                v["respawned_at"] = json!(if tick == 222 { 1 } else { 223 });
            }));
            assert!(fresh.m.snapshot().is_none());
            fresh.sync(&mut reopened);
            assert_ne!(fresh.c.link(), old.c.link());
            assert!(fresh.m.snapshot().unwrap().respawned_at().is_none());
            assert_eq!(fresh.m.local().unwrap().life, image.local().life);
            let stale = old.c.play(tick + 1, enter()).unwrap();
            assert!(matches!(
                reopened.receive(fresh.id, stale).unwrap(),
                Reply::Closed { .. }
            ));
            if tick == 222 {
                fresh.play(&mut reopened, enter());
                old.play(&mut r, enter());
                r.step(&sim).unwrap();
            }
            reopened.step(&sim).unwrap();
            if tick == 223 {
                // A v5 restore forgets the link, but the next turn must
                // still advance from the phase saved after spawning.
                let parts = fresh.parts(&mut reopened);
                assert!(!validation::accepts_copy(&mut fresh, &parts, |v| {
                    let life = &mut v["personal"]["life"];
                    assert_eq!(life["phase"], 10);
                    life["phase"] = json!(9);
                }));
                assert_eq!(fresh.m.snapshot().unwrap().local().life, image.local().life);
            }
            fresh.sync(&mut reopened);
            assert!(fresh.m.local().unwrap().life.alive());
            assert_eq!(
                fresh.m.respawned_at().map(|t| t.get()),
                (tick == 222).then_some(223)
            );
            reopened.finish().unwrap();
        }
        r.finish().unwrap();
    }
}

#[test]
fn the_connection_origin_is_earlier_than_a_mirror_created_after_the_first_respawn() {
    let source = high_spawn();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&source, 900);
        for _ in 1..=222 {
            r.step(&sim).unwrap();
        }
        let id = ids()[seat];
        let mut c = Connection::new(id, Contract::from_bytes(&source, None)).unwrap();
        let reply = r.receive(id, c.handshake().unwrap()).unwrap();
        assert_eq!(c.receive(reply), Change::Offered);
        let confirm = c.handshake().unwrap();
        assert!(matches!(
            c.receive(r.receive(id, confirm).unwrap()),
            Change::Joined { tick: 222, .. }
        ));
        assert_eq!(push(&mut r, &c, 223, enter()), Receipt::Accepted);
        for _ in 223..=225 {
            r.step(&sim).unwrap();
        }
        assert_eq!(
            c.receive(r.receive(id, confirm).unwrap()),
            Change::Clock { tick: 225 }
        );
        let m = Mirror::new(&mut c, Arc::new(Scenario::load(&source).unwrap())).unwrap();
        let mut p = Peer { c, m, id };
        p.sync(&mut r);
        assert!(p.m.local().unwrap().life.alive());
        assert_eq!(p.m.respawned_at().unwrap().get(), 223);
        assert_eq!(p.c.respawned_at, p.m.respawned_at());
        r.finish().unwrap();
    }
}

#[test]
fn the_input_remainder_advances_until_the_turn_of_death_even_without_a_known_birth() {
    let source = high_spawn();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        // The first link may have started from a checkpoint. Only count
        // turns since its previous image. Across a gap, the clock can
        // stop on any one of the intervening turns, including the first.
        for (start, end, frame, phase, wrong) in [
            (3, 4, 0, 20, 18),
            (221, 222, 46, 6, 1),
            (221, 222, 46, 6, 5),
            (220, 225, 46, 6, 5),
            (222, 456, 46, 6, 5),
        ] {
            let mut r = room(&source, 900);
            let mut p = Peer::join(&mut r, &source, seat);
            for _ in 1..=start {
                r.step(&sim).unwrap();
            }
            p.sync(&mut r);
            let before = p.m.snapshot().unwrap();
            assert_eq!(before.local().tick, start);
            assert_eq!(before.local().life.alive(), start < 222);
            assert!(before.respawned_at().is_none());
            if start == 222 {
                p.play(&mut r, enter());
            }
            for _ in start + 1..=end {
                r.step(&sim).unwrap();
            }
            let parts = p.parts(&mut r);
            if validation::accepts_copy(&mut p, &parts, |image| {
                let life = &mut image["personal"]["life"];
                assert_eq!(life["frame"], frame);
                assert_eq!(life["phase"], phase);
                life["phase"] = json!(wrong);
                if end == 4 {
                    let mut copy: native_engine::life::Life =
                        serde_json::from_value(life.clone()).unwrap();
                    copy.begin_tick(Default::default(), Default::default());
                    assert!(!copy.equipment_frame());
                    assert_eq!(copy.input_frame(), 0);
                }
            }) {
                accepted.push((seat, start, end, wrong));
            } else {
                let old = p.m.snapshot().unwrap();
                assert_eq!(old.local().tick, start);
                assert_eq!(old.local().life, before.local().life);
                assert_eq!(p.c.respawned_at, before.respawned_at());
                p.sync(&mut r);
                let current = p.m.snapshot().unwrap();
                assert_eq!(current.local().tick, end);
                assert_eq!(current.local().life.alive(), end < 222);
                assert_eq!(
                    current.respawned_at().map(|t| t.get()),
                    (start == 222).then_some(223)
                );
                let life = serde_json::to_value(&current.local().life).unwrap();
                assert_eq!(life["phase"], phase);
                assert_eq!(life["frame"], frame);
                if end == 4 {
                    r.step(&sim).unwrap();
                    p.sync(&mut r);
                    let next = p.m.local().unwrap();
                    assert_eq!(next.tick, 5);
                    assert!(next.life.equipment_frame());
                    assert_eq!(next.life.input_frame(), 1);
                }
            }
            r.finish().unwrap();
        }
    }
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[test]
fn the_first_live_clock_includes_every_step_since_joining() {
    let source = high_spawn();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for (joined, wrong) in [(0, 18), (3, 4)] {
            let mut r = room(&source, 900);
            for _ in 0..joined {
                r.step(&sim).unwrap();
            }
            let mut a = Peer::join(&mut r, &source, seat);
            for _ in joined..4 {
                r.step(&sim).unwrap();
            }
            let parts = a.parts(&mut r);
            if validation::accepts_copy(&mut a, &parts, |image| {
                assert!(image.get("respawned_at").is_none());
                let life = &mut image["personal"]["life"];
                assert_eq!(life["frame"], 0);
                assert_eq!(life["phase"], 20);
                life["phase"] = json!(wrong);
            }) {
                accepted.push((seat, joined, wrong));
                continue;
            }
            assert!(a.m.local().is_none());
            assert_eq!(a.sync(&mut r).tick, 4);
            r.step(&sim).unwrap();
            assert_eq!(a.sync(&mut r).tick, 5);
            assert!(a.m.local().unwrap().life.equipment_frame());
        }
    }
    assert!(
        accepted.is_empty(),
        "too little time in first picture {accepted:?}"
    );
}
