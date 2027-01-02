use super::*;
use crate::network::Prediction;

fn matches_owner(p: &Prediction, a: &Peer, r: &Room, source: &[u8]) {
    let pose = p.shown(&a.c).expect("a prediction");
    let actual = r
        .active()
        .game()
        .observation(a.id)
        .unwrap()
        .personal
        .install(&Scenario::load(source).unwrap())
        .unwrap();
    assert_eq!(pose.tick(), actual.tick);
    assert_eq!(
        serde_json::to_value(pose.player()).unwrap(),
        serde_json::to_value(&actual.player).unwrap(),
        "player at {}",
        actual.tick
    );
    assert_eq!(
        serde_json::to_value(pose.life()).unwrap(),
        serde_json::to_value(&actual.life).unwrap(),
        "life at {}",
        actual.tick
    );
    assert_eq!(pose.view(), actual.view());
}

fn send(a: &mut Peer, r: &mut Room, request: Request, tick: u64) {
    let reply = message(r, a.id, request);
    assert_eq!(
        a.receive(&reply),
        Progress::Control(Change::Receipt {
            tick,
            result: Receipt::Accepted
        })
    );
}

mod actions;
mod geometry;
mod horizon;

#[test]
fn a_delayed_turn_33_replays_35_and_36_even_after_host_receipts_and_a_new_clock() {
    let source = rules();
    let mut r = room(&source, 300);
    let mut a = Peer::join(&mut r, &source, 0);
    let _b = Peer::join(&mut r, &source, 1);
    let sim = Simulator::new(1).unwrap();
    let mut p = Prediction::new(&a.c, &a.m, None).unwrap();
    assert!(p.update(&a.c, &a.m, 0).is_err());
    for tick in 1..=29 {
        let equip = Command {
            slot: (tick == 1).then_some(3),
            ..input(&r, 0)
        };
        a.play(&mut r, equip);
        r.step(&sim).unwrap();
    }
    assert_eq!(a.sync(&mut r).tick, 29);
    p.update(&a.c, &a.m, 29).unwrap();
    matches_owner(&p, &a, &r, &source);
    let mut click = Command {
        jump: true,
        sprint: true,
        axes: [0, 1000],
        ..input(&r, 0)
    };
    let press = click.presses.as_mut().unwrap();
    assert_eq!(press.hand, Some(2));
    press.primary = true;
    press.primary_released = true;
    let turn = Command {
        yaw: 5200,
        pitch: -1400,
        sprint: true,
        axes: [0, 1000],
        third_person: true,
        shoulder: Some(Shoulder::Left),
        ..input(&r, 0)
    };
    let mut commands = BTreeMap::new();
    for (tick, action) in [
        (30, click),
        // The only missing movement at the host.
        (
            31,
            Command {
                axes: [-1000, 0],
                yaw: -9000,
                ..input(&r, 0)
            },
        ),
        (36, turn),
        (35, Command { yaw: 3100, ..turn }),
    ] {
        let q = a.c.play(tick, action).unwrap();
        assert!(p.record(&a.c, q).unwrap());
        assert!(!p.record(&a.c, q).unwrap());
        commands.insert(tick, q);
    }
    assert!(p.record(&a.c, a.c.play(31, turn).unwrap()).is_err());
    assert_eq!(p.pending_ticks().collect::<Vec<_>>(), [30, 31, 35, 36]);
    send(&mut a, &mut r, commands[&30], 30);
    let original = frozen(&r);
    let preview = p.update(&a.c, &a.m, 36).unwrap();
    assert_eq!(
        (preview.installed, preview.simulated, preview.through),
        (29, 7, 36)
    );
    assert_eq!(original, frozen(&r));
    let before = p.shown(&a.c).unwrap().player().position;
    for _ in 30..=33 {
        r.step(&sim).unwrap();
    }
    let parts = a.parts(&mut r);
    for piece in parts[1..].iter().rev() {
        assert_eq!(a.receive(piece), Progress::Unchanged);
    }
    send(&mut a, &mut r, commands[&35], 35);
    send(&mut a, &mut r, commands[&36], 36);
    assert_eq!(a.m.local().unwrap().tick, 29);
    assert_eq!(p.pending_ticks().collect::<Vec<_>>(), [30, 31, 35, 36]);
    for _ in 34..=36 {
        r.step(&sim).unwrap();
        assert_eq!(r.active().game().snapshot(0).unwrap().using, Some(2));
    }
    let missing = a.pull(&mut r, 0);
    assert_eq!(a.installed(&missing).tick, 33);
    assert_eq!(a.c.host_tick(), Some(36));
    let base = frozen(&r);
    let fix = p.update(&a.c, &a.m, 36).unwrap();
    assert_eq!((fix.installed, fix.through, fix.simulated), (33, 36, 3));
    assert_eq!(p.pending_ticks().collect::<Vec<_>>(), [35, 36]);
    let dx = fix.displacement.unwrap();
    let next = p.shown(&a.c).unwrap().player().position;
    assert_eq!(dx, std::array::from_fn(|i| next[i] - before[i]));
    assert_ne!(before, next);
    println!("movement at 36, predicted {before:?}, corrected {next:?}, delta {dx:?}");
    // Independent flat-floor integration. Only the first series contains
    // the left input at 31. Both use the same jump arc and ticks 35, 36.
    for (got, want) in [
        (before, [0.026_297_32, 0.730_338_67, -0.771_604_11]),
        (next, [0.025_194_12, 0.730_338_67, -0.809_502_11]),
        (dx, [-0.001_103_21, 0., -0.037_898_01]),
    ] {
        for (x, y) in got.into_iter().zip(want) {
            assert!(
                (f64::from(x) - y).abs() <= 1e-5,
                "{got:?} expected {want:?}"
            );
        }
    }
    matches_owner(&p, &a, &r, &source);
    assert!(!p.record(&a.c, commands[&31]).unwrap());
    assert_eq!(a.receive(&parts[0]), Progress::Unchanged);
    let noop = p.update(&a.c, &a.m, 36).unwrap();
    assert_eq!((noop.simulated, noop.displacement), (0, None));
    assert_eq!(base, frozen(&r));
    assert_eq!(a.m.local().unwrap().tick, 33);
    assert!(a.m.local().unwrap().actor().using.is_none());
    r.step(&sim).unwrap();
    assert_eq!(p.update(&a.c, &a.m, 37).unwrap().simulated, 1);
    matches_owner(&p, &a, &r, &source);
    assert_eq!(a.sync(&mut r).tick, 37);
    assert_eq!(
        p.update(&a.c, &a.m, 37).unwrap().displacement,
        Some([0.; 3])
    );
    assert_eq!(p.pending_ticks().count(), 0);
    let q = a.c.play(38, turn).unwrap();
    assert!(p.record(&a.c, q).unwrap());
    let close = message(&mut r, a.id, a.c.leave().unwrap());
    assert_eq!(a.receive(&close), Progress::Control(Change::Closed));
    assert!(p.shown(&a.c).is_none());
    let mut fresh = Peer::join(&mut r, &source, 0);
    assert_eq!(fresh.sync(&mut r).tick, 37);
    assert!(p.shown(&fresh.c).is_none());
    assert!(p.update(&fresh.c, &fresh.m, 38).is_err());
    let mut reopened = Prediction::new(&fresh.c, &fresh.m, None).unwrap();
    assert!(reopened.record(&fresh.c, q).is_err());
    assert_eq!(reopened.pending_ticks().count(), 0);
    reopened.update(&fresh.c, &fresh.m, 38).unwrap();
    r.step(&sim).unwrap();
    matches_owner(&reopened, &fresh, &r, &source);
}
