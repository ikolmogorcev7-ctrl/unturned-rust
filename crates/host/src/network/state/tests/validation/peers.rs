use super::*;

fn gestures(ladder: bool) -> Vec<u8> {
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    profile["gestures"] = json!([
        {"id":"wave"},
        {"id":"rest","hold":{"stance":"crouch"}},
        {"id":"stay","hold":{"stance":"stand","level_view":true}},
        {"id":"open","hold":{"stance":null}}
    ]);
    if ladder {
        profile["geometry"] = json!({"spawn":[0.,0.,0.65],
            "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![0.;81]},
            "box_colliders":[],"triangle_colliders":[],
            "ladders":[{"anchor":[0.,2.,0.],"center":[0.,2.,0.],"half_extents":[0.575,0.075,2.],
            "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]}]});
    }
    serde_json::to_vec(&profile).unwrap()
}

#[test]
fn peer_updates_require_a_possible_held_gesture_and_constrained_pitch() {
    use native_engine::gestures::Command::Select;
    let source = gestures(false);
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for full in [true, false] {
        for (i, edit) in [
            json!({"gesture":0}),
            json!({"gesture":1}),
            json!({"alive":false}),
            json!({"held_kind":337}),
            json!({"stance":PlayerStance::Prone,"gesture":3}),
            json!({"stance":PlayerStance::Crouch}),
            json!({"pitch":1}),
            json!({"gesture":null,"pitch":9000}),
            json!({"gesture":null,"stance":PlayerStance::Prone,"pitch":-3001}),
            json!({"gesture":null,"climbing":true}),
        ]
        .into_iter()
        .enumerate()
        {
            let mut r = room(&source, 60);
            let mut a = Peer::join(&mut r, &source, 0);
            let b = Peer::join(&mut r, &source, 1);
            if !full {
                assert!(a.sync(&mut r).full);
            }
            b.play(
                &mut r,
                Command {
                    pitch: -3100,
                    gesture: Some(Select(2)),
                    ..neutral()
                },
            );
            r.step(&sim).unwrap();
            let parts = a.parts(&mut r);
            if accepts_copy(&mut a, &parts, |image| {
                let peer = &mut image["personal"]["peers"][0];
                assert_eq!(peer["gesture"], 2);
                assert_eq!(peer["pitch"], 0);
                peer.as_object_mut()
                    .unwrap()
                    .extend(edit.as_object().unwrap().clone());
            }) {
                accepted.push((full, i));
                continue;
            }
            assert_eq!(a.sync(&mut r).full, full);
            assert_eq!(a.m.local().unwrap().peers[0].gesture, Some(2));
        }
    }
    assert!(
        accepted.is_empty(),
        "accepted malformed avatars {accepted:?}"
    );
}

#[test]
fn public_appearance_tracks_actual_gesture_start_stop_and_unrestricted_climb() {
    use native_engine::gestures::Command::{Cancel, Select};
    let sim = Simulator::new(1).unwrap();
    for ladder in [false, true] {
        let source = gestures(ladder);
        let mut r = room(&source, 100);
        let mut a = Peer::join(&mut r, &source, 0);
        let b = Peer::join(&mut r, &source, 1);
        for tick in 1..=6 {
            let gesture = match tick {
                1 => Some(Select(0)),
                2 => Some(Select(if ladder { 3 } else { 2 })),
                4 => Some(Cancel),
                5 if !ladder => Some(Select(1)),
                6 => Some(Cancel),
                _ => None,
            };
            b.play(
                &mut r,
                Command {
                    pitch: if ladder { 0 } else { 9000 },
                    gesture,
                    ..neutral()
                },
            );
            r.step(&sim).unwrap();
            a.sync(&mut r);
            let avatar = &a.m.local().unwrap().peers[0];
            let expected = match tick {
                2 | 3 => Some(if ladder { 3 } else { 2 }),
                5 if !ladder => Some(1),
                _ => None,
            };
            assert_eq!(avatar.climbing, ladder, "at {tick}");
            assert_eq!(avatar.gesture, expected, "ladder={ladder} at {tick}");
            assert_eq!(
                avatar.gesture,
                r.active()
                    .game()
                    .snapshot(1)
                    .unwrap()
                    .gesture
                    .map(usize::from)
            );
            if !ladder {
                if tick == 5 {
                    assert_eq!(avatar.stance, PlayerStance::Crouch);
                }
                if tick == 1 {
                    assert!(avatar.pitch > 8900 && avatar.pitch < 9000);
                }
                if matches!(tick, 2 | 3) {
                    assert_eq!(avatar.pitch, 0);
                }
            }
        }
    }
}

#[test]
fn climbing_is_a_standing_vertical_motion_for_both_a_peer_and_the_observer() {
    let source = gestures(true);
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for full in [true, false] {
        for (role, field, bad) in [
            ("peers/0", "stance", json!(PlayerStance::Crouch)),
            ("peers/0", "stance", json!(PlayerStance::Prone)),
            ("peers/0", "held_kind", json!(337)),
            ("peers/0", "velocity", json!([1., 0., 0.])),
            ("peers/0", "velocity", json!([0., 0., 1.])),
            ("peers/0", "velocity", json!([0., 2.5, 0.])),
            ("player", "stance", json!(PlayerStance::Crouch)),
            ("player", "stance", json!(PlayerStance::Prone)),
            ("player", "velocity", json!([1., 0., 0.])),
            ("player", "velocity", json!([0., 0., 1.])),
            ("player", "velocity", json!([0., -2.5, 0.])),
            ("player", "blocked_drive", json!([0., 0.1])),
        ] {
            let mut r = room(&source, 60);
            let mut a = Peer::join(&mut r, &source, 0);
            let b = Peer::join(&mut r, &source, 1);
            let climb = |r: &mut Room, a: &Peer| {
                for peer in [a, &b] {
                    peer.play(
                        r,
                        Command {
                            axes: [0, 1000],
                            ..neutral()
                        },
                    );
                }
                r.step(&sim).unwrap();
            };
            if !full {
                climb(&mut r, &a);
                assert!(a.sync(&mut r).full);
            }
            climb(&mut r, &a);
            for i in [0, 1] {
                let s = r.active().game().snapshot(i).unwrap();
                assert!(s.climbing);
                assert_eq!(s.velocity, [0., 2.25, 0.]);
            }
            let parts = a.parts(&mut r);
            let path = format!("/personal/{role}/{field}");
            if accepts_copy(&mut a, &parts, |data| {
                *data.pointer_mut(&path).unwrap() = bad.clone();
            }) {
                accepted.push((full, path, bad));
            } else {
                assert_eq!(a.sync(&mut r).full, full);
                let sight = a.m.local().unwrap();
                assert_eq!(sight.player.velocity, [0., 2.25, 0.]);
                assert_eq!(sight.peers[0].velocity, sight.player.velocity);
            }
        }
    }
    assert!(
        accepted.is_empty(),
        "inconsistent ladder motion {accepted:?}"
    );
}

#[test]
fn a_ceiling_may_stop_a_climb_before_a_full_speed_descent() {
    let mut profile: Value = serde_json::from_slice(&gestures(true)).unwrap();
    let top = native_engine::PLAYER_HEIGHT + 0.20;
    profile["geometry"]["box_colliders"] = json!([[[-1., top, -1.], [1., top + 0.1, 1.]]]);
    let source = serde_json::to_vec(&profile).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let b = Peer::join(&mut r, &source, 1);
    let sim = Simulator::new(1).unwrap();
    for tick in 1..=12 {
        let drive = if tick <= 10 { 1000 } else { -1000 };
        for peer in [&a, &b] {
            peer.play(
                &mut r,
                Command {
                    axes: [0, drive],
                    ..neutral()
                },
            );
        }
        r.step(&sim).unwrap();
        a.sync(&mut r);
        let s = a.m.local().unwrap();
        assert!(s.player.is_climbing() && s.peers[0].climbing);
        assert_eq!(s.player.velocity, s.peers[0].velocity);
        if tick == 1 {
            assert_eq!(s.player.velocity, [0., 2.25, 0.]);
        }
        if tick == 10 {
            assert_eq!(s.player.velocity, [0.; 3]);
        }
        if tick >= 11 {
            assert_eq!(s.player.velocity, [0., -2.25, 0.]);
        }
    }
}
