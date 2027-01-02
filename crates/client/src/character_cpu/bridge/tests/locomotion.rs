use super::*;
use serde_json::{Value, json};

fn bytes(cache: &PositionOnlyCharacterCache, tracks: &[Value]) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema":1,"generation":crate::character_cpu::hex(cache.generation()),
        "duration_ticks":8,"playback":"loop","tracks":tracks
    }))
    .unwrap()
}

fn step(node: u8, channel: &str, value: f32) -> Value {
    json!({"node":node,"channel":channel,"keys":[[0,value,0,0],[8,value,0,0]]})
}

fn pair() -> CaptureMesh {
    let cache = checked(world_fixture());
    // Idle has node 0. Walk has 0 and 1, with reversed order and a different channel.
    let idle = bytes(&cache, &[step(0, "ty", 2.)]);
    let walk = bytes(&cache, &[step(1, "tz", 8.), step(0, "tx", 6.)]);
    select_for_clip(&cache, 3, 0, &idle, Some(&walk)).unwrap()
}

fn check(mesh: &CaptureMesh, weight: f64) {
    assert_eq!(mesh.pose_policy(), "NativeLocomotion");
    let report = mesh.pose_sample().unwrap();
    assert!((report["walk"]["weight"].as_f64().unwrap() - weight).abs() < 1e-6);
    assert_eq!(report["bound_nodes"], 2);
    assert_eq!(report["evaluated_skins"], 2);
    // Vertex 1 follows node 0. Vertex 0 follows node 1 by 25% and node 0 by 75%.
    let points = mesh.positions().unwrap();
    close(points[1], [-1. + 6. * weight, 0.5 + 2. * (1. - weight), 0.]);
    close(
        points[0],
        [
            1. + 4.5 * weight,
            2. + 1.5 * (1. - weight),
            -3. + 2. * weight,
        ],
    );
}

#[test]
fn transition_uses_fixed_ticks_in_both_directions_even_when_frames_are_skipped() {
    let mut mesh = pair();
    check(&mesh, 0.);
    for _ in 0..8 {
        mesh.record_motion(true);
    }
    mesh.sample_pose(8, 0.5).unwrap();
    check(&mesh, 0.5);
    assert_eq!(mesh.pose_sample().unwrap()["walk"]["time_ticks"], 7.5);
    let revision = mesh.revision().unwrap();
    mesh.sample_pose(8, 0.5).unwrap();
    assert_eq!(mesh.revision().unwrap(), revision);
    for _ in 8..15 {
        mesh.record_motion(true);
    }
    mesh.sample_pose(15, 1.).unwrap();
    check(&mesh, 1.);
    for _ in 0..15 {
        mesh.record_motion(false);
    }
    mesh.sample_pose(30, 0.5).unwrap();
    check(&mesh, 0.5 / 15.);
    mesh.sample_pose(30, 1.).unwrap();
    check(&mesh, 0.);
    assert!(mesh.pose_sample().unwrap()["walk"]["time_ticks"].is_null());
    mesh.record_motion(true);
    mesh.sample_pose(31, 1.).unwrap();
    assert_eq!(mesh.pose_sample().unwrap()["walk"]["time_ticks"], 1.);
}

#[test]
fn reversal_keeps_gait_phase_and_starts_at_last_weight() {
    let mut mesh = pair();
    for _ in 0..6 {
        mesh.record_motion(true);
    }
    mesh.sample_pose(6, 1.).unwrap();
    check(&mesh, 0.4);
    let revision = mesh.revision().unwrap();
    mesh.record_motion(false);
    mesh.sample_pose(7, 0.).unwrap();
    check(&mesh, 0.4);
    assert_eq!(mesh.revision().unwrap(), revision);
    mesh.sample_pose(7, 1.).unwrap();
    check(&mesh, 5. / 15.);
    mesh.record_motion(true);
    mesh.sample_pose(8, 0.5).unwrap();
    check(&mesh, 5.5 / 15.);
    assert_eq!(mesh.pose_sample().unwrap()["walk"]["time_ticks"], 7.5);
}

#[test]
fn walk_only_and_idle_only_joints_keep_their_own_slots() {
    let cache = checked(world_fixture());
    let idle = bytes(&cache, &[step(1, "tx", 8.)]);
    let walk = bytes(&cache, &[step(0, "ty", 4.)]);
    let mut mesh = select_for_clip(&cache, 3, 0, &idle, Some(&walk)).unwrap();
    close(mesh.positions().unwrap()[0], [3., 2., -3.]);
    for _ in 0..15 {
        mesh.record_motion(true);
    }
    mesh.sample_pose(15, 1.).unwrap();
    close(mesh.positions().unwrap()[0], [1., 5., -3.]);
    assert!(mesh.pose_sample().unwrap()["idle_tracks"].is_null());
}

#[test]
fn failed_walk_sample_does_not_publish_any_part_of_a_pose() {
    let cache = checked(world_fixture());
    let idle = bytes(&cache, &[step(1, "ty", 2.)]);
    let walk = bytes(
        &cache,
        &[
            step(0, "tx", 4.),
            json!({"node":1,"channel":"ty","keys":[[0,0,0,1000000],[8,0,-1000000,0]]}),
        ],
    );
    let mut mesh = select_for_clip(&cache, 3, 0, &idle, Some(&walk)).unwrap();
    let before = mesh.pose_sample().unwrap();
    let vertices = mesh.positions().unwrap().to_vec();
    let revision = mesh.revision().unwrap();
    for _ in 0..4 {
        mesh.record_motion(true);
    }
    assert!(mesh.sample_pose(4, 1.).unwrap_err().contains("SampleRange"));
    assert_eq!(mesh.positions().unwrap(), vertices);
    assert_eq!(mesh.pose_sample().unwrap(), before);
    assert_eq!(mesh.revision().unwrap(), revision);
    for _ in 0..4 {
        mesh.record_motion(true);
    }
    mesh.sample_pose(8, 1.).unwrap();
    assert_eq!(mesh.revision().unwrap(), revision + 1);
}

#[test]
fn fully_faded_idle_cannot_reject_walk_or_publish_stale_idle_metadata() {
    let cache = checked(world_fixture());
    let idle = bytes(
        &cache,
        &[json!({"node":1,"channel":"ty","keys":[[0,0,0,1000000],[8,0,-1000000,0]]})],
    );
    let walk = bytes(&cache, &[step(0, "tx", 4.)]);
    let mut mesh = select_for_clip(&cache, 3, 0, &idle, Some(&walk)).unwrap();
    for _ in 0..20 {
        mesh.record_motion(true);
    }
    mesh.sample_pose(20, 1.).unwrap();
    close(mesh.positions().unwrap()[1], [3., 0.5, 0.]);
    let snapshot = mesh.pose_sample().unwrap();
    assert!(snapshot["time_ticks"].is_null() && snapshot["idle_tracks"].is_null());
    assert_eq!(snapshot["walk"]["time_ticks"], 4.);
    assert!(mesh.sample_pose(20, f32::NAN).is_err());
    mesh.record_motion(false);
    assert!(
        mesh.sample_pose(21, 1.)
            .unwrap_err()
            .contains("SampleRange")
    );
    assert_eq!(mesh.pose_sample().unwrap(), snapshot);
}

#[test]
fn walk_contacts_follow_unresolved_sound_requests_through_pace_changes_and_idle() {
    use native_engine::{
        FIXED_DT, PlayerStance,
        motion_audio::{MotionMode, MotionSoundKind, MotionSoundSample, MotionSoundTracker},
    };

    // Change pace six ticks into the third step without resetting the tracker.
    for (run_first, contacts) in [(false, [28, 56, 74, 92]), (true, [18, 36, 64, 92])] {
        let mut mesh = pair();
        let mut tracker = MotionSoundTracker::new(0.).unwrap();
        for tick in 1..=contacts[3] + 32 {
            let moving = tick <= contacts[3];
            let sprinting = moving && (run_first != (tick > contacts[1] + 6));
            let sample = MotionSoundSample {
                now: tick as f64 * f64::from(FIXED_DT),
                nominal_speed: if sprinting { 7. } else { 4.5 },
                requested_moving: moving,
                stance: PlayerStance::Stand,
                sprinting,
                mode: MotionMode::Ground,
                grounded: true,
                landing_impact: None,
                is_resimulating: false,
                sneaky_mastery: 0.,
                position: [0.; 3],
            };
            let mut footstep = false;
            let timing = tracker
                .advance_with_timing(sample, |request| {
                    footstep |= matches!(
                        request.kind,
                        MotionSoundKind::FootstepWalk | MotionSoundKind::FootstepRun
                    );
                    false
                })
                .unwrap();
            mesh.record_step_motion(moving, sample.sprinting, timing);

            let contact = contacts.iter().position(|&t| t == tick);
            assert_eq!(footstep, contact.is_some(), "tick {tick}");
            if let Some(index) = contact {
                let phase = [4., 0., 4., 0.][index];
                mesh.sample_pose(tick, 0.5).unwrap();
                assert_ne!(mesh.pose_sample().unwrap()["walk"]["time_ticks"], phase);
                mesh.sample_pose(tick, 1.).unwrap();
                let report = mesh.pose_sample().unwrap();
                assert_eq!(report["walk"]["time_ticks"], phase, "tick {tick}");
                let revision = mesh.revision().unwrap();
                mesh.sample_pose(tick, 1.).unwrap();
                assert_eq!(mesh.pose_sample().unwrap()["walk"], report["walk"]);
                assert_eq!(mesh.revision().unwrap(), revision);
            } else {
                mesh.sample_pose(tick, 1.).unwrap();
            }
        }
        // The idle interval includes a due check with no sound or new contact.
        assert_eq!(tracker.stats().due_checks, 5);
        assert_eq!(tracker.stats().footstep_requests, 4);
        assert_eq!(tracker.stats().logically_handled, 0);
        let idle = mesh.pose_sample().unwrap();
        assert_eq!(idle["walk"]["weight"], 0.);
        assert!(idle["walk"]["time_ticks"].is_null());
    }
}

#[test]
fn silent_deadline_during_a_stop_leaves_a_full_swing_on_restart() {
    use native_engine::{
        FIXED_DT, PlayerStance,
        motion_audio::{MotionMode, MotionSoundSample, MotionSoundTracker},
    };

    for resumed_at in [28, 56] {
        let mut mesh = pair();
        let mut tracker = MotionSoundTracker::new(0.).unwrap();
        let mut requests = Vec::new();
        for tick in 1..=resumed_at + 28 {
            let moving = tick < 28 || tick > resumed_at;
            let sample = MotionSoundSample {
                now: tick as f64 * f64::from(FIXED_DT),
                nominal_speed: 4.5,
                requested_moving: moving,
                stance: PlayerStance::Stand,
                sprinting: false,
                mode: MotionMode::Ground,
                grounded: true,
                landing_impact: None,
                is_resimulating: false,
                sneaky_mastery: 0.,
                position: [0.; 3],
            };
            let timing = tracker
                .advance_with_timing(sample, |_| {
                    requests.push(tick);
                    true
                })
                .unwrap();
            mesh.record_step_motion(moving, sample.sprinting, timing);
            mesh.sample_pose(tick, 1.).unwrap();
            if tick == resumed_at + 14 {
                assert_eq!(mesh.pose_sample().unwrap()["walk"]["time_ticks"], 6.);
            }
        }
        assert_eq!(requests, [resumed_at + 28]);
        assert_eq!(mesh.pose_sample().unwrap()["walk"]["time_ticks"], 0.);
    }
}

#[test]
fn sprint_transition_shares_the_step_phase_across_different_durations_and_joint_sets() {
    use native_engine::{
        FIXED_DT,
        motion_audio::FootstepTiming::{Requested, Waiting},
    };
    let cache = checked(world_fixture());
    let idle = bytes(&cache, &[step(0, "ty", 2.)]);
    let walk = bytes(&cache, &[step(0, "tx", 4.)]);
    // The run animates a different joint and lasts 1.5 times as long.
    let run = serde_json::to_vec(&json!({
        "schema":1,"generation":crate::character_cpu::hex(cache.generation()),
        "duration_ticks":12,"playback":"loop",
        "tracks":[{"node":1,"channel":"tx","keys":[[0,8,0,0],[12,8,0,0]]}]
    }))
    .unwrap();
    let mut mesh = select_for_locomotion(&cache, 3, 0, &idle, &walk, &run).unwrap();
    let dt = f64::from(FIXED_DT);
    for tick in 1..=28 {
        let timing = if tick == 28 {
            Requested
        } else {
            Waiting((27 - tick) as f64 * dt)
        };
        mesh.record_step_motion(true, false, timing);
    }
    mesh.sample_pose(28, 1.).unwrap();
    let pose = mesh.pose_sample().unwrap();
    assert_eq!(pose["walk"]["time_ticks"], 4.);
    assert!(pose["run"]["time_ticks"].is_null());
    close(mesh.positions().unwrap()[0], [4., 2., -3.]);
    for tick in 29..=46 {
        let timing = if tick == 46 {
            Requested
        } else {
            Waiting((45 - tick) as f64 * dt)
        };
        mesh.record_step_motion(true, true, timing);
        if tick == 36 {
            mesh.sample_pose(tick, 0.5).unwrap();
            let mixed = mesh.pose_sample().unwrap();
            assert_eq!(mixed["walk"]["weight"], 0.5);
            assert_eq!(mixed["run"]["weight"], 0.5);
            let phase = |gait: &str| {
                mixed[gait]["time_ticks"].as_f64().unwrap()
                    / mixed[gait]["duration_ticks"].as_f64().unwrap()
            };
            assert!((phase("run") - phase("walk")).abs() < 1e-6);
            assert!(phase("run") > 0.5 && phase("run") < 1.);
            close(mesh.positions().unwrap()[0], [3.5, 2., -3.]);
            let revision = mesh.revision().unwrap();
            mesh.sample_pose(tick, 0.5).unwrap();
            assert_eq!(mesh.revision().unwrap(), revision);
        }
    }
    mesh.sample_pose(46, 1.).unwrap();
    let pose = mesh.pose_sample().unwrap();
    assert_eq!(pose["run"]["weight"], 1.);
    assert_eq!(pose["run"]["time_ticks"], 0.);
    assert!(pose["walk"]["time_ticks"].is_null());
    close(mesh.positions().unwrap()[0], [3., 2., -3.]);
    for tick in 47..=61 {
        mesh.record_step_motion(true, false, Waiting((73 - tick) as f64 * dt));
    }
    mesh.sample_pose(61, 1.).unwrap();
    let pose = mesh.pose_sample().unwrap();
    assert_eq!(pose["walk"]["weight"], 1.);
    assert!(pose["run"]["time_ticks"].is_null());
    close(mesh.positions().unwrap()[0], [4., 2., -3.]);
}

#[test]
fn run_starts_directly_from_idle_and_skips_a_bad_inactive_walk() {
    use native_engine::motion_audio::FootstepTiming::{Requested, Waiting};
    let cache = checked(world_fixture());
    let idle = bytes(&cache, &[step(0, "ty", 2.)]);
    let walk = bytes(
        &cache,
        &[json!({"node":1,"channel":"ty","keys":[[0,0,0,1000000],[8,0,-1000000,0]]})],
    );
    let run = bytes(&cache, &[step(0, "tx", 4.)]);
    let mut mesh = select_for_locomotion(&cache, 3, 0, &idle, &walk, &run).unwrap();
    for _ in 0..14 {
        mesh.record_step_motion(true, true, Waiting(0.05));
    }
    mesh.sample_pose(14, 1.).unwrap();
    assert_eq!(mesh.pose_sample().unwrap()["walk"]["weight"], 0.);
    mesh.record_step_motion(true, true, Requested);
    mesh.sample_pose(15, 1.).unwrap();
    let pose = mesh.pose_sample().unwrap();
    let revision = mesh.revision().unwrap();
    let positions = mesh.positions().unwrap().to_vec();
    assert_eq!(pose["run"]["time_ticks"], 4.);
    assert_eq!(pose["run"]["weight"], 1.);
    mesh.record_step_motion(true, false, Waiting(0.4));
    assert!(
        mesh.sample_pose(16, 1.)
            .unwrap_err()
            .contains("SampleRange")
    );
    assert_eq!(mesh.pose_sample().unwrap(), pose);
    assert_eq!(mesh.revision().unwrap(), revision);
    assert_eq!(mesh.positions().unwrap(), positions);
    mesh.record_step_motion(true, true, Waiting(0.2));
    mesh.sample_pose(17, 1.).unwrap();
    assert_eq!(mesh.pose_sample().unwrap()["run"]["weight"], 1.);
    for _ in 0..15 {
        mesh.record_step_motion(false, false, Waiting(0.1));
    }
    mesh.sample_pose(32, 1.).unwrap();
    let stopped = mesh.pose_sample().unwrap();
    assert_eq!(stopped["run"]["weight"], 0.);
    assert!(stopped["run"]["time_ticks"].is_null());
    assert_eq!(stopped["walk"]["weight"], 0.);
    assert!(stopped["time_ticks"].is_number());
}
