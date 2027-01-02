//! Absolute input between a shown prediction and the first confirmed F.
//! The displayed frame here is the one explicitly sampled by the test.
use super::*;

const ENTRY: [i16; 2] = [-6000, -1500];
const LEVEL: [i16; 2] = [0, -1000];

fn check(m: &PredictedMotion, tick: u64, look: [i16; 2], feet: [f32; 3], climbing: bool) {
    let v = m.view();
    assert_eq!(
        (m.tick(), [v.yaw, v.pitch], m.player().is_climbing()),
        (tick, look, climbing)
    );
    close(m.player().position, feet);
}

fn pose(p: &Play, basis: u64, through: u64) -> &PredictedMotion {
    let f = frame(p);
    let motion = f.motion.as_ref().unwrap();
    assert_eq!(f.image.local().id, ids()[p.seat]);
    assert_eq!(
        (f.image.local().tick, f.submitted, motion.tick()),
        (basis, Some(through), through)
    );
    motion
}

fn input(look: [i16; 2], axes: [i16; 2]) -> Command {
    Command {
        yaw: look[0],
        pitch: look[1],
        axes,
        ..neutral()
    }
}

fn send_walk(p: &mut Play, now: u64, look: [i16; 2]) {
    p.submit(now, input(look, WALK));
}

fn sent(p: &Play, tick: u64) -> Command {
    p.sent.iter().find(|(t, _)| *t == tick).unwrap().1
}

// Count retries on their original date, including the last copy on a lost turn.
fn finish(p: Play, last: u64) {
    let lost = u64::from(p.skip.is_some());
    let delivery = p.peer.delivery();
    assert_eq!(
        (delivery.late, delivery.early, delivery.duplicate),
        (0, 0, 0)
    );
    assert_eq!(p.peer.last_command(), Some(last));
    let mut count = 0;
    for tick in 142..=last {
        let c = sent(&p, tick);
        assert_eq!(c.ladder_target, (tick == 148).then_some(0));
        let mut copies = 0;
        for (_, retry) in p.sent.iter().filter(|(t, _)| *t == tick) {
            assert_eq!(retry, &c);
            copies += 1;
        }
        let missing = p.skip == Some(tick);
        assert_eq!(copies, if missing { 6 } else { 1 });
        count += copies;
        if missing {
            println!(
                "lost id={:?} tick={tick} copies={copies} command={c:?}",
                ids()[p.seat]
            );
        }
    }
    assert_eq!(count, last - 141 + 5 * lost);
    assert_eq!(delivery.accepted + 6 * lost, p.sent.len() as u64);
    p.finish();
}

// Keep the same box and floor. Approach the back face from either
// edge so a missing last strafe moves the actual ray outside the box.
fn begin(seat: usize, z: f32, look: [i16; 2], skip: Option<u64>) -> (Play, Scenario, f32) {
    let back = z < 0.;
    let side = if back { -look[0].signum() } else { 1 };
    let start = if back { -0.95 * f32::from(side) } else { START };
    let mut rules: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    rules["geometry"]["spawn"] = json!([start, 0., z]);
    let bytes = serde_json::to_vec(&rules).unwrap();
    let scenario = Scenario::load(&bytes).unwrap();
    let mut p = Play::new(&bytes, seat, 60);
    p.skip = skip;
    for now in 0..=142 {
        if now == 137 {
            p.submit(now, input([0; 2], [1000 * side, 0]));
        }
        p.step(now);
    }
    let x = start + 0.45 * f32::from(side);
    report(&p, &scenario, "approach", 142);
    let shown = pose(&p, 140, 147);
    check(shown, 147, [0; 2], [x, 0., z], false);
    let [yaw, pitch] = look.map(|v| (f32::from(v) / 100.).to_radians());
    let ray = TurnInput::looking(yaw, pitch)
        .sight(
            shown.player(),
            shown.life(),
            None,
            None,
            DropWorld::default(),
        )
        .view;
    let map = scenario.geometry().unwrap().clone().build().unwrap();
    let hit = target_ladder(
        &map.ladders,
        ray.eye.to_array(),
        ray.direction.to_array(),
        ray.reach(),
    )
    .unwrap();
    let distance = (z.abs() - 0.075) / yaw.cos().abs();
    let y = 1.75 + distance * pitch.tan();
    close(hit.point, [x + distance * yaw.sin(), y, z.signum() * 0.075]);
    assert_eq!(hit.ladder_index, 0);
    p.submit(
        143,
        Command {
            ladder_target: Some(hit.ladder_index.try_into().unwrap()),
            ..input(look, [0; 2])
        },
    );
    p.step(143);
    let f = sent(&p, 148);
    assert_eq!(
        (f.ladder_target, f.axes, f.yaw, f.pitch),
        (Some(0), [0; 2], look[0], look[1])
    );
    (p, scenario, y - 0.6)
}

fn report(p: &Play, s: &Scenario, label: &str, now: u64) {
    let actual = host(p, s).motion();
    let f = frame(p);
    let shown = f.motion.as_ref().unwrap();
    let cmd = sent(p, shown.tick());
    let state = |m: &PredictedMotion| {
        (
            m.tick(),
            m.view().yaw,
            m.view().pitch,
            m.player().position,
            m.player().is_climbing(),
        )
    };
    println!(
        "{label} id={:?} now={now} host={:?} S={} P={:?} sent={:?}",
        ids()[p.seat],
        state(&actual),
        f.image.local().tick,
        state(shown),
        (shown.tick(), cmd.yaw, cmd.pitch, cmd.axes, cmd.keep_pose)
    );
}

#[test]
fn same_basis_tick_can_show_a_pitch_limit_before_the_manual_reply() {
    for seat in 0..2 {
        for (z, auto, pitch) in [(0.4499, true, -1000), (0.4501, false, -1500)] {
            let (mut p, s, y) = begin(seat, z, ENTRY, None);
            let start = if auto {
                [0., 0., 0.5]
            } else {
                [1.1945508, 0., z]
            };
            let shown = pose(&p, 142, 148);
            check(shown, 148, [-6000, pitch], start, auto);
            let raised = shown.view().pitch + 200;
            report(&p, &s, "limit", 143);
            // Look only, then pause. Isolate pitch from the W impulse.
            p.submit(144, input([-6000, raised], [0; 2]));
            p.step(144);
            report(&p, &s, "limit", 144);
            check(pose(&p, 142, 149), 149, [-6000, raised], start, false);
            let c = sent(&p, 149);
            assert_eq!((c.yaw, c.pitch), (-6000, if auto { -800 } else { -1300 }));
            p.shared.input.cancel(145);
            for now in 145..=153 {
                p.step(now);
                assert!(sent(&p, now + 5).keep_pose);
                if now == 147 {
                    check(&host(&p, &s).motion(), 148, LEVEL, [0., y, 0.5], true);
                }
                if now == 148 {
                    check(pose(&p, 146, 153), 153, [-6000, raised], start, false);
                }
                if now == 149 {
                    check(&p.image().local().motion(), 148, LEVEL, [0., y, 0.5], true);
                    check(
                        pose(&p, 148, 154),
                        154,
                        [-6000, raised.max(-1000)],
                        [0., y - 21. * (29.43 / 3600.), 0.5],
                        false,
                    );
                }
                if matches!(now, 147..=149) {
                    report(&p, &s, "limit", now);
                }
            }
            // Current absolute yaw leaves the ladder. The pre-step pitch
            // clamp still applies on that first detached turn.
            let look = [-6000, raised.max(-1000)];
            let feet = [0., y - 21. * (29.43 / 3600.), 0.5];
            check(&host(&p, &s).motion(), 154, look, feet, false);
            finish(p, 158);
        }
    }
}

// Walk using the old yaw. The two deltas are applied on P148 and P149.
// S148 does not know about the possible loss of the first walk yet.
fn front(seat: usize, lost: Option<u64>, deltas: [i16; 2]) {
    let (mut p, s, y) = begin(seat, 1.075, ENTRY, lost);
    assert!((y - 0.6141016).abs() < 1e-5);
    let shown = pose(&p, 142, 148);
    check(shown, 148, ENTRY, [1.1945508, 0., 1.075], false);
    let first = shown.view().pitch + deltas[0];
    let held = first + deltas[1];
    let label = if first == -1300 { "raise" } else { "lower" };
    report(&p, &s, label, 143);
    send_walk(&mut p, 144, [-6000, first]);
    let x = if lost == Some(147) {
        1.1195508
    } else {
        1.1945508
    };
    let ground = |start: f32, n: f32| [start - 0.075 * 0.8660254 * n, 0., 1.075 - 0.0375 * n];
    let no_entry = matches!(lost, Some(147 | 148));
    let gap = u64::from(lost == Some(149));
    // In free fall every W adds a 0.01 m horizontal step per turn.
    // Sum up to seven impulses, before reaching the air speed cap.
    let actual = |tick: u64| {
        let n = (tick - 148) as f32;
        if no_entry {
            ground(x, n)
        } else {
            let sum = n * (n + 1.) / 2.;
            [
                -0.008660254 * sum,
                y - 29.43 / 3600. * sum,
                0.5 - 0.005 * sum,
            ]
        }
    };
    for now in 144..=154 {
        if now == 145 && deltas[1] != 0 {
            let returned = pose(&p, 142, 149).view().pitch + deltas[1];
            send_walk(&mut p, now, [-6000, returned]);
        }
        if now == 150 {
            let displayed = pose(&p, 148, 154);
            check(displayed, 154, [-6000, held], actual(154), false);
            let fresh = displayed.view().pitch + 200;
            send_walk(&mut p, now, [-6000, fresh]);
        }
        p.step(now);
        let c = sent(&p, now + 5);
        let raw = match now {
            144 => first,
            145..=149 => held,
            _ => held + 200,
        };
        assert_eq!((c.axes, c.yaw, c.pitch), (WALK, -6000, raw));
        if now < 149 {
            let basis = 142 + 2 * ((now - 143) / 2);
            check(
                pose(&p, basis, now + 5),
                now + 5,
                [-6000, raw],
                ground(1.1945508, (now - 143) as f32),
                false,
            );
        }
        let tick = now + 1;
        let h = host(&p, &s).motion();
        match tick {
            147 => check(&h, 147, [0; 2], ground(x, 0.), false),
            148 | 149 if !no_entry && tick <= 148 + gap => {
                check(&h, tick, LEVEL, actual(148), true)
            }
            148 => check(
                &h,
                148,
                if lost == Some(148) { [0; 2] } else { ENTRY },
                actual(148),
                false,
            ),
            149.. => {
                let v = match tick {
                    t if !no_entry && t == 149 + gap => -1000,
                    149 => first,
                    155 => held + 200,
                    _ => held,
                };
                check(&h, tick, [-6000, v], actual(tick - gap), false);
            }
            _ => {}
        }
        if now == 150 {
            check(
                pose(&p, 148, 155),
                155,
                [-6000, held + 200],
                actual(155),
                false,
            );
        }
        if gap == 1 && now == 151 {
            // Accounting for lost W149 removes one airborne step at S150.
            check(
                pose(&p, 150, 156),
                156,
                [-6000, held + 200],
                actual(155),
                false,
            );
        }
        if matches!(now, 144..=151 | 154) {
            report(&p, &s, label, now);
        }
    }
    finish(p, 159);
}

#[test]
fn old_absolute_walk_loses_the_pitch_lift_and_detaches_after_f() {
    for seat in 0..2 {
        front(seat, None, [200, 0]);
    }
}

#[test]
fn old_yaw_loses_attachment_on_the_first_delivered_downstroke_or_return() {
    for seat in 0..2 {
        front(seat, None, [-200, 0]);
        front(seat, None, [-200, 200]);
        front(seat, Some(149), [-200, 200]);
    }
}

#[test]
fn missed_or_lost_f_applies_both_pitch_deltas_on_foot() {
    for seat in 0..2 {
        front(seat, Some(147), [200, 0]);
        front(seat, Some(148), [200, 0]);
    }
}

// Supply a facing of zero explicitly to isolate vertical input from
// detachment. No correction is added by the transport in this version.
fn vertical(seat: usize, before: Option<[i16; 2]>, skip: Option<u64>) {
    let (mut p, s, y) = begin(seat, 1.075, ENTRY, skip);
    check(
        pose(&p, 142, 148),
        148,
        ENTRY,
        [1.1945508, 0., 1.075],
        false,
    );
    if before.is_none() {
        p.shared.input.cancel(144);
    }
    let feet = |n: u64| [0., y + 0.0375 * n as f32, 0.5];
    let limited = |t: u64| {
        let pitch = match before {
            Some([first, _]) if t == 149 => first,
            Some([_, held]) if t > 149 => held,
            _ => -1000,
        };
        pitch.max(-1000)
    };
    report(&p, &s, "vertical", 143);
    let steps = |t: u64| if before.is_some() { t - 148 } else { 0 };
    for now in 144..=154 {
        if let Some(pair) = before
            && now <= 145
        {
            pose(&p, 142, now + 4);
            send_walk(&mut p, now, [0, pair[(now - 144) as usize]]);
        }
        if now == 150 {
            let shown = pose(&p, 148, 154);
            check(shown, 154, [0, limited(154)], feet(steps(154)), true);
            let fresh = shown.view().pitch + 200;
            send_walk(&mut p, now, [0, fresh]);
        }
        p.step(now);
        let cmd = sent(&p, now + 5);
        if now < 150 {
            if let Some([a, b]) = before {
                assert_eq!(
                    (cmd.axes, cmd.yaw, cmd.pitch),
                    (WALK, 0, if now == 144 { a } else { b })
                );
                if now <= 145 {
                    // Both inputs came from S142. Poll 145 installs S144 after scheduling W150.
                    let basis = if now == 144 { 142 } else { 144 };
                    check(
                        pose(&p, basis, now + 5),
                        now + 5,
                        [0, cmd.pitch],
                        [1.1945508, 0., 1.075 - 0.075 * (now - 143) as f32],
                        false,
                    );
                }
            } else {
                assert!(cmd.keep_pose);
            }
        } else {
            assert_eq!(
                (cmd.axes, cmd.yaw, cmd.pitch),
                (WALK, 0, limited(154) + 200)
            );
        }
        let t = now + 1;
        if t >= 148 {
            let missing = u64::from(t >= 149 && skip == Some(149));
            let moves = steps(t.min(154)) - missing + u64::from(t == 155);
            let v = if t == 155 {
                limited(154) + 200
            } else {
                limited(t)
            };
            check(&host(&p, &s).motion(), t, [0, v], feet(moves), true);
        }
        if matches!(now, 150 | 151) {
            // S148 still replays W149. S150 accounts for its loss.
            let basis = if now == 150 { 148 } else { 150 };
            let missing = u64::from(basis == 150 && skip == Some(149));
            check(
                pose(&p, basis, now + 5),
                now + 5,
                [0, limited(154) + 200],
                feet(steps(154) + (now - 149) - missing),
                true,
            );
        }
        if matches!(now, 144..=151 | 154) {
            report(&p, &s, "vertical", now);
        }
    }
    finish(p, 159);
}

#[test]
fn old_pitch_clamps_both_the_downstroke_and_its_return() {
    for seat in 0..2 {
        vertical(seat, Some([-1700, -1700]), None);
        vertical(seat, Some([-1700, -1500]), None);
        vertical(seat, Some([-1700, -1500]), Some(149));
    }
}

#[test]
fn a_new_lift_uses_the_shown_pitch_after_a_pause_or_an_aligned_walk() {
    for seat in 0..2 {
        vertical(seat, None, None);
        vertical(seat, Some([-800, -800]), None);
    }
}

// On the back face, add a real five-degree turn across the signed limit.
// Keep the two signs explicit. A turn across 180 must not change direction.
fn rotate(angle: i16, delta: i16) -> i16 {
    wire((f32::from(angle) / 100.).to_radians() + (f32::from(delta) / 100.).to_radians())
}

fn rear(seat: usize, sign: i16, skip: Option<u64>) {
    let entry = [sign * 17800, 0];
    let (mut p, s, y) = begin(seat, -1.075, entry, skip);
    let initial = [f32::from(sign) * 0.5, 0., -1.075];
    report(&p, &s, "rear", 143);
    let shown = pose(&p, 142, 148);
    check(shown, 148, entry, initial, false);
    let first = rotate(shown.view().yaw, sign * 500);
    assert_eq!(first, -sign * 17700);
    send_walk(&mut p, 144, [first, 0]);
    let second = -sign * 17200;
    let exit = -sign * 11200;
    let no_entry = matches!(skip, Some(147 | 148));
    let actual_x = f32::from(sign) * if skip == Some(147) { 0.575 } else { 0.5 };
    let feet = |n: u64| [0., y + 0.0375 * n as f32, -0.5];
    // Without F, W takes four floor steps. The fifth starts within
    // 0.75 m of the rear face and attaches automatically at floor level.
    let automatic = |x: f32, t: u64| {
        let n = (t - 148) as f32;
        if t < 153 {
            let a = 3_f32.to_radians();
            [
                x - f32::from(sign) * 0.075 * n * a.sin(),
                0.,
                -1.075 + 0.075 * n * a.cos(),
            ]
        } else {
            [0., 0.0375 * (n - 4.), -0.5]
        }
    };
    let climbed = |t: u64| {
        if no_entry {
            automatic(actual_x, t)
        } else {
            feet(t - 148 - u64::from(skip == Some(149)))
        }
    };
    // First airborne step receives the previous climb boost once.
    let detached = {
        let forward = |a: i16| {
            let r = (f32::from(a) / 100.).to_radians();
            [r.sin(), -r.cos()]
        };
        let boost = forward(second);
        let walk = forward(exit);
        [
            boost[0] / 120. + walk[0] * 0.01,
            climbed(155)[1] + 0.0375 - 29.43 / 3600.,
            -0.5 + boost[1] / 120. + walk[1] * 0.01,
        ]
    };
    for now in 144..=155 {
        if now == 150 || now == 151 {
            let shown = pose(&p, 148, now + 4);
            let projected = if no_entry {
                automatic(actual_x, now + 4)
            } else {
                feet(now - 144)
            };
            let (yaw, delta) = if now == 150 {
                (first, 500)
            } else {
                (second, 6000)
            };
            check(shown, now + 4, [yaw, 0], projected, true);
            let next = rotate(shown.view().yaw, sign * delta);
            send_walk(&mut p, now, [next, 0]);
        }
        p.step(now);
        let cmd = sent(&p, now + 5);
        let expected = match now {
            ..=149 => first,
            150 => second,
            _ => exit,
        };
        assert_eq!((cmd.axes, cmd.yaw, cmd.pitch), (WALK, expected, 0));
        if now < 149 {
            let basis = 142 + 2 * ((now - 143) / 2);
            check(
                pose(&p, basis, now + 5),
                now + 5,
                [first, 0],
                automatic(initial[0], now + 5),
                now == 148,
            );
        }
        if now == 151 {
            check(pose(&p, 150, 156), 156, [exit, 0], detached, false);
        }
        let h = host(&p, &s).motion();
        let t = now + 1;
        if matches!(now, 144 | 147..=151 | 155) {
            report(&p, &s, "rear", now);
        }
        match t {
            147 => check(&h, t, [0; 2], [actual_x, 0., -1.075], false),
            148 if no_entry => check(
                &h,
                t,
                if skip == Some(147) { entry } else { [0; 2] },
                automatic(actual_x, t),
                false,
            ),
            148 | 149 if t == 148 || skip == Some(149) => check(&h, t, [18000, 0], feet(0), true),
            149..=155 => {
                let yaw = if t < 155 { first } else { second };
                check(&h, t, [yaw, 0], climbed(t), !no_entry || t >= 153);
            }
            156 => check(&h, t, [exit, 0], detached, false),
            _ => {}
        }
    }
    finish(p, 160);
}

#[test]
fn old_yaw_across_both_seams_discards_two_degrees_even_after_a_lost_walk() {
    for seat in 0..2 {
        for sign in [-1, 1] {
            rear(seat, sign, None);
            rear(seat, sign, Some(149));
        }
    }
}

#[test]
fn missing_or_rejected_rear_f_keeps_the_real_turn_through_automatic_entry_and_exit() {
    for seat in 0..2 {
        for sign in [-1, 1] {
            rear(seat, sign, Some(147));
            rear(seat, sign, Some(148));
        }
    }
}
