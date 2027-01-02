use super::*;
use serde_json::{Value, json};

fn player(
    cache: &PositionOnlyCharacterCache,
    ordinal: usize,
    playback: &str,
    tracks: &[Value],
) -> CaptureMesh {
    let bytes = serde_json::to_vec(&json!({
        "schema": 1, "generation": crate::character_cpu::hex(cache.generation()),
        "duration_ticks": 8, "playback": playback, "tracks": tracks
    }))
    .unwrap();
    select_for_clip(cache, 3, ordinal, &bytes, None).unwrap()
}

fn peak(node: u8, channel: &str, value: i32) -> Value {
    json!({"node": node, "channel": channel, "keys": [[0,0,0,0],[4,value,0,0],[8,0,0,0]]})
}

// Include the working locals and the published worlds and vertices of both skins.
pub(super) fn bits(mesh: &CaptureMesh) -> Vec<u32> {
    let MeshOutput::Clip(player) = &mesh.output else {
        panic!("missing clip player")
    };
    let frame = player.candidate.instance.frame().unwrap();
    let mut bits = Vec::new();
    for (node, &local) in player.definition.locals[..2].iter().enumerate() {
        let world = frame.pose().world(node).unwrap();
        for matrix in [local, world] {
            bits.extend(matrix.to_cols().map(f32::to_bits));
        }
    }
    for output in &player.candidate.outputs {
        for point in output.positions().unwrap() {
            bits.extend(point.map(f32::to_bits));
        }
    }
    bits
}

#[test]
fn clip_composes_native_channels_in_fixed_order_and_loops_without_drift() {
    let mut data = world_fixture();
    let child = &mut data.nodes[1];
    child.parent = Some(0);
    child.translation_bits = [4_f32, 2., 1.].map(f32::to_bits);
    child.rotation_bits = [1_f32.to_bits(), 0, 0, 0];
    child.scale_bits = [-2_f32, 3., 1.].map(f32::to_bits);
    data.skins[0].weight_bits[..2].copy_from_slice(&[1_f32.to_bits(), 0]);
    let cache = checked(data);
    let mut tracks = [
        peak(1, "rz", -90),
        peak(1, "ty", -3),
        peak(0, "rz", 90),
        peak(1, "rx", 90),
        // Midway from 2 to 6, tx = 1 + (3 - 1) * 4 / 8 = 2.
        json!({"node":1, "channel":"tx", "keys":[[0,0,0,0],[2,1,0,3],[6,1,1,0],[8,0,0,0]]}),
        peak(1, "ry", 30),
        peak(1, "tz", 4),
    ];
    let mut mesh = player(&cache, 0, "loop", &tracks);
    tracks.reverse();
    let mut reversed = player(&cache, 1, "loop", &tracks);
    mesh.sample_pose(0, 0.).unwrap();
    reversed.sample_pose(0, 0.).unwrap();
    let rest = bits(&mesh);
    close(mesh.positions().unwrap()[0], [2., -4., 2.]);
    let start = mesh.revision().unwrap();
    mesh.sample_pose(4, 1.).unwrap();
    reversed.sample_pose(4, 1.).unwrap();
    let posed = bits(&mesh);
    assert_eq!(bits(&reversed), posed);
    // S then Rx maps [1,2,-3] to [-2,3,6]. Ry then Rz gives [3,r-3,1+3r].
    // Authored Rx(180), T=[6,-1,3], then parent Rz(90) complete the chain.
    let r = 3_f64.sqrt();
    close(mesh.positions().unwrap()[0], [r - 2., 9., 2. - 3. * r]);
    // The second skin blends 1/4 child with 3/4 parent at [-2,1,-3].
    close(
        reversed.positions().unwrap()[0],
        [r / 4. - 2., 3., -1.75 - 0.75 * r],
    );
    let report = mesh.pose_sample().unwrap();
    let channels = report["tracks"].as_array().unwrap();
    assert_eq!(channels.len(), 7);
    assert!(
        channels
            .iter()
            .any(|t| t["node"] == 1 && t["channel"] == "tx" && t["value"] == 2.)
    );
    assert_eq!(report["evaluated_skins"], 2);

    for cycle in 1..=32 {
        mesh.sample_pose(cycle * 8, 1.).unwrap();
        assert_eq!(bits(&mesh), rest);
        mesh.sample_pose(cycle * 8 + 4, 1.).unwrap();
        assert_eq!(bits(&mesh), posed);
        assert_eq!(mesh.revision().unwrap(), start + cycle * 2 + 1);
    }
    mesh.sample_pose(33 * 8 + 3, 0.5).unwrap();
    let partial = bits(&mesh);
    // u64::MAX - 4 is congruent to 3 modulo 8, still at half a tick.
    mesh.sample_pose(u64::MAX - 4, 0.5).unwrap();
    assert_eq!(mesh.pose_sample().unwrap()["time_ticks"], 2.5);
    assert_eq!(bits(&mesh), partial);
}

#[test]
fn once_samples_nonzero_start_per_tick_slopes_and_the_held_endpoint() {
    let track = json!({"node":0, "channel":"ty", "keys":[[0,1,0,2],[4,5,-1,0],[8,-3,0,0]]});
    let mut mesh = player(&checked(world_fixture()), 0, "once", &[track]);
    // Vertex 1 belongs entirely to node 0. For s=t/4 the first segment
    // adds 1 + 8s - 4s^3 to its authored Y coordinate of 0.5.
    for (tick, alpha, time, y) in [
        (0, 0., 0., 1.5),
        (3, 0.5, 2.5, 5.5234375),
        (8, 1., 8., -2.5),
    ] {
        mesh.sample_pose(tick, alpha).unwrap();
        close(mesh.positions().unwrap()[1], [-1., y, 0.]);
        let report = mesh.pose_sample().unwrap();
        assert_eq!(report["time_ticks"], time);
        assert_eq!(report["completed_ticks"], tick);
        assert_eq!(report["alpha"], alpha);
        assert_eq!(report["tracks"][0]["value"], y - 0.5);
    }
    let last = bits(&mesh);
    let revision = mesh.revision().unwrap();
    let reused = mesh.pose_sample().unwrap()["reused_samples"]
        .as_u64()
        .unwrap();
    mesh.sample_pose(u64::MAX, 0.5).unwrap();
    assert_eq!(mesh.revision().unwrap(), revision);
    assert_eq!(bits(&mesh), last);
    let report = mesh.pose_sample().unwrap();
    assert_eq!(report["time_ticks"], 8.);
    assert_eq!(report["reused_samples"], reused + 1);
}

#[test]
fn failed_clip_sample_preserves_all_channels_both_skins_and_time_until_recovery() {
    let mut data = world_fixture();
    data.nodes[1].parent = Some(0);
    // The last vertex of the unselected mesh fits at 0 and 90 degrees.
    // At 45 degrees its Y is about 2.6e38 * sqrt(2), above f32::MAX.
    let other = &mut data.skins[1];
    other.bind_rows_bits[0][0] = 1e33_f32.to_bits();
    other.bind_rows_bits[0][4] = 1e33_f32.to_bits();
    other.positions_bits[2] = [2.6e5_f32, 0., 0.].map(f32::to_bits);
    other.weight_bits[8..].copy_from_slice(&[1_f32.to_bits(), 0, 0, 0]);
    let tracks = [peak(1, "tx", -4), peak(0, "ty", 4), peak(1, "rz", 90)];
    let mut mesh = player(&checked(data), 0, "once", &tracks);
    mesh.sample_pose(0, 0.).unwrap();
    let rest = bits(&mesh);
    mesh.sample_pose(4, 1.).unwrap();
    close(mesh.positions().unwrap()[0], [-0.75, 5.75, -3.]);
    let published = bits(&mesh);
    let report = mesh.pose_sample().unwrap();
    let revision = mesh.revision().unwrap();
    for _ in 0..2 {
        let err = mesh.sample_pose(6, 1.).unwrap_err();
        assert!(
            err.contains("deformation skin 1") && err.contains("VertexFailure(2)"),
            "{err}"
        );
        assert_eq!(mesh.revision().unwrap(), revision);
        assert_eq!(bits(&mesh), published);
        assert_eq!(mesh.pose_sample().unwrap(), report);
    }
    mesh.sample_pose(8, 1.).unwrap();
    assert_eq!(mesh.revision().unwrap(), revision + 1);
    assert_eq!(bits(&mesh), rest);
    assert_eq!(mesh.pose_sample().unwrap()["time_ticks"], 8.);
}
