use super::*;

#[test]
fn shared_cursors_and_item_counts_cannot_invent_instances() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    let mut faults = Vec::new();
    for first in [2, 50_002] {
        profile["items"][0]["id"] = json!(first);
        profile["shortcuts"][1] = json!(first);
        let b = Binding::new(&serde_json::to_vec(&profile).unwrap()).unwrap();
        let mut game = b.start(&ids(), 2).unwrap();
        game.step(&Simulator::new(1).unwrap(), 1, &[Command::default(); 2])
            .unwrap();
        let path = dir.path().join(first.to_string());
        store(&b, &path, &game);
        let base: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let session = &base["session"];
        let floor = first + 2;
        assert_eq!(session["state"]["game"]["kit"]["next_id"], floor);
        let (valid, published) = probe_image(&b, session.clone());
        assert!(valid.is_ok() && published);
        for (next, change) in [
            (first + 998, "ack"),
            (u32::MAX, "cursor"),
            (floor + 1, "extra"),
            (floor + 1, "replaced"),
        ] {
            let mut image = session.clone();
            let state = &mut image["state"];
            state["game"]["kit"]["next_id"] = json!(next);
            state["guests"][0]["kit"]["next_id"] = json!(next);
            match change {
                "ack" => {
                    state["game"]["changed_id"] = json!(next - 1);
                    state["guests"][0]["ack"] = json!([1, next - 1, true]);
                }
                "extra" | "replaced" => {
                    let kit = &mut state["game"]["kit"];
                    let mut extra = kit["items"][0].clone();
                    extra["id"] = json!(floor);
                    if change == "extra" {
                        extra["place"]["cell"] = json!([2, 0]);
                        kit["items"].as_array_mut().unwrap().push(extra);
                    } else {
                        kit["items"][0] = extra;
                        kit["quick"]["items"][1] = json!(floor);
                    }
                }
                _ => {}
            }
            let (opened, published) = probe_image(&b, image);
            if opened.is_ok() || published {
                faults.push((first, change, next, opened.is_ok(), published));
            }
        }
    }
    assert!(faults.is_empty(), "unexpected read/write {faults:?}");
}

#[test]
fn parsing_a_profile_keeps_the_kit_rules_and_geometry_bound_together() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    profile["geometry"] = json!({"spawn":[0.,4.,0.],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![4.;81]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    let a = serde_json::to_vec(&profile).unwrap();
    for target in ["kit", "geometry"] {
        let selected = Scenario::load_detailed(&a).unwrap();
        let game = Roster::identified(World::demo(42, 0), &selected, &ids()).unwrap();
        let map = selected.into_geometry().unwrap();
        assert_eq!(map.spawn, [0., 4., 0.]);
        let mut edited = profile.clone();
        if target == "kit" {
            edited["items"][0]["water"] = json!(0);
        } else {
            edited["geometry"]["spawn"] = json!([2., 4., 0.]);
        }
        let b = serde_json::to_vec(&edited).unwrap();
        let binding = Binding::new(&b).unwrap();
        let mut writer = Writer::default();
        let path = dir.path().join(target);
        assert!(binding.submit(&mut writer, path.clone(), &game).is_err());
        assert!(!path.exists());
        let original = Binding::new(&a).unwrap();
        store(&original, &path, &game);
        assert!(original.open(&path).is_ok());
        assert!(binding.open(&path).is_err());
    }
}
