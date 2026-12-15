use super::*;
use serde_json::{Value, json};

fn cycle(cache: &PositionOnlyCharacterCache, tracks: Value) -> Vec<u8> {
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
