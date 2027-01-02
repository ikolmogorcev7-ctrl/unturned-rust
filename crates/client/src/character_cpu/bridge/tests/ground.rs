use super::*;
#[path = "../shared/tests.rs"]
mod sharing;
use serde_json::{Value, json};

pub(super) fn cycle(cache: &PositionOnlyCharacterCache, tracks: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema":1,"generation":crate::character_cpu::hex(cache.generation()),
        "duration_ticks":8,"playback":"loop","tracks":tracks
    }))
    .unwrap()
}

fn cycles(cache: &PositionOnlyCharacterCache) -> [Vec<u8>; 7] {
    [1, 2, 3, 4, 5, 6, 7].map(|x| {
        cycle(
            cache,
            json!([{"node":0,"channel":"tx","keys":[[0,x,0,0],[8,x,0,0]]}]),
        )
    })
}

#[test]
fn configured_initial_pose_can_be_last_and_uses_actual_bank_length() {
    let cache = checked(world_fixture());
    let cycles = cycles(&cache);
    let clips = &cycles[..3];
    let mesh = select_cycles(&cache, 3, 0, clips, 2).unwrap();
    close(mesh.positions().unwrap()[1], [2., 0.5, 0.]);
    let pose = mesh.pose_sample().unwrap();
    assert_eq!(pose["weights"], json!([0., 0., 1.]));
    assert_eq!(pose["time_ticks"], json!([null, null, 0.]));
    assert!(select_cycles(&cache, 3, 0, clips, 3).is_err());
    let mut full = vec![cycles[0].clone(); crate::animation_set::MAX_CYCLES];
    let last = full.len() - 1;
    full[last] = cycles[1].clone();
    let mut mesh = select_cycles(&cache, 3, 0, &full, last).unwrap();
    close(mesh.positions().unwrap()[1], [1., 0.5, 0.]);
    let weights = [1. / 32.; crate::animation_set::MAX_CYCLES];
    mesh.sample_ground(1, 1., weights).unwrap();
    close(mesh.positions().unwrap()[1], [1. / 32., 0.5, 0.]);
    full.push(cycles[1].clone());
    assert!(select_cycles(&cache, 3, 0, &full, 0).is_err());
}

#[test]
fn starts_in_stand_and_switches_all_seven_slots_at_the_same_time() {
    let cache = checked(world_fixture());
    let mut mesh = select_for_ground(&cache, 3, 0, &cycles(&cache)).unwrap();
    close(mesh.positions().unwrap()[1], [0., 0.5, 0.]);
    assert_eq!(mesh.pose_sample().unwrap()["time_ticks"][0], 0.);
    for slot in [1, 2, 3, 4, 5, 6, 0] {
        let mut weights = [0.; 7];
        weights[slot] = 1.;
        mesh.sample_ground(11, 0.5, weights).unwrap();
        close(mesh.positions().unwrap()[1], [slot as f64, 0.5, 0.]);
        let pose = mesh.pose_sample().unwrap();
        assert_eq!(pose["weights"], json!(weights));
        let mut times = [None; 7];
        times[slot] = Some(2.5);
        assert_eq!(pose["time_ticks"], json!(times));
    }
}

#[test]
fn absent_joints_and_channels_contribute_rest_on_both_skins() {
    let cache = checked(world_fixture());
    let mut clips = cycles(&cache);
    clips[0] = cycle(
        &cache,
        json!([{"node":0,"channel":"ty","keys":[[0,2,0,0],[8,2,0,0]]}]),
    );
    clips[4] = cycle(
        &cache,
        json!([{"node":1,"channel":"tz","keys":[[0,0,0,0],[4,8,0,0],[8,0,0,0]]}]),
    );
    let weights = [0.25, 0., 0., 0., 0.5, 0.25, 0.];
    // At tick 12 node 0 moves by (1.5, 0.5, 0), node 1 by (0, 0, 4).
    // Vertex 1 has 0% influence from node 1 on skin 0 and 25% on skin 1.
    for (ordinal, expected) in [[0.5, 1., 0.], [0.125, 0.875, 1.]].into_iter().enumerate() {
        let mut mesh = select_for_ground(&cache, 3, ordinal, &clips).unwrap();
        mesh.sample_ground(12, 1., weights).unwrap();
        close(mesh.positions().unwrap()[0], [2.125, 2.375, -2.]);
        close(mesh.positions().unwrap()[1], expected);
        let pose = mesh.pose_sample().unwrap();
        assert_eq!(pose["weights"], json!(weights));
        assert_eq!(
            pose["time_ticks"],
            json!([4., null, null, null, 4., 4., null])
        );
        mesh.sample_ground(16, 1., weights).unwrap();
        close(mesh.positions().unwrap()[0], [2.125, 2.375, -3.]);
    }
}

#[test]
fn failed_last_channel_preserves_published_pose_until_recovery() {
    let cache = checked(world_fixture());
    let mut clips = cycles(&cache);
    clips[6] = cycle(
        &cache,
        json!([
            {"node":0,"channel":"tx","keys":[[0,9,0,0],[8,9,0,0]]},
            {"node":1,"channel":"ty","keys":[[0,0,0,1000000],[8,0,-1000000,0]]}
        ]),
    );
    for ordinal in 0..2 {
        let mut mesh = select_for_ground(&cache, 3, ordinal, &clips).unwrap();
        mesh.sample_ground(4, 1., [0., 1., 0., 0., 0., 0., 0.])
            .unwrap();
        let before = mesh.pose_sample().unwrap();
        let points = mesh.positions().unwrap().to_vec();
        let revision = mesh.revision().unwrap();
        let mix = [0., 0., 0., 0., 0., 0.5, 0.5];
        assert!(
            mesh.sample_ground(4, 1., mix)
                .unwrap_err()
                .contains("SampleRange")
        );
        assert_eq!(mesh.pose_sample().unwrap(), before);
        assert_eq!(mesh.positions().unwrap(), points);
        assert_eq!(mesh.revision().unwrap(), revision);
        mesh.sample_ground(8, 1., mix).unwrap();
        close(mesh.positions().unwrap()[0], [6.625, 2., -3.]);
    }
}

#[test]
fn even_initially_inactive_cycles_require_loop_and_matching_generation() {
    let cache = checked(world_fixture());
    for (field, value) in [
        ("playback", json!("once")),
        ("generation", json!("0".repeat(64))),
    ] {
        let mut clips = cycles(&cache);
        let mut last: Value = serde_json::from_slice(&clips[6]).unwrap();
        last[field] = value;
        clips[6] = serde_json::to_vec(&last).unwrap();
        assert!(select_for_ground(&cache, 3, 0, &clips).is_err());
    }
}

#[test]
fn rejects_partial_or_invalid_weights_before_advancing() {
    let cache = checked(world_fixture());
    let mut mesh = select_for_ground(&cache, 3, 0, &cycles(&cache)).unwrap();
    let before = mesh.pose_sample();
    for weight in [0., 0.5, 1.01, -1., f32::NAN] {
        assert!(
            mesh.sample_ground(17, 0.5, [weight, 0., 0., 0., 0., 0., 0.])
                .is_err()
        );
    }
    assert_eq!(mesh.pose_sample(), before);
}

pub(super) fn once_clip(cache: &PositionOnlyCharacterCache, tracks: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema":1,"generation":crate::character_cpu::hex(cache.generation()),
        "duration_ticks":8,"playback":"once","tracks":tracks
    }))
    .unwrap()
}

pub(super) fn ground_player(
    mesh: &mut CaptureMesh,
) -> &mut crate::character_cpu::bridge::clip::ground::Player {
    let MeshOutput::Ground(player) = &mut mesh.output else {
        panic!("expected a ground player")
    };
    player
}

#[test]
fn replacing_a_gesture_restores_the_current_phase_and_respects_both_masks() {
    let cache = checked(world_fixture());
    let mut clips = cycles(&cache);
    clips[1] = cycle(
        &cache,
        json!([
            {"node":0,"channel":"tx","keys":[[0,0,0,0],[4,8,0,0],[8,0,0,0]]},
            {"node":1,"channel":"ty","keys":[[0,1,0,0],[8,1,0,0]]}
        ]),
    );
    let wave = once_clip(
        &cache,
        json!([
            {"node":0,"channel":"tx","keys":[[0,10,0,0],[8,10,0,0]]},
            {"node":1,"channel":"ty","keys":[[0,99,0,0],[8,99,0,0]]}
        ]),
    );
    let salute = once_clip(
        &cache,
        json!([
            {"node":1,"channel":"ty","keys":[[0,5,0,0],[8,9,0,0]]}
        ]),
    );
    let walk = [0., 1., 0., 0., 0., 0., 0.];
    for ordinal in 0..2 {
        let mut mesh = select_for_ground(&cache, 3, ordinal, &clips).unwrap();
        let durations = ground_player(&mut mesh)
            .bind_gestures(
                &cache,
                &[&wave, &salute],
                &[&[true, false, false, false], &[true, true, false, false]],
            )
            .unwrap();
        assert_eq!(durations, [8, 8]);

        // Vertex zero is 75% node zero and 25% node one on both skins.
        // The first gesture contains a 99-unit channel excluded by its mask.
        ground_player(&mut mesh)
            .sample_layered(9, 1., &walk, Some((0, 3, 0.5)))
            .unwrap();
        close(mesh.positions().unwrap()[0], [8.5, 2.25, -3.]);
        assert_eq!(
            mesh.pose_sample().unwrap()["gesture"],
            json!({"slot":0,"time_ticks":2.5})
        );

        // The replacement includes node zero in the mask but has no curve for it.
        // Walk t=2 contributes tx=4 even though the gesture just started.
        ground_player(&mut mesh)
            .sample_layered(10, 1., &walk, Some((1, 0, 0.)))
            .unwrap();
        close(mesh.positions().unwrap()[0], [4., 3.25, -3.]);
        let report = mesh.pose_sample().unwrap();
        assert_eq!(report["time_ticks"][1], 2.);
        assert_eq!(report["gesture"], json!({"slot":1,"time_ticks":0.}));

        ground_player(&mut mesh)
            .sample_layered(18, 1., &walk, Some((1, 8, 1.)))
            .unwrap();
        close(mesh.positions().unwrap()[0], [4., 4.25, -3.]);
        mesh.sample_ground(20, 1., walk).unwrap();
        close(mesh.positions().unwrap()[0], [7., 2.25, -3.]);
        assert!(mesh.pose_sample().unwrap().get("gesture").is_none());
    }
}

#[test]
fn bad_gesture_binding_or_sample_preserves_the_installed_pair_and_published_pose() {
    let cache = checked(world_fixture());
    let clips = cycles(&cache);
    let mut mesh = select_for_ground(&cache, 3, 0, &clips).unwrap();
    let good = once_clip(
        &cache,
        json!([
            {"node":0,"channel":"tx","keys":[[0,5,0,0],[8,5,0,0]]}
        ]),
    );
    let bad = once_clip(
        &cache,
        json!([
            {"node":0,"channel":"tx","keys":[[0,0,0,1000000],[8,0,-1000000,0]]}
        ]),
    );
    let outside = once_clip(
        &cache,
        json!([
            {"node":1,"channel":"ty","keys":[[0,3,0,0],[8,3,0,0]]}
        ]),
    );
    let mask: &[bool] = &[true, false, false, false];
    let other: &[bool] = &[false, true, false, false];
    let walk = [0., 1., 0., 0., 0., 0., 0.];
    let player = ground_player(&mut mesh);
    assert!(
        player
            .sample_layered(4, 1., &walk, Some((0, 0, 0.)))
            .is_err()
    );
    player
        .bind_gestures(&cache, &[&good, &bad], &[mask, mask])
        .unwrap();
    player
        .sample_layered(4, 1., &walk, Some((0, 0, 0.)))
        .unwrap();
    let before = mesh.pose_sample().unwrap();
    let points = mesh.positions().unwrap().to_vec();
    let revision = mesh.revision().unwrap();
    for (second, selection) in [
        (&clips[0], mask),
        (&good, &mask[..3]),
        (&good, other),
        (&outside, other),
    ] {
        assert!(
            ground_player(&mut mesh)
                .bind_gestures(&cache, &[&bad, second], &[mask, selection],)
                .is_err()
        );
    }
    for request in [(2, 0, 0.), (0, 0, f32::NAN), (0, 9, 0.25), (1, 4, 1.)] {
        assert!(
            ground_player(&mut mesh)
                .sample_layered(5, 1., &walk, Some(request))
                .is_err()
        );
        assert_eq!(mesh.revision().unwrap(), revision);
        assert_eq!(mesh.positions().unwrap(), points);
        assert_eq!(mesh.pose_sample().unwrap(), before);
    }
    ground_player(&mut mesh)
        .sample_layered(6, 1., &walk, Some((0, 4, 1.)))
        .unwrap();
    assert_eq!(mesh.positions().unwrap(), points);
    assert_eq!(mesh.pose_sample().unwrap()["gesture"]["time_ticks"], 4.);
}

fn climb_cycles(cache: &PositionOnlyCharacterCache) -> Vec<Vec<u8>> {
    let mut clips = Vec::from(cycles(cache));
    clips.push(cycle(
        cache,
        json!([{"node":0,"channel":"tx","keys":[[0,9,0,0],[8,9,0,0]]}]),
    ));
    clips.push(cycle(
        cache,
        json!([
            {"node":0,"channel":"tx","keys":[[0,0,0,0],[4,8,0,0],[8,0,0,0]]},
            {"node":1,"channel":"ty","keys":[[0,4,0,0],[8,4,0,0]]}
        ]),
    ));
    clips
}

#[test]
fn climb_pair_blends_all_nine_slots_and_keeps_gestures_masked() {
    let cache = checked(world_fixture());
    let clips = climb_cycles(&cache);
    let wave = once_clip(
        &cache,
        json!([{"node":0,"channel":"tx","keys":[[0,2,0,0],[8,2,0,0]]}]),
    );
    let mask: &[bool] = &[true, false, false, false];
    let mut idle = [0.; 9];
    idle[7] = 1.;
    let mut moving = [0.; 9];
    moving[8] = 1.;
    for ordinal in 0..2 {
        let mut mesh = select_for_ground(&cache, 3, ordinal, &clips).unwrap();
        let initial = mesh.pose_sample().unwrap();
        assert_eq!(
            initial["weights"],
            json!([1., 0., 0., 0., 0., 0., 0., 0., 0.])
        );
        assert_eq!(
            initial["duration_ticks"],
            serde_json::to_value([8; 9]).unwrap()
        );
        assert_eq!(initial["binding_buffer_bytes"].as_array().unwrap().len(), 9);
        mesh.sample_ground(10, 1., idle).unwrap();
        close(mesh.positions().unwrap()[0], [7.75, 2., -3.]);
        mesh.sample_ground(10, 1., moving).unwrap();
        close(mesh.positions().unwrap()[0], [4., 3., -3.]);

        // At phase 2 the nine clips contribute 4.3125 units to node zero
        // and 0.25 to node one. Vertex zero uses a 75:25 split.
        let mut mix = [0.125; 9];
        mix[7..].fill(0.0625);
        mesh.sample_ground(10, 1., mix).unwrap();
        close(mesh.positions().unwrap()[0], [4.234375, 2.0625, -3.]);
        let report = mesh.pose_sample().unwrap();
        assert_eq!(report["weights"], json!(mix));
        assert_eq!(report["time_ticks"], serde_json::to_value([2.; 9]).unwrap());

        // The gesture replaces node zero. Node one exists only in Move_Climb.
        ground_player(&mut mesh)
            .bind_gestures(&cache, &[&wave, &wave], &[mask, mask])
            .unwrap();
        mesh.sample_gesture(11, 1., moving, (0, 1, 1.)).unwrap();
        close(mesh.positions().unwrap()[0], [2.5, 3., -3.]);
        mesh.sample_ground(12, 1., moving).unwrap();
        close(mesh.positions().unwrap()[0], [7., 3., -3.]);
        assert!(mesh.pose_sample().unwrap().get("gesture").is_none());
    }
}

#[test]
fn rejects_partial_climb_sets_wrong_weight_width_and_non_looping_last_clip() {
    let cache = checked(world_fixture());
    let mut clips = climb_cycles(&cache);
    clips.push(clips[0].clone());
    for len in [0, 6, 8, 10] {
        assert!(select_for_ground(&cache, 3, 0, &clips[..len]).is_err());
    }
    let mut seven = select_for_ground(&cache, 3, 0, &clips[..7]).unwrap();
    let mut nine = select_for_ground(&cache, 3, 0, &clips[..9]).unwrap();
    let before = nine.pose_sample();
    let mut wrong_width = [0.; 9];
    wrong_width[0] = 1.;
    assert!(seven.sample_ground(1, 1., wrong_width).is_err());
    assert_eq!(
        seven.pose_sample().unwrap()["weights"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert!(
        nine.sample_ground(1, 1., [1., 0., 0., 0., 0., 0., 0.])
            .is_err()
    );
    wrong_width[8] = f32::NAN;
    assert!(nine.sample_ground(1, 1., wrong_width).is_err());
    assert_eq!(nine.pose_sample(), before);
    clips[8] = once_clip(
        &cache,
        json!([{"node":0,"channel":"tx","keys":[[0,1,0,0],[8,1,0,0]]}]),
    );
    assert!(select_for_ground(&cache, 3, 0, &clips[..9]).is_err());
}

#[test]
fn failed_climb_sample_keeps_both_skins_and_all_reported_times() {
    let cache = checked(world_fixture());
    let mut clips = climb_cycles(&cache);
    clips[8] = cycle(
        &cache,
        json!([{"node":1,"channel":"ty","keys":[[0,0,0,1000000],[8,0,-1000000,0]]}]),
    );
    let mut moving = [0.; 9];
    moving[8] = 1.;
    for ordinal in 0..2 {
        let mut mesh = select_for_ground(&cache, 3, ordinal, &clips).unwrap();
        let before = mesh.pose_sample();
        let points = mesh.positions().unwrap().to_vec();
        let revision = mesh.revision().unwrap();
        assert!(
            mesh.sample_ground(4, 1., moving)
                .unwrap_err()
                .contains("SampleRange")
        );
        assert_eq!(mesh.pose_sample(), before);
        assert_eq!(mesh.revision().unwrap(), revision);
        assert_eq!(mesh.positions().unwrap(), points);
        mesh.sample_ground(8, 1., moving).unwrap();
        close(mesh.positions().unwrap()[0], [1., 2., -3.]);
    }
}

#[test]
fn the_pose_player_accepts_a_third_masked_gesture() {
    let cache = checked(world_fixture());
    let mut mesh = select_for_ground(&cache, 3, 0, &cycles(&cache)).unwrap();
    let clip = once_clip(
        &cache,
        json!([{"node":0,"channel":"tx","keys":[[0,5,0,0],[8,5,0,0]]}]),
    );
    let mask: &[bool] = &[true, false, false, false];
    let durations = ground_player(&mut mesh)
        .bind_gestures(&cache, &[clip.as_slice(); 3], &[mask; 3])
        .unwrap();
    assert_eq!(durations, [8; 3]);
    mesh.sample_gesture(4, 1., [1., 0., 0., 0., 0., 0., 0.], (2, 3, 1.))
        .unwrap();
    assert_eq!(mesh.pose_sample().unwrap()["gesture"]["slot"], 2);
}

#[test]
fn masked_loop_fades_in_once_then_preserves_the_base_phase_on_exit() {
    let cache = checked(world_fixture());
    let clips = cycles(&cache);
    let weights = [1., 0., 0., 0., 0., 0., 0.];
    let mask = &[true, false, false, false][..];
    for ordinal in 0..2 {
        let mut mesh = select_for_ground(&cache, 3, ordinal, &clips).unwrap();
        let bind = ground_player(&mut mesh);
        assert!(
            bind.bind_bank(&cache, &[&clips[5]], &[mask], &[None])
                .is_err()
        );
        bind.bind_bank(&cache, &[&clips[5]], &[mask], &[Some(4)])
            .unwrap();
        let mut x = |t: Option<u64>| {
            let pose = t.map(|tick| (0, tick, 1.));
            ground_player(&mut mesh)
                .sample_layered(100, 1., &weights, pose)
                .unwrap();
            mesh.positions().unwrap()[0][0]
        };
        let start = x(Some(0));
        let end = x(Some(4));
        assert!((end - start).abs() > 1.);
        assert!((x(Some(2)) - (start + end) * 0.5).abs() < 0.00001);
        assert_eq!(x(Some(8000)), end);
        assert_eq!(x(None), start);
    }
}

#[test]
fn lean_binds_once_and_does_not_accumulate_in_the_published_pose() {
    let cache = checked(world_fixture());
    let mut mesh = select_cycles(&cache, 3, 0, &cycles(&cache), 0).unwrap();
    let weights = [1., 0., 0., 0., 0., 0., 0.];
    let neutral = mesh.joint_in_mesh(0).unwrap().to_cols();
    assert!(mesh.bind_lean(usize::MAX).is_err());
    mesh.bind_lean(0).unwrap();
    mesh.set_look(None, 0.3);
    mesh.sample_ground(0, 0., weights).unwrap();
    let tilted = mesh.joint_in_mesh(0).unwrap().to_cols();
    assert_ne!(tilted, neutral);
    mesh.sample_ground(0, 0., weights).unwrap();
    assert_eq!(mesh.joint_in_mesh(0).unwrap().to_cols(), tilted);
    mesh.set_look(None, 0.);
    mesh.sample_ground(0, 0., weights).unwrap();
    assert_eq!(mesh.joint_in_mesh(0).unwrap().to_cols(), neutral);
}
