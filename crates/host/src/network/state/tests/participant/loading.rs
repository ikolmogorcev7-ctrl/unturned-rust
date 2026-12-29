use super::*;

// The wall time supplied by the caller is independent of host tick.
// A zero-latency channel makes any late message a scheduling failure.
fn delivery(rate: u64, idle: u64, items: usize) {
    let source = scene(items);
    let mut r = room(&source, idle);
    let mut p = client(&source);
    let sim = Simulator::new(1).unwrap();
    let mut next = 0;
    let mut last_input = None;
    let mut first = None;
    let mut peak = 0;
    let mut images = Vec::new();
    let mut total = 0;
    let mut positions = vec![r.active().game().snapshot(0).unwrap().position];
    let mut first_ready = None;
    let mut first_target = None;
    let mut first_host = None;
    let mut first_prediction = None;
    let mut first_delivery = None;
    let mut max_age = 0;
    let mut run = 0;
    let mut longest = 0;
    let mut resumed = None;
    let mut ahead = std::collections::BTreeMap::new();
    let mut checked = 0;
    let mut waiting = false;
    for tick in 0..=1800 {
        let presented = next * 60 / rate == tick;
        while next * 60 / rate == tick {
            next += 1;
            let tx = step(&mut p, &mut r, tick, |target, _| {
                if let Some(last) = last_input {
                    assert_eq!(last + 1, target);
                }
                first_target.get_or_insert((tick, target));
                last_input = Some(target);
                Command {
                    axes: [1000, 0],
                    ..neutral()
                }
            });
            assert_eq!(tx.retries, 0);
            let sent = tx.inputs + tx.parts + tx.controls;
            peak = peak.max(sent);
            if next >= 2 && (next - 2) * 60 / rate == tick {
                assert_eq!(sent, 0);
            }
            total += tx.parts;
            if let Some(seat) = p.mirror().and_then(Mirror::local)
                && images.last().is_none_or(|&(t, _, _)| t < seat.tick)
            {
                assert_eq!(p.mirror().unwrap().ground().len(), items);
                assert_eq!(seat.player.position, positions[seat.tick as usize]);
                first.get_or_insert(tick);
                images.push((seat.tick, tick, total));
                total = 0;
            }
        }
        if p.closed() {
            assert_eq!((rate, idle, items), (30, 2, 0));
            assert_eq!(tick, 2);
            assert!(images.is_empty());
            return;
        }
        let actual = positions[tick as usize];
        if actual[0] > 0.001 {
            first_host.get_or_insert(tick);
        }
        if let Some(predicted) = ahead.remove(&tick) {
            assert_eq!(actual, predicted);
            checked += 1;
        }
        if presented && let Some(s) = p.mirror().and_then(Mirror::local) {
            if s.player.position[0] > 0.001 {
                first_delivery.get_or_insert(tick);
            }
            if !p.ready_for_input() {
                assert!(
                    first_target.is_none() && p.shown().is_none() && p.project().unwrap().is_none()
                );
                assert_eq!(p.delivery().accepted, 0);
                assert_eq!(actual[0], 0.);
            } else {
                let first_sample = first_ready.is_none();
                first_ready.get_or_insert((tick, tick - s.tick));
                let status = p.project().unwrap().unwrap();
                if first_sample {
                    assert_eq!(status.displayed, tick);
                    assert_eq!(status.simulated, tick - status.installed);
                    assert_eq!(p.shown().unwrap().player().position, actual);
                }
                assert!(status.installed <= status.displayed);
                waiting = status.waiting;
                let position = p.shown().unwrap().player().position;
                if position[0] > 0.001 {
                    first_prediction.get_or_insert(tick);
                }
                if status.displayed > tick {
                    ahead.insert(status.displayed, position);
                } else {
                    assert_eq!(positions[status.displayed as usize], position);
                }
            }
        }
        if let Some(pose) = p.shown() {
            max_age = max_age.max(tick.saturating_sub(pose.tick()));
            if waiting {
                run += 1;
                longest = longest.max(run);
            } else if run > 0 {
                resumed.get_or_insert(tick);
                run = 0;
            }
        }
        let done = images.len() >= 3
            && tick >= first.unwrap_or(tick) + 30
            && first_delivery.is_some()
            && checked >= 25
            && !waiting;
        if done {
            assert!(p.delivery().accepted >= 25);
            assert_eq!(
                (
                    p.delivery().duplicate,
                    p.delivery().early,
                    p.delivery().late
                ),
                (0, 0, 0)
            );
            assert!(r.active().game().snapshot(0).unwrap().position[0] > 1.);
            assert!(peak <= 2 * WINDOW + 4);
            if items == 10_000 {
                assert!(images[0].2 > 1500);
                assert!(images[1].2 > 100);
            }
            println!("ready and age: {first_ready:?}");
            println!(
                "start {rate} Hz, {items} objects, command {first_target:?} host {first_host:?} prediction {first_prediction:?} delivered {first_delivery:?}, waiting {longest} resumed {resumed:?} age {max_age} exact {checked}"
            );
            assert!(first_host.is_some() && first_prediction.is_some());
            assert_eq!(longest, 0, "stuck after enabling input");
            assert_eq!(first_host.unwrap(), first_target.unwrap().1);
            assert_eq!(first_prediction.unwrap(), first_target.unwrap().0);
            assert!(max_age <= 60_u64.div_ceil(rate).saturating_sub(1));
            println!(
                "{rate} Hz, idle {idle}, {items} objects, max batch {peak}, first three (image, delivery, parts) {:?}, accepted {}",
                &images[..3],
                p.delivery().accepted
            );
            p.leave();
            let goodbye = step(&mut p, &mut r, tick + 1, |_, _| {
                panic!("input after departure")
            });
            assert_eq!(goodbye.controls, 1);
            assert!(p.closed() && p.shown().is_none() && p.mirror().is_none());
            p.finish().unwrap();
            return;
        }
        r.step(&sim).unwrap();
        positions.push(r.active().game().snapshot(0).unwrap().position);
    }
    panic!(
        "images {images:?}, first {first_target:?}, {first_host:?}, {first_prediction:?}, {first_delivery:?}, waiting {longest}, age {max_age}, exact {checked}"
    );
}

#[test]
fn the_input_and_state_budget_is_per_turn_even_on_slow_and_fast_displays() {
    for hz in [15, 20] {
        delivery(hz, 60, 0)
    }
    for hz in [30, 60, 144] {
        for idle in [2, 3] {
            delivery(hz, idle, 0)
        }
    }
}

#[test]
#[ignore = "10,000 visible instances with ongoing input at four frame rates"]
fn input_keeps_priority_while_a_dense_initial_image_and_two_deltas_are_in_flight() {
    for hz in [20, 30, 60, 144] {
        delivery(hz, 60, 10_000);
    }
}

#[test]
#[ignore = "sustained motion of 1,024 to 4,096 falling bodies on three download budgets"]
fn falling_objects_cannot_keep_a_live_player_loading_forever() {
    // Same height and first 64 by 16 positions as profile_regions::seam.
    let sim = Simulator::new(1).unwrap();
    let mut slow = Vec::new();
    for (count, period, warm) in [(1024, 4, 96), (1024, 1, 96), (2048, 2, 180), (4096, 1, 350)] {
        let mut profile: Value = serde_json::from_slice(&scene(count)).unwrap();
        profile["geometry"] = json!({"spawn":[127.96,0.,64.],
            "terrain":{"origin":[-256.,0.],"spacing":64.,"dimensions":[13,3],"heights":vec![0.;39]},
            "box_colliders":[],"triangle_colliders":[],"ladders":[]});
        for (i, item) in profile["spawns"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            item["position"] = json!([96 + i % 64, 768, 56 + i / 64]);
        }
        let source = serde_json::to_vec(&profile).unwrap();
        let mut r = room(&source, 60);
        for _ in 0..warm {
            r.step(&sim).unwrap();
        }
        let mut p = client(&source);
        let mut images = Vec::new();
        let mut in_flight = None;
        let mut sent = None;
        let mut jumps = Vec::new();
        let mut previous = 0.;
        let mut wait = 0;
        for now in 0_u64..=700 {
            if now % period == 0 {
                let mut out = Vec::new();
                p.dispatch(
                    now,
                    |turn, _| {
                        if sent.is_none() {
                            sent = Some(turn);
                            return Command {
                                jump: true,
                                ..neutral()
                            };
                        }
                        neutral()
                    },
                    |b| {
                        out.push(b.to_vec());
                        Ok(())
                    },
                )
                .unwrap();
                for b in out {
                    let reply = route(&mut r, ids()[0], &b);
                    let host_tick = r.active().game().tick();
                    if reply.first() == Some(&b'+') && in_flight.is_none() {
                        let (header, _) = Header::parse(&reply).unwrap();
                        let observation = r.active().game().observation(ids()[0]).unwrap();
                        assert_eq!(observation.ground.len(), count);
                        in_flight = Some((observation, header.count()));
                    }
                    if let Progress::Installed(app) = p.receive(&reply).unwrap() {
                        let (original, parts) = in_flight.take().unwrap();
                        assert_eq!(original.personal.tick, app.tick);
                        assert_eq!(&original.ground, p.mirror().unwrap().ground());
                        images.push((app.tick, parts, host_tick - app.tick, app.changed.len()));
                    }
                }
                assert!(!p.closed());
                if p.project().unwrap().is_some_and(|s| s.waiting) {
                    wait += 1;
                }
            }
            r.step(&sim).unwrap();
            let y = r.active().game().snapshot(0).unwrap().position[1];
            if y > 0. && previous == 0. {
                jumps.push(r.active().game().tick());
            }
            previous = y;
            if images.len() >= 3 && (sent.is_none() || !jumps.is_empty()) {
                break;
            }
        }
        println!(
            "falling {count} at {} Hz, (state, parts, age, changed) {images:?}, first {sent:?} jumps {jumps:?} wait {wait}",
            60 / period
        );
        assert!(images.len() >= 3 && images[1].3 > count / 2);
        if sent.is_none()
            || jumps.as_slice() != sent.as_slice()
            || wait != 0
            || p.delivery().late != 0
        {
            slow.push((count, period));
        }
        p.finish().unwrap();
    }
    assert!(
        slow.is_empty(),
        "late acquisition of moving snapshots {slow:?}"
    );
}
