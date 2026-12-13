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
