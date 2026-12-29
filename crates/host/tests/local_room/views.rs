//! Exercise both directions of state delivery with deterministic copies,
//! reordering, loss, concurrent commands and a bounded catch-up interval.
use super::*;
use native_engine::{inventory::actor::Scenario, life::WaterKind};
use native_host::network::{Mirror, Progress};
use serde_json::json;
use std::sync::Arc;

#[path = "views/correction.rs"]
mod correction;

#[test]
fn staggered_state_streams_install_only_completed_turns_on_two_and_eight_seats() {
    exercise(false);
}

#[test]
fn prediction_corrects_a_lost_jump_once_with_live_fragment_loss_on_two_and_eight_seats() {
    exercise(true);
}

fn exercise(lose_jump: bool) {
    let mut profile: serde_json::Value = serde_json::from_slice(&flask_source()).unwrap();
    profile["spawns"] =
        json!([{"kind":337,"position":[1.,0.,1.],"yaw":0.,"quality":76,"fill_percent":40}]);
    let data = serde_json::to_vec(&profile).unwrap();
    let scenario = Arc::new(Scenario::load(&data).unwrap());
    let binding = Binding::new(&data).unwrap();
    let sim = Simulator::new(2).unwrap();
    const END: u64 = 180;
    for n in [2, 8] {
        let ids: Vec<_> = (0..n)
            .map(|i| PlayerId::new(500 - i as u64 * 3).unwrap())
            .collect();
        let mut r = Room::new(
            binding.start_in(&ids, n, None).unwrap(),
            60.try_into().unwrap(),
        )
        .unwrap();
        let mut peers = ids
            .iter()
            .map(|&id| {
                let mut c = Connection::new(id, Contract::from_bytes(&data, None)).unwrap();
                for _ in 0..2 {
                    c.receive(r.receive(id, c.handshake().unwrap()).unwrap());
                }
                let m = Mirror::new(&mut c, scenario.clone()).unwrap();
                (c, m)
            })
            .collect::<Vec<_>>();
        let mut forecasts = peers
            .iter()
            .enumerate()
            .map(|(i, (c, m))| lose_jump.then(|| correction::Track::new(c, m, i == 0 && n == 8)))
            .collect::<Vec<_>>();
        let mut network = Transit::<Vec<u8>>::new(2048);
        let mut history = Vec::new();
        let mut completed = vec![0; n];
        let mut dropped = [0; 2];
        let mut serial = 0;
        let mut max_clock_gap = 0;
        let mut max_install_age = 0;
        let mut max_display_age = 0;
        let mut last_first_install = 0;
        for now in 0..=END + 100 {
            if now <= END {
                let game = r.active().game();
                let shots: Vec<_> = (0..n)
                    .map(|i| {
                        (
                            game.snapshot(i).unwrap(),
                            game.observation(ids[i]).unwrap().ground,
                        )
                    })
                    .collect();
                history.push(shots);
            }
            for (i, (c, m)) in peers.iter_mut().enumerate() {
                if m.local().is_some_and(|s| s.tick == END) {
                    continue;
                }
                let missing = m.missing().take(6).collect::<Vec<_>>();
                for j in missing {
                    let mut buf = [0; DATAGRAM];
                    let len = m.pull(c, j, &mut buf).unwrap();
                    serial += 1;
                    let delays: &[u64] = match serial % 7 {
                        2 => {
                            dropped[0] += 1;
                            &[]
                        }
                        0 | 4 => &[3, 1],
                        _ => &[1],
                    };
                    network
                        .send(now, i, ToHost, buf[..len].to_vec(), delays)
                        .unwrap();
                }
            }
            for item in network.drain(now).unwrap() {
                let i = item.seat;
                match item.direction {
                    ToHost => {
                        let mut result = [0; DATAGRAM];
                        let len = r
                            .datagram(ids[i], &item.payload, &mut result)
                            .unwrap()
                            .unwrap();
                        let delays: &[u64] = match (now + i as u64 + item.sent) % 5 {
                            0 => {
                                dropped[1] += 1;
                                &[]
                            }
                            1 | 3 => &[3, 1],
                            _ => &[1],
                        };
                        network
                            .send(now, i, ToClient, result[..len].to_vec(), delays)
                            .unwrap();
                    }
                    ToClient => {
                        let (c, m) = &mut peers[i];
                        let before = m.local().map(|p| p.tick);
                        let old_clock = c.host_tick().unwrap();
                        let update = m.receive(c, &item.payload).unwrap();
                        let current = c.host_tick().unwrap();
                        assert!(current >= old_clock && current <= now.min(END));
                        if let Progress::Installed(app) = update {
                            completed[i] += 1;
                            assert_eq!(app.full, before.is_none());
                            assert!(before.is_none_or(|t| t < app.tick));
                            let me = m.local().unwrap();
                            assert_eq!((me.id, me.tick, me.peers.len()), (ids[i], app.tick, n - 1));
                            let host = r.active().game().tick();
                            assert!(app.tick <= current && current <= host);
                            max_clock_gap = max_clock_gap.max(current - app.tick);
                            max_install_age = max_install_age.max(host - app.tick);
                            if app.full {
                                last_first_install = last_first_install.max(now);
                            }
                            let (ref shot, ref ground) = history[app.tick as usize][i];
                            assert_eq!(m.ground(), ground);
                            assert_eq!(me.player.position, shot.position);
                            assert_eq!(me.player.velocity, shot.velocity);
                            assert_eq!(me.life.vitals(), shot.vitals);
                            assert_eq!(me.actor().held(), shot.held);
                            assert_eq!(me.actor().state.gameplay_revision(), shot.revision);
                            let items = me.actor().state.items();
                            assert_eq!(items.len(), 1);
                            assert_eq!(items[0].water == WaterKind::Empty, app.tick >= 34);
                        } else {
                            assert_eq!(m.local().map(|p| p.tick), before);
                        }
                    }
                }
            }
            // Sample the state available to draw after all traffic for
            // this tick, even while a later image is incomplete. Until
            // the first complete view there is no position to display.
            let host = r.active().game().tick();
            assert_eq!(host, now.min(END));
            for (i, (c, m)) in peers.iter().enumerate() {
                if let Some(view) = m.local() {
                    max_display_age = max_display_age.max(host - view.tick);
                    if let Some(track) = &mut forecasts[i] {
                        track.advance(c, m, host, &history[host as usize][i].0);
                    }
                }
            }
            // The first pass isolates state losses. The second also loses
            // one input that the local player had already predicted.
            if now < END {
                for (i, (c, _)) in peers.iter().enumerate() {
                    let mut cmd = command(i, now + 1);
                    cmd.presses.as_mut().unwrap().hand =
                        r.active().game().snapshot(i).unwrap().held;
                    if let Some(track) = &mut forecasts[i]
                        && !track.send(c, now + 1, &mut cmd)
                    {
                        continue;
                    }
                    let play = encode(c.play(now + 1, cmd).unwrap());
                    let mut out = [0; DATAGRAM];
                    let len = r.datagram(ids[i], &play, &mut out).unwrap().unwrap();
                    assert!(matches!(
                        Reply::decode(&out[..len]),
                        Some(Reply::Received {
                            result: Receipt::Accepted,
                            ..
                        })
                    ));
                }
                r.step(&sim).unwrap();
            }
        }
        assert_eq!(network.pending(), 0);
        if lose_jump {
            let fixes = forecasts
                .into_iter()
                .flatten()
                .map(|f| f.finish(END))
                .collect::<Vec<_>>();
            assert_eq!(fixes.len(), n);
            println!(
                "{n} seats, lost jump on 45, first corrected tick and displacement in metres {fixes:?}"
            );
        }
        // A drained network can still leave the final image pending on
        // the host. Lose its first acknowledgement, resend it, then ask
        // for the next turn to prove END is the accepted baseline.
        for (i, (c, m)) in peers.iter_mut().enumerate() {
            assert_eq!(m.local().unwrap().tick, END);
            let mut query = [0; DATAGRAM];
            let mut response = [0; DATAGRAM];
            let len = m.pull(c, 0, &mut query).unwrap();
            network
                .send(END + 101, i, ToHost, query[..len].to_vec(), &[])
                .unwrap();
            let len = m.pull(c, 0, &mut query).unwrap();
            let n = r
                .datagram(ids[i], &query[..len], &mut response)
                .unwrap()
                .unwrap();
            assert!(matches!(
                Reply::decode(&response[..n]),
                Some(Reply::Current { tick: END, .. })
            ));
            assert!(matches!(
                m.receive(c, &response[..n]).unwrap(),
                Progress::Control(_)
            ));
        }
        assert_eq!(network.pending(), 0);
        r.step(&sim).unwrap();
        for (i, (c, m)) in peers.iter_mut().enumerate() {
            for _ in 0..32 {
                let part = m.missing().next().unwrap();
                let mut query = [0; DATAGRAM];
                let mut response = [0; DATAGRAM];
                let len = m.pull(c, part, &mut query).unwrap();
                let n = r
                    .datagram(ids[i], &query[..len], &mut response)
                    .unwrap()
                    .unwrap();
                if let Progress::Installed(app) = m.receive(c, &response[..n]).unwrap() {
                    assert!(!app.full);
                    assert_eq!(app.tick, END + 1);
                    assert_eq!(
                        m.ground(),
                        &r.active().game().observation(ids[i]).unwrap().ground
                    );
                    break;
                }
            }
            assert_eq!(m.local().unwrap().tick, END + 1);
        }
        assert!(completed.iter().all(|n| *n > 5));
        assert!(dropped.iter().all(|n| *n > 0) && max_clock_gap > 0);
        assert!(max_clock_gap < max_install_age && max_install_age < max_display_age);
        assert!(last_first_install > 0 && last_first_install < END);
        println!(
            "{n} seats: installed {completed:?}, losses per direction {dropped:?}, last first install {last_first_install}, max clock gap {max_clock_gap}, max install age {max_install_age}, max available age {max_display_age}"
        );
    }
}
