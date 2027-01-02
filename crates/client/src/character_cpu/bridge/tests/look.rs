use super::ground::{cycle, ground_player, once_clip};
use super::*;
use crate::look_pose::{LookJoints, LookState};
use glam::{Mat4, Quat, Vec3};
use native_engine::PlayerStance;
use serde_json::json;

const BINDING: LookJoints = LookJoints {
    spine: 4,
    skull: 5,
    left_shoulder: 6,
    right_shoulder: 7,
    spine_hook: 8,
};

fn character(parent_scale: [f32; 3]) -> PositionOnlyCharacterCache {
    let mut data = world_fixture();
    data.nodes[2].scale_bits = parent_scale.map(f32::to_bits);
    for id in 4..=8 {
        let mut node = data.nodes[0].clone();
        node.transform.path_id = id + 50;
        node.owner.path_id = id + 60;
        node.parent = Some(if id == 4 { 2 } else { 4 });
        if id == 4 {
            node.rotation_bits = Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2)
                .to_array()
                .map(f32::to_bits);
        }
        if id == 6 {
            node.translation_bits = [0.2_f32, 0., 0.].map(f32::to_bits);
        }
        data.nodes.push(node);
    }
    for skin in &mut data.skins {
        skin.palette_nodes = vec![4, 5];
    }
    checked(data)
}

fn player(cache: &PositionOnlyCharacterCache, skin: usize) -> CaptureMesh {
    // The head is sampled first, and the attachment has no channel.
    let clip = cycle(
        cache,
        json!([
            {"node":5,"channel":"tx","keys":[[0,0,0,0],[8,0,0,0]]},
            {"node":4,"channel":"tx","keys":[[0,0,0,0],[8,0,0,0]]}
        ]),
    );
    select_cycles(cache, 3, skin, &[clip], 0).unwrap()
}

fn pose(stance: PlayerStance, pitch: f32) -> Option<LookState> {
    Some(LookState::update(None, stance, pitch.to_radians(), 0., 1. / 60.).unwrap())
}

fn joint(m: &CaptureMesh, i: usize) -> Mat4 {
    Mat4::from_cols_array(&m.joint_in_mesh(i).unwrap().to_cols())
}

#[test]
fn head_and_body_follow_half_angles_on_both_skins_and_release_exactly() {
    let cache = character([1.; 3]);
    for skin in 0..2 {
        let mut mesh = player(&cache, skin);
        mesh.bind_look(&cache, BINDING).unwrap();
        let base = mesh.positions().unwrap().to_vec();
        let feet = joint(&mesh, 2);
        for angle in [30_f32, -30., 89., -89.] {
            mesh.set_look(pose(PlayerStance::Stand, angle), 0.);
            mesh.sample_ground(16, 1., [1.]).unwrap();
            let forward = |node| joint(&mesh, node).transform_vector3(Vec3::NEG_Z);
            assert!((forward(4).y - (angle * 0.5).to_radians().sin()).abs() < 2e-6);
            assert!((forward(5).y - angle.to_radians().sin()).abs() < 2e-6);
            assert_ne!(base, mesh.positions().unwrap());
            assert_eq!(feet, joint(&mesh, 2));
            let revision = mesh.revision().unwrap();
            mesh.sample_ground(16, 1., [1.]).unwrap();
            assert_eq!(revision, mesh.revision().unwrap());
            mesh.set_look(None, 0.);
            mesh.sample_ground(16, 1., [1.]).unwrap();
            assert_eq!(base, mesh.positions().unwrap());
        }
    }
}

#[test]
fn world_offset_respects_signed_scale_and_ignores_translation() {
    for parent in [[1., 1., 1.], [-2., 3., 0.5]] {
        let cache = character(parent);
        let mut m = player(&cache, 0);
        m.bind_look(&cache, BINDING).unwrap();
        for (stance, metres) in [(PlayerStance::Crouch, 0.1), (PlayerStance::Prone, 0.2)] {
            for angle in [0_f32, -30., 30.] {
                m.set_look(pose(stance, angle), 0.);
                m.sample_ground(6, 1., [1.]).unwrap();
                let delta = joint(&m, 5).w_axis.truncate() - joint(&m, 4).w_axis.truncate();
                let expected = Quat::from_rotation_x(angle.to_radians()) * Vec3::NEG_Z * metres;
                assert!(delta.abs_diff_eq(expected, 3e-6), "{delta:?} {expected:?}");
            }
        }
    }
}

#[test]
fn active_clip_moves_unkeyed_followers_then_restores_them_without_touching_head() {
    for (parent, supported) in [
        ([1., 1., 1.], true),
        ([1., 1.0000001, 1.], true),
        ([-1., 1., 1.], false),
    ] {
        let cache = character(parent);
        let mut mesh = player(&cache, 0);
        mesh.bind_look(&cache, BINDING).unwrap();
        let clip = once_clip(
            &cache,
            json!([{"node":7,"channel":"tx","keys":[[0,0,0,0],[8,0,0,0]]}]),
        );
        let mut mask = [false; 9];
        mask[7] = true;
        ground_player(&mut mesh)
            .bind_gestures(&cache, &[&clip], &[&mask])
            .unwrap();
        mesh.set_look(pose(PlayerStance::Crouch, 30.), 0.);
        mesh.sample_ground(2, 1., [1.]).unwrap();
        let ordinary = [5, 6, 8].map(|i| joint(&mesh, i));
        ground_player(&mut mesh)
            .sample_layered(2, 1., &[1.], Some((0, 2, 1.)))
            .unwrap();
        assert_eq!(joint(&mesh, 5), ordinary[0]);
        assert_eq!(joint(&mesh, 6) != ordinary[1], supported);
        assert_eq!(joint(&mesh, 8) != ordinary[2], supported);
        assert_eq!(
            mesh.pose_sample().unwrap()["look"]["follower_skip"].is_null(),
            supported
        );
        mesh.sample_ground(2, 1., [1.]).unwrap();
        assert_eq!([5, 6, 8].map(|i| joint(&mesh, i)), ordinary);
    }
}

#[test]
fn bad_look_topology_refused_at_load_before_changing_binding() {
    let cache = character([1.; 3]);
    let mut mesh = player(&cache, 0);
    for bad in [
        LookJoints {
            spine: 3,
            ..BINDING
        },
        LookJoints {
            skull: 2,
            ..BINDING
        },
        LookJoints {
            right_shoulder: 6,
            ..BINDING
        },
        LookJoints {
            spine_hook: usize::MAX,
            ..BINDING
        },
    ] {
        assert!(mesh.bind_look(&cache, bad).is_err());
    }
    mesh.bind_look(&cache, BINDING).unwrap();
    assert!(mesh.bind_look(&cache, BINDING).is_err());
}
