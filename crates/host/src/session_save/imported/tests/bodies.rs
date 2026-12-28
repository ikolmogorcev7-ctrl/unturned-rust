use super::*;

#[test]
fn resting_bodies_need_a_real_contact_in_the_bound_scene() {
    // All four bodies must be resting after the exact same fixed-step run.
    // The box and the two mesh triangles are above the terrain. The last
    // body is adjacent to the heightfield edge, with only partial support.
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["geometry"]["box_colliders"] = json!([[[-3., 4., -3.], [-1., 4.4, -1.]]]);
    p["geometry"]["triangle_colliders"] = json!([
        [[1., 4.4, -3.], [1., 4.4, -1.], [3., 4.4, -1.]],
        [[1., 4.4, -3.], [3., 4.4, -1.], [3., 4.4, -3.]]
    ]);
    let spawn = p["spawns"][0].clone();
    for x in [-2., 2., 3.999] {
        let mut next = spawn.clone();
        next["position"] = json!([x, 4., -2.]);
        p["spawns"].as_array_mut().unwrap().push(next);
    }
    let bytes = serde_json::to_vec(&p).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let bind = Binding::new([1; 32], [2; 32], bytes);
    let mut live = Session::new(World::demo(42, 0), &rules).unwrap();
    let sim = Simulator::new(1).unwrap();
    for tick in 1..=600 {
        live.step(&sim, tick, Command::default(), &Scene::default())
            .unwrap();
    }
    let state = serde_json::to_value(offline(&live).freeze()).unwrap();
    let sleeping = state["physics"]["sleeping"].as_array().unwrap();
    let locations = sleeping
        .iter()
        .map(|m| &m["fall"]["center"])
        .collect::<Vec<_>>();
    assert_eq!(locations.len(), 4, "{locations:?}");
    assert_eq!(
        locations
            .iter()
            .filter(|v| v[1].as_f64().unwrap() > 4.3)
            .count(),
        2,
        "{locations:?}"
    );
    let index = locations
        .iter()
        .position(|v| v[0].as_f64().unwrap().abs() < 0.5)
        .unwrap();
    let seat = verify(&bind, state.clone()).unwrap();
    assert_eq!(seat.world.tick, 600);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slot");
    let mut wall = state.clone();
    let side = &mut wall["physics"]["sleeping"][index]["fall"];
    side["center"] = json!([-0.95, 4.2, -2.]);
    side["turn"] = json!([0., 0., 0., 1.]);
    for key in ["velocity", "spin"] {
        side[key] = json!([0., 0., 0.]);
    }
    // Same location, awake. It must fall clear of a single wall.
    let mut awake = wall.clone();
    let mut motion = awake["physics"]["sleeping"]
        .as_array_mut()
        .unwrap()
        .remove(index);
    let id = motion["id"].as_u64().unwrap() as u32;
    motion["asleep"] = json!(false);
    motion["fall"]["quiet"] = json!(0);
    awake["physics"]["active"]
        .as_array_mut()
        .unwrap()
        .push(motion);
    let mut falling = serde_json::from_value::<SessionSave>(awake)
        .unwrap()
        .restore(&rules)
        .unwrap();
    for t in 601..=650 {
        falling
            .step(&sim, t, Command::default(), &Scene::default())
            .unwrap();
    }
    let base = falling.completed().ground().unwrap().get(id).unwrap().base;
    assert!(base.y < 4.1 && base.y > 4.0, "{base:?}");
    let height = |y| {
        let mut bad = state.clone();
        bad["physics"]["sleeping"][index]["fall"]["center"][1] = json!(y);
        bad
    };
    let on_box = locations
        .iter()
        .position(|v| v[0].as_f64().unwrap() < -1.)
        .unwrap();
    let mut buried = state.clone();
    let inside = &mut buried["physics"]["sleeping"][on_box]["fall"];
    inside["center"] = json!([-2., 4.05011, -2.]);
    inside["turn"] = json!([0., 0., 0., 1.]);
    for key in ["velocity", "spin"] {
        inside[key] = json!([0., 0., 0.]);
    }
    let mut active = buried.clone();
    let mut hidden = active["physics"]["sleeping"]
        .as_array_mut()
        .unwrap()
        .remove(on_box);
    hidden["asleep"] = json!(false);
    hidden["fall"]["quiet"] = json!(0);
    active["physics"]["active"]
        .as_array_mut()
        .unwrap()
        .push(hidden);
    let mut accepted = Vec::new();
    for (name, bad) in [
        ("below", height(-5.)),
        ("air", height(50.)),
        ("wall", wall),
        ("inside", buried),
        ("active", active),
    ] {
        let opened = verify(&bind, bad.clone()).is_ok();
        // Keep the historical host restore path independent of v4-only checks.
        assert!(
            serde_json::from_value::<SessionSave>(bad.clone())
                .unwrap()
                .restore(&rules)
                .is_ok()
        );
        let mut writer = Writer::default();
        Binding::new([1; 32], [2; 32], bind.rules.clone())
            .submit(
                &mut writer,
                path.with_extension(name),
                serde_json::from_value(bad).unwrap(),
                controls(),
            )
            .unwrap();
        accepted.push((opened, writer.finish().is_ok()));
    }
    assert_eq!(accepted, [(false, false); 5]);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn authored_drop_cannot_sleep_inside_a_solid_box() {
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["geometry"]["box_colliders"] = json!([[[-3., 4., -3.], [-1., 5.5, -1.]]]);
    p["spawns"][0]["position"] = json!([-2., 4., -2.]);
    let rules = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
    assert!(matches!(
        Session::new(World::demo(42, 0), &rules),
        Err(native_engine::inventory::Reject::Occupied)
    ));
    // A real drop just above the same box is allowed to land on its top.
    p["spawns"][0]["position"][1] = json!(5.5);
    let rules = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
    let mut game = Session::new(World::demo(42, 0), &rules).unwrap();
    let sim = Simulator::new(1).unwrap();
    let id = game.snapshot().ground.unwrap().sample.unwrap().id;
    let pos = |game: &Session| game.completed().ground().unwrap().get(id).unwrap().base;
    let start = pos(&game);
    for tick in 1..=600 {
        game.step(&sim, tick, Command::default(), &Scene::default())
            .unwrap();
    }
    let end = pos(&game);
    let stopped = game.completed().ground().unwrap().awake() == 0;
    assert!(
        end.y > 5.5 && stopped,
        "id={id}, start={start:?}, end={end:?}, stopped={stopped}"
    );
}

#[test]
fn queued_drop_inside_a_box_cannot_enter_a_new_slot() {
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["geometry"]["box_colliders"] = json!([[[-3., 4., -3.], [-1., 5.5, -1.]]]);
    let bytes = serde_json::to_vec(&p).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let bind = Binding::new([1; 32], [2; 32], bytes.clone());
    let game = Session::new(World::demo(42, 0), &rules).unwrap();
    let mut state = serde_json::to_value(offline(&game).freeze()).unwrap();
    verify(&bind, state.clone()).unwrap();
    let fall = &mut state["physics"]["pending"][0]["fall"];
    fall["anchor"] = json!([-2., 4., -2.]);
    fall["center"] = json!([-2., 4.75, -2.]);
    fall["turn"] = json!([0., 0., 0., 1.]);
    let old = serde_json::from_value::<SessionSave>(state.clone())
        .unwrap()
        .restore(&rules)
        .unwrap();
    assert_eq!(old.completed().ground().unwrap().waiting(), 1);
    let read = verify(&bind, state.clone()).is_ok();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("queued");
    let mut writer = Writer::default();
    bind.submit(
        &mut writer,
        path.clone(),
        serde_json::from_value(state).unwrap(),
        controls(),
    )
    .unwrap();
    assert_eq!(
        (read, writer.finish().is_ok(), path.exists()),
        (false, false, false)
    );
}

#[test]
fn enclosed_spawn_has_no_publication_even_on_retry() {
    use native_engine::{
        ground::DropWorld, inventory::Reject, random::Rng, simulation::ItemSession,
    };
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["geometry"]["box_colliders"] = json!([[[-3., 4., -3.], [-1., 5.5, -1.]]]);
    let mut blocked = p["spawns"][0].clone();
    blocked["position"] = json!([-2., 4., -2.]);
    p["spawns"].as_array_mut().unwrap().push(blocked);
    let rules = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
    let mut actor = rules.spawn().unwrap();
    let mut bodies = ItemSession::default();
    let mut rng = Rng::new(0);
    let shape = rules
        .rules
        .get(337)
        .unwrap()
        .ground
        .unwrap()
        .shape()
        .unwrap();
    for &spawn in rules.rules.spawns().unwrap() {
        bodies.place(&mut actor, spawn, shape, &mut rng).unwrap();
    }
    let map = rules.geometry.unwrap().build().unwrap();
    let world = DropWorld {
        boxes: &map.boxes,
        terrain: Some(&map.terrain),
        triangles: Some(&map.triangles),
    };
    let mut published = Vec::new();
    for _ in 0..2 {
        assert_eq!(
            bodies.initialize(
                &actor,
                map.spawn.into(),
                world,
                |_| Some(shape),
                |item, _| published.push(item.id)
            ),
            Err(Reject::Occupied)
        );
        assert!(!bodies.initialized());
    }
    assert!(published.is_empty(), "{published:?}");
    bodies
        .initialize(
            &actor,
            map.spawn.into(),
            DropWorld {
                boxes: &[],
                ..world
            },
            |_| Some(shape),
            |item, _| published.push(item.id),
        )
        .unwrap();
    assert_eq!(published, [3, 4]);
}

#[test]
fn manual_drop_above_a_low_box_can_be_saved_and_reclaimed() {
    let sim = Simulator::new(1).unwrap();
    let mut results = Vec::new();
    for (top, ceiling) in [
        (4.95, None),
        (4.999, None),
        (5.2, None),
        (4., None),
        (4.6, Some(6.3)),
        (4.6, Some(5.17)),
    ] {
        let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
        p["spawns"] = json!([]);
        if top > 4. {
            p["geometry"]["box_colliders"] = json!([[[-1., 4., -2.], [1., top, -0.41]]]);
            if let Some(cap) = ceiling {
                p["geometry"]["box_colliders"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!([[-1., 5.15, -2.], [1., cap, -0.41]]));
            }
        }
        let failures = reclaim_after_drop(&sim, p, false, |anchor, end| {
            if top >= 5. || ceiling.is_some() {
                anchor[2] > -0.41 && end[2] > -0.41
            } else {
                end[1] > top || end[2] > -0.41
            }
        });
        if !failures.is_empty() {
            results.push((top, ceiling, failures));
        }
    }
    assert!(results.is_empty(), "{results:?}");
}

#[test]
fn prone_drop_stays_under_the_ceiling_with_the_player() {
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["spawns"] = json!([]);
    p["geometry"]["box_colliders"] = json!([[[-2., 4.84, -3.9], [2., 4.87, -0.6]]]);
    let failures = reclaim_after_drop(&Simulator::new(1).unwrap(), p, true, |anchor, end| {
        (anchor[1] - 4.).abs() < 0.001 && end[1] < 4.84
    });
    assert!(failures.is_empty(), "{failures:?}");
}

fn reclaim_after_drop(
    sim: &Simulator,
    p: serde_json::Value,
    crawl: bool,
    visible: impl Fn([f32; 3], [f32; 3]) -> bool,
) -> Vec<String> {
    use native_engine::ground::{GroundAction, GroundRequest};
    let mut results = Vec::new();
    let bytes = serde_json::to_vec(&p).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let bind = Binding::new([1; 32], [2; 32], bytes);
    let mut game = Session::new(World::demo(42, 0), &rules).unwrap();
    let stance = if crawl {
        PlayerStance::Prone
    } else {
        PlayerStance::Stand
    };
    if crawl {
        for tick in 1..=80 {
            game.step(
                sim,
                tick,
                Command {
                    axes: [0, 1000],
                    stance,
                    ..Default::default()
                },
                &Scene::default(),
            )
            .unwrap();
        }
        let pos = game.snapshot().position;
        assert!(pos[2] < -1.2 && pos[2] > -3.2, "{pos:?}");
        assert_eq!(game.snapshot().stance, PlayerStance::Prone);
    }
    let drop_tick = game.world().tick + 1;
    let cmd = |game: &Session, action| Command {
        stance,
        ground: Some(GroundRequest {
            id: 2,
            revision: game.snapshot().revision,
            action,
        }),
        ..Default::default()
    };
    let before = game.actor().state.item(2).unwrap();
    game.step(
        sim,
        drop_tick,
        cmd(&game, GroundAction::Drop),
        &Scene::default(),
    )
    .unwrap();
    assert_eq!(
        game.snapshot().ground.unwrap().last_request,
        Some((drop_tick, 2, true))
    );
    let anchor = game.completed().ground().unwrap().get(2).unwrap().anchor;
    let dir = tempfile::tempdir().unwrap();
    for t in [drop_tick, drop_tick + 599] {
        while game.world().tick < t {
            game.step(
                sim,
                game.world().tick + 1,
                Command {
                    stance,
                    ..Default::default()
                },
                &Scene::default(),
            )
            .unwrap();
        }
        let end = game.completed().ground().unwrap().get(2).unwrap().base;
        let path = dir.path().join(format!("drop-{t}"));
        let mut writer = Writer::default();
        Binding::new([1; 32], [2; 32], bind.rules.clone())
            .submit(
                &mut writer,
                path.clone(),
                offline(&game).freeze(),
                View {
                    desired: stance,
                    ..controls()
                },
            )
            .unwrap();
        let state = writer.finish().and_then(|_| bind.open(&path));
        let saved = state.is_ok();
        let reclaimed = state.is_ok_and(|(seat, _)| {
            // Feed the loaded equipment and body table to the normal
            // command path. No access to the pre-save session here.
            let mut loaded = CompletedSeat::offline(
                &seat.world,
                &seat.player,
                &seat.life,
                &seat.gestures,
                &seat.actor,
                seat.ground.as_ref(),
            )
            .unwrap()
            .freeze()
            .restore(&rules)
            .unwrap();
            assert_eq!(loaded.world().tick, t);
            loaded
                .step(
                    sim,
                    t + 1,
                    cmd(&loaded, GroundAction::Nearby),
                    &Scene::default(),
                )
                .unwrap();
            loaded.snapshot().ground.unwrap().last_request == Some((t + 1, 2, true))
                && loaded.actor().state.item(2).is_some_and(|item| {
                    item.kind == before.kind
                        && item.quality == before.quality
                        && item.water == before.water
                        && item.fill_percent == before.fill_percent
                })
                && loaded.completed().ground().unwrap().get(2).is_none()
        });
        let clear = visible(anchor.to_array(), end.to_array());
        if !(saved && reclaimed && clear) {
            results.push(format!(
                "t={t} {anchor:?} {end:?} saved={saved} reclaimed={reclaimed} clear={clear}"
            ));
        }
    }
    results
}

#[test]
fn authored_bodies_require_a_landing_surface_on_a_complete_map() {
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut traces = Vec::new();
    for (i, (x, y, floor, geometry)) in [
        (0., 3., 4., "none"),
        (7., 4., 4., "none"),
        (0., 3.17, 4., "none"), // The sphere reaches the surface above the box.
        (7., 4., 4., "near"),   // The sphere clips the side of another box.
        (0., 4., 4., "none"),
        (0., -8., -8., "none"),
        (7., 4., 4., "box"),
        (7., 4., 4., "mesh"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
        p["spawns"][0]["position"] = json!([x, y, -2.]);
        p["geometry"]["terrain"]["heights"] = json!(vec![floor; 81]);
        p["geometry"]["spawn"][1] = json!(floor);
        match geometry {
            "near" => p["geometry"]["box_colliders"] = json!([[[7.08, 3., -3.], [8., 4., -1.]]]),
            "box" => p["geometry"]["box_colliders"] = json!([[[6., 3., -3.], [8., 4., -1.]]]),
            "mesh" => {
                p["geometry"]["triangle_colliders"] = json!([
                    [[6., 4., -3.], [6., 4., -1.], [8., 4., -1.]],
                    [[6., 4., -3.], [8., 4., -1.], [8., 4., -3.]]
                ])
            }
            "none" => {}
            _ => unreachable!(),
        }
        let bytes = serde_json::to_vec(&p).unwrap();
        let rules = Scenario::load(&bytes).unwrap();
        let b = Binding::new([1; 32], [2; 32], bytes);
        let mut trace = Vec::new();
        if let Ok(mut game) = Session::new(World::demo(42, 0), &rules) {
            for end in [0, 1, 6, 600, 3600] {
                for tick in game.world().tick + 1..=end {
                    game.step(&sim, tick, Command::default(), &Scene::default())
                        .unwrap();
                }
                let path = dir.path().join(format!("{i}-{end}"));
                let mut writer = Writer::default();
                Binding::new([1; 32], [2; 32], b.rules.clone())
                    .submit(
                        &mut writer,
                        path.clone(),
                        offline(&game).freeze(),
                        controls(),
                    )
                    .unwrap();
                let ok = writer.finish().is_ok();
                if ok {
                    let (seat, _) = b.open(&path).unwrap();
                    assert_eq!(seat.world.tick, end);
                    assert_eq!(seat.actor.state.ground_item(3).unwrap().quality, 73);
                }
                trace.push(ok);
            }
        }
        traces.push(trace);
    }
    assert_eq!(
        traces,
        [
            vec![],
            vec![],
            vec![],
            vec![],
            vec![true; 5],
            vec![true; 5],
            vec![true; 5],
            vec![true; 5]
        ]
    );
}

#[test]
fn a_distant_platform_can_still_arrive_with_a_region() {
    use native_engine::{RegionCoordinate, regions::Window};
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["spawns"][0]["position"] = json!([800., 4., -2.]);
    let bytes = serde_json::to_vec(&p).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let prepared = Session::prepare(World::demo(42, 0), &rules).unwrap();
    let window = Window::new(
        RegionCoordinate::checked(prepared.spawn()).unwrap(),
        prepared.obstacles(),
        [],
    )
    .unwrap();
    let game = prepared.start(Some(&window)).unwrap();
    assert_eq!(game.snapshot().ground.unwrap().sample.unwrap().id, 3);
    // The identical pose has no support if these are all of the colliders.
    let full = Binding::new([1; 32], [2; 32], bytes);
    assert!(
        verify(
            &full,
            serde_json::to_value(offline(&game).freeze()).unwrap()
        )
        .is_err()
    );
}
