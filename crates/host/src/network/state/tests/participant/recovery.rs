//! The finite room may catch up on several 60 Hz deadlines after its
//! whole process was delayed. In that case even a reply to the latest
//! probe may have been produced before the host advanced.
use super::*;
use std::collections::{BTreeSet, VecDeque};

#[test]
fn the_first_jump_after_a_full_host_stall_waits_for_a_current_clock() {
    let source = scene(0);
    let sim = Simulator::new(1).unwrap();
    let mut fail = Vec::new();
    for (period, delay, split) in (1_u64..=4).flat_map(|p| {
        [1, 2, 3, 4, 5, 6, 7, 8, 11, 19, 30]
            .map(move |d| (p, d, 0))
            .into_iter()
            .chain([1, 2, 3].map(move |n| (p, 7, n)))
    }) {
        let resume = 48 + delay;
        let after = resume + 1 + u64::from(split > 0);
        let mut r = room(&source, 60);
        let mut p = client(&source);
        let mut queue = VecDeque::new();
        let mut pressed = None;
        let mut delivered = BTreeSet::new();
        let mut launches = Vec::new();
        let mut previous = 0.;
        let mut stale = Vec::new();
        let mut late = Vec::new();
        let mut first = None;
        let mut steps = 0;
        let mut x = 0.;
        for now in 0_u64..=140 {
            if now.is_multiple_of(period) {
                let current = r.active().game().tick();
                p.dispatch(
                    now,
                    |turn, _| {
                        if now < after {
                            return neutral();
                        }
                        assert_eq!(current, now);
                        if turn <= current {
                            stale.push((now, turn));
                        }
                        let jump = pressed.is_none();
                        pressed.get_or_insert((now, turn));
                        Command {
                            jump,
                            axes: [1000, 0],
                            ..neutral()
                        }
                    },
                    |b| {
                        queue.push_back(b.to_vec());
                        Ok(())
                    },
                )
                .unwrap();
            }
            if (48..resume).contains(&now) {
                continue;
            }
            if now == resume {
                assert_eq!(r.active().game().tick(), 48);
                assert!(!queue.is_empty());
            }
            while r.active().game().tick() <= now {
                let tick = r.active().game().tick() + 1;
                // The first one, two or three catch-up turns may themselves
                // cost a whole client interval before the next host poll.
                if now == resume && split > 0 && tick > 48 + split {
                    break;
                }
                // The exact budget in LocalHost::poll. When catching up
                // there is no intervening call to client dispatch.
                for _ in 0..2 * WINDOW + 4 {
                    let Some(b) = queue.pop_front() else {
                        break;
                    };
                    let mut out = [0; DATAGRAM];
                    let catching_up = tick < now + 1;
                    let len = r
                        .datagram_before_step(ids()[0], &b, &mut out, catching_up)
                        .unwrap()
                        .unwrap();
                    let event = p.receive(&out[..len]).unwrap();
                    if let Progress::Control(Change::Receipt { tick, result }) = event
                        && let Some(Request::Play { command, .. }) = Request::decode(&b)
                        && command.axes[0] != 0
                    {
                        if result == Receipt::Late {
                            late.push(tick);
                        }
                        if result == Receipt::Accepted {
                            assert!(delivered.insert(tick));
                        }
                    }
                }
                r.step(&sim).unwrap();
                let [position, y, _] = r.active().game().snapshot(0).unwrap().position;
                if y > 0. && previous == 0. {
                    launches.push(tick);
                }
                previous = y;
                if let Some((_, target)) = pressed
                    && tick >= target
                {
                    if !delivered.contains(&tick) || position <= x {
                        first.get_or_insert(tick);
                    }
                    steps += 1;
                }
                x = position;
            }
            p.project().unwrap();
        }
        let d = p.delivery();
        if pressed.is_none_or(|(t, k)| t > after + 20 || launches.as_slice() != [k])
            || !stale.is_empty()
            || !late.is_empty()
            || first.is_some()
            || steps < 40
            || p.closed()
        {
            fail.push((
                period,
                delay,
                split,
                pressed,
                launches,
                stale.first().copied(),
                late.len(),
                first,
                steps,
                d,
            ));
        }
        p.finish().unwrap();
    }
    assert!(fail.is_empty(), "late after host catch-up: {fail:?}");
}

// Probes, whether timely or not, must never keep a silent seat alive.
#[test]
fn the_clock_echo_only_resumes_scheduling_after_catch_up_and_cannot_extend_a_lease() {
    let source = scene(0);
    let mut r = room(&source, 4);
    let sim = Simulator::new(1).unwrap();
    let mut p = Peer::join(&mut r, &source, 0);
    let link = p.c.link().unwrap();
    let mut out = [0; DATAGRAM];
    let mut data = [0; DATAGRAM];
    for tick in 1..=4 {
        r.step(&sim).unwrap();
        let sample = tick + 24;
        let size = Request::Probe { link, sample }.encode(&mut data).unwrap();
        let n = r
            .datagram_before_step(ids()[0], &data[..size], &mut out, tick != 3)
            .unwrap()
            .unwrap();
        let progress = p.receive(&out[..n]);
        let expected = match tick {
            1 | 2 => Change::Clock { tick },
            3 => Change::Time { sample, tick },
            _ => Change::Closed,
        };
        assert_eq!(progress, Progress::Control(expected));
    }
    assert!(p.c.link().is_none());
}
