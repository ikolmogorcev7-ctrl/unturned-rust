use super::actions::tap;
use super::*;

#[test]
fn the_worker_cannot_spend_a_new_click_on_an_interrupted_poll() {
    let mut failures = vec![];
    for seat in 0..2 {
        for gap in [4, 5, 6, 10] {
            let (mut p, _, b) = switched(seat);
            for _ in 0..gap {
                p.room.step(&p.sim).unwrap();
            }
            let actual = 115 + gap;
            assert_eq!(p.room.active().game().tick(), actual);
            p.shared.submit(&b, tap(true), actual).unwrap();
            p.poll(115);
            for now in actual..=actual + 45 {
                p.step(now);
            }
            let clicks: Vec<_> = p
                .sent
                .iter()
                .filter_map(|(tick, cmd)| cmd.presses.unwrap().primary.then_some(*tick))
                .collect();
            let state = p.room.active().game().snapshot(seat).unwrap();
            if clicks.len() != 1
                || clicks[0] <= actual
                || state.using != b.local().actor().held()
                || state.revision != 1
            {
                failures.push((seat, actual, clicks, state.using, state.revision));
            }
            p.finish();
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn a_slower_input_consumer_cannot_starve_the_next_press_under_steady_mouse_motion() {
    let (mut p, _, b) = switched(0);
    for now in 115..=185 {
        let c = if now == 115 { tap(true) } else { neutral() };
        p.shared
            .submit(
                &b,
                Command {
                    yaw: now as i16,
                    ..c
                },
                now + 1,
            )
            .unwrap();
        p.step(now);
    }
    let clicks: Vec<_> = p
        .sent
        .iter()
        .filter_map(|(t, c)| c.presses.unwrap().primary.then_some((*t, c.yaw)))
        .collect();
    assert_eq!(clicks.len(), 1);
    assert_eq!(clicks[0].1, 115);
    assert!((120..=122).contains(&clicks[0].0));
    assert!(p.sent.last().unwrap().1.yaw >= 184);
    assert_eq!(p.room.active().game().snapshot(0).unwrap().revision, 1);
    p.finish();
}

#[test]
fn the_latest_mouse_sample_cannot_hide_older_controls_if_every_poll_finishes_late() {
    let mut bad = vec![];
    for lag in 1..=4 {
        let (mut p, _, b) = switched(0);
        let mut yaw = 0;
        for i in 0..35 {
            let now = 115 + lag * i;
            for _ in 0..lag {
                p.room.step(&p.sim).unwrap();
            }
            let cmd = if i == 0 { tap(true) } else { neutral() };
            yaw = now as i16;
            p.shared
                .submit(
                    &b,
                    Command {
                        yaw,
                        axes: [1000, 0],
                        ..cmd
                    },
                    now + lag,
                )
                .unwrap();
            p.poll(now);
        }
        let clicks: Vec<_> = p
            .sent
            .iter()
            .filter_map(|(t, c)| c.presses.unwrap().primary.then_some((*t, c.yaw)))
            .collect();
        let (end, last) = *p.sent.last().unwrap();
        let current = p.room.active().game().snapshot(0).unwrap();
        if clicks.len() != 1
            || clicks[0].1 != 115
            || last.yaw < yaw - lag as i16
            || current.revision != 1
            || last.axes != [1000, 0]
        {
            bad.push((lag, clicks, current.revision, end, last.yaw, yaw, last.axes));
        }
        p.finish();
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn an_undated_click_survives_preemption_even_without_a_new_ui_update() {
    for seat in 0..2 {
        for after_plan in [true, false] {
            let (mut p, _, b) = switched(seat);
            p.shared.submit(&b, tap(true), 115).unwrap();
            for _ in 0..10 {
                p.room.step(&p.sim).unwrap();
            }
            p.poll_at(if after_plan { 115 } else { 125 }, 125);
            for t in 125..=165 {
                p.step(t);
            }
            let clicks: Vec<_> = p
                .sent
                .iter()
                .filter_map(|(t, c)| c.presses.unwrap().primary.then_some(*t))
                .collect();
            assert_eq!(clicks.len(), 1);
            assert!(clicks[0] > 125);
            let host = p.room.active().game().snapshot(seat).unwrap();
            assert_eq!(host.revision, 1);
            assert_eq!(host.using, b.local().actor().held());
            p.finish();
        }
    }
}
