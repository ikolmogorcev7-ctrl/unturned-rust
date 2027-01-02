use super::{CacheInput, CaptureMesh, MeshOutput, close, moving, world_fixture};
use serde_json::json;
use std::array::from_fn;

fn chain() -> CacheInput {
    let mut data = world_fixture();
    // Root 3 -> parent 0 -> child 1. Undo the child's Y offset in its
    // inverse bind so the two palette entries coincide at rest.
    data.nodes[1].parent = Some(0);
    data.nodes[1].translation_bits[1] = 1_f32.to_bits();
    for skin in &mut data.skins {
        skin.bind_rows_bits[0][7] = (-1_f32).to_bits();
    }
    data
}

#[derive(Debug, PartialEq)]
struct PoseBits {
    locals: [[u32; 16]; 2],
    worlds: [[u32; 16]; 2],
    positions: [Vec<[u32; 3]>; 2],
}

fn bits(mesh: &CaptureMesh) -> PoseBits {
    let MeshOutput::Moving(swing) = &mesh.output else {
        panic!("missing runtime")
    };
    let frame = swing.candidate.instance.frame().unwrap();
    PoseBits {
        locals: from_fn(|i| swing.definition.locals[i].to_cols().map(f32::to_bits)),
        worlds: from_fn(|i| frame.pose().world(i).unwrap().to_cols().map(f32::to_bits)),
        positions: from_fn(|i| {
            swing.candidate.outputs[i]
                .positions()
                .unwrap()
                .iter()
                .map(|p| p.map(f32::to_bits))
                .collect()
        }),
    }
}

#[test]
fn linked_rotations_follow_the_hierarchy_in_either_track_order() {
    let mut child_first = moving(chain(), 0, "1,x,90,4/0,z,90,4");
    let mut parent_first = moving(chain(), 1, "0,z,90,4/1,x,90,4");
    let rest = bits(&child_first);
    for mesh in [&mut child_first, &mut parent_first] {
        mesh.sample_pose(4, 1.).unwrap();
        assert_eq!(mesh.revision().unwrap(), 2);
        // Native [1,2,-3] rotates about (0,1,0) to [1,4,1], then
        // Rz gives [-4,1,1]. Blend 1/4 of that with 3/4 of [-2,1,-3].
        close(mesh.positions().unwrap()[0], [-2.5, 1., -2.]);
    }
    // Vertex 1 is entirely on the parent in skin 0, 1/4 on the child in skin 1.
    close(child_first.positions().unwrap()[1], [-0.5, -1., 0.]);
    close(parent_first.positions().unwrap()[1], [-0.625, -1., -0.125]);
    assert_eq!(bits(&child_first), bits(&parent_first));
    for mesh in [&mut child_first, &mut parent_first] {
        mesh.sample_pose(8, 1.).unwrap();
        assert_eq!(mesh.revision().unwrap(), 3);
        assert_eq!(bits(mesh), rest);
    }
}

#[test]
fn only_the_second_angle_changes_then_identical_samples_reuse_the_pair() {
    let mut mesh = moving(chain(), 0, "0,z,90,2/1,x,90,8");
    // At both ticks the parent is at +90. The child is 1/4 then 3/4
    // of the way to its peak in time, with smoothstep interpolation.
    for (tick, angle, revision) in [(2, 14.0625_f64, 2), (6, 75.9375, 3)] {
        mesh.sample_pose(tick, 1.).unwrap();
        assert_eq!(mesh.revision().unwrap(), revision);
        let (s, c) = angle.to_radians().sin_cos();
        let x = -1.75 - (c + 3. * s) / 4.;
        let z = -2.25 + (s - 3. * c) / 4.;
        close(mesh.positions().unwrap()[0], [x, 1., z]);
        let report = mesh.pose_sample().unwrap();
        let tracks = report["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(), 2);
        assert!(tracks.contains(&json!({
            "node": 0, "axis": "z", "angle_degrees": 90., "peak_degrees": 90., "peak_ticks": 2
        })));
        assert!(tracks.contains(&json!({
            "node": 1, "axis": "x", "angle_degrees": angle, "peak_degrees": 90., "peak_ticks": 8
        })));
        assert_eq!(report["evaluated_skins"], 2);
        assert_eq!(report["reused_samples"], 0);
    }
    let published = bits(&mesh);
    for (tick, alpha, reused) in [(6, 1., 1), (7, 0., 2)] {
        mesh.sample_pose(tick, alpha).unwrap();
        assert_eq!(mesh.revision().unwrap(), 3);
        assert_eq!(bits(&mesh), published);
        let report = mesh.pose_sample().unwrap();
        assert_eq!(report["completed_ticks"], tick);
        assert_eq!(report["alpha"], alpha);
        assert_eq!(report["reused_samples"], reused);
    }
}

#[test]
fn late_vertex_failure_rolls_back_both_moving_locals_and_the_published_pose() {
    let mut data = chain();
    let other = &mut data.skins[1];
    // In child bind space the last point is approximately (a,a,0), a=3e38.
    // Both endpoints fit. At Rx=Rz=45 degrees Y = a*(1/sqrt(2)+1/2)
    // exceeds f32::MAX. No other vertex uses this large input.
    other.bind_rows_bits[0][0] = 1e33_f32.to_bits();
    other.bind_rows_bits[0][4] = 1e33_f32.to_bits();
    other.positions_bits[2] = [3e5_f32, 0., 0.].map(f32::to_bits);
    other.weight_bits[8..].copy_from_slice(&[1_f32.to_bits(), 0, 0, 0]);
    let mut mesh = moving(data, 0, "1,x,90,2/0,z,90,2");
    let rest = bits(&mesh);
    mesh.sample_pose(2, 1.).unwrap();
    close(mesh.positions().unwrap()[0], [-2.5, 1., -2.]);
    let peak = bits(&mesh);
    let report = mesh.pose_sample().unwrap();
    for _ in 0..2 {
        let err = mesh.sample_pose(3, 1.).unwrap_err();
        assert!(
            err.contains("deformation skin 1") && err.contains("VertexFailure(2)"),
            "{err}"
        );
        assert_eq!(mesh.revision().unwrap(), 2);
        assert_eq!(bits(&mesh), peak);
        assert_eq!(mesh.pose_sample().unwrap(), report);
    }
    mesh.sample_pose(4, 1.).unwrap();
    assert_eq!(mesh.revision().unwrap(), 3);
    assert_eq!(bits(&mesh), rest);
    assert_eq!(mesh.pose_sample().unwrap()["completed_ticks"], 4);
}

#[test]
fn both_tracks_share_fractional_time_even_after_many_cycles() {
    let mut mesh = moving(chain(), 0, "0,z,90,4/1,x,-30,8");
    // 2^64 is a multiple of the common 16-tick cycle. Sampling the
    // preceding interval at 0.5 lands 1.5 ticks before the return to rest.
    mesh.sample_pose(u64::MAX, 0.5).unwrap();
    let before = bits(&mesh);
    let sample = mesh.pose_sample().unwrap();
    assert_eq!(sample["tracks"][0]["angle_degrees"], 28.4765625);
    assert_eq!(sample["tracks"][1]["angle_degrees"], -2.7685546875);
    assert_eq!(sample["curve_key_logical_bytes"], 96);
    assert!(sample.get("node").is_none());
    assert!(mesh.sample_pose(3, f32::NAN).is_err());
    assert_eq!(mesh.pose_sample().unwrap(), sample);
    mesh.sample_pose(15, 0.5).unwrap();
    assert_eq!(mesh.revision().unwrap(), 2);
    assert_eq!(bits(&mesh), before);
    let single = moving(chain(), 0, "1,x,-30,8").pose_sample().unwrap();
    assert!(single.get("tracks").is_none());
    assert_eq!(single["node"], 1);
    assert_eq!(single["curve_key_logical_bytes"], 48);
}
