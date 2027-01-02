use super::*;
use crate::network::tests::high_spawn;

mod renewal;

type State = (u8, u64, u64);

fn with_illness(amount: u8) -> Vec<u8> {
    let mut profile: Value = serde_json::from_slice(&medicine(amount)).unwrap();
    let effect = &mut profile["catalog"][0]["action"]["consume"]["effect"];
    effect["virus"] = json!(100);
    effect["bleeding"] = json!(true);
    serde_json::to_vec(&profile).unwrap()
}

fn during_fall(height: u32) -> Vec<u8> {
    let mut profile: Value = serde_json::from_slice(&medicine(3)).unwrap();
    let mut map: Value = serde_json::from_slice(&high_spawn()).unwrap();
    profile["geometry"] = map["geometry"].take();
    profile["geometry"]["spawn"][1] = json!(height);
    serde_json::to_vec(&profile).unwrap()
}

fn dosed(sim: &Simulator, source: &[u8], click: u64, dose: u64) -> (Room, [Peer; 2]) {
    let mut r = room(source, 20_000);
    let mut seats = [0, 1].map(|i| Peer::join(&mut r, source, i));
    for a in &mut seats {
        a_fresh_seat(a, &mut r);
    }
    for tick in 1..=dose {
        for (seat, a) in seats.iter().enumerate() {
            let mut cmd = input(&r, seat);
            if tick == 1 {
                cmd.slot = Some(2);
            }
            if tick == click {
                let presses = cmd.presses.as_mut().unwrap();
                assert!(presses.hand.is_some());
                presses.primary = true;
                presses.primary_released = true;
            }
            a.play(&mut r, cmd);
        }
        r.step(sim).unwrap();
        for a in &seats {
            let vision = r.active().game().seat_vision(a.id).unwrap();
            assert_eq!(vision.revision, u64::from(tick == dose));
        }
    }
    (r, seats)
}

fn through(r: &mut Room, sim: &Simulator, death: u64, end: u64) {
    while r.active().game().tick() < end {
        r.step(sim).unwrap();
        let game = r.active().game();
        if (death - 1..=death).contains(&game.tick()) {
            for i in 0..2 {
                assert_eq!(
                    game.snapshot(i).unwrap().vitals.health == 0,
                    game.tick() == death
                );
            }
        }
    }
}

fn check(a: &mut Peer, r: &mut Room, frame: u64, phase: u8, expected: State, wrong: &[State]) {
    let start = a.m.snapshot().unwrap();
    let end = r.active().game().tick();
    let parts = a.parts(r);
    let image = unpack(&parts);
    let life = &image["personal"]["life"];
    let recorded = &life["timers"];
    eprintln!(
        "seat={:?} from={} to={end} clock={}/{} vision={} last_view={}",
        a.id,
        start.local().tick,
        life["frame"],
        life["phase"],
        recorded["vision"],
        recorded["last_view"]
    );
    assert_eq!(image["doses"], 1);
    assert_eq!(life["frame"], frame);
    assert_eq!(life["phase"], phase);
    assert_eq!(recorded["vision"]["remaining"], expected.0);
    assert_eq!(recorded["vision"]["revision"], expected.1);
    assert_eq!(recorded["last_view"], expected.2);
    for &bad in wrong {
        reject(a, &parts, bad);
    }
    assert_eq!(a.m.local().unwrap().tick, start.local().tick);
    assert_eq!(a.sync(r).tick, end);
    assert!(!a.m.local().unwrap().life.alive());
    assert_eq!(a.m.local().unwrap().life.vision().remaining, expected.0);
}

fn reject(a: &mut Peer, parts: &[Vec<u8>], bad: State) {
    assert!(
        !validation::accepts_copy(a, parts, |image| {
            let timers = &mut image["personal"]["life"]["timers"];
            timers["vision"]["remaining"] = json!(bad.0);
            timers["vision"]["revision"] = json!(bad.1);
            timers["last_view"] = json!(bad.2);
        }),
        "accepted incorrect vision {bad:?} on seat {:?}",
        a.id
    );
}

fn enter() -> Command {
    Command {
        respawn: true,
        ..Default::default()
    }
}

#[test]
fn the_vision_timer_runs_up_to_death_even_if_many_turns_were_skipped() {
    let sim = Simulator::new(1).unwrap();
    let (mut r, mut seats) = dosed(&sim, &with_illness(255), 11, 29);
    for _ in 30..=35 {
        r.step(&sim).unwrap();
    }
    for a in &mut seats {
        a.sync(&mut r);
    }
    through(&mut r, &sim, 4368, 4415);
    for a in &mut seats {
        check(
            a,
            &mut r,
            910,
            0,
            (186, 1, 903),
            &[(185, 1, 903), (187, 1, 903), (186, 1, 902), (0, 2, 903)],
        );
    }
}

#[test]
fn the_final_sample_can_kill_before_or_after_updating_the_vision_timer() {
    let sim = Simulator::new(1).unwrap();
    // Infection kills before exposure. Landing happens after exposure.
    for (source, click, dose, death, frame, phase, expected) in [
        (with_illness(67), 45, 63, 4244, 884, 4, (1, 1, 871)),
        (during_fall(199), 16, 34, 221, 46, 1, (0, 2, 46)),
    ] {
        let (mut r, mut seats) = dosed(&sim, &source, click, dose);
        for a in &mut seats {
            a.sync(&mut r);
        }
        through(&mut r, &sim, death, death + 9);
        for a in &mut seats {
            check(a, &mut r, frame, phase, expected, &[]);
        }
    }
}

#[test]
fn death_between_samples_keeps_the_last_expiry_until_a_new_life() {
    let sim = Simulator::new(1).unwrap();
    let (mut r, mut seats) = dosed(&sim, &during_fall(200), 16, 34);
    for a in &mut seats {
        a.sync(&mut r);
    }
    through(&mut r, &sim, 222, 222);
    for a in &mut seats {
        check(a, &mut r, 46, 6, (0, 2, 46), &[(1, 1, 33)]);
        a.play(&mut r, enter());
    }
    through(&mut r, &sim, 444, 444);
    for a in &mut seats {
        check(a, &mut r, 46, 6, (0, 0, 0), &[(0, 2, 46), (0, 0, 1)]);
    }
}

#[test]
fn the_first_picture_after_a_known_spawn_cannot_inherit_an_expired_dose() {
    let source = high_spawn();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 900);
    through(&mut r, &sim, 222, 222);
    let mut seats = [0, 1].map(|i| Peer::join(&mut r, &source, i));
    for a in &seats {
        a.play(&mut r, enter());
    }
    for _ in 223..=227 {
        r.step(&sim).unwrap();
    }
    for a in &mut seats {
        let parts = a.parts(&mut r);
        let image = unpack(&parts);
        assert_eq!(image["respawned_at"], 223);
        assert!(image.get("doses").is_none());
        assert_eq!(image["personal"]["life"]["frame"], 1);
        reject(a, &parts, (0, 2, 1));
        assert!(a.m.local().is_none());
        assert_eq!(a.sync(&mut r).tick, 227);
        assert_eq!(a.m.local().unwrap().life.vision(), Default::default());
    }
}

#[test]
fn an_old_dose_on_the_connection_cannot_start_a_new_timer_at_the_first_sample() {
    let source = during_fall(200);
    let sim = Simulator::new(1).unwrap();
    let (mut r, mut seats) = dosed(&sim, &source, 16, 34);
    through(&mut r, &sim, 222, 222);
    for a in &seats {
        a.play(&mut r, enter());
    }
    for _ in 223..=227 {
        r.step(&sim).unwrap();
    }
    for a in &mut seats {
        let parts = a.parts(&mut r);
        let image = unpack(&parts);
        assert_eq!(image["respawned_at"], 223);
        assert_eq!(image["doses"], 1);
        assert_eq!(image["personal"]["life"]["frame"], 1);
        assert_eq!(image["personal"]["life"]["timers"]["last_view"], 0);
        for bad in [(1, 1, 1), (0, 2, 1)] {
            reject(a, &parts, bad);
        }
        assert_eq!(a.m.local().unwrap().tick, 0);
        assert_eq!(a.sync(&mut r).tick, 227);
        assert_eq!(a.m.local().unwrap().life.vision(), Default::default());
    }
}

#[test]
fn the_first_live_view_after_v5_keeps_a_previous_dose_or_its_expiry() {
    use crate::save::Writer;
    let sim = Simulator::new(1).unwrap();
    let source = during_fall(200);
    let binding = Binding::new(&source).unwrap();
    let (mut original, mut seats) = dosed(&sim, &source, 16, 34);
    let dir = tempfile::tempdir().unwrap();
    // A nonzero phase predating this connection, first with an active
    // dose and then after the same dose expires, but before landing.
    for (saved, frame, phase, last, remaining, revision) in
        [(37, 7, 17, 7, 3, 1), (221, 46, 1, 46, 0, 2)]
    {
        let clock = |image: &Value, extra: u8| {
            let life = &image["personal"]["life"];
            assert_eq!(life["frame"], frame);
            assert_eq!(life["phase"], phase + extra);
            assert_eq!(life["timers"]["last_view"], last);
            assert_eq!(life["timers"]["vision"]["remaining"], remaining);
            assert_eq!(life["timers"]["vision"]["revision"], revision);
        };
        while original.active().game().tick() < saved {
            original.step(&sim).unwrap();
        }
        let path = dir.path().join(format!("saved-{saved}.json"));
        let mut writer = Writer::default();
        original
            .active()
            .submit(&binding, &mut writer, path.clone())
            .unwrap();
        writer.finish().unwrap();
        let mut r = Room::new(
            binding.open_in(&path, None).unwrap(),
            900.try_into().unwrap(),
        )
        .unwrap();
        let mut fresh = [0, 1].map(|i| Peer::join(&mut r, &source, i));
        for (old, new) in seats.iter_mut().zip(&mut fresh) {
            assert_ne!(old.c.link(), new.c.link());
            old.sync(&mut original);
            let parts = new.parts(&mut r);
            let image = unpack(&parts);
            assert!(image.get("respawned_at").is_none());
            assert_eq!(image.get("doses").is_some(), saved == 37);
            clock(&image, 0);
            assert_eq!(new.sync(&mut r).tick, saved);
            let restored = &new.m.local().unwrap().life;
            assert_eq!(*restored, old.m.local().unwrap().life);
        }
        r.step(&sim).unwrap();
        for a in &mut fresh {
            clock(&unpack(&a.parts(&mut r)), 5);
            assert_eq!(a.sync(&mut r).tick, saved + 1);
            assert_eq!(a.m.local().unwrap().life.alive(), saved == 37);
        }
        r.finish().unwrap();
    }
    original.finish().unwrap();
}

#[test]
fn a_lost_join_reply_can_hide_a_second_completed_dose_before_the_first_picture() {
    use crate::save::Writer;
    let sim = Simulator::new(1).unwrap();
    let source = during_fall(200);
    let binding = Binding::new(&source).unwrap();
    let (mut original, seats) = dosed(&sim, &source, 11, 29);
    for tick in 30..=91 {
        for (seat, a) in seats.iter().enumerate() {
            let mut cmd = input(&original, seat);
            if tick == 76 {
                let click = cmd.presses.as_mut().unwrap();
                assert!(click.hand.is_some());
                click.primary = true;
                click.primary_released = true;
            }
            a.play(&mut original, cmd);
        }
        original.step(&sim).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two-beverages.json");
    let mut writer = Writer::default();
    original
        .active()
        .submit(&binding, &mut writer, path.clone())
        .unwrap();
    writer.finish().unwrap();
    original.finish().unwrap();
    let mut r = Room::new(
        binding.open_in(&path, None).unwrap(),
        900.try_into().unwrap(),
    )
    .unwrap();
    let clients = ids().map(|id| {
        let mut c = Connection::new(id, Contract::from_bytes(&source, None)).unwrap();
        let reply = message(&mut r, id, c.handshake().unwrap());
        assert_eq!(c.receive(Reply::decode(&reply).unwrap()), Change::Offered);
        let confirm = c.handshake().unwrap();
        let lost = message(&mut r, id, confirm);
        assert!(matches!(
            Reply::decode(&lost).unwrap(),
            Reply::Joined { tick: 91, .. }
        ));
        (id, c, confirm)
    });
    for seat in &r.seats {
        assert_eq!(seat.publisher.doses, 1);
    }
    r.step(&sim).unwrap();
    for seat in &r.seats {
        assert_eq!(seat.publisher.doses, 2);
    }
    through(&mut r, &sim, 222, 222);
    // The host counted the first active dose at Confirm, then saw the
    // pending use finish on 92. The first delivered Joined says 222.
    let mut fresh = clients.map(|(id, mut c, confirm)| {
        assert_eq!(c.handshake().unwrap(), confirm);
        let current = message(&mut r, id, confirm);
        assert!(matches!(
            c.receive(Reply::decode(&current).unwrap()),
            Change::Joined { .. }
        ));
        assert_eq!(c.host_tick(), Some(222));
        let m = Mirror::new(&mut c, Arc::new(Scenario::load(&source).unwrap())).unwrap();
        let a = Peer { c, m, id };
        a.play(&mut r, enter());
        a
    });
    r.step(&sim).unwrap();
    for a in &mut fresh {
        let image = unpack(&a.parts(&mut r));
        assert_eq!(image["respawned_at"], 223);
        assert_eq!(image["doses"], 2);
        assert!(a.m.local().is_none());
        assert_eq!(a.sync(&mut r).tick, 223);
        assert_eq!(a.m.local().unwrap().life.vision(), Default::default());
    }
    r.finish().unwrap();
}
