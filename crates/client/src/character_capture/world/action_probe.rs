//! Exercise the real camera and pose selection without a renderer or audio device.
//! The pinned local action profile supplies "inspect" and its "inspect_view" variant.
use super::*;
use clap::Parser;
use native_engine::{Aabb, Player, PlayerInput};

#[test]
#[ignore = "requires a pinned inspect action profile with separate body and hand clips"]
fn action_at_wall_with_hands() {
    check_action(true);
}

#[test]
#[ignore = "requires the same inspect action profile without the viewmodel"]
fn action_at_wall_without_hands() {
    check_action(false);
}

fn check_action(has_hands: bool) {
    let path = std::env::var("UNTURNED_GROUND_PREVIEW").unwrap();
    let hash = std::env::var("UNTURNED_GROUND_SHA256").unwrap();
    let wall = [Aabb {
        min: [-5., 0., 0.45],
        max: [5., 3., 0.65],
    }];
    let motion = Player::spawn([0.; 3]).motion_state(PlayerInput::default());
    for side in ["right", "left"] {
        let args = Args::try_parse_from([
            "client",
            "--character-live",
            "--character-preview",
            &path,
            "--character-preview-sha256",
            &hash,
            "--player-view",
            side,
            "--action-key",
            "F5=inspect",
        ])
        .unwrap();
        let mut player = Preview::prepare(&args).unwrap().unwrap();
        assert_eq!(player.viewmodel.is_some(), has_hands);
        player.press(KeyCode::F5, 0).unwrap();
        for tick in 1..=16 {
            player.record_motion(&motion, motion.position);
            player.resolve_pose(&motion, tick).unwrap();
            match tick {
                6 | 10 => player.press(KeyCode::KeyH, tick).unwrap(),
                15 => player.press(KeyCode::KeyK, tick).unwrap(),
                _ => {}
            }
            let at_wall = (3..=12).contains(&tick);
            let first = (6..10).contains(&tick);
            player
                .update_camera(
                    Frame {
                        feet: Vec3::ZERO,
                        eye: Vec3::Y * 1.75,
                        yaw: 0.,
                        pitch: 0.,
                        stance: motion.stance,
                        dt: 1. / 60.,
                        obstacles: if at_wall { &wall } else { &[] },
                        triangles: None,
                        terrain: None,
                    },
                    None,
                    None,
                )
                .unwrap();
            let view = player.view.unwrap();
            assert_eq!(view.show_body, !first);
            if at_wall && !first {
                assert!(view.constrained && view.distance < 0.1);
            }
            for alpha in [0., 0.5, 1.] {
                player.sample_pose(tick, alpha).unwrap();
                let mut pose = player.mesh.pose_sample().unwrap();
                player.controls.as_ref().unwrap().describe(&mut pose);
                let elapsed = (tick - 1) as f32 + alpha;
                if elapsed >= 15. {
                    assert!(pose.get("action").is_none());
                } else {
                    let clip = if first && has_hands {
                        "inspect_view"
                    } else {
                        "inspect"
                    };
                    assert_eq!(pose["action"]["id"], "inspect");
                    assert_eq!(pose["action"]["clip"], clip);
                    assert_eq!(pose["action"]["time_ticks"], elapsed);
                }
            }
        }
    }
}
