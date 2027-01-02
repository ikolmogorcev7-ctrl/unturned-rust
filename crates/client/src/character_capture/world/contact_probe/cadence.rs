//! Cross-check the client's fixed-tick sound requests against animated positions.
//! This observes the existing clocks. Neither clock drives the other.
use super::super::GroundBlend;
use super::{
    CaptureMesh, GroundMotion, Soles, character_cpu, check_indices, descending, fixture, json,
    sample,
};
use native_engine::{
    FIXED_DT, PlayerStance,
    motion_audio::{
        FootstepTiming, MotionMode, MotionSoundKind, MotionSoundSample, MotionSoundTracker,
    },
};

struct Case {
    stance: PlayerStance,
    sprint: bool,
    motion: GroundMotion,
    period: u64,
    request_gap: Option<u64>,
}

const CASES: [Case; 4] = [
    Case {
        stance: PlayerStance::Stand,
        sprint: false,
        motion: GroundMotion::MoveWalk,
        period: 58,
        request_gap: Some(28),
    },
    Case {
        stance: PlayerStance::Stand,
        sprint: true,
        motion: GroundMotion::MoveRun,
        period: 38,
        request_gap: Some(18),
    },
    Case {
        stance: PlayerStance::Crouch,
        sprint: false,
        motion: GroundMotion::MoveCrouch,
        period: 58,
        request_gap: Some(51),
    },
    Case {
        stance: PlayerStance::Prone,
        sprint: false,
        motion: GroundMotion::MoveProne,
        period: 58,
        request_gap: None,
    },
];

impl Case {
    fn input(&self, tick: u64, moving: bool) -> MotionSoundSample {
        MotionSoundSample {
            now: tick as f64 * f64::from(FIXED_DT),
            nominal_speed: self.stance.speed(self.sprint),
            requested_moving: moving,
            stance: self.stance,
            sprinting: self.sprint,
            mode: MotionMode::Ground,
            grounded: true,
            landing_impact: None,
            is_resimulating: false,
            sneaky_mastery: 0.,
            position: [0.; 3],
        }
    }

    fn record(
        &self,
        tick: u64,
        moving: bool,
        sound: &mut MotionSoundTracker,
        blend: &mut GroundBlend,
    ) -> bool {
        let input = self.input(tick, moving);
        let mut event = None;
        let timing = sound
            .advance_with_timing(input, |e| {
                assert!(event.replace(e.kind).is_none());
                false // no audio backend
            })
            .unwrap();
        let kind = if self.sprint {
            MotionSoundKind::FootstepRun
        } else {
            MotionSoundKind::FootstepWalk
        };
        let expected = moving && self.request_gap.is_some_and(|gap| tick.is_multiple_of(gap));
        assert_eq!(event, expected.then_some(kind), "tick {tick}");
        assert_eq!(matches!(timing, FootstepTiming::Requested), expected);
        let state = native_engine::player::MotionState {
            mode: input.mode,
            stance: input.stance,
            requested_moving: input.requested_moving,
            sprinting: input.sprinting,
            grounded: input.grounded,
            position: input.position,
        };
        let selected = blend.record(&state).unwrap();
        if moving {
            assert_eq!(selected, self.motion);
        }
        event.is_some()
    }
}

#[test]
fn idle_consumes_deadlines_and_crawl_stays_silent() {
    for case in CASES {
        let mut sound = MotionSoundTracker::new(0.).unwrap();
        let mut blend = GroundBlend::new(GroundMotion::IdleStand);
        for tick in 1..=600 {
            case.record(tick, !(21..=40).contains(&tick), &mut sound, &mut blend);
        }
    }
}

// Signed ticks from the closest rearward bracket end to a sound request.
// Only for a steady periodic motion. Count the seam once, and prefer the
// earlier bracket on an equal-distance tie. A missing crossing stays unknown.
fn nearest_offset(request: u64, ends: &[u64], period: u64) -> Option<i64> {
    let phase = (request % period) as i64;
    let width = period as i64;
    ends.iter()
        .take_while(|&&tick| tick <= period)
        .flat_map(|&tick| {
            let delta = phase - tick as i64;
            [delta, delta - width, delta + width]
        })
        .min_by_key(|&offset| (offset.abs(), offset < 0))
}

#[test]
fn periodic_offsets_handle_the_seam_ties_and_missing_crossings() {
    assert_eq!(nearest_offset(29, &[1, 6, 11], 10), Some(-2));
    assert_eq!(nearest_offset(20, &[4, 9], 10), Some(1));
    assert_eq!(nearest_offset(20, &[10], 10), Some(0));
    assert_eq!(nearest_offset(4, &[2, 6], 10), Some(2));
    assert_eq!(nearest_offset(2, &[], 10), None);
}

fn measure(mesh: &mut CaptureMesh, soles: &Soles, case: &Case, pause: bool) -> serde_json::Value {
    // Match the independent steady-state calculation, then repeat from idle
    // with an interruption at ticks 21..40 and the actual ground fade.
    let mut blend = GroundBlend::new(if pause {
        GroundMotion::IdleStand
    } else {
        case.motion
    });
    let mut sound = MotionSoundTracker::new(0.).unwrap();
    let mut requests = Vec::new();
    let mut rear = Vec::new();
    let mut forward = Vec::new();
    let mut phases = Vec::new();
    let mut reentry = Vec::new();
    let slot = case.motion as usize;
    let feet = |mesh: &CaptureMesh| {
        soles
            .each_ref()
            .map(|ids| sample(mesh.positions().unwrap(), ids))
    };
    mesh.sample_ground(0, 1., blend.sample(1.).unwrap())
        .unwrap();
    let mut previous = feet(mesh);
    let duration = if pause { 60 } else { 600 };
    for tick in 1..=duration {
        let moving = !pause || !(21..=40).contains(&tick);
        let requested = case.record(tick, moving, &mut sound, &mut blend);
        let weights = blend.sample(1.).unwrap();
        mesh.sample_ground(tick, 1., weights).unwrap();
        let current = feet(mesh);
        for foot in 0..2 {
            match descending(previous[foot], current[foot]) {
                Some("rearward") => rear.push(tick),
                Some("forward") => forward.push(tick),
                _ => {}
            }
        }
        previous = current;
        let pose = mesh.pose_sample().unwrap();
        assert_eq!(pose["duration_ticks"][slot], case.period);
        let phase = pose["time_ticks"][slot].as_f64();
        assert_eq!(
            phase,
            (weights[slot] > 0.).then_some((tick % case.period) as f64)
        );
        if pause && matches!(tick, 41 | 55) {
            reentry.push(json!([tick, phase.unwrap(), weights[slot]]));
        }
        if requested {
            requests.push(tick);
            phases.push(phase.unwrap() as u64);
        }
    }
    let counts = |ends: &[u64]| {
        [
            ends.len(),
            requests.iter().filter(|t| ends.contains(t)).count(),
        ]
    };
    let offsets = (!pause && !rear.is_empty()).then(|| {
        requests
            .iter()
            .map(|&tick| nearest_offset(tick, &rear, case.period).unwrap())
            .collect::<Vec<_>>()
    });
    json!({
        "ticks": duration,
        "request_ticks": requests,
        "request_phases": phases,
        "rearward": counts(&rear),
        "forward": counts(&forward),
        "nearest_rearward_offset_ticks": offsets,
        "reentry": reentry
    })
}

#[test]
#[ignore = "requires pinned local SDK cycles and measured sole indices"]
fn measure_native_cadence() {
    let (inputs, soles) = fixture();
    let cache = character_cpu::load(&inputs.positions, Some(inputs.generation)).unwrap();
    let clips = inputs.ground.as_ref().unwrap();
    assert_eq!(soles.len(), cache.data().skins.len());
    for (ordinal, selection) in soles.iter().enumerate() {
        let mut mesh = character_cpu::prepare_ground(&cache, inputs.root, ordinal, clips).unwrap();
        assert!(check_indices(selection, mesh.positions().unwrap().len()));
        for case in CASES {
            let steady = measure(&mut mesh, selection, &case, false);
            let interrupted = measure(&mut mesh, selection, &case, true);
            println!(
                "cadence_probe {}",
                json!({"mesh":ordinal,"clip":case.motion.clip_name(),"steady":steady,"interrupted":interrupted})
            );
        }
    }
}
