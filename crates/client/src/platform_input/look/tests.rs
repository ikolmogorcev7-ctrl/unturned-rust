use super::*;
use crate::camera::third::{Follow, Frame, Start};
use native_engine::simulation::clock::deadline;
use std::time::Duration;
use winit::event::WindowEvent;

const ZERO: Look = Look { yaw: 0., pitch: 0. };

fn commit(inputs: &mut Inputs, look: &mut Look, rule: MouseLook, end: Duration) {
    while let Some((_, edge)) = inputs.pop(end) {
        if let Edge::Pointer(delta) = edge {
            look.turn(delta, &rule);
        }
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
                assert!((shown.yaw - raw as f32 * 0.002).abs() < 0.00003);
                assert!((shown.pitch - raw as f32 * 0.0005).abs() < 0.00001);
                for (i, step) in [simulated.yaw - old.yaw, shown.yaw - last.yaw]
                    .into_iter()
                    .enumerate()
                {
                    repeats[i] += u64::from(step == 0.);
                    max_step[i] = max_step[i].max(step);
                }
                let view = camera.update(Frame {
                    feet: Vec3::ZERO,
                    eye: Vec3::Y * 1.75,
                    yaw: shown.yaw,
                    pitch: shown.pitch,
                    stance: PlayerStance::Stand,
                    dt: 1. / hz as f32,
                    obstacles: &[],
                    triangles: None,
                    terrain: None,
                });
                let direction = view.target - view.eye;
                let offset = match start {
                    Start::First => 0.,
                    Start::Right => -5f32.to_radians(),
                    Start::Left => 5f32.to_radians(),
                };
                let expected = Look {
                    yaw: shown.yaw + offset,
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
            assert!((shown.yaw + 0.008).abs() < 1e-6);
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
    assert!((shown.yaw - 0.006).abs() < 1e-6);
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
        yaw: turn,
        pitch: -turn,
    };
    assert!(q.push(deadline(2), Edge::Pointer((4., 1.))));
    for i in 0..=4 {
        let alpha = f64::from(i) / 4.;
        let base = end.sample_keys([turn, -turn], alpha);
        let shown = q.pending_look(base, Some(rule));
        assert!((shown.yaw - (turn * alpha as f32 + 0.008)).abs() < 1e-6);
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
