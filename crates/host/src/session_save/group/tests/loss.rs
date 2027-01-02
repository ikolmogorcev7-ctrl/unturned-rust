use super::*;

#[test]
fn a_closed_group_cannot_lose_unspent_instances_from_either_seat() {
    let dir = tempfile::tempdir().unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut faults = vec![];
    for purify in [false, true] {
        let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
        if purify {
            let ground = profile["catalog"][0]["ground"].clone();
            profile["catalog"].as_array_mut().unwrap().push(json!({
                "definition":{"id":10,"size":[1,1]},"usable":false,"ground":ground
            }));
            profile["items"][0]["quality"] = json!(60);
            profile["items"].as_array_mut().unwrap().push(json!({
                "id":3,"kind":10,"place":{"page":2,"cell":[2,0]}
            }));
            profile["recipes"] =
                json!([{"product":337,"material":10,"count":1,"operation":"purify"}]);
        }
        let b = Binding::new(&serde_json::to_vec(&profile).unwrap()).unwrap();
        let mut r = b.start(&ids(), 2).unwrap();
        for tick in 0..=1 {
            if tick == 1 {
                let commands = [0, 1].map(|seat| Command {
                    control: purify.then(|| {
                        (
                            r.snapshot(seat).unwrap().revision,
                            Control::Craft {
                                product: 337,
                                all: false,
                            },
                        )
                    }),
                    ..Default::default()
                });
                r.step(&sim, tick, &commands).unwrap();
            }
            let path = dir.path().join(format!("{purify}-{tick}"));
            store(&b, &path, &r);
            let doc: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            let original = &doc["session"];
            let (opened, published) = probe_image(&b, original.clone());
            assert!(opened.is_ok() && published);
            for (seat, key) in ["game/kit", "guests/0/kit"].into_iter().enumerate() {
                let pointer = format!("/state/{key}");
                let kit = original.pointer(&pointer).unwrap();
                let items = kit["items"].as_array().unwrap();
                assert_eq!(kit["next_id"], if purify { 6 } else { 4 });
                assert_eq!(items.len(), 1 + usize::from(purify && tick == 0));
                assert_eq!(items[0]["kind"], 337);
                assert_eq!(items[0]["id"], 2 + seat * if purify { 2 } else { 1 });
                if purify && tick == 1 {
                    assert_eq!(items[0]["quality"], 100);
                }
                for (i, item) in items.iter().enumerate() {
                    let mut image = original.clone();
                    let altered = image.pointer_mut(&pointer).unwrap();
                    altered["items"].as_array_mut().unwrap().remove(i);
                    if i == 0 {
                        altered["quick"]["items"][1] = Value::Null;
                    }
                    let (opened, published) = probe_image(&b, image);
                    if opened.is_ok() || published {
                        faults.push((
                            purify,
                            tick,
                            seat,
                            item["kind"] == 337,
                            opened.is_ok(),
                            published,
                        ));
                    }
                }
            }
        }
    }
    assert!(
        faults.is_empty(),
        "missing instance accepted (purify, tick, seat, flask, read, write) {faults:?}"
    );
}

#[test]
fn a_meal_can_disappear_but_not_its_only_permanent_return() {
    let dir = tempfile::tempdir().unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut faults = vec![];
    for returns in [false, true] {
        let p = food(returns);
        let b = Binding::new(&serde_json::to_vec(&p).unwrap()).unwrap();
        let mut group = b.start(&ids(), 2).unwrap();
        for tick in 0..=49 {
            if tick > 0 {
                let cmd = Command {
                    slot: (tick == 2).then_some(2),
                    primary: tick == 16,
                    ..Default::default()
                };
                group.step(&sim, tick, &[cmd; 2]).unwrap();
            }
            if !matches!(tick, 0 | 1 | 49) {
                continue;
            }
            let path = dir.path().join(format!("meal-{returns}-{tick}"));
            store(&b, &path, &group);
            let doc: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            let original = &doc["session"];
            let (opened, published) = probe_image(&b, original.clone());
            assert!(opened.is_ok() && published);
            let kit = &original["state"]["guests"][0]["kit"];
            if tick == 49 && !returns {
                assert_eq!(kit["items"], json!([]));
                assert_eq!(kit["next_id"], 3);
                continue;
            }
            assert_eq!(kit["items"].as_array().unwrap().len(), 1);
            let returned = tick == 49;
            assert_eq!(kit["items"][0]["kind"], if returned { 1930 } else { 1931 });
            assert_eq!(kit["next_id"], if returned { 5 } else { 3 });
            // Only check claims that follow from the initial roster and
            // allocator, without re-simulating the times of accepted clicks.
            if tick == 1 && !returns {
                continue;
            }
            let mut image = original.clone();
            let changed = &mut image["state"]["guests"][0]["kit"];
            changed["items"] = json!([]);
            changed["quick"]["items"][0] = Value::Null;
            let (opened, published) = probe_image(&b, image);
            if opened.is_ok() || published {
                faults.push((returns, tick, opened.is_ok(), published));
            }
        }
    }
    assert!(
        faults.is_empty(),
        "missing meal or return accepted (returns, tick, read, write) {faults:?}"
    );
}

fn food(returns: bool) -> Value {
    let mut p: Value = serde_json::from_slice(&rules()).unwrap();
    let ground = p["catalog"][0]["ground"].clone();
    p["catalog"] = json!([
        {"definition":{"id":1931,"size":[2,2]},"usable":true,"equip_ticks":12,"ground":ground,
          "action":{"consume":{"ticks":24,"effect":{"virus":7}}}},
        {"definition":{"id":1930,"size":[1,1]},"usable":false,"ground":ground}
    ]);
    if returns {
        p["catalog"][0]["action"]["consume"]["reward"] = json!({"item":1930});
    }
    p["items"] = json!([{"id":1,"kind":1931,"place":{"page":2,"cell":[0,0]}}]);
    p["shortcuts"] = json!([1, null, null, null, null, null, null, null]);
    p
}

#[test]
fn one_container_cannot_pay_for_two_meals_or_for_a_different_meal() {
    let dir = tempfile::tempdir().unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut faults = vec![];
    for count in 0..=2 {
        let b = Binding::new(&serde_json::to_vec(&food(true)).unwrap()).unwrap();
        let mut game = b.start(&ids(), 2).unwrap();
        for tick in 1..=49 {
            let commands = [0, 1].map(|i| Command {
                slot: (i < count && tick == 2).then_some(2),
                primary: i < count && tick == 16,
                ..Default::default()
            });
            game.step(&sim, tick, &commands).unwrap();
        }
        let path = dir.path().join(format!("served-{count}"));
        store(&b, &path, &game);
        let doc: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let original = &doc["session"];
        let (opened, published) = probe_image(&b, original.clone());
        assert!(opened.is_ok() && published);
        let state = &original["state"];
        for (seat, kit) in [&state["game"]["kit"], &state["guests"][0]["kit"]]
            .into_iter()
            .enumerate()
        {
            assert_eq!(kit["next_id"], 3 + count);
            assert_eq!(
                kit["items"][0]["id"],
                if seat < count { 3 + seat } else { 1 + seat }
            );
            assert_eq!(
                kit["items"][0]["kind"],
                if seat < count { 1930 } else { 1931 }
            );
        }
        if count != 1 {
            continue;
        }
        let mut image = original.clone();
        let guest = &mut image["state"]["guests"][0]["kit"];
        guest["items"] = json!([]);
        guest["quick"]["items"][0] = Value::Null;
        let (opened, published) = probe_image(&b, image);
        if opened.is_ok() || published {
            faults.push(("second meal", opened.is_ok(), published));
        }

        // Transfer the first player's container without spending another meal.
        for tick in 50..=140 {
            let mut commands = [Command::default(); 2];
            if tick == 50 {
                commands[0] = move_item(&game, 0, 3, GroundAction::Drop);
            }
            if tick == 140 {
                commands[1] = move_item(&game, 1, 3, GroundAction::Nearby);
            }
            game.step(&sim, tick, &commands).unwrap();
            if tick == 50 || tick == 140 {
                let path = dir.path().join(format!("transfer-{tick}"));
                store(&b, &path, &game);
                game = b.open(&path).unwrap();
                let doc: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
                let state = &doc["session"]["state"];
                let items = if tick == 50 {
                    &state["game"]["kit"]["distant"]
                } else {
                    &state["guests"][0]["kit"]["items"]
                };
                assert_eq!(
                    items
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|v| v["id"] == 3 && v["kind"] == 1930)
                        .count(),
                    1
                );
            }
        }
    }

    // Both containers are reachable types, but only type 1931 was consumed.
    let mut p = food(true);
    let mut other = p["catalog"][0].clone();
    other["definition"]["id"] = json!(1932);
    other["action"]["consume"]["reward"]["item"] = json!(1933);
    let mut can = p["catalog"][1].clone();
    can["definition"]["id"] = json!(1933);
    p["catalog"].as_array_mut().unwrap().extend([other, can]);
    p["items"].as_array_mut().unwrap().push(json!({
        "id":2,"kind":1932,"place":{"page":2,"cell":[2,0]}
    }));
    let b = Binding::new(&serde_json::to_vec(&p).unwrap()).unwrap();
    let mut game = b.start(&ids(), 2).unwrap();
    for tick in 1..=49 {
        let c = Command {
            slot: (tick == 2).then_some(2),
            primary: tick == 16,
            ..Default::default()
        };
        game.step(&sim, tick, &[c, Command::default()]).unwrap();
    }
    let path = dir.path().join("two-kinds");
    store(&b, &path, &game);
    let mut doc: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let mut image = doc["session"].take();
    let (opened, published) = probe_image(&b, image.clone());
    assert!(opened.is_ok() && published);
    let returned = image["state"]["game"]["kit"]["items"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["id"] == 5)
        .unwrap();
    assert_eq!(returned["kind"], 1930);
    returned["kind"] = json!(1933);
    let (opened, published) = probe_image(&b, image);
    if opened.is_ok() || published {
        faults.push(("wrong type", opened.is_ok(), published));
    }
    assert!(faults.is_empty(), "unearned returns {faults:?}");
}

#[test]
fn containers_can_feed_the_same_recipe_again_after_multiple_restarts() {
    // Three starting units leave one original and one return for the
    // next recipe. Four units leave two returns and no originals.
    for count in [3, 4] {
        check_repeated_recipe(count);
    }
}

fn check_repeated_recipe(count: usize) {
    let mut profile = food(true);
    profile["catalog"][0]["definition"]["size"] = json!([1, 1]);
    profile["items"] = (0..count)
        .map(|x| {
            json!({
                "id":x+1,"kind":1930,"place":{"page":2,"cell":[x,0]}
            })
        })
        .collect::<Vec<_>>()
        .into();
    profile["shortcuts"] = json!(vec![Value::Null; 8]);
    profile["recipes"] = json!([{"product":1931,"material":1930,"count":2,"operation":"combine"}]);
    let b = Binding::new(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut live = b.start(&ids(), 2).unwrap();
    let mut resumed = b.start(&ids(), 2).unwrap();
    for tick in 1..=201 {
        let mut commands = [Command::default(); 2];
        if matches!(tick, 1 | 130) {
            commands[1].control = Some((
                live.snapshot(1).unwrap().revision,
                Control::Craft {
                    product: 1931,
                    all: true,
                },
            ));
        }
        commands[1].primary = matches!(tick, 16 | 72 | 147);
        live.step(&sim, tick, &commands).unwrap();
        resumed.step(&sim, tick, &commands).unwrap();
        let wanted: &[(u64, u64)] = match (count, tick) {
            (3, 1 | 29) => &[(6, 1930), (7, 1931)],
            (3, 49 | 115) => &[(6, 1930), (8, 1930)],
            (3, 130 | 160) => &[(9, 1931)],
            (3, 201) => &[(10, 1930)],
            (4, 1 | 29) => &[(9, 1931), (10, 1931)],
            (4, 49) => &[(10, 1931), (11, 1930)],
            (4, 115) => &[(11, 1930), (12, 1930)],
            (4, 130 | 160) => &[(13, 1931)],
            (4, 201) => &[(14, 1930)],
            _ => continue,
        };
        let path = dir.path().join(tick.to_string());
        store(&b, &path, &resumed);
        let doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let kit = &doc["session"]["state"]["guests"][0]["kit"];
        let mut items: Vec<_> = kit["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| (v["id"].as_u64().unwrap(), v["kind"].as_u64().unwrap()))
            .collect();
        items.sort_unstable();
        assert_eq!(items, wanted, "tick {tick}");
        resumed = b.open(&path).unwrap();
        assert_eq!(
            save::digest(&live.freeze().unwrap()).unwrap(),
            save::digest(&resumed.freeze().unwrap()).unwrap()
        );
    }
}
