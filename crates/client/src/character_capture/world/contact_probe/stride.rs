//! Straight travel on the controller's Y=0 floor. Observe the audio clock and
//! the animated soles independently, even while the player has no support.
use super::super::Cycles;
use super::{character_cpu, check_indices, fixture, json, sample};
use native_engine::{
    FIXED_DT, Player, PlayerInput,
    motion_audio::{MotionSoundKind, MotionSoundSample, MotionSoundTracker},
    player::MotionState,
};

const CHANGE: u64 = 61;
const JUMP: u64 = 121;
const RESUME: u64 = 201;

fn travel(
    run: bool,
    release: bool,
    handled: bool,
    mut observe: impl FnMut(u64, MotionState, &[MotionSoundKind]),
) {
    let mut player = Player::spawn([0.; 3]);
    let mut sound = MotionSoundTracker::new(0.).unwrap();
    let mut landing = None;
    let mut next_step = None;
    let mut last_ground_step = None;
    let mut events = Vec::new();
    for tick in 1..=260 {
        let moving = !release || tick <= JUMP || tick >= RESUME;
        let input = PlayerInput {
            wish_direction: if moving { [0., -1.] } else { [0.; 2] },
            sprint: moving && if tick < CHANGE { !run } else { run },
            jump: tick == JUMP,
        };
        let previous = player.position;
        let supported = player.grounded;
        player.step(input, &[]);
        let state = player.motion_state(input);
        let landed = !supported && state.grounded;
        if tick == JUMP {
            assert!(!state.grounded);
        }
        if !state.grounded || landed {
            assert!(state.position[2] < previous[2], "lost momentum at {tick}");
        }
        let sample = MotionSoundSample::local(
            state,
            tick as f64 * f64::from(FIXED_DT),
            state.grounded,
            player.landing_impact(),
        );
        events.clear();
        sound
            .advance(sample, |event| {
                events.push(event.kind);
                handled
            })
            .unwrap();
        assert_eq!(events.contains(&MotionSoundKind::Land), landed);
        if landed {
            assert!(landing.replace(tick).is_none());
            if handled {
                assert_eq!(events, [MotionSoundKind::Land]);
            }
        }
        for kind in &events {
            if *kind != MotionSoundKind::Land {
                assert!(moving && state.grounded);
                assert_eq!(
                    *kind,
                    if input.sprint {
                        MotionSoundKind::FootstepRun
                    } else {
                        MotionSoundKind::FootstepWalk
                    }
                );
                if landing.is_some() {
                    next_step.get_or_insert(tick);
                } else {
                    last_ground_step = Some(tick);
                }
            }
        }
        observe(tick, state, &events);
    }
    let landed = landing.unwrap();
    assert!(landed > JUMP && landed < RESUME);
    assert_eq!(sound.stats().landing_requests, 1);
    let next = next_step.unwrap();
    if release {
        assert!(next >= RESUME);
    } else {
        let gap = if run { 18 } else { 28 };
        if handled {
            assert_eq!(next - landed, gap);
        } else {
            // With no matching landing clip the timer keeps its old cadence.
            assert_eq!(next % gap, last_ground_step.unwrap() % gap);
            assert!(next - landed <= gap);
        }
    }
}

#[test]
fn jump_keeps_momentum_and_only_supported_steps_request_sound() {
    for run in [false, true] {
        for release in [false, true] {
            for handled in [false, true] {
                travel(run, release, handled, |_, _, _| {});
            }
        }
    }
}

#[test]
#[ignore = "requires a pinned animation set and sole indices for each skin"]
fn measure_stride() {
    let (inputs, soles) = fixture();
    let cache = character_cpu::load(&inputs.positions, Some(inputs.generation)).unwrap();
    assert_eq!(soles.len(), cache.data().skins.len());
    for (ordinal, selection) in soles.iter().enumerate() {
        for run in [false, true] {
            for release in [false, true] {
                // Start each case with a fresh controller on the same pinned set.
                let set = fixture().0.catalog.unwrap();
                let mut mesh =
                    character_cpu::prepare_set(&cache, inputs.root, ordinal, &set).unwrap();
                let mut cycles = Cycles::Configured(set.controller);
                assert!(check_indices(selection, mesh.positions().unwrap().len()));
                let mut previous = [0.; 2];
                travel(run, release, true, |tick, state, events| {
                    cycles.record(&state);
                    cycles.sample(&mut mesh, None, None, tick, 1.).unwrap();
                    let positions = mesh.positions().unwrap();
                    let feet = selection.each_ref().map(|ids| sample(positions, ids));
                    // Native forward is -Z. Add the actual root displacement
                    // before differentiating. No speed exists for the first sample.
                    let z = feet.map(|s| s.center_z + f64::from(state.position[2]));
                    let y = feet.map(|s| s.low_y + state.position[1]);
                    let speed = (tick > 1)
                        .then(|| [0, 1].map(|i| (previous[i] - z[i]) / f64::from(FIXED_DT)));
                    previous = z;
                    assert!(z.iter().all(|v| v.is_finite()) && y.iter().all(|v| v.is_finite()));
                    println!(
                        "stride_probe {}",
                        json!({
                            "mesh":ordinal, "run":run, "release":release, "tick":tick,
                            "root":state.position, "grounded":state.grounded, "events":events,
                            "y":y, "z":z, "forward_mps":speed
                        })
                    );
                });
            }
        }
    }
}
