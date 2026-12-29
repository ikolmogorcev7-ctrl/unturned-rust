use super::*;

#[test]
fn pulse_retries_the_original_signed_angle_and_jump_until_receipt_or_leave() {
    use crate::network::{Change, Reply, Request};
    let source = scene(0);
    let mut r = room(&source, 60);
    let mut p = client(&source);
    let sim = Simulator::new(1).unwrap();
    let mut calls = 0;
    let mut copies = Vec::new();
    let mut joined_lost = false;
    let mut receipt_lost = false;
    let mut ground = None;
    let mut jumping = None;
    let mut appointments = Vec::new();
    for t in 0..55 {
        let mut datagrams = Vec::new();
        let stats = p
            .dispatch(
                t,
                |turn, _| {
                    appointments.push(turn);
                    if turn == 30 {
                        calls += 1;
                        return Command {
                            jump: true,
                            yaw: -18000,
                            ..neutral()
                        };
                    }
                    Command {
                        yaw: 18000,
                        ..neutral()
                    }
                },
                |bytes| {
                    datagrams.push(bytes.to_vec());
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(
            datagrams.len(),
            stats.inputs + stats.parts + stats.retries + stats.controls
        );
        for bytes in datagrams {
            let target = matches!(
                Request::decode(&bytes),
                Some(Request::Play { tick: 30, .. })
            );
            if target {
                copies.push(bytes.clone());
                if copies.len() == 1 {
                    continue;
                }
            }
            let reply = route(&mut r, ids()[0], &bytes);
            if !joined_lost && matches!(Reply::decode(&reply), Some(Reply::Joined { .. })) {
                joined_lost = true;
                continue;
            }
            if target && copies.len() == 2 {
                assert!(matches!(
                    Reply::decode(&reply),
                    Some(Reply::Received {
                        result: Receipt::Accepted,
                        ..
                    })
                ));
                receipt_lost = true;
                continue;
            }
            let changed = p.receive(&reply).unwrap();
            if target {
                assert!(matches!(
                    changed,
                    Progress::Control(Change::Receipt {
                        tick: 30,
                        result: Receipt::Duplicate
                    })
                ));
            }
        }
        let no_second = p.dispatch(t, |_, _| panic!(), |_| panic!()).unwrap();
        assert_eq!(no_second, Dispatch::default());
        p.project().unwrap();
        r.step(&sim).unwrap();
        let y = r.active().game().snapshot(0).unwrap().position[1];
        match t + 1 {
            29 => ground = Some(y),
            30 => jumping = Some(y),
            _ => {}
        }
    }
    assert!(joined_lost && receipt_lost);
    assert_eq!((calls, copies.len()), (1, 3));
    assert!(copies.windows(2).all(|p| p[0] == p[1]));
    assert!(matches!(
        Request::decode(&copies[0]),
        Some(Request::Play {
            command: Command {
                yaw: -18000,
                jump: true,
                ..
            },
            ..
        })
    ));
    assert!(appointments.windows(2).all(|p| p[0] + 1 == p[1]));
    assert!(jumping.unwrap() > ground.unwrap());
    assert_eq!(
        (
            p.delivery().duplicate,
            p.delivery().early,
            p.delivery().late
        ),
        (1, 0, 0)
    );
    assert!(p.dispatch(52, |_, _| panic!(), |_| panic!()).is_err());
    p.leave();
    assert!(p.mirror().is_none() && p.shown().is_none());
    let mut lost = Vec::new();
    let tx = p
        .dispatch(
            55,
            |_, _| panic!(),
            |bytes| {
                lost = route(&mut r, ids()[0], bytes);
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(tx.controls, 1);
    assert!(matches!(Reply::decode(&lost), Some(Reply::Closed { .. })));
    assert!(!p.closed());
    let final_tx = step(&mut p, &mut r, 56, |_, _| panic!());
    assert!(p.closed());
    assert_eq!(final_tx.controls, 1);
    assert_eq!(
        step(&mut p, &mut r, 57, |_, _| panic!()),
        Dispatch::default()
    );
    p.finish().unwrap();
}

#[test]
fn one_missing_reply_does_not_idle_the_only_download_request() {
    let source = scene(0);
    let sim = Simulator::new(1).unwrap();
    let mut failures = Vec::new();
    for period in [1, 2, 3, 4] {
        let idle = period + 2;
        for last in [false, true] {
            let mut r = room(&source, idle);
            let mut p = client(&source);
            let b = Peer::join(&mut r, &source, 1);
            let mut lost: Option<Pull> = None;
            let mut retry = None;
            let mut first_play = None;
            let mut absent = None;
            for now in 0..=32 {
                if now % period == 0 {
                    let mut out = Vec::new();
                    let issued = p
                        .dispatch(
                            now,
                            |_, _| neutral(),
                            |packet| {
                                out.push(packet.to_vec());
                                Ok(())
                            },
                        )
                        .unwrap();
                    assert!(out.len() <= 2 * WINDOW + 4);
                    if issued.inputs > 0 {
                        first_play.get_or_insert(now);
                    }
                    for packet in out {
                        let answer = route(&mut r, ids()[0], &packet);
                        if let Some(q) = Pull::decode(&packet)
                            && answer.first() == Some(&b'+')
                        {
                            let (header, _) = Header::parse(&answer).unwrap();
                            if last && header.part + 1 == header.count()
                                || !last && header.part == 0
                            {
                                if let Some(prev) = lost {
                                    if retry.is_none() {
                                        assert_eq!(
                                            (q.link, q.installed, q.part),
                                            (prev.link, prev.installed, prev.part)
                                        );
                                        assert!(q.request > prev.request);
                                        retry = Some(now);
                                    }
                                } else {
                                    assert_eq!(header.part == 0, !last);
                                    lost = Some(q);
                                    continue;
                                }
                            }
                        }
                        p.receive(&answer).unwrap();
                    }
                }
                b.play(
                    &mut r,
                    Command {
                        axes: [0, 1000],
                        ..neutral()
                    },
                );
                r.step(&sim).unwrap();
                assert!(r.link(ids()[1]).is_some());
                if now >= period && r.link(ids()[0]).is_none() {
                    absent.get_or_insert(now + 1);
                }
            }
            if lost.is_none()
                || retry.is_none()
                || absent.is_some()
                || first_play.is_none()
                || p.delivery().accepted < 12
                || p.delivery().late > 0
            {
                failures.push((period, last, retry, absent, first_play, p.delivery()));
            }
            assert!(r.active().game().snapshot(1).unwrap().position[2].abs() > 1.);
            p.finish().unwrap();
            r.finish().unwrap();
        }
    }
    assert!(
        failures.is_empty(),
        "idle during initial transfer: {failures:?}"
    );
}

#[test]
fn first_completed_image_cannot_backdate_a_jump_after_slow_delivery() {
    let source = scene(0);
    let mut r = room(&source, 60);
    let mut p = client(&source);
    let sim = Simulator::new(1).unwrap();
    let mut queued = Vec::new();
    let mut jump = None;
    let mut launches = Vec::new();
    let mut prev = 0.;
    let mut first = 0;
    for now in 0..=45 {
        let mut out = Vec::new();
        p.dispatch(
            now,
            |turn, _| {
                assert!(now > 10);
                if jump.is_none() {
                    jump = Some((now, turn));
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
        for packet in out {
            let b = route(&mut r, ids()[0], &packet);
            if (3..=10).contains(&now) {
                queued.push(b);
                if now == 3 {
                    first += 1;
                }
            } else {
                p.receive(&b).unwrap();
            }
        }
        if now == 10 {
            assert!(first > 0 && queued.len() > first);
            for b in queued.drain(..first) {
                p.receive(&b).unwrap();
            }
            assert_eq!(p.host_tick(), Some(3));
            assert_eq!(p.mirror().unwrap().local().unwrap().tick, 2);
        }
        if now == 11 {
            let current = p.host_tick().unwrap();
            for b in queued.drain(..).rev() {
                p.receive(&b).unwrap();
            }
            assert!(p.host_tick().unwrap() >= current);
        }
        p.project().unwrap();
        r.step(&sim).unwrap();
        let y = r.active().game().snapshot(0).unwrap().position[1];
        if y > 0. && prev == 0. {
            launches.push(now + 1);
        }
        prev = y;
    }
    let (at, target) = jump.unwrap();
    assert!(
        at <= 13 && target >= at + 2,
        "jump {jump:?}, starts {launches:?}, results {:?}",
        p.delivery()
    );
    assert_eq!(launches, [target]);
    assert_eq!((p.delivery().late, p.delivery().early), (0, 0));
    p.finish().unwrap();
}

#[test]
fn the_first_command_after_a_press_can_lose_one_datagram_at_thirty_or_sixty_hz() {
    let source = scene(0);
    let sim = Simulator::new(1).unwrap();
    let mut bad = Vec::new();
    for period in [1_u64, 2] {
        let mut r = room(&source, 60);
        let mut p = client(&source);
        let mut appointed = None;
        let mut copies = Vec::new();
        let mut launches = Vec::new();
        let mut prev = 0.;
        for now in 0..=96 {
            if now % period == 0 {
                let mut out = Vec::new();
                p.dispatch(
                    now,
                    |turn, _| {
                        if now >= 38 && appointed.is_none() {
                            appointed = Some((now, turn));
                            Command {
                                jump: true,
                                yaw: -18000,
                                ..neutral()
                            }
                        } else {
                            Command {
                                yaw: 18000,
                                ..neutral()
                            }
                        }
                    },
                    |b| {
                        out.push(b.to_vec());
                        Ok(())
                    },
                )
                .unwrap();
                for b in out {
                    if let Some(Request::Play { tick, command, .. }) = Request::decode(&b)
                        && command.jump
                    {
                        copies.push((now, tick, b.clone()));
                        if copies.len() == 1 {
                            continue;
                        }
                    }
                    let answer = route(&mut r, ids()[0], &b);
                    p.receive(&answer).unwrap();
                }
                p.project().unwrap();
            }
            r.step(&sim).unwrap();
            let y = r.active().game().snapshot(0).unwrap().position[1];
            if y > 0. && prev == 0. {
                launches.push(now + 1);
            }
            prev = y;
        }
        let (at, target) = appointed.unwrap();
        assert_eq!(at, 38);
        assert_eq!(copies.len(), 2);
        assert_eq!((copies[0].0, copies[1].0), (38, 38 + period));
        assert_eq!(copies[0].2, copies[1].2);
        let d = p.delivery();
        if launches != [target] || d.late != 0 || d.early != 0 || d.duplicate != 0 {
            bad.push((period, target, launches, d));
        }
        p.finish().unwrap();
    }
    assert!(bad.is_empty(), "lost first transmission of click {bad:?}");
}
