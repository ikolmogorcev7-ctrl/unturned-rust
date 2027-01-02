//! Exercise the actual offline input and presentation adapters beside a
//! separate host Session. The two worlds share no actors, bodies or RNGs.
use super::*;
use native_engine::{
    Player, Simulator, World,
    ladder::LadderInput,
    life::{Life, WaterKind},
    simulation::{Command, PlayerTick, Scene, Session, SessionSave},
};
use serde_json::json;

fn empty_world() -> World {
    let mut world = World::demo(42, 0);
    world.obstacles.clear();
    world
}

fn setup(seed: u64, water: Option<u8>, nearby: bool) -> (Scenario, Panel, Session) {
    setup_with_height(
        seed,
        water,
        nearby,
        Player::spawn([0.; 3]).eye_height() - 0.75,
    )
}

fn setup_with_height(
    seed: u64,
    water: Option<u8>,
    nearby: bool,
    height: f32,
) -> (Scenario, Panel, Session) {
    setup_at(seed, water, nearby, [0., height, -2.])
}

fn setup_at(
    seed: u64,
    water: Option<u8>,
    nearby: bool,
    position: [f32; 3],
) -> (Scenario, Panel, Session) {
    let mut profile = json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":22,"size":[1,1],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}},
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":seed,
        "shortcuts":[null,null,null,null,null,null,null,null],"items":[],
        "spawns":[{"kind":22,"fill_percent":37,"yaw":0.0,"position":position}]
    });
    if let Some(water) = water {
        profile["spawns"] = json!([]);
        profile["items"] = json!([{"id":1,"kind":22,"water":water,"quality":73,"fill_percent":37,
            "place":{"page":2,"cell":[0,0]}}]);
    }
    if nearby {
        profile["items"][0]["place"]["page"] = json!(8);
        profile["geometry"] = json!({"spawn":[100.,4.,100.],
            "terrain":{"origin":[90.,90.],"spacing":1.,"dimensions":[21,21],"heights":vec![4.;441]},
            "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    }
    from_ground_profile(profile)
}

fn from_ground_profile(profile: serde_json::Value) -> (Scenario, Panel, Session) {
    let scenario = Scenario::load_detailed(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let host = Session::new(empty_world(), &scenario).unwrap();
    let mut panel = Panel::with_actor(
        scenario.spawn().unwrap(),
        crate::dashboard::tests::panel().catalog,
    );
    panel.layout = Layout::new([1280, 720], 1., &panel.state);
    let rules = panel.actor.rules().clone();
    let shape = rules.get(22).unwrap().ground.unwrap().shape().unwrap();
    let mut bodies = ItemSession::default();
    let mut rng = quality::stream(rules.loot_seed());
    for spawn in rules.spawns().unwrap() {
        bodies
            .place(&mut panel.actor.inventory, *spawn, shape, &mut rng)
            .unwrap();
    }
    panel.ground = Some(Ground {
        models: None,
        scene: String::new(),
        waters: vec![],
        shapes: BTreeMap::from([(22, shape)]),
        bodies,
        slots: HashMap::new(),
        render: vec![],
        window: Default::default(),
        updates: Vec::new(),
        rebuild_pending: false,
        ground_revision: None,
        eyes: None,
        releases_from: None,
    });
    (scenario, panel, host)
}

fn show_nearby(panel: &mut Panel) {
    let world = DropWorld::default();
    let eyes = Vec3::Y * Player::spawn([0.; 3]).eye_height();
    panel
        .project_nearby(eyes, |a, b| world.visible(a, b))
        .unwrap();
}

fn compare(panel: &Panel, host: &Session) {
    let snap = host.snapshot();
    let g = panel.ground.as_ref().unwrap();
    assert_eq!(snap.revision, panel.state.gameplay_revision());
    assert_eq!(snap.held, panel.actor.held());
    assert_eq!(host.actor().selected(), panel.actor.selected());
    assert_eq!(g.bodies.len(), g.render.len());
    assert_eq!(g.bodies.len(), snap.ground.as_ref().map_or(0, |s| s.count));
    if let Some(sample) = snap.ground.and_then(|s| s.sample) {
        let item = panel.state.ground_item(sample.id).unwrap();
        let body = g.bodies.get(sample.id).unwrap();
        assert_eq!(
            (
                item.id,
                item.kind,
                item.quality,
                item.fill_percent,
                item.water
            ),
            (
                sample.id,
                sample.kind,
                sample.quality,
                sample.fill_percent,
                sample.water
            )
        );
        assert_eq!(body.base.to_array(), sample.base);
        assert_eq!(body.rotation.to_array(), sample.rotation);
        assert_eq!(g.render[0].position, sample.base);
        assert_eq!(g.render[0].rotation, body.rotation);
        assert_eq!(g.render[0].id, item.id);
    } else {
        assert!(g.bodies.is_empty());
        assert_eq!(panel.state.item(1), host.actor().state.item(1));
        assert!(panel.state.item(1).is_some());
    }
}

#[test]
fn offline_and_host_match_every_tick_including_rejection_and_resume() {
    let sim = Simulator::new(2).unwrap();
    for (seed, water) in [
        (7, None),
        (83, None),
        (7, Some(0)),
        (7, Some(1)),
        (7, Some(2)),
        (7, Some(3)),
    ] {
        let (sc, mut p, mut host) = setup(seed, water, false);
        let mut player = Player::spawn([0.; 3]);
        let mut life = Life::default();
        let mut gestures = Default::default();
        let mut local_world = empty_world();
        let world = DropWorld::default();
        p.initialize_ground(&player, world).unwrap();
        compare(&p, &host);
        let initial = p.state.item(1).or_else(|| p.state.ground_item(1)).unwrap();
        assert_eq!(initial.fill_percent, 37);
        assert_eq!(u8::from(initial.water), water.unwrap_or(0));
        for tick in 1..=360 {
            let revision = host.snapshot().revision;
            let mut cmd = Command::default();
            let request = |action| {
                Some(GroundRequest {
                    revision,
                    id: 1,
                    action,
                })
            };
            let mut dir = Vec3::NEG_Z;
            match tick {
                1 | 2 if water.is_none() => {
                    // Same ID and revision. First face away, then face the object.
                    if tick == 1 {
                        dir = Vec3::X;
                        cmd.yaw = 9000;
                    }
                    cmd.ground = request(GroundAction::Pick);
                    p.pick_at_tick(
                        p.state.ground_item(1).unwrap(),
                        ItemView::aimed(
                            &player,
                            native_engine::simulation::TurnInput::looking(
                                dir.x.atan2(-dir.z),
                                dir.y.asin(),
                            )
                            .aiming(&life, None, None, world),
                            &[],
                            world,
                        ),
                    );
                }
                3 => {
                    let action = Action::Move(
                        1,
                        Place {
                            page: 2,
                            cell: [3, 1],
                            turn: 0,
                        },
                    );
                    cmd.inventory = Some(Edit { revision, action });
                    p.commit_drag(Edit {
                        revision: p.state.revision(),
                        action,
                    });
                }
                4 | 182 => {
                    cmd.ground = request(GroundAction::Drop);
                    p.apply(p.state.revision(), p.quick_transfer(1));
                }
                181 => {
                    p.set_mode(Mode::Inventory);
                    show_nearby(&mut p);
                    assert_eq!(p.ground.as_ref().unwrap().bodies.awake(), 0);
                    cmd.ground = request(GroundAction::Nearby);
                    p.check_action(1);
                }
                _ => {}
            }
            assert_eq!(
                p.state.gameplay_revision(),
                if tick == 2 && water.is_none() {
                    revision + 1
                } else {
                    revision
                }
            );
            assert_eq!(
                p.commit_item_input(tick, life.alive(), &player, world),
                matches!(tick, 3 | 4 | 181 | 182)
            );
            let event = host.step(&sim, tick, cmd, &Scene::default()).unwrap();
            let input = PlayerTick {
                lean: None,
                tick,
                input: Default::default(),
                desired: cmd.stance,
                ladder: LadderInput {
                    view_forward: [dir.x, dir.z],
                    forward: 0.,
                },
                direction: dir,
                world: &mut local_world,
                simulator: &sim,
                scene: Scene::default(),
                attached: false,
            };
            p.advance_player(
                input,
                &mut player,
                &mut life,
                &mut gestures,
                (f32::from(cmd.yaw) * 0.01).to_radians(),
            )
            .unwrap();
            assert_eq!(local_world.tick, host.world().tick);
            // The body and receipt exist before any refresh of Nearby.
            compare(&p, &host);
            let eyes = Vec3::from_array(player.position) + Vec3::Y * player.eye_height();
            for _ in 0..2 {
                p.project_nearby(eyes, |a, b| world.visible(a, b)).unwrap();
            }
            compare(&p, &host);
            let pickup = (tick == 2 && water.is_none()) || tick == 181;
            let released = tick == 4 || tick == 182;
            if tick == 1 && water.is_none() {
                assert!(matches!(event.inventory, Some(Err(Reject::InvalidData))));
                assert_eq!(p.notice, Some(reason(Reject::InvalidData)));
            } else if pickup || released || tick == 3 {
                assert_eq!(event.inventory.unwrap().unwrap().id, 1);
                assert!(p.notice.is_none());
            }
            assert_eq!(std::mem::take(&mut p.pickup_gesture), pickup);
            assert_eq!(event.pickup.is_some(), pickup);
            let cue = event
                .pickup
                .map(|e| {
                    assert_eq!((e.id, e.kind, e.gesture), (1, 22, true));
                    e.anchor
                })
                .or_else(|| {
                    released.then(|| p.ground.as_ref().unwrap().bodies.get(1).unwrap().anchor)
                });
            let expected: Vec<_> = cue
                .into_iter()
                .map(|anchor| ItemEvent {
                    kind: 22,
                    cue: Cue::World(anchor),
                })
                .collect();
            assert_eq!(std::mem::take(&mut p.sounds.events), expected);
            if tick == 20 || tick == 180 {
                let v3 = serde_json::to_vec(&host.freeze()).unwrap();
                host = serde_json::from_slice::<SessionSave>(&v3)
                    .unwrap()
                    .restore(&sc)
                    .unwrap();
                compare(&p, &host);
            }
        }
        let item = p.state.ground_item(1).unwrap();
        assert_eq!(
            (item.kind, item.quality, item.fill_percent, item.water),
            (initial.kind, initial.quality, 37, initial.water)
        );
        if water.is_none() {
            assert_eq!(item.water, WaterKind::Empty);
        }
    }
}

fn move_local(
    p: &mut Panel,
    player: &mut Player,
    life: &mut Life,
    gestures: &mut native_engine::gestures::HeldActions,
    scene: (&Simulator, &mut World, DropWorld<'_>),
    tick: u64,
    cmd: Command,
) {
    let (sim, local_world, world) = scene;
    let [right, forward] = cmd.axes;
    let mut keys = std::collections::HashSet::new();
    use winit::keyboard::KeyCode::*;
    for (axis, positive, negative) in [(right, KeyD, KeyA), (forward, KeyW, KeyS)] {
        match axis {
            1000 => {
                keys.insert(positive);
            }
            -1000 => {
                keys.insert(negative);
            }
            0 => {}
            _ => panic!("a physical key adapter requires digital axes"),
        }
    }
    if cmd.sprint {
        keys.insert(ShiftLeft);
    }
    let mut jump = cmd.jump;
    let input = crate::player_tick::keyboard(
        &keys,
        crate::vision::VisionInput::new(Some(7)).controls,
        &mut jump,
        (f32::from(cmd.yaw) * 0.01).to_radians(),
        (f32::from(cmd.pitch) * 0.01).to_radians(),
        p.mode != Mode::Closed,
    );
    let input = PlayerTick {
        lean: None,
        tick,
        input: input.movement,
        desired: cmd.stance,
        ladder: input.ladder,
        direction: input.direction,
        world: local_world,
        simulator: sim,
        scene: Scene {
            terrain: world.terrain,
            triangles: world.triangles,
            ..Default::default()
        },
        attached: false,
    }
    .for_respawn(cmd.respawn);
    p.advance_player(
        input,
        player,
        life,
        gestures,
        (f32::from(cmd.yaw) * 0.01).to_radians(),
    )
    .unwrap();
    assert_eq!(local_world.tick, tick);
}

#[test]
fn startup_places_nearby_before_the_first_movement_or_fall() {
    let sim = Simulator::new(1).unwrap();
    for forward in [0, 1000] {
        let (sc, mut p, mut host) = setup(7, Some(2), true);
        let map = sc.into_geometry().unwrap().build().unwrap();
        let world = DropWorld {
            boxes: &map.boxes,
            terrain: Some(&map.terrain),
            triangles: Some(&map.triangles),
        };
        let mut player = Player::spawn_on_terrain(map.spawn, &map.terrain);
        let spawn = player.position;
        let mut life = Life::default();
        let mut gestures = Default::default();
        let mut local_world = empty_world();
        local_world.obstacles = map.boxes.clone();
        // Reproduce the old ordering separately: load left page 8 unbound.
        let (_, mut late, _) = setup(7, Some(2), true);
        assert!(late.ground.as_ref().unwrap().bodies.is_empty());
        assert_eq!(host.snapshot().ground.unwrap().count, 1);
        p.initialize_ground(&player, world).unwrap();
        compare(&p, &host);
        let first = *p.ground.as_ref().unwrap().bodies.get(1).unwrap();
        assert!(first.anchor.distance(player.position.into()) < 2.);
        assert!(first.anchor.y >= 4.);
        for tick in 1..=90 {
            let cmd = Command {
                axes: [0, forward],
                ..Command::default()
            };
            host.step(&sim, tick, cmd, &Scene::default()).unwrap();
            move_local(
                &mut p,
                &mut player,
                &mut life,
                &mut gestures,
                (&sim, &mut local_world, world),
                tick,
                cmd,
            );
            assert_eq!(host.snapshot().position, player.position);
            let feet = Vec3::from_array(player.position);
            if tick == 1 {
                if forward != 0 {
                    assert_ne!(player.position, spawn);
                }
                late.ground
                    .as_mut()
                    .unwrap()
                    .advance(Some(&sim), world, feet);
                late.sync_ground(
                    feet,
                    feet + Vec3::Y * player.eye_height(),
                    0.,
                    |a, b, r| world.settle(a, b, r),
                    |a, b| world.visible(a, b),
                )
                .unwrap();
                let delayed = late.ground.as_ref().unwrap().bodies.get(1).unwrap();
                assert_ne!(
                    delayed.base.to_array(),
                    host.snapshot().ground.unwrap().sample.unwrap().base
                );
            }
            p.initialize_ground(&player, world).unwrap();
            compare(&p, &host);
            let body = p.ground.as_ref().unwrap().bodies.get(1).unwrap();
            assert_eq!(body.anchor, first.anchor);
            assert!(p.sounds.events.is_empty() && !p.pickup_gesture);
        }
    }
}

#[test]
fn nearby_clicks_use_tick_geometry_and_never_redirect_to_a_new_projection() {
    use native_engine::Aabb;
    let sim = Simulator::new(1).unwrap();
    let wall = Aabb {
        min: [-1., 0., -1.1],
        max: [1., 3., -0.9],
    };
    for input in 0..3 {
        for case in ["near", "wall", "far", "stale", "dead"] {
            let (sc, mut p, _) = setup(7, None, false);
            let mut player = Player::spawn([0.; 3]);
            p.initialize_ground(&player, DropWorld::default()).unwrap();
            p.set_mode(Mode::Inventory);
            show_nearby(&mut p);
            let item = p.state.item(1).unwrap();
            let revision = p.state.revision();
            let target = Place {
                page: 2,
                cell: [3, 1],
                turn: 0,
            };
            let before = *p.ground.as_ref().unwrap().bodies.get(1).unwrap();
            for _ in 0..2 {
                match input {
                    0 => p.apply(revision, p.quick_transfer(1)),
                    1 => p.check_action(1),
                    _ => p.commit_drag(Edit {
                        revision,
                        action: Action::Move(1, target),
                    }),
                }
                assert_eq!(p.state.item(1), Some(item));
                assert_eq!(p.state.revision(), revision);
                assert!(p.sounds.events.is_empty() && !p.pickup_gesture);
            }
            let mut map = World::demo(42, 0);
            map.obstacles.clear();
            match case {
                "wall" => map.obstacles.push(wall.clone()),
                "far" => player.position[0] = 10.,
                "stale" => {
                    assert!(p.actor.inventory.project_nearby(&BTreeSet::new()).unwrap());
                }
                _ => {}
            }
            let world = DropWorld {
                boxes: &map.obstacles,
                ..Default::default()
            };
            let expected = case == "near";
            let token = p.state.gameplay_revision();
            let committed = p.commit_item_input(1, case != "dead", &player, world);
            assert_eq!(committed, case != "dead");
            assert!(!p.commit_item_input(1, true, &player, DropWorld::default()));
            let g = p.ground.as_ref().unwrap();
            assert_eq!(g.bodies.is_empty(), expected);
            assert_eq!(p.state.gameplay_revision(), token + u64::from(expected));
            if expected {
                let acquired = p.state.item(1).unwrap();
                if input == 2 {
                    assert_eq!(acquired.place, Some(target));
                }
                assert_eq!(
                    p.sounds.events,
                    [ItemEvent {
                        kind: 22,
                        cue: Cue::World(before.anchor)
                    }]
                );
                assert!(p.pickup_gesture);
            } else {
                assert!(p.state.ground_item(1).is_some());
                assert_eq!(g.bodies.get(1).unwrap().anchor, before.anchor);
                assert!(p.sounds.events.is_empty() && !p.pickup_gesture);
            }
            if matches!(case, "near" | "wall") && input != 2 {
                let mut host = Session::new(map, &sc).unwrap();
                let command = Command {
                    ground: Some(GroundRequest {
                        revision: token,
                        id: 1,
                        action: GroundAction::Nearby,
                    }),
                    ..Default::default()
                };
                let event = host.step(&sim, 1, command, &Scene::default()).unwrap();
                assert_eq!(event.inventory.unwrap().is_ok(), expected);
                assert_eq!(event.pickup.is_some(), expected);
                assert_eq!(host.snapshot().revision, p.state.gameplay_revision());
                if expected {
                    assert_eq!(host.actor().state.item(1), p.state.item(1));
                }
            }
        }
    }
}

#[test]
fn delayed_nearby_action_after_walking_away_matches_the_host() {
    let sim = Simulator::new(1).unwrap();
    let (_, mut p, mut host) = setup(83, None, false);
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut local_world = empty_world();
    let world = DropWorld::default();
    p.initialize_ground(&player, world).unwrap();
    p.set_mode(Mode::Inventory);
    show_nearby(&mut p);
    let revision = p.state.revision();
    p.set_mode(Mode::Closed);
    // Keep an old projection for this test. Only physical reach can veto
    // the click, not a revision change. Move both simulations independently.
    for tick in 1..=90 {
        let cmd = Command {
            axes: [0, -1000],
            ..Default::default()
        };
        host.step(&sim, tick, cmd, &Scene::default()).unwrap();
        move_local(
            &mut p,
            &mut player,
            &mut life,
            &mut gestures,
            (&sim, &mut local_world, world),
            tick,
            cmd,
        );
        assert_eq!(player.position, host.snapshot().position);

        compare(&p, &host);
    }
    assert!(player.position[2] > 2.);
    p.set_mode(Mode::Inventory);
    assert_eq!(revision, p.state.revision());
    assert!(p.state.item(1).is_some());
    p.check_action(1);
    let next = local_world.checked_end_tick(1).unwrap();
    assert_eq!(next, 91);
    assert!(p.commit_item_input(next, true, &player, world));
    let req = GroundRequest {
        revision: p.state.gameplay_revision(),
        id: 1,
        action: GroundAction::Nearby,
    };
    let command = Command {
        ground: Some(req),
        ..Default::default()
    };
    let event = host.step(&sim, next, command, &Scene::default()).unwrap();
    move_local(
        &mut p,
        &mut player,
        &mut life,
        &mut gestures,
        (&sim, &mut local_world, world),
        next,
        command,
    );
    assert_eq!(local_world.tick, host.world().tick);
    assert!(matches!(event.inventory, Some(Err(Reject::InvalidData))));
    assert!(event.pickup.is_none());
    assert_eq!(p.notice, Some(reason(Reject::InvalidData)));
    assert!(p.sounds.events.is_empty() && !p.pickup_gesture);
    assert_eq!(p.state.revision(), revision);
    compare(&p, &host);
}

#[test]
fn projected_commands_do_not_claim_hidden_items_or_replace_a_pending_drag() {
    let (_, mut p, _) = setup(7, None, false);
    let player = Player::spawn([0.; 3]);
    let world = DropWorld::default();
    p.initialize_ground(&player, world).unwrap();
    assert!(p.state.item(1).is_none());
    p.check_action(1);
    assert!(p.commit_item_input(1, true, &player, world));
    assert_eq!(p.notice, Some(reason(Reject::UnknownItem)));
    assert!(p.ground.as_ref().unwrap().bodies.get(1).is_some());
    assert!(p.sounds.events.is_empty() && !p.pickup_gesture);
    p.set_mode(Mode::Inventory);
    show_nearby(&mut p);
    let target = Place {
        page: 2,
        cell: [3, 1],
        turn: 0,
    };
    p.commit_drag(Edit {
        revision: p.state.revision(),
        action: Action::Move(1, target),
    });
    p.check_action(1);
    p.set_mode(Mode::Closed);
    assert!(p.commit_item_input(1, true, &player, world));
    assert!(!p.commit_item_input(1, true, &player, world));
    assert_eq!(p.state.item(1).unwrap().place, Some(target));
    assert_eq!(p.sounds.events.len(), 1);
    assert!(p.ground.as_ref().unwrap().bodies.is_empty());
}

#[test]
fn pointer_drag_between_click_and_tick_survives_only_unchanged_ownership() {
    use winit::event::MouseButton::Left;
    let point_at = |p: &mut Panel, id| {
        let rect = p
            .layout
            .item(p.state.item(id).unwrap(), &p.catalog)
            .unwrap();
        p.cursor = Some([rect.x + rect.width * 0.5, rect.y + rect.height * 0.5]);
        assert_eq!(p.hover(), Some(id));
    };
    let click = |p: &mut Panel| {
        p.mouse(Left, true);
        p.mouse(Left, false);
    };
    for blocked in [true, false] {
        let (_, mut p, _) = setup(7, None, false);
        let mut player = Player::spawn([0.; 3]);
        let world = DropWorld::default();
        p.initialize_ground(&player, world).unwrap();
        p.layout = Layout::new([3440, 1440], 1., &p.state);
        p.set_mode(Mode::Inventory);
        p.motion
            .advance(Instant::now() + Duration::from_secs(1), true);
        show_nearby(&mut p);
        point_at(&mut p, 1);
        let before = p.state.revision();
        p.control = true;
        click(&mut p);
        p.control = false;
        assert!(p.drag.is_none());
        click(&mut p);
        assert_eq!(p.drag.map(|d| (d.id, d.revision)), Some((1, before)));
        assert_eq!(p.sounds.events.len(), 1);
        assert_eq!(p.sounds.events[0].cue, Cue::Inventory);
        if blocked {
            player.position[0] = 10.;
        } else {
            // A third press has not yet been released when ownership changes.
            p.mouse(Left, true);
        }
        assert!(p.commit_item_input(1, true, &player, world));
        assert!(!p.commit_item_input(1, true, &player, world));
        let world_cues = |p: &Panel| {
            p.sounds
                .events
                .iter()
                .filter(|e| matches!(e.cue, Cue::World(_)))
                .count()
        };
        if blocked {
            assert_eq!(p.drag.map(|d| (d.id, d.revision)), Some((1, before)));
            assert_eq!(p.state.revision(), before);
            assert_eq!(world_cues(&p), 0);
            assert!(!p.pickup_gesture);
            assert!(p.ground.as_ref().unwrap().bodies.get(1).is_some());
        } else {
            show_nearby(&mut p);
            assert!(p.drag.is_none(), "pickup left an obsolete pointer drag");
            let item = p.state.item(1).unwrap();
            assert_eq!(item.place.unwrap().page, 2);
            assert_eq!(p.state.revision(), before + 1);
            assert!(p.ground.as_ref().unwrap().bodies.is_empty());
            assert!(std::mem::take(&mut p.pickup_gesture));
            assert_eq!(world_cues(&p), 1);
            point_at(&mut p, 1);
            p.mouse(Left, false);
            assert!(p.drag.is_none());
            click(&mut p);
            assert_eq!(p.drag.map(|d| (d.id, d.revision)), Some((1, before + 1)));
            assert!(!p.commit_item_input(1, true, &player, world));
            assert!(!p.pickup_gesture);
            assert_eq!(p.state.item(1), Some(item));
            assert_eq!(world_cues(&p), 1);
        }
    }
}

#[test]
fn held_pointer_action_is_independent_of_draw_frequency() {
    use winit::event::MouseButton::Left;
    let sim = Simulator::new(1).unwrap();
    for pickup in [true, false] {
        for hold in [true, false] {
            let run = |draws| {
                let (_, mut p, _) = setup(7, (!pickup).then_some(2), false);
                let mut player = Player::spawn([0.; 3]);
                let mut local_world = empty_world();
                let world = DropWorld::default();
                p.initialize_ground(&player, world).unwrap();
                p.layout = Layout::new([3440, 1440], 1., &p.state);
                p.set_mode(Mode::Inventory);
                let now = Instant::now() + Duration::from_secs(1);
                p.motion.advance(now, true);
                show_nearby(&mut p);
                let r = p.layout.item(p.state.item(1).unwrap(), &p.catalog).unwrap();
                let [x, y] = [r.x + r.width * 0.5, r.y + r.height * 0.5];
                let rev = p.state.gameplay_revision();
                p.control = true;
                p.cursor = Some([x, y]);
                p.mouse(Left, true);
                assert!(!p.commit_item_input(1, true, &player, world));
                p.cursor = Some([x + 6., y]);
                assert_eq!(p.hover(), Some(1));
                for _ in 0..draws {
                    p.prepare_overlay(now);
                }
                // Release before the next tick wins over this final move.
                if hold {
                    assert!(!p.commit_item_input(1, true, &player, world));
                    p.cursor = Some([x, y]);
                }
                p.mouse(Left, false);
                p.commit_item_input(1, true, &player, world);
                move_local(
                    &mut p,
                    &mut player,
                    &mut Life::default(),
                    &mut Default::default(),
                    (&sim, &mut local_world, world),
                    1,
                    Command::default(),
                );
                show_nearby(&mut p);
                (
                    p.state.gameplay_revision() - rev,
                    p.ground.as_ref().unwrap().bodies.get(1).is_some(),
                    p.state.ground_item(1).is_some(),
                    p.sounds
                        .events
                        .iter()
                        .filter(|e| matches!(e.cue, Cue::World(_)))
                        .count(),
                    p.pickup_gesture,
                )
            };
            let outcome = run(0);
            for renders in [1, 4] {
                assert_eq!(
                    run(renders),
                    outcome,
                    "pickup {pickup} held {hold} draws {renders}"
                );
            }
            let on_ground = pickup == hold;
            assert_eq!(
                outcome,
                (
                    u64::from(!hold),
                    on_ground,
                    on_ground,
                    usize::from(!hold),
                    pickup && !hold
                )
            );
        }
    }
}

mod aim;
mod buttons;
mod carried;
mod completed;
mod consumables;
mod controls;
mod placement;
mod projection;
mod receipts;
mod release;

/// Stop at the simulation boundary, before any preview, sound or Nearby pass.
/// A subsequent frame may never be drawn (minimized window or failed preview).
#[test]
fn moving_drop_is_complete_before_presentation_or_nearby_refresh() {
    check_moving_drop(empty_world());
}

#[test]
fn loaded_world_matches_serial_and_host_before_presentation() {
    let mut world = World::demo(42, 65);
    world.obstacles.clear();
    world.tick = 137;
    check_moving_drop(world);
}

fn check_moving_drop(mut local_world: World) {
    let sim = Simulator::new(2).unwrap();
    let (sc, mut p, _) = setup(83, Some(2), false);
    let mut host = Session::new(local_world.clone(), &sc).unwrap();
    let mut serial = local_world.clone();
    let epoch = local_world.tick;
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();

    let world = DropWorld::default();
    p.initialize_ground(&player, world).unwrap();
    p.set_mode(Mode::Closed);
    let initial = player.position;
    let mut capacity = 0;
    for step in 1..=180 {
        let tick = epoch + step;
        let mut cmd = Command::default();
        if step == 1 {
            cmd.axes = [0, 1000];
            cmd.ground = Some(GroundRequest {
                revision: p.state.gameplay_revision(),
                id: 1,
                action: GroundAction::Drop,
            });
            p.apply(p.state.revision(), p.quick_transfer(1));
        }
        assert_eq!(p.commit_item_input(tick, true, &player, world), step == 1);
        let remote = host.step(&sim, tick, cmd, &Scene::default()).unwrap();
        if step == 1 {
            assert!(remote.inventory.unwrap().unwrap().sent_to_ground);
        }
        move_local(
            &mut p,
            &mut player,
            &mut life,
            &mut gestures,
            (&sim, &mut local_world, world),
            tick,
            cmd,
        );
        Simulator::step_serial(&mut serial);
        assert_eq!(local_world, serial, "offline world at {tick}");
        assert_eq!(host.world(), &serial, "host world at {tick}");
        assert_eq!(player.position, host.snapshot().position);
        let g = p.ground.as_ref().unwrap();
        assert_eq!(g.bodies.len(), 1, "release missing at tick {tick}");
        let body = g.bodies.get(1).unwrap();
        if step == 1 {
            assert_ne!(player.position, initial);
            // Both drivers use the same phase. Check its release origin independently.
            let (offset, _) =
                native_engine::ground::scatter(1, p.state.gameplay_revision(), 0., false);
            assert_eq!(
                body.anchor,
                world.settle(player.position.into(), offset, 0.18)
            );
            assert_ne!(body.anchor, world.settle(initial.into(), offset, 0.18));
            assert_eq!(body.base, body.anchor + Vec3::Y * 0.75);
            capacity = g.updates.capacity();
        }
        assert!(g.updates.is_empty());
        assert_eq!(g.updates.capacity(), capacity);
        assert_eq!(g.eyes, None);
        assert_eq!(p.sounds.events.len(), 1);
        assert_eq!(p.sounds.events[0].cue, Cue::World(body.anchor));
        compare(&p, &host);
        if matches!(step, 1 | 60 | 170) {
            let bytes = serde_json::to_vec(&host.freeze()).unwrap();
            host = serde_json::from_slice::<SessionSave>(&bytes)
                .unwrap()
                .restore(&sc)
                .unwrap();
        }
    }
    let g = p.ground.as_ref().unwrap();
    assert_eq!(g.bodies.awake(), 0);
    assert_eq!((g.render.len(), g.slots.len()), (1, 1));
}
