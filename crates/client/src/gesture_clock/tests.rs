use super::{GestureClock, GestureTime, MAX_DURATION};
use native_engine::{
    animation_clip::{BoundClip, Channel, Playback, Track},
    animation_curve::{ScalarHermiteCurve, ScalarHermiteKey},
    rig::Skeleton,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Id {
    Wave,
    Salute,
}
use Id::{Salute, Wave};

fn at(id: Id, ticks: u64, alpha: f32) -> Option<GestureTime<Id>> {
    Some(GestureTime { id, ticks, alpha })
}

// Authored unit-speed translation. Distinct first and last values expose loops.
fn linear_clip(duration: u32) -> (Arc<Skeleton>, BoundClip) {
    let skeleton = Skeleton::new(&[None, Some(0)]).unwrap();
    let key = |time| ScalarHermiteKey {
        time,
        value: time,
        in_derivative: 1.,
        out_derivative: 1.,
    };
    let track = Track {
        node: 1,
        channel: Channel::Tx,
        curve: ScalarHermiteCurve::try_new(&[key(0.), key(duration as f32)]).unwrap(),
    };
    let clip =
        BoundClip::bind(Arc::clone(&skeleton), duration, Playback::Once, vec![track]).unwrap();
    (skeleton, clip)
}

#[test]
fn start_and_end_have_identical_samples_in_both_boundary_encodings() {
    let mut clock = GestureClock::new();
    assert_eq!(clock.sample(0, 0.).unwrap(), None);
    clock.play(Wave, 7, 4).unwrap();
    assert_eq!(clock.sample(7, 1_f32.next_down()).unwrap(), None);
    for (boundary, expected) in [
        (7, at(Wave, 0, 0.)),
        (8, at(Wave, 1, 1.)),
        (11, at(Wave, 4, 1.)),
    ] {
        assert_eq!(clock.sample(boundary, 1.).unwrap(), expected);
        assert_eq!(clock.sample(boundary + 1, 0.).unwrap(), expected);
    }
    assert_eq!(clock.sample(8, 0.125).unwrap(), at(Wave, 1, 0.125));
    assert_eq!(clock.sample(11, 0.75).unwrap(), at(Wave, 4, 0.75));
    assert_eq!(clock.sample(12, f32::from_bits(1)).unwrap(), None);
    assert_eq!(clock.sample(15, 1.).unwrap(), None);
    assert_eq!(clock.sample(u64::MAX, 1.).unwrap(), None);
}

#[test]
fn first_tick_is_frozen_at_zero_and_a_skipped_end_never_holds_or_loops() {
    let mut clock = GestureClock::new();
    clock.play(Wave, 0, 1).unwrap();
    for alpha in [-0., 0.25, 1.] {
        assert_eq!(clock.sample(0, alpha).unwrap(), at(Wave, 0, 0.));
    }
    assert_eq!(clock.sample(1, 0.5).unwrap(), at(Wave, 1, 0.5));
    assert_eq!(clock.sample(2, 0.25).unwrap(), None);
    assert_eq!(clock.sample(6, 0.5).unwrap(), None);
    // Sampling is read-only, including retries after a later query.
    assert_eq!(clock.sample(1, 0.5).unwrap(), at(Wave, 1, 0.5));
}

#[test]
fn bound_clip_gets_the_final_key_only_at_the_exact_end() {
    for duration in [1, 19, MAX_DURATION] {
        let (skeleton, mut clip) = linear_clip(duration);
        let mut clock = GestureClock::new();
        clock.play(Wave, 0, clip.duration_ticks()).unwrap();
        let ticks = u64::from(duration);
        let end = duration as f32;
        for (completed, alpha, expected) in [
            (ticks, 1_f32.next_down(), end.next_down()),
            (ticks, 1., end),
            (ticks + 1, 0., end),
        ] {
            let time = clock.sample(completed, alpha).unwrap().unwrap();
            let sample = clip.sample(&skeleton, time.ticks, time.alpha).unwrap();
            assert_eq!(sample.time_ticks, expected);
            assert_eq!(sample.joints[0].value(Channel::Tx), expected);
        }
        assert_eq!(clock.sample(ticks + 1, f32::from_bits(1)).unwrap(), None);
    }
}

#[test]
fn varying_render_rates_and_retries_agree_with_rational_simulation_time() {
    let (skeleton, mut clip) = linear_clip(19);
    let mut clock = GestureClock::new();
    clock.play(Wave, 7, clip.duration_ticks()).unwrap();
    for rate in [30_u64, 60, 144] {
        let mut ends = 0;
        for frame in 0..=rate {
            // Compare against a timeline measured in 1/rate parts of a tick.
            let units = frame * 60;
            let completed = units / rate + 1;
            let alpha = (units % rate) as f32 / rate as f32;
            let result = clock.sample(completed, alpha).unwrap();
            assert_eq!(clock.sample(completed, alpha).unwrap(), result);
            if !(7 * rate..=26 * rate).contains(&units) {
                assert_eq!(result, None);
                continue;
            }
            let expected = (units - 7 * rate) as f64 / rate as f64;
            let time = result.unwrap();
            assert_eq!(time.id, Wave);
            let sample = clip.sample(&skeleton, time.ticks, time.alpha).unwrap();
            // The largest f32 spacing on [0,19] is 2^-19 ticks.
            assert!((f64::from(sample.time_ticks) - expected).abs() < 2e-6);
            assert!((f64::from(sample.joints[0].value(Channel::Tx)) - expected).abs() < 2e-6);
            ends += usize::from(sample.time_ticks == 19.);
        }
        assert_eq!(ends, usize::from(rate != 144));
    }
}

#[test]
fn replacement_preserves_the_preceding_fraction_and_stop_checks_the_current_id() {
    let mut clock = GestureClock::new();
    clock.play(Wave, 2, 20).unwrap();
    clock.play(Salute, 5, 6).unwrap();
    clock.stop(Wave, 5).unwrap();
    assert_eq!(clock.sample(5, 0.75).unwrap(), at(Wave, 3, 0.75));
    assert_eq!(clock.sample(5, 1.).unwrap(), at(Salute, 0, 0.));
    assert_eq!(clock.sample(6, 0.).unwrap(), at(Salute, 0, 0.));
    clock.stop(Salute, 7).unwrap();
    assert_eq!(clock.sample(7, 0.25).unwrap(), at(Salute, 2, 0.25));
    assert_eq!(clock.sample(7, 1.).unwrap(), None);
    assert_eq!(clock.sample(8, 0.).unwrap(), None);
    assert_eq!(clock.sample(12, 0.5).unwrap(), None);
}

#[test]
fn commands_at_the_last_key_take_priority_without_restarting_a_separate_loop() {
    let (skeleton, mut gesture) = linear_clip(3);
    let key = |time, value| ScalarHermiteKey {
        time,
        value,
        in_derivative: 0.,
        out_derivative: 0.,
    };
    let base_track = Track {
        node: 0,
        channel: Channel::Ty,
        curve: ScalarHermiteCurve::try_new(&[key(0., 0.), key(2., 1.), key(4., 0.)]).unwrap(),
    };
    let mut base =
        BoundClip::bind(Arc::clone(&skeleton), 4, Playback::Loop, vec![base_track]).unwrap();
    let mut check = |clock: &GestureClock<Id>, completed, alpha, expected, base_phase| {
        let selected = clock.sample(completed, alpha).unwrap().map(|time| {
            let sample = gesture.sample(&skeleton, time.ticks, time.alpha).unwrap();
            (time.id, sample.time_ticks)
        });
        assert_eq!(selected, expected);
        assert_eq!(
            base.sample(&skeleton, completed, alpha).unwrap().time_ticks,
            base_phase
        );
    };
    let mut clock = GestureClock::new();
    clock.play(Wave, 0, 3).unwrap();
    clock.play(Salute, 3, 3).unwrap();
    check(&clock, 3, 0.5, Some((Wave, 2.5)), 2.5);
    check(&clock, 3, 1., Some((Salute, 0.)), 3.);
    check(&clock, 4, 1., Some((Salute, 1.)), 0.);
    clock.stop(Salute, 6).unwrap();
    check(&clock, 6, 0.5, Some((Salute, 2.5)), 1.5);
    check(&clock, 6, 1., None, 2.);
    check(&clock, 7, 0.5, None, 2.5);
}

#[test]
fn restart_and_multiple_commands_at_one_boundary_keep_only_the_final_choice() {
    let mut clock = GestureClock::new();
    clock.play(Wave, 0, 12).unwrap();
    clock.play(Wave, 3, 4).unwrap();
    assert_eq!(clock.sample(3, 0.5).unwrap(), at(Wave, 3, 0.5));
    assert_eq!(clock.sample(3, 1.).unwrap(), at(Wave, 0, 0.));
    assert_eq!(clock.sample(4, 0.5).unwrap(), at(Wave, 1, 0.5));
    clock.play(Salute, 5, 10).unwrap();
    clock.stop(Salute, 5).unwrap();
    assert_eq!(clock.sample(5, 0.5).unwrap(), at(Wave, 2, 0.5));
    assert_eq!(clock.sample(5, 1.).unwrap(), None);
    clock.play(Wave, 5, 1).unwrap();
    assert_eq!(clock.sample(5, 0.5).unwrap(), at(Wave, 2, 0.5));
    assert_eq!(clock.sample(5, 1.).unwrap(), at(Wave, 0, 0.));
    assert_eq!(clock.sample(6, 1.).unwrap(), at(Wave, 1, 1.));
    assert_eq!(clock.sample(7, 0.1).unwrap(), None);
}

#[test]
fn reset_forgets_both_states_and_accepts_a_new_time_origin() {
    let mut clock = GestureClock::new();
    clock.play(Wave, 50, 20).unwrap();
    clock.play(Salute, 54, 4).unwrap();
    clock.reset();
    assert_eq!(clock.sample(54, 0.5).unwrap(), None);
    assert_eq!(clock.sample(54, 1.).unwrap(), None);
    clock.play(Salute, 0, 2).unwrap();
    assert_eq!(clock.sample(0, 0.).unwrap(), at(Salute, 0, 0.));
}

#[test]
fn invalid_inputs_do_not_replace_or_advance_an_existing_clip() {
    let mut clock = GestureClock::new();
    let invalid = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -f32::from_bits(1),
        1_f32.next_up(),
    ];
    for alpha in invalid {
        assert!(clock.sample(0, alpha).is_err());
    }
    clock.play(Wave, 5, 6).unwrap();
    for duration in [0, MAX_DURATION + 1, u32::MAX] {
        assert!(clock.play(Salute, 6, duration).is_err());
    }
    assert!(clock.play(Salute, 4, 1).is_err());
    assert!(clock.stop(Wave, 4).is_err());
    for alpha in invalid {
        assert!(clock.sample(6, alpha).is_err());
    }
    assert_eq!(clock.sample(6, 0.5).unwrap(), at(Wave, 1, 0.5));
    clock.play(Salute, 5, 2).unwrap();
    assert_eq!(clock.sample(6, 0.5).unwrap(), at(Salute, 1, 0.5));
}

#[test]
fn relative_ticks_survive_large_origins_and_an_unrepresentable_absolute_end() {
    let mut clock = GestureClock::new();
    let last = u64::MAX;
    clock.play(Wave, last - 4, 4).unwrap();
    assert_eq!(clock.sample(last - 4, 0.75).unwrap(), None);
    assert_eq!(clock.sample(last - 4, 1.).unwrap(), at(Wave, 0, 0.));
    assert_eq!(clock.sample(last, 0.25).unwrap(), at(Wave, 4, 0.25));
    assert_eq!(clock.sample(last, 1.).unwrap(), at(Wave, 4, 1.));
    clock.play(Salute, last - 1, MAX_DURATION).unwrap();
    assert_eq!(clock.sample(last, 0.75).unwrap(), at(Salute, 1, 0.75));
    clock.play(Wave, last, 1).unwrap();
    assert_eq!(clock.sample(last, 0.5).unwrap(), at(Salute, 1, 0.5));
    assert_eq!(clock.sample(last, 1.).unwrap(), at(Wave, 0, 0.));
}

#[test]
fn loop_preserves_elapsed_blend_time_and_interpolates_stop() {
    let mut clock = super::GestureClock::new();
    clock.start(7, 4, 2, true).unwrap();
    assert_eq!(clock.sample(405, 1.).unwrap().unwrap().ticks, 401);
    clock.cancel(406).unwrap();
    assert_eq!(clock.sample(406, 0.5).unwrap().unwrap().id, 7);
    assert!(clock.sample(406, 1.).unwrap().is_none());
}
