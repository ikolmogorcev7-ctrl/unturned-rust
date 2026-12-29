use super::*;

fn move_until(r: &mut Room, sim: &Simulator, peer: &Peer, i: usize, x: f32) {
    let from = r.active().game().snapshot(i).unwrap().position[0];
    let d = (x - from).signum();
    let cmd = Command {
        axes: [if d > 0. { 1000 } else { -1000 }, 0],
        ..neutral()
    };
    for _ in 0..2000 {
        peer.play(r, cmd);
        r.step(sim).unwrap();
        if (r.active().game().snapshot(i).unwrap().position[0] - x) * d >= 0. {
            return;
        }
    }
    panic!("failed to reach {x} from {from}");
}

#[test]
fn shared_collision_windows_do_not_publish_the_other_seats_distant_region() {
    let mut profile: Value = serde_json::from_slice(&scene(1)).unwrap();
    profile["geometry"] = json!({"spawn":[127.,0.,1.],
        "terrain":{"origin":[0.,0.],"spacing":64.,"dimensions":[9,3],"heights":vec![0.;27]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    profile["spawns"][0]["position"] = json!([257., 0., 1.]);
    let source = serde_json::to_vec(&profile).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let index = tmp.path().join("index.json");
    let manifest = br#"{"schema":1,"regions":[]}"#;
    std::fs::write(&index, manifest).unwrap();
    let binding = Binding::new(&source).unwrap();
    let active = binding.start_in(&ids(), 2, Some(&index)).unwrap();
    let mut r = Room::new(active, 5000.try_into().unwrap()).unwrap();
    let sim = Simulator::new(1).unwrap();
    let [mut a, mut b] = [0, 1].map(|i| Peer::join_in(&mut r, &source, i, Some(manifest)));
    for p in [&mut a, &mut b] {
        let wire = unpack(&p.parts(&mut r));
        assert_eq!(wire["changed"], json!([]));
        assert_eq!(wire["personal"]["kit"]["distant"], json!([]));
        assert!(p.sync(&mut r).changed.is_empty());
    }
    move_until(&mut r, &sim, &b, 1, 128.3);
    let arrive = b.parts(&mut r);
    for p in &arrive[1..] {
        assert_eq!(b.receive(p), Progress::Unchanged);
    }
    assert!(a.sync(&mut r).changed.is_empty());
    move_until(&mut r, &sim, &b, 1, 127.);
    let delayed = b.pull(&mut r, 0);
    assert_eq!(b.installed(&delayed).changed, [1]);
    assert_eq!(b.sync(&mut r).removed, [1]);
    assert!(b.m.ground().is_empty());
    move_until(&mut r, &sim, &b, 1, 256.7);
    assert_eq!(b.sync(&mut r).changed, [1]);
    assert!(b.m.local().unwrap().peers.is_empty());
    let remote = unpack(&a.parts(&mut r));
    assert_eq!(remote["changed"], json!([]));
    assert_eq!(remote["personal"]["peers"], json!([]));
    assert!(a.sync(&mut r).changed.is_empty());
    let request = pick(&r, 1, 1, GroundAction::Nearby);
    b.play(&mut r, request);
    r.step(&sim).unwrap();
    assert_eq!(b.sync(&mut r).removed, [1]);
    assert!(b.m.local().unwrap().actor().state.item(1).is_some());
    move_until(&mut r, &sim, &a, 0, 128.3);
    assert!(a.sync(&mut r).changed.is_empty());
    assert_eq!(a.m.local().unwrap().peers.len(), 1);
    assert!(a.m.local().unwrap().actor().state.items().is_empty());
    let request = pick(&r, 1, 1, GroundAction::Drop);
    b.play(&mut r, request);
    r.step(&sim).unwrap();
    for p in [&mut a, &mut b] {
        assert_eq!(p.sync(&mut r).changed, [1]);
        assert_eq!(p.m.ground()[&1].pose.quality, 47);
        assert!(p.m.local().unwrap().actor().state.items().is_empty());
    }
    assert_eq!(a.m.ground(), b.m.ground());
    r.finish().unwrap();
}
