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

#[test]
fn an_existing_instance_cannot_switch_to_an_unused_catalog_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    let mut other = profile["catalog"][0].clone();
    other["definition"]["id"] = json!(338);
    other["definition"]["flask"]["clean_water"] = json!(22);
    profile["catalog"].as_array_mut().unwrap().push(other);
    let mut accepted = vec![];
    for map in [false, true] {
        if map {
            profile["spawns"] = json!([{"kind":337,"position":[0.,0.,-2.],"yaw":0.0,"quality":71,"fill_percent":40}]);
            profile["items"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":8,"kind":337,"water":1,"place":{"page":8,"cell":[0,0]}}));
        }
        let b = Binding::new(&serde_json::to_vec(&profile).unwrap()).unwrap();
        let mut game = b.start(&ids(), 2).unwrap();
        game.step(&Simulator::new(1).unwrap(), 1, &[Command::default(); 2])
            .unwrap();
        let p = dir.path().join(map.to_string());
        store(&b, &p, &game);
        let full: Value = serde_json::from_slice(&fs::read(p).unwrap()).unwrap();
        let base = &full["session"];
        let (valid, published) = probe_image(&b, base.clone());
        assert!(valid.is_ok() && published);
        let mut tested = vec![];
        for path in [
            "/game/kit/items",
            "/guests/0/kit/items",
            "/game/kit/distant",
        ] {
            let items = base["state"].pointer(path).unwrap().as_array().unwrap();
            for (i, item) in items.iter().enumerate() {
                let id = item["id"].as_u64().unwrap();
                tested.push(id);
                assert_eq!(item["kind"], 337);
                let mut modified = base.clone();
                modified["state"].pointer_mut(path).unwrap()[i]["kind"] = json!(338);
                let (opened, written) = probe_image(&b, modified);
                if opened.is_ok() || written {
                    accepted.push((id, opened.is_ok(), written));
                }
            }
        }
        tested.sort_unstable();
        assert_eq!(tested, if map { vec![2, 8, 9, 10] } else { vec![2, 3] });
    }
    assert!(
        accepted.is_empty(),
        "substituted IDs (id,read,write) {accepted:?}"
    );
}

#[test]
fn sparse_authored_items_spawns_and_guest_copies_keep_source_order() {
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    let ground = profile["catalog"][0]["ground"].clone();
    profile["catalog"] = json!([10, 11, 12].map(|kind| json!({
        "definition":{"id":kind,"size":[1,1]},"usable":false,"ground":ground
    })));
    profile["items"] = json!([
        {"id":25,"kind":11,"place":{"page":2,"cell":[0,0]}},
        {"id":2,"kind":12,"place":{"page":8,"cell":[0,0]}},
        {"id":20,"kind":10,"place":{"page":2,"cell":[1,0]}}
    ]);
    profile["shortcuts"] = json!(vec![Value::Null; 8]);
    profile["spawns"] = json!([12, 10].map(|kind| json!({
        "kind":kind,"position":[0.,0.,-2.],"yaw":0.0,"quality":71,"fill_percent":40
    })));
    let b = Binding::new(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let players = [50, 9, 83].map(|id| PlayerId::new(id).unwrap());
    let mut game = b.start(&players, 3).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sparse");
    game.step(&Simulator::new(1).unwrap(), 1, &[Command::default(); 3])
        .unwrap();
    store(&b, &path, &game);
    let restored = b.open(&path).unwrap();
    let state = serde_json::to_value(restored.freeze().unwrap()).unwrap();
    let mut actual = vec![];
    for key in ["/game/kit", "/guests/0/kit", "/guests/1/kit"] {
        let kit = state.pointer(key).unwrap();
        for field in ["items", "distant"] {
            for it in kit[field].as_array().unwrap() {
                actual.push((it["id"].as_u64().unwrap(), it["kind"].as_u64().unwrap()));
            }
        }
    }
    actual.sort_unstable();
    assert_eq!(
        actual,
        [
            (2, 12),
            (20, 10),
            (25, 11),
            (26, 12),
            (27, 10),
            (28, 11),
            (29, 10),
            (30, 11),
            (31, 10)
        ]
    );
}

#[test]
fn crafting_cannot_issue_an_unrelated_usable_definition() {
    let mut p: Value = serde_json::from_slice(&rules()).unwrap();
    let ground = p["catalog"][0]["ground"].clone();
    p["catalog"] = json!([
        {"definition":{"id":10,"size":[1,1]},"usable":false,"ground":ground},
        {"definition":{"id":11,"size":[1,1]},"usable":true,"equip_ticks":18,"ground":ground},
        {"definition":{"id":12,"size":[1,1]},"usable":true,"equip_ticks":18,"ground":ground}
    ]);
    p["items"] = json!([
        {"id":1,"kind":10,"place":{"page":2,"cell":[0,0]}},
        {"id":2,"kind":10,"place":{"page":2,"cell":[1,0]}}
    ]);
    p["shortcuts"] = json!(vec![Value::Null; 8]);
    p["recipes"] = json!([{"product":11,"material":10,"count":2,"operation":"combine"}]);
    let b = Binding::new(&serde_json::to_vec(&p).unwrap()).unwrap();
    let players = [500, 101, 70].map(|i| PlayerId::new(i).unwrap());
    let mut game = b.start(&players, 3).unwrap();
    let rev = game.snapshot(2).unwrap().revision;
    let cmd = Command {
        control: Some((
            rev,
            Control::Craft {
                product: 11,
                all: false,
            },
        )),
        ..Default::default()
    };
    game.step(
        &Simulator::new(1).unwrap(),
        1,
        &[Command::default(), Command::default(), cmd],
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let [a_path, b_path] = ["a", "b"].map(|n| dir.path().join(n));
    fs::write(&a_path, serde_json::to_vec(&p).unwrap()).unwrap();
    // Consuming 13 would give 12. This extension has no source of 13 in
    // the closed group, so 12 still cannot be issued by its allocator.
    p["catalog"].as_array_mut().unwrap().push(json!({
        "definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":18,"ground":ground,
        "action":{"consume":{"ticks":24,"effect":{"virus":7},"reward":{"item":12}}}
    }));
    let more = serde_json::to_vec(&p).unwrap();
    fs::write(&b_path, &more).unwrap();
    let extended = Binding::new(&more).unwrap();
    let mut invalid = vec![];
    let mut material_loss = vec![];
    let sim = Simulator::new(1).unwrap();
    // While held, a non-usable substitute can already fail the hand check.
    // Once stowed, neither candidate is excluded by a selection constraint.
    for tick in 1..=16 {
        if tick > 1 {
            let mut cmds = [Command::default(); 3];
            if tick == 2 {
                cmds[2].control = Some((game.snapshot(2).unwrap().revision, Control::Stow));
            }
            game.step(&sim, tick, &cmds).unwrap();
        }
        if tick != 1 && tick != 16 {
            continue;
        }
        let path = dir.path().join(tick.to_string());
        store(&b, &path, &game);
        let moved = dir.path().join(format!("migrated-{tick}"));
        let report =
            crate::session_save::migrate_catalog(&path, &moved, &a_path, &b_path, None).unwrap();
        assert_eq!((report.schema, report.tick, report.added), (5, tick, 1));
        for (binding, source, after) in [(&b, &path, false), (&extended, &moved, true)] {
            let image: Value = serde_json::from_slice(&fs::read(source).unwrap()).unwrap();
            let session = &image["session"];
            let (ok, published) = probe_image(binding, session.clone());
            assert!(ok.is_ok() && published);
            let kit = &session["state"]["guests"][1]["kit"];
            assert_eq!(kit["next_id"], 8);
            assert_eq!(kit["items"][0]["id"], 7);
            assert_eq!(kit["items"][0]["kind"], 11);
            assert_eq!(
                kit["in_hand"],
                if tick == 1 { json!(7) } else { Value::Null }
            );
            // The one issued result pays for exactly two units. Neither
            // player's spare inputs can vanish, even after adding a type.
            for removed in [1, 2] {
                let mut missing = session.clone();
                let items = missing["state"]["game"]["kit"]["items"]
                    .as_array_mut()
                    .unwrap();
                assert_eq!(items[0]["id"], 1);
                items.drain(..removed);
                let (read, write) = probe_image(binding, missing);
                if read.is_ok() || write {
                    material_loss.push((after, tick, removed, read.is_ok(), write));
                }
            }
            for kind in [10, 12] {
                let mut edited = session.clone();
                edited["state"]["guests"][1]["kit"]["items"][0]["kind"] = json!(kind);
                let (opened, published) = probe_image(binding, edited);
                if opened.is_ok() || published {
                    invalid.push((after, tick, kind, opened.is_ok(), published));
                }
            }
        }
    }
    assert!(
        material_loss.is_empty(),
        "excess material gone (extension, tick, removed, read, write) {material_loss:?}"
    );
    assert!(
        invalid.is_empty(),
        "substitution accepted (after, tick, kind, read, write) {invalid:?}"
    );
}

#[test]
fn two_spent_items_issue_only_the_returned_type_on_the_shared_ground() {
    let mut p: Value = serde_json::from_slice(&rules()).unwrap();
    let ground = p["catalog"][0]["ground"].clone();
    p["hands"]["size"] = json!([2, 2]);
    p["catalog"] = json!([
        {"definition":{"id":1931,"size":[2,2]},"usable":true,"equip_ticks":12,"ground":ground,
        "action":{"consume":{"ticks":24,"effect":{"virus":7},"reward":{"item":1930}}}},
        {"definition":{"id":1930,"size":[2,1]},"usable":false,"ground":ground},
        {"definition":{"id":61088,"size":[2,1]},"usable":false,"ground":ground}
    ]);
    p["items"] = json!([{"id":1,"kind":1931,"place":{"page":2,"cell":[0,0]}}]);
    p["shortcuts"] = json!([1, null, null, null, null, null, null, null]);
    let b = Binding::new(&serde_json::to_vec(&p).unwrap()).unwrap();
    let mut game = b.start(&ids(), 2).unwrap();
    let sim = Simulator::new(1).unwrap();
    for tick in 1..=49 {
        let cmd = Command {
            slot: (tick == 1).then_some(2),
            primary: tick == 16,
            ..Default::default()
        };
        game.step(&sim, tick, &[cmd; 2]).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("containers");
    store(&b, &path, &game);
    let doc: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let session = &doc["session"];
    let (ok, published) = probe_image(&b, session.clone());
    assert!(ok.is_ok() && published);
    let items = session["state"]["game"]["kit"]["distant"]
        .as_array()
        .unwrap();
    assert_eq!(items.len(), 2);
    let mut invalid = vec![];
    for (i, item) in items.iter().enumerate() {
        assert_eq!(item["id"], 3 + i);
        assert_eq!(item["kind"], 1930);
        let mut edited = session.clone();
        edited["state"]["game"]["kit"]["distant"][i]["kind"] = json!(61088);
        let (opened, published) = probe_image(&b, edited);
        if opened.is_ok() || published {
            invalid.push((i, opened.is_ok(), published));
        }
    }
    assert!(
        invalid.is_empty(),
        "substitution accepted (index, read, write) {invalid:?}"
    );
}

#[test]
fn successive_recipes_and_a_container_survive_real_group_restarts() {
    for returns in [true, false] {
        check_chain(returns);
    }
}

fn check_chain(returns: bool) {
    let mut p: Value = serde_json::from_slice(&rules()).unwrap();
    let ground = p["catalog"][0]["ground"].clone();
    p["catalog"] = json!([
        {"definition":{"id":10,"size":[1,1]},"usable":false,"ground":ground},
        {"definition":{"id":11,"size":[1,1]},"usable":false,"ground":ground},
        {"definition":{"id":12,"size":[1,1]},"usable":true,"equip_ticks":12,"ground":ground,
        "action":{"consume":{"ticks":24,"effect":{"virus":7},"reward":{"item":13}}}},
        {"definition":{"id":13,"size":[1,1]},"usable":false,"ground":ground}
    ]);
    if !returns {
        p["catalog"][2]["action"]["consume"]
            .as_object_mut()
            .unwrap()
            .remove("reward");
    }
    p["items"] = (0..4)
        .map(|x| {
            json!({
                "id":x+1,"kind":10,"place":{"page":2,"cell":[x,0]}
            })
        })
        .collect::<Vec<_>>()
        .into();
    p["shortcuts"] = json!(vec![Value::Null; 8]);
    // The dependency comes after the recipe that needs it.
    p["recipes"] = json!([
        {"product":12,"material":11,"count":2,"operation":"combine"},
        {"product":11,"material":10,"count":2,"operation":"combine"}
    ]);
    let b = Binding::new(&serde_json::to_vec(&p).unwrap()).unwrap();
    let mut group = b.start(&ids(), 2).unwrap();
    let mut reference = b.start(&ids(), 2).unwrap();
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for tick in 1..=72 {
        let mut input = [Command::default(); 2];
        if tick <= 2 {
            input[1].control = Some((
                reference.snapshot(1).unwrap().revision,
                Control::Craft {
                    product: if tick == 1 { 11 } else { 12 },
                    all: true,
                },
            ));
        }
        input[1].primary = tick == 16;
        reference.step(&sim, tick, &input).unwrap();
        group.step(&sim, tick, &input).unwrap();
        if matches!(tick, 1 | 2 | 29 | 72) {
            let path = dir.path().join(tick.to_string());
            store(&b, &path, &group);
            let image: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let kit = &image["session"]["state"]["guests"][0]["kit"];
            let mut observed: Vec<_> = kit["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| (i["id"].as_u64().unwrap(), i["kind"].as_u64().unwrap()))
                .collect();
            observed.sort_unstable();
            let expected: &[(u64, u64)] = match tick {
                1 => &[(9, 11), (10, 11)],
                2 | 29 => &[(11, 12)],
                _ if returns => &[(12, 13)],
                _ => &[],
            };
            assert_eq!(observed, expected, "at {tick}");
            assert_eq!(kit["using"].is_object(), tick == 29);
            if tick == 72 && returns {
                let mut missing = image["session"].clone();
                missing["state"]["guests"][0]["kit"]["items"] = json!([]);
                let (opened, published) = probe_image(&b, missing);
                assert!(
                    opened.is_err() && !published,
                    "last container absent: read={}, write={published}",
                    opened.is_ok()
                );
            }
            group = b.open(&path).unwrap();
        }
        assert_eq!(
            save::digest(&group.freeze().unwrap()).unwrap(),
            save::digest(&reference.freeze().unwrap()).unwrap(),
            "at {tick}"
        );
    }
}
