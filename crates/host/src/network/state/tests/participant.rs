use super::*;
use crate::{
    network::{Dispatch, Participant},
    protocol::WINDOW,
};

fn client(source: &[u8]) -> Participant {
    Participant::new(ids()[0], Arc::new(Scenario::load(source).unwrap()), None).unwrap()
}

fn step(
    p: &mut Participant,
    host: &mut Room,
    t: u64,
    make: impl FnMut(u64, &native_engine::simulation::LocalSeat) -> Command,
) -> Dispatch {
    let mut list = Vec::new();
    let tx = p
        .dispatch(t, make, |data| {
            list.push(data.to_vec());
            Ok(())
        })
        .unwrap();
    assert_eq!(list.len(), tx.controls + tx.inputs + tx.retries + tx.parts);
    assert!(list.len() <= 2 * WINDOW + 4);
    for bytes in list {
        let reply = route(host, ids()[0], &bytes);
        p.receive(&reply).unwrap();
    }
    tx
}

mod loading;
mod rates;
mod recovery;
mod retries;

#[test]
fn losing_the_host_expires_the_attempt_in_initial_loading_and_during_play() {
    let source = scene(0);
    let sim = Simulator::new(1).unwrap();
    for cut in [0, 2, 20] {
        let mut r = room(&source, 60);
        let mut p = client(&source);
        let mut stale = Vec::new();
        let mut submitted = 0;
        for t in 0..=cut {
            let mut datagrams = vec![];
            p.dispatch(
                t,
                |_, _| {
                    submitted += 1;
                    neutral()
                },
                |b| {
                    datagrams.push(b.to_vec());
                    Ok(())
                },
            )
            .unwrap();
            for bytes in datagrams {
                let answer = route(&mut r, ids()[0], &bytes);
                if cut != 0 {
                    p.receive(&answer).unwrap();
                }
                if t == cut && cut != 0 {
                    stale.push(answer);
                }
            }
            p.project().unwrap();
            r.step(&sim).unwrap();
        }
        let old_link = p.link();
        assert_eq!(p.ready_for_input(), cut == 20);
        assert_eq!(p.shown().is_some(), cut == 20);
        assert_eq!(submitted > 0, cut == 20);
        if cut == 20 {
            assert!(
                stale
                    .iter()
                    .any(|b| matches!(Reply::decode(b), Some(Reply::Received { .. })))
            );
        }
        r.finish().unwrap();
        drop(r);
        for t in cut + 1..cut + 180 {
            for b in &stale {
                p.receive(b).unwrap();
            }
            p.dispatch(
                t,
                |_, _| Command {
                    jump: true,
                    ..neutral()
                },
                |_| Ok(()),
            )
            .unwrap();
            assert!(!p.closed(), "too early at {t} after {cut}");
        }
        assert_eq!(
            p.dispatch(cut + 180, |_, _| panic!(), |_| panic!())
                .unwrap(),
            Dispatch::default()
        );
        assert!(p.closed() && p.timed_out());
        assert!(p.link().is_none() && p.mirror().is_none() && p.shown().is_none());
        assert!(!p.ready_for_input() && p.project().unwrap().is_none());
        assert_eq!(p.last_command(), None);
        for b in &stale {
            assert!(matches!(p.receive(b).unwrap(), Progress::Unchanged));
        }
        p.finish().unwrap();

        // A fresh attempt starts without the old picture, pending inputs
        // or clock, even at the same seat and the same simulation date.
        let mut r = room(&source, 60);
        let mut fresh = client(&source);
        for t in 0..=25 {
            for b in &stale {
                fresh.receive(b).unwrap();
            }
            step(&mut fresh, &mut r, t, |_, _| neutral());
            if t == 0 {
                assert!(fresh.mirror().is_none() && fresh.host_tick().is_none());
            }
            r.step(&sim).unwrap();
            assert_eq!(r.active().game().snapshot(0).unwrap().position[1], 0.);
        }
        assert!(fresh.ready_for_input() && !fresh.timed_out());
        assert_ne!(fresh.link(), old_link);
        assert!(fresh.delivery().accepted > 12);
        fresh.finish().unwrap();
        r.finish().unwrap();
    }
}
