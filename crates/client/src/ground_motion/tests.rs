use super::{GroundBlend, GroundMotion, GroundMotion::*};
use native_engine::{
    Aabb, FIXED_DT, Player, PlayerInput, PlayerStance,
    PlayerStance::*,
    StanceChange,
    motion_audio::{FootstepTiming, MotionSoundSample, MotionSoundTracker},
    player::{MotionMode, MotionState},
};

const STATES: [(PlayerStance, bool, bool, GroundMotion, &str); 7] = [
    (Stand, false, false, IdleStand, "Idle_Stand"),
    (Stand, true, false, MoveWalk, "Move_Walk"),
    (Stand, true, true, MoveRun, "Move_Run"),
    (Crouch, false, false, IdleCrouch, "Idle_Crouch"),
    (Crouch, true, false, MoveCrouch, "Move_Crouch"),
    (Prone, false, false, IdleProne, "Idle_Prone"),
    (Prone, true, false, MoveProne, "Move_Prone"),
];

fn input(stance: PlayerStance, moving: bool, sprinting: bool) -> MotionState {
    MotionState {
        requested_moving: moving,
        stance,
        sprinting,
        mode: MotionMode::Ground,
        grounded: true,
        position: [0.; 3],
    }
}

fn pure(motion: GroundMotion) -> [f32; 7] {
    STATES.map(|(_, _, _, state, _)| if state == motion { 1. } else { 0. })
}

fn weights(blend: &GroundBlend, alpha: f32) -> [f32; 7] {
    let w = blend.sample(alpha).unwrap();
    assert!(w.iter().all(|v| (0.0..=1.0).contains(v)));
    assert_eq!(w.into_iter().map(f64::from).sum::<f64>(), 1.);
    assert_eq!(blend.sample(alpha), Some(w));
    w
}

#[test]
fn seven_named_states_depend_on_stance_and_intent_only() {
    for (i, (stance, moving, sprinting, expected, name)) in STATES.into_iter().enumerate() {
        assert_eq!(GroundMotion::ALL[i], expected);
        assert_eq!(expected.clip_name(), name);
        for grounded in [false, true] {
            for mode in [MotionMode::Ground, MotionMode::Climb, MotionMode::Other] {
                let mut sample = input(stance, moving, sprinting);
                sample.grounded = grounded;
                sample.mode = mode;
                let selection = (mode == MotionMode::Ground).then_some(expected);
                assert_eq!(GroundMotion::select(&sample), selection);
                // Even a stale sprint flag cannot override idle, crouch or prone.
                if !moving || stance != Stand {
                    sample.sprinting = true;
                    assert_eq!(GroundMotion::select(&sample), selection);
                }
            }
        }
    }
}

#[test]
fn blocked_forward_input_keeps_the_requested_gait() {
    let wall = [Aabb {
        min: [1., 0., -2.],
        max: [2., 3., 2.],
    }];
    let mut player = Player::spawn([0.; 3]);
    let forward = PlayerInput {
        wish_direction: [1., 0.],
        ..Default::default()
    };
    for _ in 0..20 {
        player.step(forward, &wall);
    }
    let stopped = player.position;
    assert!(stopped[0] > 0. && stopped[0] < 1.);
    player.step(forward, &wall);
    assert_eq!(player.position, stopped);
    let mut sample = player.motion_state(forward);
    assert_eq!(sample.position, stopped);
    assert_eq!(GroundMotion::select(&sample), Some(MoveWalk));
    sample.requested_moving = false;
    assert_eq!(GroundMotion::select(&sample), Some(IdleStand));
}

#[test]
fn airborne_intent_and_grounded_crawling_do_not_require_a_step() {
    let mut air = input(Stand, true, true);
    air.grounded = false;
    for (sample, expected) in [(air, MoveRun), (input(Prone, true, false), MoveProne)] {
        let mut tracker = MotionSoundTracker::new(0.).unwrap();
        assert_eq!(GroundMotion::select(&sample), Some(expected));
        let timing = tracker
            .advance_with_timing(
                MotionSoundSample::local(sample, 2., sample.grounded, None),
                |_| panic!("unexpected sound"),
            )
            .unwrap();
        assert_eq!(timing, FootstepTiming::Restarted);
        assert_eq!(tracker.stats().footstep_requests, 0);
    }
}

#[test]
fn blocked_rise_uses_the_actual_stance_until_accepted() {
    for (low, idle) in [(Crouch, IdleCrouch), (Prone, IdleProne)] {
        let mut player = Player::spawn([0.; 3]);
        let ceiling = [Aabb {
            min: [-1., 1.4, -1.],
            max: [1., 2.5, 1.],
        }];
        assert_eq!(
            player.try_set_stance(low, &[], None, None),
            StanceChange::Applied
        );
        let mut blend = GroundBlend::new(idle);
        player.request_stance(Stand);
        player.step(PlayerInput::default(), &ceiling);
        assert_eq!(player.last_stance_change(), StanceChange::BlockedByGeometry);
        assert_eq!(
            blend.record(&input(player.stance(), false, false)),
            Some(idle)
        );
        assert_eq!(weights(&blend, 1.), pure(idle));

        // With the obstruction gone the controller still owns the cooldown.
        for _ in 0..30 {
            player.request_stance(Stand);
            player.step(PlayerInput::default(), &[]);
            assert_eq!(player.last_stance_change(), StanceChange::BlockedByCooldown);
            assert_eq!(
                blend.record(&input(player.stance(), false, false)),
                Some(idle)
            );
            assert_eq!(weights(&blend, 1.), pure(idle));
        }
        player.request_stance(Stand);
        player.step(PlayerInput::default(), &[]);
        assert_eq!(player.last_stance_change(), StanceChange::Applied);
        assert_eq!(
            blend.record(&input(player.stance(), false, false)),
            Some(IdleStand)
        );
        assert_eq!(weights(&blend, 0.), pure(idle));
        assert!((weights(&blend, 1.)[0] - 1. / 15.).abs() < f32::EPSILON);
    }
}

#[test]
fn all_ordered_pairs_follow_a_quarter_second_envelope() {
    assert_eq!(15. * FIXED_DT, 0.25);
    for from in GroundMotion::ALL {
        for (stance, moving, sprinting, to, _) in STATES {
            let sample = input(stance, moving, sprinting);
            let mut blend = GroundBlend::new(from);
            let mut last = pure(from);
            assert_eq!(weights(&blend, 1.), last);
            for tick in 1..=15 {
                assert_eq!(blend.record(&sample), Some(to));
                assert_eq!(weights(&blend, 0.), last);
                for alpha in [0., 0.5, 1.] {
                    let t = (f64::from(tick - 1) + f64::from(alpha)) / 15.;
                    for ((a, b), actual) in pure(from)
                        .into_iter()
                        .zip(pure(to))
                        .zip(weights(&blend, alpha))
                    {
                        let expected = (1. - t) * f64::from(a) + t * f64::from(b);
                        assert!((f64::from(actual) - expected).abs() <= 0.5 / 16_777_216.);
                    }
                }
                last = weights(&blend, 1.);
                if from != to && tick < 15 {
                    assert_ne!(last, pure(to));
                }
            }
            assert_eq!(last, pure(to));
            blend.record(&sample);
            assert_eq!(weights(&blend, 0.), last);
            assert_eq!(weights(&blend, 1.), last);
        }
    }
}

#[test]
fn reversal_reuses_the_mixture_on_either_side_of_halfway() {
    for tick in [7, 8] {
        let mut blend = GroundBlend::new(IdleStand);
        for _ in 0..tick {
            blend.record(&input(Stand, true, true));
        }
        let last = weights(&blend, 1.);
        assert!((last[2] - tick as f32 / 15.).abs() < f32::EPSILON);
        for back in 1..=15 {
            blend.record(&input(Stand, false, false));
            if back == 1 {
                assert_eq!(weights(&blend, 0.), last);
            }
            let run = last[2] * (15 - back) as f32 / 15.;
            assert!((weights(&blend, 1.)[2] - run).abs() < f32::EPSILON);
        }
        assert_eq!(weights(&blend, 1.), pure(IdleStand));
    }
}

#[test]
fn run_to_crouch_to_crawl_to_stop_preserves_all_outgoing_channels() {
    let mut blend = GroundBlend::new(MoveRun);
    for _ in 0..5 {
        blend.record(&input(Crouch, true, false));
    }
    for _ in 0..9 {
        blend.record(&input(Prone, true, false));
    }
    // Remaining run/crouch split is 2:1 at 40% total. The rest is crawl.
    let before = weights(&blend, 1.);
    for (actual, expected) in before
        .into_iter()
        .zip([0., 0., 4. / 15., 0., 2. / 15., 0., 9. / 15.])
    {
        assert!((actual - expected).abs() < f32::EPSILON);
    }
    for tick in 1..=15 {
        assert_eq!(blend.record(&input(Prone, false, false)), Some(IdleProne));
        if tick == 1 {
            assert_eq!(weights(&blend, 0.), before);
        }
        let result = weights(&blend, 1.);
        let t = tick as f32 / 15.;
        for (i, start) in before.into_iter().enumerate() {
            let expected = if i == 5 { t } else { start * (1. - t) };
            assert!((result[i] - expected).abs() <= 2. * f32::EPSILON);
        }
    }
    assert_eq!(weights(&blend, 1.), pure(IdleProne));
}

#[test]
fn excluded_modes_and_invalid_samples_leave_the_interval_intact() {
    let mut blend = GroundBlend::new(IdleStand);
    let mut walk = input(Stand, true, false);
    blend.record(&walk);
    let previous = weights(&blend, 0.);
    let current = weights(&blend, 1.);
    for alpha in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 1.01] {
        assert_eq!(blend.sample(alpha), None);
    }
    for mode in [MotionMode::Climb, MotionMode::Other] {
        walk.mode = mode;
        assert_eq!(blend.record(&walk), None);
        assert_eq!(weights(&blend, 0.), previous);
        assert_eq!(weights(&blend, 1.), current);
    }
    walk.mode = MotionMode::Ground;
    blend.record(&walk);
    assert_eq!(weights(&blend, 0.), current);
    assert!((weights(&blend, 1.)[1] - 2. / 15.).abs() < f32::EPSILON);
}

#[test]
fn rapid_retargeting_is_bounded_and_exactly_normalized() {
    assert!(size_of::<GroundBlend>() <= 32);
    let mut blend = GroundBlend::new(IdleStand);
    let mut last = pure(IdleStand);
    for (stance, moving, sprinting, target, _) in STATES.into_iter().cycle().take(10_000) {
        blend.record(&input(stance, moving, sprinting));
        assert_eq!(weights(&blend, 0.), last);
        let half = weights(&blend, 0.5);
        let next = weights(&blend, 1.);
        for (i, motion) in GroundMotion::ALL.into_iter().enumerate() {
            if motion == target {
                assert!(last[i] <= half[i] && half[i] <= next[i]);
            } else {
                assert!(last[i] >= half[i] && half[i] >= next[i]);
            }
        }
        last = next;
    }
    assert!(last.iter().all(|&w| w > 0.));
}

fn climb(moving: bool) -> MotionState {
    MotionState {
        mode: MotionMode::Climb,
        grounded: false,
        ..input(Stand, moving, false)
    }
}

#[test]
fn ladder_channels_are_an_optional_ordered_pair() {
    assert_eq!(&GroundMotion::WITH_CLIMB[..7], &GroundMotion::ALL);
    for (index, motion, name) in [(7, IdleClimb, "Idle_Climb"), (8, MoveClimb, "Move_Climb")] {
        assert_eq!(GroundMotion::WITH_CLIMB[index], motion);
        assert_eq!(motion as usize, index);
        assert_eq!(motion.clip_name(), name);
        let mut legacy = GroundBlend::<7>::new(motion);
        assert_eq!(legacy.record(&climb(motion == MoveClimb)), None);
        assert_eq!(weights(&legacy, 1.), pure(IdleStand));
        let extended = GroundBlend::<9>::new(motion);
        assert_eq!(extended.sample(1.).unwrap()[index], 1.);
    }
}

#[test]
fn ladder_motion_uses_intent_even_when_airborne_or_blocked() {
    for stance in [Stand, Crouch, Prone] {
        for grounded in [false, true] {
            for sprinting in [false, true] {
                let mut blend = GroundBlend::<9>::new(MoveWalk);
                for (moving, motion) in [(true, MoveClimb), (false, IdleClimb), (true, MoveClimb)] {
                    let sample = MotionState {
                        stance,
                        grounded,
                        sprinting,
                        ..climb(moving)
                    };
                    for tick in 1..=15 {
                        assert_eq!(blend.record(&sample), Some(motion));
                        let weights = blend.sample(1.).unwrap();
                        let expected = tick as f32 / 15.;
                        assert!((weights[motion as usize] - expected).abs() < f32::EPSILON);
                    }
                }
            }
        }
    }
}

#[test]
fn interrupted_entry_and_exit_keep_all_outgoing_weights() {
    let mut blend = GroundBlend::<9>::new(MoveRun);
    let mut last = blend.sample(1.).unwrap();
    for (request, target, ticks) in [
        (climb(true), MoveClimb, 5),
        (climb(false), IdleClimb, 4),
        (input(Crouch, false, false), IdleCrouch, 3),
        (climb(true), MoveClimb, 6),
        (input(Stand, true, false), MoveWalk, 15),
    ] {
        let start = last;
        for tick in 1..=ticks {
            assert_eq!(blend.record(&request), Some(target));
            assert_eq!(blend.sample(0.).unwrap(), last);
            for alpha in [0.5, 1.] {
                let w = blend.sample(alpha).unwrap();
                assert_eq!(blend.sample(alpha), Some(w));
                assert_eq!(w.into_iter().map(f64::from).sum::<f64>(), 1.);
                let keep = 1. - (f64::from(tick - 1) + f64::from(alpha)) / 15.;
                for (i, weight) in w.into_iter().enumerate() {
                    if i != target as usize {
                        assert!(
                            (f64::from(weight) - f64::from(start[i]) * keep).abs()
                                <= 0.5 / 16_777_216.
                        );
                    }
                }
            }
            last = blend.sample(1.).unwrap();
        }
        let other = MotionState {
            mode: MotionMode::Other,
            ..request
        };
        assert_eq!(blend.record(&other), None);
        assert_eq!(blend.sample(1.).unwrap(), last);
    }
    assert_eq!(last, [0., 1., 0., 0., 0., 0., 0., 0., 0.]);
}

#[test]
fn restored_ground_and_hand_blends_retarget_at_the_same_fraction() {
    fn check<const N: usize>() {
        let mut live = GroundBlend::<N>::new(IdleStand);
        for (tick, target) in [1, 1, 1, 2, 2, 4, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1]
            .into_iter()
            .enumerate()
        {
            live.retarget(target, 7);
            let phase = live.phase(7);
            let mut loaded = GroundBlend::<N>::new(IdleStand);
            loaded.resume_phase(&phase, 7).unwrap();
            for a in [0., 0.25, 0.5, 1.] {
                assert_eq!(live.sample(a), loaded.sample(a), "{tick}");
            }
            assert!(loaded.resume_phase(&phase, 6).is_err());
            let mut bad = phase;
            bad.start[0] = u32::MAX;
            assert!(loaded.resume_phase(&bad, 7).is_err());
            let mut bad = phase;
            bad.target = 7;
            assert!(loaded.resume_phase(&bad, 7).is_err());
            let mut bad = phase;
            bad.remaining = 8;
            assert!(loaded.resume_phase(&bad, 7).is_err());
            let mut bad = phase;
            bad.start[8] = 100;
            assert!(loaded.resume_phase(&bad, 7).is_err());
        }
    }
    check::<7>();
    check::<32>();
}
