use super::*;

#[test]
fn an_extra_wall_from_a_real_v5_allows_observation_but_disables_local_motion() {
    use crate::save::Writer;
    use native_engine::{Aabb, World};
    let source = rules();
    let bind = Binding::new(&source).unwrap();
    let scene = Scenario::load(&source).unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut world = World::demo(42, 0);
    world.obstacles.push(Aabb {
        min: [-2., 0., -2.],
        max: [2., 3., -1.5],
    });
    let roster = Roster::identified(world, &scene, &ids()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("wall.json");
    let mut writer = Writer::default();
    bind.submit(&mut writer, path.clone(), &roster).unwrap();
    writer.finish().unwrap();
    let mut wall = Room::new(bind.open_in(&path, None).unwrap(), 60.try_into().unwrap()).unwrap();
    let mut plain = room(&source, 60);
    let mut a = Peer::join(&mut wall, &source, 0);
    let mut b = Peer::join(&mut plain, &source, 0);
    assert!(!a.c.supports_prediction());
    assert!(b.c.supports_prediction());
    assert!(Prediction::new(&a.c, &a.m, None).is_err());
    let mut p = Prediction::new(&b.c, &b.m, None).unwrap();
    assert_eq!(unpack(&a.parts(&mut wall)), unpack(&b.parts(&mut plain)));
    a.sync(&mut wall);
    b.sync(&mut plain);
    let go = Command {
        axes: [0, 1000],
        ..neutral()
    };
    for tick in 1..=40 {
        a.play(&mut wall, go);
        b.play(&mut plain, go);
        p.record(&b.c, b.c.play(tick, go).unwrap()).unwrap();
        wall.step(&sim).unwrap();
        plain.step(&sim).unwrap();
        p.update(&b.c, &b.m, tick).unwrap();
        matches_owner(&p, &b, &plain, &source);
    }
    assert_eq!(a.sync(&mut wall).tick, 40);
    assert_eq!(b.sync(&mut plain).tick, 40);
    let stopped = a.m.local().unwrap().player.position[2];
    let walked = b.m.local().unwrap().player.position[2];
    assert!(stopped > -1.5 && stopped < -0.5 && walked < -2.);
    assert_eq!(
        stopped,
        wall.active().game().snapshot(0).unwrap().position[2]
    );
    assert!(Prediction::new(&a.c, &a.m, None).is_err());
    println!("v5 custom wall z={stopped}, profile plane z={walked}");
}

#[test]
fn a_missing_prediction_cell_keeps_the_last_position_and_inputs_for_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    profile["geometry"] = json!({"spawn":[127.,0.,1.],
        "terrain":{"origin":[0.,0.],"spacing":64.,"dimensions":[9,3],"heights":vec![0.;27]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    let source = serde_json::to_vec(&profile).unwrap();
    let key = json!({"x":35,"y":32});
    let region = serde_json::to_vec(&json!({"schema":1,"key":key,"colliders":[]})).unwrap();
    let manifest = serde_json::to_vec(&json!({"schema":1,"regions":[{"key":key,
        "sha256":Sha256::digest(&region).to_vec()}]}))
    .unwrap();
    let server = tempfile::tempdir().unwrap();
    let server_index = server.path().join("index.json");
    std::fs::write(&server_index, &manifest).unwrap();
    std::fs::write(server.path().join("35-32.json"), &region).unwrap();
    let index = dir.path().join("index.json");
    let other = dir.path().join("other.json");
    std::fs::write(&index, &manifest).unwrap();
    std::fs::write(&other, [manifest.clone(), b" ".to_vec()].concat()).unwrap();
    let bind = Binding::new(&source).unwrap();
    let mut r = Room::new(
        bind.start_in(&ids(), 2, Some(&server_index)).unwrap(),
        64.try_into().unwrap(),
    )
    .unwrap();
    let mut a = Peer::join_in(&mut r, &source, 1, Some(&manifest));
    assert!(Prediction::new(&a.c, &a.m, None).is_err());
    assert!(Prediction::new(&a.c, &a.m, Some(&other)).is_err());
    let mut p = Prediction::new(&a.c, &a.m, Some(&index)).unwrap();
    let sim = Simulator::new(1).unwrap();
    a.sync(&mut r);
    let go = Command {
        axes: [1000, 0],
        ..neutral()
    };
    for tick in 1..=16 {
        let control = if tick == 15 {
            Command {
                axes: [-1000, 0],
                ..neutral()
            }
        } else {
            go
        };
        let q = a.c.play(tick, control).unwrap();
        assert!(p.record(&a.c, q).unwrap());
        send(&mut a, &mut r, q, tick);
        r.step(&sim).unwrap();
        if tick == 10 {
            assert_eq!(a.sync(&mut r).tick, 10);
        }
        if tick <= 11 {
            p.update(&a.c, &a.m, tick).unwrap();
            matches_owner(&p, &a, &r, &source);
        }
        if tick == 14 {
            assert!(r.active().game().snapshot(1).unwrap().position[0] > 128.);
        }
    }
    let before = p.shown(&a.c).unwrap().player().position;
    let inputs = p.pending_ticks().collect::<Vec<_>>();
    assert_eq!(inputs, [11, 12, 13, 14, 15, 16]);
    let err = p.update(&a.c, &a.m, 16).unwrap_err();
    assert!(err.to_string().contains("35-32"), "{err}");
    println!("replay error {err}");
    let stalled = p.shown(&a.c).unwrap();
    assert_eq!(stalled.player().position, before);
    assert_eq!(stalled.tick(), 11);
    assert_eq!(a.m.local().unwrap().tick, 10);
    assert_eq!(p.pending_ticks().collect::<Vec<_>>(), inputs);
    std::fs::write(dir.path().join("35-32.json"), region).unwrap();
    assert_eq!(p.update(&a.c, &a.m, 16).unwrap().simulated, 5);
    matches_owner(&p, &a, &r, &source);
    p.finish().unwrap();
    r.finish().unwrap();
    assert!(err.to_string().contains("Tick 15 "), "{err}");
}

#[test]
#[ignore = "uses the local Tutorial profile and its numeric collision map"]
fn two_private_motion_tracks_follow_the_tutorial_shuttle_on_every_turn() {
    let source = std::fs::read(std::env::var_os("NATIVE_GAMEPLAY_RULES").unwrap()).unwrap();
    let mut r = room(&source, 60);
    let mut peers = [
        Peer::join(&mut r, &source, 0),
        Peer::join(&mut r, &source, 1),
    ];
    let sim = Simulator::new(2).unwrap();
    let mut tracks = Vec::new();
    let mut previous = [[0.; 3]; 2];
    let mut walked = [0_f64; 2];
    let mut turns = 0;
    let mut installations = [0; 2];
    let mut hands = [0; 2];
    let mut total = [0_f64; 2];
    let mut backward = 0;
    for (i, p) in peers.iter_mut().enumerate() {
        assert_eq!(p.sync(&mut r).tick, 0);
        // CLI digit 3 is the zero-based control slot 2, after both weapons.
        let owner = p.m.local().unwrap().actor();
        hands[i] = owner.quick().iter().nth(2).flatten().unwrap();
        assert_eq!(owner.state.item(hands[i]).unwrap().kind, 13);
        let mut history = Prediction::new(&p.c, &p.m, None).unwrap();
        history.update(&p.c, &p.m, 0).unwrap();
        previous[i] = history.shown(&p.c).unwrap().player().position;
        tracks.push(history);
    }
    assert_eq!(hands[0], 11);
    assert_ne!(hands[0], hands[1]);
    for tick in 1_u64..=1054 {
        let forward = ((tick - 1) / 64).is_multiple_of(2);
        backward += usize::from(tick > 30 && !forward);
        turns += usize::from(tick > 1 && (tick - 1).is_multiple_of(64));
        for (i, (peer, p)) in peers.iter_mut().zip(&mut tracks).enumerate() {
            let cmd = Command {
                yaw: 16200,
                pitch: -344,
                third_person: i == 1,
                slot: (tick == 1).then_some(2),
                axes: [0, if forward { 1000 } else { -1000 }],
                ..input(&r, i)
            };
            let request = peer.c.play(tick, cmd).unwrap();
            assert!(p.record(&peer.c, request).unwrap());
            send(peer, &mut r, request, tick);
            let d = p.update(&peer.c, &peer.m, tick).unwrap();
            assert_eq!(d.displayed, tick);
            assert!(!d.waiting);
        }
        r.step(&sim).unwrap();
        for (i, (peer, p)) in peers.iter_mut().zip(&mut tracks).enumerate() {
            let shot = r.active().game().snapshot(i).unwrap();
            let estimated = p.shown(&peer.c).unwrap();
            assert_eq!(
                estimated.player().position,
                shot.position,
                "seat {i} tick {tick}"
            );
            assert_eq!(estimated.player().velocity, shot.velocity);
            assert_eq!(estimated.life().vitals(), shot.vitals);
            assert_eq!(estimated.view().third_person, i == 1);
            let ground =
                (shot.position[0] - previous[i][0]).hypot(shot.position[2] - previous[i][2]);
            total[i] += f64::from(ground);
            if tick > 30 {
                assert!(ground > 0.07, "stall at {tick} for {i}");
                walked[i] += f64::from(ground);
            }
            previous[i] = shot.position;
            if tick.is_multiple_of(11 + 2 * i as u64) || tick == 1054 {
                let entry = peer.sync(&mut r);
                assert_eq!((entry.tick, entry.full), (tick, false));
                let check = p.update(&peer.c, &peer.m, tick).unwrap();
                assert_eq!(check.displacement, Some([0.; 3]));
                assert_eq!(p.pending_ticks().count(), 0);
                assert_eq!(peer.m.local().unwrap().actor().held(), shot.held);
                installations[i] += 1;
            }
        }
    }
    assert_eq!((turns, backward), (16, 512));
    assert_eq!(installations, [96, 82]);
    for found in walked {
        assert!((found - 76.8).abs() < 0.01);
    }
    assert_eq!(previous[0], previous[1]);
    // Measured endpoint from the 1054-frame baseline on the same
    // authored scene. The command pitch is rounded to hundredths.
    for (i, hand) in hands.into_iter().enumerate() {
        let actual = r.active().game().snapshot(i).unwrap();
        assert_eq!(actual.held, Some(hand));
        assert!((total[i] - 78.80485).abs() < 0.01);
        for (xyz, expected) in [
            (actual.position, [17.636_496, 33.825_35, -15.738_207]),
            (actual.velocity, [1.390_576_6, 0., 4.279_754]),
        ] {
            for (x, y) in xyz.into_iter().zip(expected) {
                assert!(
                    (f64::from(x) - y).abs() <= 1e-4,
                    "{xyz:?} expected {expected:?}"
                );
            }
        }
        tracks[i].finish().unwrap();
    }
    println!(
        "Tutorial 2 x 1054, {hands:?} total {total:?}, after 30: {walked:?} m, {turns} turns, snapshots {installations:?}, feet {previous:?}"
    );
}
