use super::*;
use crate::save::Writer;
use native_engine::simulation::MissingInput;

fn recovered(sim: &Simulator, timeout: u64) -> Room {
    let b = Binding::new(&rules()).unwrap();
    let mut group = b.start_in(&ids(), 2, None).unwrap();
    for tick in 1..=30 {
        let mut c = Command {
            stance: PlayerStance::Crouch,
            yaw: 8700,
            pitch: -1450,
            slot: (tick == 1).then_some(3),
            third_person: true,
            shoulder: Some(Shoulder::Left),
            ..neutral()
        };
        c.presses.as_mut().unwrap().hand = group.game().snapshot(0).unwrap().held;
        group.step(sim, tick, &[c, neutral()]).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("joined.json");
    let mut writer = Writer::default();
    group.submit(&b, &mut writer, path.clone()).unwrap();
    writer.finish().unwrap();
    Room::new(b.open_in(&path, None).unwrap(), timeout.try_into().unwrap()).unwrap()
}

fn step_neighbor(r: &mut Room, b: &Peer, sim: &Simulator) {
    let before = r.active().game().snapshot(1).unwrap().position;
    b.play(
        r,
        Command {
            axes: [0, 1000],
            ..neutral()
        },
    );
    r.step(sim).unwrap();
    assert_ne!(before, r.active().game().snapshot(1).unwrap().position);
    let pose = r
        .active()
        .game()
        .missing_input(0, MissingInput::Gap)
        .unwrap();
    assert_eq!(
        (pose.stance, pose.yaw, pose.pitch, pose.shoulder),
        (PlayerStance::Crouch, 8700, -1450, Some(Shoulder::Left))
    );
}

#[test]
fn the_first_click_uses_reply_time_even_after_the_missing_part_outlives_the_input_deadline() {
    let sim = Simulator::new(1).unwrap();
    let mut r = recovered(&sim, 6);
    let mut a = Peer::join(&mut r, &rules(), 0);
    let b = Peer::join(&mut r, &rules(), 1);
    let parts = a.parts(&mut r);
    let gap = parts.len() - 2;
    for (i, p) in parts.iter().enumerate() {
        if i != gap {
            assert_eq!(a.receive(p), Progress::Unchanged);
        }
    }
    let stale = a.request(gap as u16);
    let _ = route(&mut r, a.id, &stale);
    for t in 31..=50 {
        step_neighbor(&mut r, &b, &sim);
        assert!(a.m.local().is_none());
        assert_eq!(r.link(a.id), a.c.link());
        assert_eq!(a.m.missing().collect::<Vec<_>>(), [gap as u16]);
        assert!(r.active().game().snapshot(0).unwrap().using.is_none());
        if t % 5 == 0 && t != 50 {
            // A fresh retry crosses the wire. Lose its reply.
            let _ = a.pull(&mut r, gap as u16);
        }
    }
    assert_eq!(a.c.host_tick(), Some(30));
    let last = a.pull(&mut r, gap as u16);
    assert_eq!(a.installed(&last).tick, 30);
    assert_eq!(a.c.host_tick(), Some(50));
    assert_eq!(a.receive(&parts[gap]), Progress::Unchanged);
    assert_eq!(a.c.host_tick(), Some(50));
    let lost = a.pull(&mut r, 0);
    assert_eq!(Header::parse(&lost).unwrap().0.host_tick, 50);
    let ready = a.m.local().unwrap();
    assert_eq!(ready.tick, 30);
    assert_eq!(ready.actor().held(), Some(2));
    let mut first = Command {
        stance: ready.player.stance(),
        presses: neutral().presses,
        ..ready.view()
    };
    let press = first.presses.as_mut().unwrap();
    press.hand = ready.actor().held();
    press.primary = true;
    press.primary_released = true;
    let scheduled = a.c.host_tick().unwrap() + 3;
    assert_eq!(scheduled, 53);
    assert_eq!(push(&mut r, &a.c, scheduled, first), Receipt::Accepted);
    for t in 51..=56 {
        let _ = route(&mut r, a.id, &stale);
        let _ = a.pull(&mut r, 0);
        step_neighbor(&mut r, &b, &sim);
        assert_eq!(r.link(a.id).is_some(), t < 56);
        let s = r.active().game().snapshot(0).unwrap();
        assert_eq!(s.using, (t >= 53).then_some(2), "{t}");
    }
    assert_eq!(r.link(b.id), b.c.link());
}

#[test]
fn stale_retries_and_pulls_after_input_cannot_replace_the_sender() {
    let sim = Simulator::new(1).unwrap();
    for (play, installed) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut r = recovered(&sim, 4);
        let mut a = Peer::join(&mut r, &rules(), 0);
        let b = Peer::join(&mut r, &rules(), 1);
        let stale = a.request(0);
        let _ = route(&mut r, a.id, &stale);
        let copied = a.request(0);
        let _ = route(&mut r, a.id, &copied);
        if play {
            let cmd = Command {
                primary: true,
                ..r.active()
                    .game()
                    .missing_input(0, MissingInput::Gap)
                    .unwrap()
            };
            a.play(&mut r, cmd);
        }
        if installed {
            a.sync(&mut r);
            let _ = a.pull(&mut r, 0);
        }
        for t in 31..=35 {
            let _ = route(&mut r, a.id, &stale);
            let _ = route(&mut r, a.id, &copied);
            if play || installed {
                let _ = a.pull(&mut r, 0);
            }
            step_neighbor(&mut r, &b, &sim);
            assert_eq!(r.link(a.id).is_some(), t < 34, "{t} {play} {installed}");
            if t >= 34 {
                let c = r
                    .active()
                    .game()
                    .missing_input(0, MissingInput::Gap)
                    .unwrap();
                assert!(!c.primary && !c.secondary);
            }
        }
        let reply = a.pull(&mut r, 0);
        assert_eq!(a.receive(&reply), Progress::Control(Change::Closed));
    }
}

#[test]
fn ten_thousand_items_install_together_over_more_than_one_timeout() {
    let source = scene(10_000);
    let mut r = room(&source, 60);
    let sim = Simulator::new(1).unwrap();
    let mut a = Peer::join(&mut r, &source, 0);
    let b = Peer::join(&mut r, &source, 1);
    let first = a.pull(&mut r, 0);
    let (meta, _) = Header::parse(&first).unwrap();
    assert_eq!(a.receive(&first), Progress::Unchanged);
    let budget = 2 * crate::protocol::WINDOW + 4;
    assert!(usize::from(meta.count()) > 60 * budget);
    let mut requested = 1;
    while a.m.local().is_none() {
        let batch: Vec<_> = a.m.missing().take(budget).collect();
        assert!(!batch.is_empty());
        b.play(
            &mut r,
            Command {
                axes: [0, 1000],
                ..neutral()
            },
        );
        r.step(&sim).unwrap();
        assert_eq!(r.link(a.id), a.c.link());
        for i in batch {
            assert!(a.m.ground().is_empty());
            requested += 1;
            let response = a.pull(&mut r, i);
            let (h, _) = Header::parse(&response).unwrap();
            assert_eq!(h.stamp, meta.stamp);
            assert_eq!(h.host_tick, r.active().game().tick());
            if let Progress::Installed(app) = a.receive(&response) {
                assert_eq!((app.tick, app.full, app.changed.len()), (0, true, 10_000));
            }
        }
    }
    let elapsed = r.active().game().tick();
    assert_eq!(usize::from(meta.count()), requested);
    assert_eq!(elapsed as usize, (requested - 1).div_ceil(budget));
    assert_eq!(a.c.host_tick(), Some(elapsed));
    assert_eq!(a.m.ground().len(), 10_000);
    assert!(r.active().game().snapshot(1).unwrap().position[2] < -1.);
    println!(
        "full tick 0, {} bytes, {} parts, {} host steps, 10000 items",
        meta.size, requested, elapsed
    );
}
