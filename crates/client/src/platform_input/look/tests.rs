use super::*;
use crate::camera::third::{Follow, Frame, Start};
use native_engine::simulation::clock::deadline;
use std::time::Duration;
use winit::event::WindowEvent;

const ZERO: Look = Look {
    yaw: Heading(0.),
    pitch: 0.,
};

fn commit(inputs: &mut Inputs, look: &mut Look, rule: MouseLook, end: Duration) {
    while let Some((_, edge)) = inputs.pop(end) {
        if let Edge::Pointer(delta) = edge {
            look.turn(delta, &rule);
        }
    }
}

fn start_yaw(yaw: f32) -> Look {
    Look {
        yaw: yaw.into(),
        pitch: 0.,
    }
}

#[test]
fn inverse_mouse_reports_restore_the_heading_after_many_complete_turns() {
    let mut wrong = Vec::new();
    for start in [64., f32::from_bits(0x449d14a7)] {
        let reverse = if start == 64. { 4 } else { 2 };
        for direction in [-1., 1.] {
            for inverted in [-1., 1.] {
                for batch in [1, 37, 1000] {
                    let rule = MouseLook::new(PlayerStance::Stand, false, false, inverted, 1.);
                    let angle = direction * start;
                    let origin = start_yaw(angle);
                    let mut committed = origin;
                    let mut q = Inputs::default();
                    for (n, dx) in [(1000, 1.), (1000 / reverse, -f64::from(reverse))] {
                        for i in 1..=n {
                            assert!(q.push(deadline(1), Edge::Pointer((dx, 0.))));
                            if i % batch == 0 || i == n {
                                let shown = q.pending_look(committed, Some(rule));
                                assert_eq!(q.pending_look(committed, Some(rule)), shown);
                                commit(&mut q, &mut committed, rule, deadline(1));
                                assert_eq!(shown, committed);
                                assert!(q.queue.is_empty());
                            }
                        }
                    }
                    let wire = |rad| TurnInput::wire_angles(rad, 0.).unwrap()[0];
                    let expected = wire(angle);
                    let actual = wire(committed.yaw.radians());
                    let miss = committed
                        .forward()
                        .distance(TurnInput::looking(angle, 0.).direction);
                    if expected != actual || miss > 0.000001 {
                        wrong.push((angle, inverted, batch, expected, actual, miss));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "return movement drifted: {wrong:?}");
}

#[test]
fn crossing_north_and_the_signed_boundary_keeps_the_mouse_fraction() {
    let rule = MouseLook::new(PlayerStance::Stand, false, false, 1., 1.);
    for sign in [-1., 1.] {
        let mut look = start_yaw((sign * 179_f32).to_radians());
        let mut q = Inputs::default();
        for (start, end, expected) in [
            (179., 181., -17900),
            (181., 541., -17900),
            (541., 179., 17900),
        ] {
            let degrees: f64 = end - start;
            let amount = f64::from(sign) * degrees.to_radians() / f64::from(SENSITIVITY);
            assert!(q.push(deadline(1), Edge::Pointer((amount, 0.))));
            let shown = q.pending_look(look, Some(rule));
            let command = TurnInput::wire_angles(shown.yaw.radians(), shown.pitch).unwrap();
            assert_eq!(command[0], expected * sign as i16);
            let near = TurnInput::nearest_yaw(look.yaw.radians(), command[0]).unwrap();
            assert!((near - look.yaw.radians()).abs() <= 2.001_f32.to_radians());
            commit(&mut q, &mut look, rule, deadline(1));
            assert_eq!(shown, look);
        }
        let base = look;
        // A single event is far below one hundredth of a degree.
        for _ in 0..500 {
            assert!(q.push(deadline(1), Edge::Pointer((0.002 * f64::from(sign), 0.))));
            commit(&mut q, &mut look, rule, deadline(1));
        }
        let change = look.yaw.radians() - base.yaw.radians();
        assert!(
            (change - sign * SENSITIVITY).abs() < 0.000001,
            "fraction {change}"
        );
    }
}

#[test]
fn returning_across_a_full_turn_keeps_the_same_signed_hundredth() {
    let rule = MouseLook::new(PlayerStance::Stand, false, false, 1., 1.);
    for sign in [-1., 1.] {
        let mut look = start_yaw(0.);
        let mut q = Inputs::default();
        for _ in 0..5215 {
            assert!(q.push(deadline(1), Edge::Pointer((sign, 0.))));
            commit(&mut q, &mut look, rule, deadline(1));
        }
        let code = |view: Look| TurnInput::wire_angles(view.yaw.radians(), view.pitch).unwrap()[0];
        let before = look;
        for delta in [sign, -sign] {
            for _ in 0..1100 {
                assert!(q.push(deadline(1), Edge::Pointer((delta, 0.))));
                let preview = q.pending_look(look, Some(rule));
                commit(&mut q, &mut look, rule, deadline(1));
                assert_eq!(look, preview);
            }
        }
        assert_eq!(
            code(look),
            code(before),
            "same angle before and after the full turn"
        );
        assert!(look.forward().abs_diff_eq(before.forward(), 0.000001));
    }
}

#[test]
fn continuous_motion_reaches_both_cameras_between_ticks() {
    // One second at 1000 Hz. On every image compare the old tick-only
    // presentation, the live camera and an independent count of raw reports.
    for start in [Start::First, Start::Right, Start::Left] {
        for hz in [30u64, 60, 75, 120, 144, 165, 240] {
            let rule = MouseLook::new(PlayerStance::Stand, false, false, 1., 1.);
            let mut queue = Inputs::default();
            let mut camera = Follow::new(start);
            let mut tick = 0;
            let mut raw = 0;
            let mut old = ZERO;
            let mut last = ZERO;
            let mut repeats = [0; 2];
            let mut simulated = ZERO;
            let mut max_step = [0.0f32; 2];
            for index in 1..=hz {
                let elapsed = Duration::from_nanos((index * 1_000_000_000).div_ceil(hz));
                while raw < elapsed.as_millis() as u64 {
                    raw += 1;
                    assert!(queue.push(Duration::from_millis(raw), Edge::Pointer((1., -0.25))));
                }
                while deadline(tick + 1) <= elapsed {
                    tick += 1;
                    commit(&mut queue, &mut simulated, rule, deadline(tick));
                }
                let shown = queue.pending_look(simulated, Some(rule));
                assert_eq!(queue.pending_look(simulated, Some(rule)), shown);
                assert!((shown.yaw.radians() - raw as f32 * 0.002).abs() < 0.00003);
                assert!((shown.pitch - raw as f32 * 0.0005).abs() < 0.00001);
                for (i, step) in [
                    simulated.yaw.radians() - old.yaw.radians(),
                    shown.yaw.radians() - last.yaw.radians(),
                ]
                .into_iter()
                .enumerate()
                {
                    repeats[i] += u64::from(step == 0.);
                    max_step[i] = max_step[i].max(step);
                }
                let view = camera.update(Frame {
                    feet: Vec3::ZERO,
                    eye: Vec3::Y * 1.75,
                    yaw: shown.yaw.radians(),
                    pitch: shown.pitch,
                    stance: PlayerStance::Stand,
                    dt: 1. / hz as f32,
                    obstacles: &[],
                    triangles: None,
                    terrain: None,
                });
                let direction = view.direction;
                let offset = match start {
                    Start::First => 0.,
                    Start::Right => -5f32.to_radians(),
                    Start::Left => 5f32.to_radians(),
                };
                let expected = Look {
                    yaw: shown.yaw.shifted(f64::from(offset)),
                    ..shown
                };
                assert!(direction.abs_diff_eq(expected.forward(), 1e-5));
                old = simulated;
                last = shown;
            }
            eprintln!("{start:?} {hz}Hz repeated {repeats:?} max yaw step (rad) {max_step:?}");
            assert_eq!(repeats, [hz.saturating_sub(60), 0]);
            assert_eq!(last, simulated);
            assert_eq!(tick, 60);
            assert!(queue.queue.is_empty());
        }
    }
}

#[test]
fn prediction_is_read_only_even_at_limits_and_inverted_controls() {
    for stance in [
        PlayerStance::Stand,
        PlayerStance::Crouch,
        PlayerStance::Prone,
    ] {
        for (climb, level) in [(true, false), (false, true), (false, false)] {
            let rule = MouseLook::new(stance, climb, level, -1., -1.);
            let mut q = Inputs::default();
            let mut committed = ZERO;
            assert!(q.push(deadline(1), Edge::Pointer((5., 2000.))));
            assert!(q.push(deadline(2), Edge::Pointer((-1., -20.))));
            let shown = q.pending_look(committed, Some(rule));
            assert_eq!(q.pending_look(committed, None), ZERO);
            assert!((shown.yaw.radians() + 0.008).abs() < 1e-6);
            assert!((shown.pitch - if level { 0. } else { rule.max - 0.04 }).abs() < 1e-6);
            commit(&mut q, &mut committed, rule, deadline(1));
            assert_eq!(committed.pitch, rule.max);
            assert_eq!(q.pending_look(committed, Some(rule)), shown);
            commit(&mut q, &mut committed, rule, deadline(2));
            assert_eq!(committed, shown);
        }
    }
}

#[test]
fn a_pending_cursor_release_fences_world_motion() {
    let rule = MouseLook::new(PlayerStance::Stand, false, false, 1., 1.);
    let mut q = Inputs::default();
    for edge in [
        Edge::Pointer((1., 0.)),
        Edge::Window(WindowEvent::ModifiersChanged(Default::default())),
        Edge::Pointer((2., 0.)),
        Edge::CaptureKey(WindowEvent::Focused(false)),
        Edge::Pointer((50., 0.)),
    ] {
        assert!(q.push(Duration::ZERO, edge));
    }
    let shown = q.pending_look(ZERO, Some(rule));
    assert!((shown.yaw.radians() - 0.006).abs() < 1e-6);
    assert_eq!(q.queue.len(), 5);
    q.queue.clear();
    assert_eq!(q.pending_look(ZERO, Some(rule)), ZERO);
}

#[test]
fn keyboard_turns_interpolate_without_delaying_the_mouse() {
    let rule = MouseLook::new(PlayerStance::Stand, false, false, 1., 1.);
    let mut q = Inputs::default();
    let turn = native_engine::FIXED_DT;
    let end = Look {
        yaw: turn.into(),
        pitch: -turn,
    };
    assert!(q.push(deadline(2), Edge::Pointer((4., 1.))));
    for i in 0..=4 {
        let alpha = f64::from(i) / 4.;
        let base = end.sample_keys([turn, -turn], alpha);
        let shown = q.pending_look(base, Some(rule));
        assert!((shown.yaw.radians() - (turn * alpha as f32 + 0.008)).abs() < 1e-6);
        assert!((shown.pitch - (-turn * alpha as f32 - 0.002)).abs() < 1e-6);
    }
    let mut committed = end;
    commit(&mut q, &mut committed, rule, deadline(2));
    assert_eq!(committed.sample_keys([0.; 2], 0.), committed);
}

#[test]
fn view_limits_match_stance_ladder_and_held_gesture_at_both_ends() {
    use PlayerStance::{Crouch, Prone, Stand};
    for (stance, climb, level, lo, hi) in [
        (Crouch, false, false, -70., 70.),
        (Prone, false, false, -30., 30.),
        (Stand, true, false, -10., 45.),
        (Stand, false, true, 0., 0.),
        (Crouch, true, true, 0., 0.),
    ] {
        let limits = MouseLook::new(stance, climb, level, 1., 1.);
        for bound in [lo, hi] {
            for delta in [-0.01_f32, 0., 0.01] {
                let angle = bound + delta;
                let mut look = ZERO;
                look.turn((0., -f64::from(angle.to_radians() / SENSITIVITY)), &limits);
                assert!((look.pitch - angle.clamp(lo, hi).to_radians()).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn the_keyboard_step_and_still_pending_mouse_are_short_across_a_reduction() {
    for sign in [-1., 1.] {
        let rotation = sign * native_engine::FIXED_DT;
        let old = std::f64::consts::PI * f64::from(sign) - f64::from(rotation) / 2.;
        let end = Look {
            yaw: Heading::bounded(old).shifted(f64::from(rotation)),
            pitch: 0.,
        };
        assert!(end.yaw.radians() * sign < -3.13);
        let mut q = Inputs::default();
        assert!(q.push(deadline(1), Edge::Pointer((0.125, 0.))));
        let rule = MouseLook::new(PlayerStance::Stand, false, false, 1., 1.);
        for step in 0..=10 {
            let alpha = f64::from(step) / 10.;
            let look = q.pending_look(end.sample_keys([rotation, 0.], alpha), Some(rule));
            let exact = old + alpha * f64::from(rotation) + 0.125 * f64::from(SENSITIVITY);
            let dir = Vec3::new(exact.sin() as f32, 0., -exact.cos() as f32);
            assert!(look.forward().abs_diff_eq(dir, 0.000001));
        }
        let mut once = end;
        let preview = q.pending_look(end, Some(rule));
        commit(&mut q, &mut once, rule, deadline(1));
        assert_eq!(preview, once);
        commit(&mut q, &mut once, rule, deadline(2));
        assert_eq!(preview, once);
    }
}

#[test]
fn restored_signed_limits_and_small_direction_residuals_are_preserved() {
    for sign in [-1_f32, 1.] {
        for (start, expected) in [
            (std::f32::consts::PI, 18000),
            (f32::from_bits(0x40c91092), 1),
            (f32::from_bits(0x449d14a7), 48),
        ] {
            let view = start_yaw(sign * start);
            let rounded = TurnInput::wire_angles(view.yaw.radians(), view.pitch).unwrap()[0];
            assert_eq!(rounded, expected * sign as i16);
            assert!(
                view.forward()
                    .abs_diff_eq(TurnInput::looking(sign * start, 0.).direction, 0.000001)
            );
        }
    }
}
