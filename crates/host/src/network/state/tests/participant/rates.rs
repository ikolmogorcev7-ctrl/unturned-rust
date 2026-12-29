//! The first input after a change of cadence must still be in the future.
//! A one-shot is latched until the scheduler actually asks for a new turn.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transit {
    Immediate,
    RepliesAfterNextPoll,
    OneTurnToHost,
}

fn transitions(transit: Transit) {
    const SWITCH: u64 = 36;
    let source = scene(0);
    let sim = Simulator::new(1).unwrap();
    let mut failures = Vec::new();
    for old in 1_u64..=4 {
        for new in 1_u64..=4 {
            let mut r = room(&source, 60);
            let mut p = client(&source);
            let mut click = None;
            let mut replies = Vec::new();
            let mut held = Vec::<Vec<u8>>::new();
            let mut launches = Vec::new();
            let mut appointments = Vec::new();
            let mut previous = 0.;
            for now in 0_u64..=96 {
                for b in held.drain(..) {
                    let answer = route(&mut r, ids()[0], &b);
                    p.receive(&answer).unwrap();
                }
                let poll = if now <= SWITCH {
                    now.is_multiple_of(old)
                } else {
                    (now - SWITCH).is_multiple_of(new)
                };
                if poll {
                    let mut out = Vec::new();
                    p.dispatch(
                        now,
                        |t, _| {
                            appointments.push((now, t));
                            if now > SWITCH && click.is_none() {
                                click = Some((now, t));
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
                    assert!(out.len() <= 2 * WINDOW + 4);
                    if transit == Transit::OneTurnToHost && now == SWITCH + new {
                        held = out;
                    } else {
                        for packet in out {
                            let answer = route(&mut r, ids()[0], &packet);
                            if transit == Transit::RepliesAfterNextPoll && now == SWITCH {
                                replies.push(answer);
                            } else {
                                p.receive(&answer).unwrap();
                            }
                        }
                    }
                    if now > SWITCH {
                        // Deliver old receipts in reverse order after newer data.
                        let clock = p.host_tick();
                        for b in replies.drain(..).rev() {
                            p.receive(&b).unwrap();
                        }
                        assert!(p.host_tick() >= clock);
                    }
                    p.project().unwrap();
                }
                r.step(&sim).unwrap();
                let y = r.active().game().snapshot(0).unwrap().position[1];
                if y > 0. && previous == 0. {
                    launches.push(now + 1);
                }
                previous = y;
            }
            let d = p.delivery();
            let late = appointments.iter().find(|(now, t)| t <= now).copied();
            let reset = appointments.windows(2).any(|p| p[0].1 >= p[1].1);
            // With a delayed receipt a retransmission may be late. The
            // original accepted input must still act on its exact date.
            let late_delivery = d.late > 0 && transit != Transit::RepliesAfterNextPoll;
            if click.is_none_or(|(now, t)| now > SWITCH + new * 2 || launches.as_slice() != [t])
                || late.is_some()
                || reset
                || late_delivery
                || d.early > 0
                || p.closed()
            {
                failures.push((old, new, click, launches, late, d));
            }
            p.finish().unwrap();
        }
    }
    assert!(
        failures.is_empty(),
        "late after rate change {transit:?}: {failures:?}"
    );
}

#[test]
fn the_first_edge_after_switching_between_frame_periods_never_uses_an_elapsed_turn() {
    transitions(Transit::Immediate)
}
#[test]
fn a_delayed_clock_at_a_change_of_frame_rate_cannot_consume_the_new_edge() {
    transitions(Transit::RepliesAfterNextPoll)
}
#[test]
fn one_turn_in_flight_after_a_change_of_rate_preserves_the_jump() {
    transitions(Transit::OneTurnToHost)
}

#[test]
fn the_first_jump_after_a_frame_stall_is_assigned_once_to_a_future_turn() {
    for period in [1, 2, 3, 4] {
        let source = scene(0);
        let mut r = room(&source, 60);
        let mut p = client(&source);
        let sim = Simulator::new(1).unwrap();
        let mut clicks = Vec::new();
        let mut jump_ticks = Vec::new();
        let mut height = 0.;
        let mut after = 0;
        for now in 0..=60 {
            if now <= 20 && now % 2 == 0 || now >= 30 && (now - 30) % period == 0 {
                step(&mut p, &mut r, now, |t, _| {
                    if now >= 30 && clicks.is_empty() {
                        clicks.push((now, t));
                        return Command {
                            jump: true,
                            ..neutral()
                        };
                    }
                    neutral()
                });
                if let Some(c) = p.project().unwrap() {
                    after = c.displayed;
                }
            }
            r.step(&sim).unwrap();
            let y = r.active().game().snapshot(0).unwrap().position[1];
            if y > 0. && height == 0. {
                jump_ticks.push(now + 1);
            }
            height = y;
        }
        let d = p.delivery();
        eprintln!(
            "{} Hz after pause: {clicks:?}, jumps {jump_ticks:?}, {d:?}",
            60 / period
        );
        assert_eq!(clicks.len(), 1);
        let (now, tick) = clicks[0];
        assert!(
            (now + 1..=now + WINDOW as u64).contains(&tick),
            "{clicks:?}"
        );
        assert_eq!(jump_ticks, [tick]);
        assert_eq!((d.late, d.early), (0, 0));
        assert!(after >= 60);
        p.finish().unwrap();
    }
}

#[test]
fn one_turn_in_flight_preserves_continuous_walking_at_thirty_and_sixty_hz() {
    let source = scene(0);
    let sim = Simulator::new(1).unwrap();
    for period in [1_u64, 2] {
        let mut r = room(&source, 60);
        let mut p = client(&source);
        let mut buffer = Vec::<Vec<u8>>::new();
        let mut targets = Vec::new();
        let mut last_position = 0.;
        let mut gaps = Vec::new();
        let mut count = 0;
        for now in 0_u64..=96 {
            for b in buffer.drain(..) {
                let answer = route(&mut r, ids()[0], &b);
                p.receive(&answer).unwrap();
            }
            if now % period == 0 {
                p.dispatch(
                    now,
                    |turn, _| {
                        targets.push((now, turn));
                        Command {
                            axes: [0, 1000],
                            ..neutral()
                        }
                    },
                    |b| {
                        buffer.push(b.to_vec());
                        Ok(())
                    },
                )
                .unwrap();
                assert!(buffer.len() <= 2 * WINDOW + 4);
                p.project().unwrap();
            }
            r.step(&sim).unwrap();
            let position = r.active().game().snapshot(0).unwrap().position[2];
            if targets.first().is_some_and(|&(_, t)| now + 1 >= t) {
                if position >= last_position {
                    gaps.push(now + 1);
                }
                count += 1;
            }
            last_position = position;
        }
        let d = p.delivery();
        assert!(
            count >= 70 && gaps.is_empty(),
            "{period} tick polling, walks {count} gaps {gaps:?}, {d:?}"
        );
        assert_eq!((d.late, d.early), (0, 0));
        assert!(targets.windows(2).all(|p| p[0].1 + 1 == p[1].1));
        assert!(targets.iter().all(|&(at, t)| t >= at + 2));
        p.finish().unwrap();
    }
}

// The local clock keeps ticking during a short host pause. Replies from
// the same host tick report a real limit on how far it will queue inputs.
#[test]
fn a_host_pause_limits_speculation_and_keeps_each_input_on_its_original_turn() {
    let source = scene(0);
    let sim = Simulator::new(1).unwrap();
    let mut fail = Vec::new();
    for (period, at_boundary) in [
        (1_u64, false),
        (2, false),
        (3, false),
        (4, false),
        (4, true),
    ] {
        let mut r = room(&source, 60);
        let mut p = client(&source);
        let mut request = None;
        let mut previous = 0.;
        let mut launches = Vec::new();
        let mut early = Vec::new();
        let mut copies = Vec::new();
        let mut last = None;
        for now in 0_u64..=156 {
            let at = r.active().game().tick();
            if now.is_multiple_of(period) {
                let mut out = Vec::new();
                p.dispatch(
                    now,
                    |t, _| {
                        if t <= at || t > at + WINDOW as u64 {
                            early.push((now, at, t));
                        }
                        if let Some(old) = last {
                            assert!(old < t);
                        }
                        last = Some(t);
                        if (if at_boundary { t == 57 } else { now >= 55 }) && request.is_none() {
                            request = Some((now, t));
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
                    let event = p.receive(&reply).unwrap();
                    if period == 4
                        && let Some(Request::Play {
                            tick: 57, command, ..
                        }) = Request::decode(&b)
                    {
                        assert_eq!(command.jump, at_boundary);
                        let expected = if copies.is_empty() {
                            Receipt::Early
                        } else {
                            Receipt::Accepted
                        };
                        assert!(
                            matches!(event,Progress::Control(Change::Receipt{tick:57,result}) if result==expected)
                        );
                        copies.push(b);
                    }
                }
                p.project().unwrap();
            }
            if (48..=54).contains(&now) {
                continue;
            }
            r.step(&sim).unwrap();
            let y = r.active().game().snapshot(0).unwrap().position[1];
            if y > 0. && previous == 0. {
                launches.push(at + 1);
            }
            previous = y;
        }
        let d = p.delivery();
        // At period 4 the dispatch at 52 follows the last fresh reply at
        // 48. The pause is then still indistinguishable from normal play.
        if period == 4 {
            assert_eq!(early, [(52, 48, 57)]);
            assert_eq!(copies.len(), 2);
            assert_eq!(copies[0], copies[1]);
        } else {
            assert!(early.is_empty());
        }
        if request.is_none_or(|(now, t)| now > 72 || launches.as_slice() != [t])
            || d.early != u64::from(period == 4)
            || d.late > 0
        {
            fail.push((
                period,
                request,
                launches,
                early.len(),
                early.first().copied(),
                d,
            ));
        }
        p.finish().unwrap();
    }
    assert!(fail.is_empty(), "pause on host: {fail:?}");
}

// Continuous movement must cover every host tick when the caller changes
// cadence. A single lost edge must also be retryable at 30 and 60 Hz.
#[test]
fn continuous_input_covers_cadence_changes_and_a_single_retry() {
    let source = scene(0);
    let sim = Simulator::new(1).unwrap();
    let mut fail = Vec::new();
    for old in 1_u64..=4 {
        for new in 1_u64..=4 {
            let mut r = room(&source, 60);
            let mut p = client(&source);
            let mut clicked = None;
            let mut copies = Vec::new();
            let mut launches = Vec::new();
            let mut ticks = Vec::new();
            let mut previous = 0.;
            for now in 0_u64..=90 {
                if (now <= 36 && now.is_multiple_of(old))
                    || (now > 36 && (now - 36).is_multiple_of(new))
                {
                    let mut out = Vec::new();
                    p.dispatch(
                        now,
                        |t, _| {
                            ticks.push(t);
                            let jump = now > 36 && clicked.is_none();
                            if jump {
                                clicked = Some(t);
                            }
                            Command {
                                axes: [0, 1000],
                                jump,
                                yaw: -18000,
                                ..neutral()
                            }
                        },
                        |b| {
                            out.push(b.to_vec());
                            Ok(())
                        },
                    )
                    .unwrap();
                    for packet in out {
                        if let Some(Request::Play { command, .. }) = Request::decode(&packet)
                            && command.jump
                            && new <= 2
                        {
                            copies.push(packet.clone());
                            if copies.len() == 1 {
                                continue;
                            }
                        }
                        let answer = route(&mut r, ids()[0], &packet);
                        p.receive(&answer).unwrap();
                    }
                }
                r.step(&sim).unwrap();
                let y = r.active().game().snapshot(0).unwrap().position[1];
                if y > 0. && previous == 0. {
                    launches.push(now + 1);
                }
                previous = y;
            }
            if new <= 2 {
                assert_eq!(copies.len(), 2);
                assert_eq!(copies[0], copies[1]);
            }
            let d = p.delivery();
            let gap = ticks.windows(2).find(|p| p[0] + 1 != p[1]);
            if clicked.is_none_or(|t| launches.as_slice() != [t])
                || gap.is_some()
                || d.early > 0
                || d.late > 0
            {
                fail.push((old, new, clicked, launches, gap.map(|s| s[0] + 1), d));
            }
            p.finish().unwrap();
        }
    }
    assert!(fail.is_empty(), "input gap: {fail:?}");
}
