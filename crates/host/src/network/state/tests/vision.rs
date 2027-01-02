use super::*;
use native_engine::simulation::vision::{VisionInput, VisionSequence};

fn medicine(amount: u8) -> Vec<u8> {
    overflow::physical(json!({
        "schema":1,"hands":{"page":2,"size":[2,1]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":42,"size":[1,1]},"usable":true,"equip_ticks":6,
            "action":{"consume":{"ticks":12,"effect":{"vision":amount}}}}],
        "items":[{"id":1,"kind":42,"place":{"page":2,"cell":[0,0]}},
            {"id":2,"kind":42,"place":{"page":2,"cell":[1,0]}}],
        "shortcuts":[1,2,null,null,null,null,null,null]
    }))
}

fn play(r: &mut Room, a: &Peer, tick: u64, second: u64, sim: &Simulator) {
    let mut cmd = input(r, 0);
    if tick == 1 {
        cmd.slot = Some(2);
    }
    if tick == 11 || tick == second {
        let press = cmd.presses.as_mut().unwrap();
        assert_eq!(press.hand, Some(if tick == 11 { 1 } else { 2 }));
        press.primary = true;
        press.primary_released = true;
    }
    a.play(r, cmd);
    r.step(sim).unwrap();
}

#[test]
fn the_same_two_doses_have_the_same_controls_after_missing_all_intermediate_states() {
    let sim = Simulator::new(1).unwrap();
    let mut missed = vec![];
    for (amount, second, expected) in [(12, 65, 2), (1, 125, 3)] {
        let source = medicine(amount);
        let mut r = room(&source, 240);
        let rules = Scenario::load(&source).unwrap();
        let mut a = Peer::join(&mut r, &source, 0);
        let mut b = Peer::join(&mut r, &source, 1);
        a.sync(&mut r);
        b.sync(&mut r);
        let mut frequent = VisionInput::new(Some(2));
        let delivered = VisionSequence::new(Some(2));
        let mut previously = 0;
        let mut events = vec![];
        for tick in 1..=second + 25 {
            play(&mut r, &a, tick, second, &sim);
            let state = r.active().game().observation(a.id).unwrap();
            let seat = state.personal.install(&rules).unwrap();
            let current = seat.life.vision();
            frequent.update(current);
            if previously != current.revision {
                events.push((tick, current.revision, current.remaining));
                previously = current.revision;
            }
        }
        let parts = a.parts(&mut r);
        for wrong in [json!(1), json!(500), Value::Null] {
            assert!(!validation::accepts_copy(&mut a, &parts, |data| {
                assert_eq!(data["doses"], 2);
                data["doses"] = wrong;
            }));
            assert_eq!(a.m.local().unwrap().tick, 0);
        }
        for part in &parts[1..] {
            assert_eq!(a.receive(part), Progress::Unchanged);
        }
        assert_eq!(a.m.local().unwrap().tick, 0);
        assert_eq!(a.installed(&parts[0]).tick, second + 25);
        let local = a.m.local().unwrap();
        assert!(local.actor().state.items().is_empty());
        let final_vision = local.life.vision();
        assert_eq!(final_vision.revision, expected);
        assert!(final_vision.remaining > 0);
        let sparse = a.m.snapshot().unwrap().vision(&delivered);
        assert_eq!(frequent.controls.yaw, -1.);
        assert!(frequent.controls.swap);
        eprintln!(
            "vision notifications {events:?}, complete={:?}, sparse={:?}",
            frequent.controls, sparse.controls
        );
        if sparse != frequent {
            missed.push(amount);
        }
        let before = sparse.clone();
        for part in parts.iter().rev() {
            assert_eq!(a.receive(part), Progress::Unchanged);
        }
        assert_eq!(a.m.snapshot().unwrap().vision(&delivered), before);
        b.sync(&mut r);
        assert_eq!(b.m.local().unwrap().life.vision().revision, 0);
    }
    assert!(
        missed.is_empty(),
        "lost a control change for amounts {missed:?}"
    );
}

#[test]
fn reconnect_has_its_own_first_mapping_and_no_prior_link_can_finish_the_new_image() {
    let source = medicine(12);
    let mut r = room(&source, 240);
    let sim = Simulator::new(1).unwrap();
    let mut first = Peer::join(&mut r, &source, 0);
    a_fresh_seat(&mut first, &mut r);
    for tick in 1..=96 {
        play(&mut r, &first, tick, 65, &sim);
    }
    let old_parts = first.parts(&mut r);
    for part in old_parts.iter().skip(1) {
        first.receive(part);
    }
    first.installed(&old_parts[0]);
    let old = first.m.snapshot().unwrap();
    let seq = VisionSequence::new(Some(2));
    assert!(old.vision(&seq).controls.swap);
    let leave = first.c.leave().unwrap();
    let reply = message(&mut r, first.id, leave);
    assert_eq!(first.receive(&reply), Progress::Control(Change::Closed));
    let mut again = Peer::join(&mut r, &source, 0);
    let parts = again.parts(&mut r);
    for part in parts.iter().skip(1) {
        again.receive(part);
    }
    for part in &old_parts {
        assert_eq!(again.receive(part), Progress::Unchanged);
    }
    assert!(again.m.snapshot().is_none());
    again.installed(&parts[0]);
    let current = again.m.snapshot().unwrap();
    assert_ne!(old.link(), current.link());
    assert_eq!(old.local().tick, current.local().tick);
    assert_eq!(old.local().life.vision(), current.local().life.vision());
    assert!(!current.vision(&seq).controls.swap);
    assert!(old.vision(&seq).controls.swap);
}

fn a_fresh_seat(a: &mut Peer, r: &mut Room) {
    assert!(a.m.snapshot().is_none());
    assert_eq!(a.sync(r).tick, 0);
    let initial = a.m.snapshot().unwrap();
    assert_eq!(initial.local().life.vision().remaining, 0);
}

#[test]
fn a_frozen_seat_keeps_its_ground_and_uses_the_same_storage_when_it_has_not_changed() {
    let source = scene(1);
    let mut r = room(&source, 60);
    let sim = Simulator::new(1).unwrap();
    let mut a = Peer::join(&mut r, &source, 0);
    a_fresh_seat(&mut a, &mut r);
    let initial = a.m.snapshot().unwrap();
    assert!(initial.ground().contains_key(&1));
    let take = pick(&r, 0, 1, GroundAction::Nearby);
    a.play(&mut r, take);
    r.step(&sim).unwrap();
    a.sync(&mut r);
    let carried = a.m.snapshot().unwrap();
    assert_eq!(carried.local().ack, Some((1, 1, true)));
    assert!(carried.ground().is_empty());
    assert_eq!(carried.local().actor().state.item(1).unwrap().id, 1);
    r.step(&sim).unwrap();
    a.sync(&mut r);
    let later = a.m.snapshot().unwrap();
    assert!(std::ptr::eq(carried.ground(), later.ground()));
    assert!(!std::ptr::eq(initial.ground(), later.ground()));
    assert!(initial.ground().contains_key(&1));
    assert!(initial.local().actor().state.item(1).is_none());
    assert_eq!(
        (
            initial.local().tick,
            carried.local().tick,
            later.local().tick
        ),
        (0, 1, 2)
    );
}

#[test]
fn an_in_flight_image_keeps_the_old_mapping_when_the_next_dose_completes() {
    let source = medicine(12);
    let mut r = room(&source, 240);
    let mut a = Peer::join(&mut r, &source, 0);
    let seq = VisionSequence::new(Some(2));
    let sim = Simulator::new(1).unwrap();
    for tick in 1..=35 {
        play(&mut r, &a, tick, 65, &sim);
    }
    let old_parts = a.parts(&mut r);
    for part in &old_parts[1..] {
        assert_eq!(a.receive(part), Progress::Unchanged);
    }
    assert_eq!(unpack(&old_parts)["doses"], 1);
    for tick in 36..=92 {
        play(&mut r, &a, tick, 65, &sim);
    }
    let retry = a.pull(&mut r, 0);
    assert_eq!(
        Header::parse(&retry).unwrap().1,
        Header::parse(&old_parts[0]).unwrap().1
    );
    assert!(a.m.snapshot().is_none());
    assert_eq!(a.installed(&retry).tick, 35);
    assert_eq!(a.c.host_tick(), Some(92));
    let old = a.m.snapshot().unwrap();
    assert!(!old.vision(&seq).controls.swap);
    assert_eq!(a.sync(&mut r).tick, 92);
    for packet in old_parts.iter().rev() {
        assert_eq!(a.receive(packet), Progress::Unchanged);
    }
    let final_state = a.m.snapshot().unwrap();
    assert_eq!(final_state.local().tick, 92);
    assert!(final_state.vision(&seq).controls.swap);
    assert!(!old.vision(&seq).controls.swap);
}

#[test]
fn the_first_picture_before_any_respawn_must_account_for_connection_doses() {
    let source = medicine(1);
    let sim = Simulator::new(1).unwrap();
    // An early join, then an active dose, its expiry, and a distinct
    // use ending on the exact sample of that expiry. No earlier Pull.
    for (end, renew, count, last, remaining, excess) in [
        (0, false, 0, 0, 0, 1),
        (2, false, 0, 0, 0, 1),
        (4, false, 0, 0, 0, 1),
        (29, false, 1, 6, 1, 8),
        (92, false, 1, 19, 0, 8),
        (92, true, 2, 19, 1, 21),
    ] {
        let mut r = room(&source, 240);
        let mut peers = [0, 1].map(|seat| Peer::join(&mut r, &source, seat));
        for tick in 1..=end {
            for (seat, a) in peers.iter().enumerate() {
                let mut cmd = input(&r, seat);
                if tick == 1 {
                    cmd.slot = Some(2);
                }
                if tick == 11 || (renew && tick == 76) {
                    let p = cmd.presses.as_mut().unwrap();
                    assert!(p.hand.is_some());
                    p.primary = true;
                    p.primary_released = true;
                }
                a.play(&mut r, cmd);
            }
            r.step(&sim).unwrap();
        }
        for a in &mut peers {
            assert!(a.m.local().is_none());
            let parts = a.parts(&mut r);
            let image = unpack(&parts);
            assert!(image.get("respawned_at").is_none());
            assert_eq!(image["doses"].as_u64().unwrap_or(0), count);
            let t = &image["personal"]["life"]["timers"];
            assert_eq!(t["last_view"], last);
            assert_eq!(t["vision"]["remaining"], remaining);
            assert!(
                !validation::accepts_copy(a, &parts, |data| data["doses"] = json!(excess)),
                "accepted {excess} activations for seat {:?} at {end}",
                a.id,
            );
            assert!(a.m.local().is_none());
            assert_eq!(a.sync(&mut r).tick, end);
        }
        r.step(&sim).unwrap();
        for a in &mut peers {
            assert_eq!(a.sync(&mut r).tick, end + 1);
        }
        r.finish().unwrap();
    }
}

mod continuity;
mod death;
