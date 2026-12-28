use super::*;

mod regions;
use native_engine::{
    ground::{GroundAction, GroundRequest},
    simulation::SessionSave,
};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Platform {
    Slope,
    Edge,
    Wall,
    Pocket,
    WideWall,
    Lower,
}

fn platform(case: Platform) -> Vec<u8> {
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["spawns"][0]["position"] = json!([7., 4., -2.]);
    p["geometry"]["spawn"] = json!([2., 4., -2.]);
    if case == Platform::WideWall {
        p["geometry"]["spawn"][0] = json!(1.5);
    }
    if case != Platform::Edge {
        p["geometry"]["triangle_colliders"] = json!([
            [[6., 5., -3.], [6., 5., -1.], [8., 3., -1.]],
            [[6., 5., -3.], [8., 3., -1.], [8., 3., -3.]]
        ]);
    }
    p["geometry"]["box_colliders"] = match case {
        Platform::Edge => json!([[[7.04, 3., -3.], [8., 4., -1.]]]),
        Platform::Wall => json!([[[3.25, 4., -4.], [4., 8., 0.]]]),
        Platform::Pocket => json!([[[3.25, 4., -4.], [3.35, 8., 4.]]]),
        Platform::WideWall => json!([[[2.15, 4., -4.], [3.35, 8., 4.]]]),
        Platform::Lower => json!([[[5., -9., -6.], [16., -8., 0.]]]),
        Platform::Slope => json!([]),
    };
    serde_json::to_vec(&p).unwrap()
}

fn open_seat(bytes: &[u8], state: SessionSave) -> native_engine::simulation::OfflineSeat {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slot");
    let mut writer = Writer::default();
    let b = || Binding::new([1; 32], [2; 32], bytes.to_vec());
    b().submit(&mut writer, path.clone(), state, controls())
        .unwrap();
    writer.finish().unwrap();
    b().open(&path).unwrap().0
}

fn restore_file(bytes: &[u8], rules: &Scenario, state: SessionSave) -> Session {
    let seat = open_seat(bytes, state);
    CompletedSeat::offline(
        &seat.world,
        &seat.player,
        &seat.life,
        &seat.gestures,
        &seat.actor,
        seat.ground.as_ref(),
    )
    .unwrap()
    .freeze()
    .restore(rules)
    .unwrap()
}

fn same_state(a: &Session, b: &Session) {
    let frame = |g: &Session| serde_json::to_vec(&offline(g).freeze()).unwrap();
    assert_eq!(frame(a), frame(b), "tick {}", a.world().tick);
}

fn reclaim(sim: &Simulator, mut resumed: Session) {
    let c = Command {
        ground: Some(GroundRequest {
            id: 3,
            action: GroundAction::Nearby,
            revision: resumed.snapshot().revision,
        }),
        ..Default::default()
    };
    resumed
        .step(sim, resumed.world().tick + 1, c, &Scene::default())
        .unwrap();
    assert!(resumed.completed().ground().unwrap().is_empty());
    let item = resumed.actor().state.item(3).unwrap();
    assert_eq!((item.kind, item.quality, item.fill_percent), (337, 73, 37));
    assert_eq!(
        resumed
            .actor()
            .state
            .items()
            .iter()
            .filter(|i| i.id == 3)
            .count(),
        1
    );
}

#[test]
fn sliding_off_a_real_platform_does_not_disable_future_saves() {
    let sim = Simulator::new(1).unwrap();
    let parallel = Simulator::new(4).unwrap();
    for case in [
        Platform::Slope,
        Platform::Edge,
        Platform::Wall,
        Platform::Pocket,
        Platform::WideWall,
        Platform::Lower,
    ] {
        let bytes = platform(case);
        let rules = Scenario::load(&bytes).unwrap();
        let mut game = Session::new(World::demo(42, 0), &rules).unwrap();
        let mut first_contact = false;
        let mut replay = None;
        let mut returned = None;
        let step = |g: &mut Session, s: &Simulator| {
            let tick = g.world().tick + 1;
            let mut command = Command::default();
            // The anchor must come from the map, including when a file
            // was opened after the player moved away from the spawn.
            if case == Platform::WideWall && tick <= 20 {
                command.axes = [-1000, 0];
            }
            g.step(s, tick, command, &Scene::default()).unwrap()
        };
        for end in [0, 1, 24, 60, 180, 600, 3600, 4200] {
            while game.world().tick < end {
                let before = (returned.is_none() && case != Platform::Lower)
                    .then(|| offline(&game).freeze());
                step(&mut game, &sim);
                let ground = game.completed().ground().unwrap();
                assert_eq!(ground.len(), 1);
                let pos = ground.get(3).unwrap().base;
                first_contact |= pos.x > 6. && pos.y < 4.2;
                if let Some(copy) = &mut replay {
                    step(copy, &parallel);
                    if game.world().tick <= returned.unwrap() + 12 {
                        same_state(&game, copy);
                    }
                }
                if pos.x < 4. && returned.is_none() {
                    assert_ne!(case, Platform::Lower);
                    if matches!(case, Platform::Wall | Platform::Pocket) {
                        assert!(pos.x < 3.25);
                    }
                    if case == Platform::WideWall {
                        assert_eq!(ground.get(3).unwrap().anchor.to_array(), [1.5, 4., -2.]);
                        assert!(game.snapshot().position[0] < 1.);
                        assert!(pos.x < 2.15);
                    }
                    let mut before = restore_file(&bytes, &rules, before.unwrap());
                    if case == Platform::WideWall {
                        // Drive the actual restored client-side physics
                        // directly, without rebuilding a host session first.
                        let mut seat = open_seat(&bytes, offline(&before).freeze());
                        let ground = seat.ground.as_mut().unwrap();
                        let map = seat.map.as_ref().unwrap();
                        assert!(seat.player.position[0] < 1.);
                        let world = native_engine::ground::DropWorld {
                            boxes: &seat.world.obstacles,
                            terrain: Some(&map.terrain),
                            triangles: Some(&map.triangles),
                        };
                        assert_eq!(
                            ground.step(
                                Some(&parallel),
                                world,
                                seat.player.position.into(),
                                |_| {}
                            ),
                            1
                        );
                        let item = ground.get(3).unwrap();
                        assert_eq!(item.anchor.to_array(), [1.5, 4., -2.]);
                        assert_eq!(item.base, pos);
                    }
                    step(&mut before, &parallel);
                    same_state(&game, &before);
                    let after = restore_file(&bytes, &rules, offline(&game).freeze());
                    same_state(&game, &after);
                    returned = Some(game.world().tick);
                    replay = Some(after);
                    eprintln!("returned {case:?} at tick {} to {pos:?}", game.world().tick);
                }
            }
            if let Some(copy) = &replay {
                same_state(&game, copy);
            }
            let loaded = restore_file(&bytes, &rules, offline(&game).freeze());
            same_state(&game, &loaded);
            if end >= 600 {
                let ground = loaded.completed().ground().unwrap();
                assert_eq!((ground.len(), ground.awake(), ground.waiting()), (1, 0, 0));
                let base = ground.get(3).unwrap().base;
                if case == Platform::Lower {
                    assert!(base.x > 5. && (-8.1..-7.8).contains(&base.y), "{base:?}");
                } else {
                    assert!((4.0..4.2).contains(&base.y), "{base:?}");
                    reclaim(&sim, loaded);
                }
            }
        }
        assert!(first_contact);
        assert_eq!(returned.is_some(), case != Platform::Lower);
    }
}
