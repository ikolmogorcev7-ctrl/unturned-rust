use super::*;

#[test]
fn one_seat_cannot_complete_a_binding_and_a_ground_request_on_the_same_turn() {
    let b = Binding::new(&rules()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for reject_bind in [false, true] {
        for reject_drop in [false, true] {
            let mut r = b.start(&ids(), 2).unwrap();
            let binding = [0, 1].map(|i| Command {
                control: Some((
                    r.snapshot(i).unwrap().revision,
                    Control::Bind {
                        index: 3,
                        item: Some(if reject_bind { 999 } else { 2 + i as u32 }),
                    },
                )),
                ..Command::default()
            });
            r.step(&sim, 1, &binding).unwrap();
            let drops = [0, 1].map(|i| {
                move_item(
                    &r,
                    i,
                    if reject_drop { 999 } else { 2 + i as u32 },
                    GroundAction::Drop,
                )
            });
            r.step(&sim, 2, &drops).unwrap();
            r.step(&sim, 3, &[Command::default(); 2]).unwrap();
            let path = tmp.path().join(format!("{reject_bind}-{reject_drop}"));
            store(&b, &path, &r);
            let record: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            let session = &record["session"];
            let (good, published) = probe_image(&b, session.clone());
            assert!(published);
            let opened = good.unwrap();
            for (i, key) in ["/game", "/guests/0"].into_iter().enumerate() {
                let snap = opened.snapshot(i).unwrap();
                assert_eq!(snap, r.snapshot(i).unwrap());
                let bound = snap.binding.unwrap();
                assert_eq!((bound.0, bound.3.is_some()), (1, reject_bind));
                let ground = snap.ground.unwrap().last_request.unwrap();
                assert_eq!((ground.0, ground.2), (2, !reject_drop));
                // Names, IDs, answers and the other player's data stay
                // intact. Only the time of this one binding changes.
                let mut copy = session.clone();
                *copy["state"]
                    .pointer_mut(&format!("{key}/kit/binding/0"))
                    .unwrap() = json!(2);
                let (read, write) = probe_image(&b, copy);
                if read.is_ok() || write {
                    accepted.push((reject_bind, reject_drop, i, read.is_ok(), write));
                }
            }
        }
    }
    assert!(
        accepted.is_empty(),
        "contradictory v5 read/write {accepted:?}"
    );
}

#[test]
fn the_group_reader_and_writer_require_the_same_standing_climb_as_personal_updates() {
    use native_engine::PlayerStance;
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    profile["geometry"] = json!({"spawn":[0.,0.,0.65],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![0.;81]},
        "box_colliders":[],"triangle_colliders":[],
        "ladders":[{"anchor":[0.,2.,0.],"center":[0.,2.,0.],"half_extents":[0.575,0.075,2.],
        "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]}]});
    let b = Binding::new(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let mut group = b.start(&ids(), 2).unwrap();
    let sim = Simulator::new(1).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut accepted = Vec::new();
    for tick in 1..=4 {
        let drive = if tick < 4 { 1000 } else { -1000 };
        group
            .step(
                &sim,
                tick,
                &[Command {
                    axes: [0, drive],
                    ..Command::default()
                }; 2],
            )
            .unwrap();
        if tick < 3 {
            continue;
        }
        let path = tmp.path().join(tick.to_string());
        store(&b, &path, &group);
        let file: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let image = &file["session"];
        let (opened, published) = probe_image(&b, image.clone());
        assert!(published);
        let restored = opened.unwrap();
        for (seat, key) in ["/game", "/guests/0"].into_iter().enumerate() {
            let status = restored.snapshot(seat).unwrap();
            assert!(status.climbing);
            assert_eq!(
                status.velocity,
                [0., if tick == 3 { 2.25 } else { -2.25 }, 0.]
            );
            for (field, wrong) in [
                ("stance", json!(PlayerStance::Crouch)),
                ("stance", json!(PlayerStance::Prone)),
                ("velocity/0", json!(1.)),
                ("velocity/2", json!(1.)),
                ("velocity/1", json!(if tick == 3 { 2.5 } else { -2.5 })),
                ("blocked_drive/0", json!(1.)),
            ] {
                let mut copy = image.clone();
                *copy["state"]
                    .pointer_mut(&format!("{key}/player/{field}"))
                    .unwrap() = wrong;
                let (read, write) = probe_image(&b, copy);
                if read.is_ok() || write {
                    accepted.push((tick, seat, field, read.is_ok(), write));
                }
            }
        }
    }
    assert!(
        accepted.is_empty(),
        "impossible climb in group {accepted:?}"
    );
}
