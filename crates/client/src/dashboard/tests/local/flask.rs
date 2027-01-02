use super::*;
use native_engine::{
    Aabb,
    collision::StaticTriangleScene,
    ground::DropWorld,
    life::{Effect, Life, WaterKind},
    terrain::HeightField,
};

#[test]
#[ignore = "local CONTENT-054 cases, action profile, and matching Tutorial scene"]
fn local_flask_tutorial_rays_fill_silent_drink_once_and_keep_equipped() {
    let source = std::fs::read(std::env::var_os("NATIVE_REFILL_CASES").unwrap()).unwrap();
    assert_eq!(
        native_assets::source::sha256(&source),
        "7f46033f0d23403239414179f93247a9a416fb6d337affbf2f76d520df255830"
    );
    let reference: serde_json::Value = serde_json::from_slice(&source).unwrap();
    let bytes = std::fs::read(std::env::var_os("NATIVE_INTERACTION_SCENE").unwrap()).unwrap();
    let cache = native_assets::cache::SceneCache::from_json(&bytes).unwrap();
    let boxes: Vec<_> = cache
        .box_colliders
        .iter()
        .map(|b| Aabb {
            min: b[0],
            max: b[1],
        })
        .collect();
    let t = cache.terrain;
    let field = HeightField::new(t.origin, t.spacing, t.dimensions, t.heights).unwrap();
    let triangles = StaticTriangleScene::new(cache.triangle_colliders).unwrap();
    let world = DropWorld {
        boxes: &boxes,
        terrain: Some(&field),
        triangles: Some(&triangles),
    };
    #[derive(PartialEq, Eq, Clone, Copy, Debug)]
    enum Cursor {
        Closed,
        PressThenOpen,
        OpenThenRetry,
    }
    for (profile, cursor, interrupt) in [
        ("inventory/inventory.json", Cursor::Closed, false),
        ("normal/inventory.json", Cursor::Closed, false),
        ("inventory/inventory.json", Cursor::OpenThenRetry, false),
        ("inventory/inventory.json", Cursor::PressThenOpen, false),
        ("inventory/inventory.json", Cursor::Closed, true),
    ] {
        let with_cursor = cursor != Cursor::Closed;
        // Transfer takes 17 equipment frames. Give the primary button a
        // new press after completion. Drinking takes another 29 frames.
        let (fill, ready, drink, done) = if cursor == Cursor::OpenThenRetry {
            (10, 27, 28, 57)
        } else {
            (9, 26, 27, 56)
        };
        let (mut d, mut preview) = load_with_preview(profile, 42);
        d.verify_map(Some(&bytes)).unwrap();
        let p = &mut d.active.as_deref_mut().unwrap().0;
        let rays = reference["tutorial"]["rays"].as_array().unwrap();
        assert_eq!(rays.len(), 8);
        let mut shallow = None;
        let mut miss = None;
        for r in rays {
            let vec3 =
                |key: &str| Vec3::from_array(serde_json::from_value(r[key].clone()).unwrap());
            let aim = Aim {
                world,
                origin: vec3("aim_native"),
                direction: vec3("direction_native"),
            };
            let hit = aim.hit(&p.ground.as_ref().unwrap().waters);
            if let Some(distance) = r["hit"]["distance"].as_f64() {
                let hit = hit.unwrap_or_else(|| panic!("missed {}", r["key"]));
                assert!(
                    (f64::from(hit.distance) - distance).abs() < 0.0001,
                    "{}: {} vs {distance}",
                    r["key"],
                    hit.distance
                );
                assert_eq!(
                    hit.submerged as u8,
                    r["empty_secondary"].as_u64().unwrap_or(0) as u8
                );
            } else {
                assert!(hit.is_none(), "{}", r["key"]);
                miss = Some(aim);
            }
            if r["key"] == "shallow" {
                shallow = Some(aim);
            }
        }
        let mut life = Life::default();
        life.apply(Effect {
            water: -1,
            ..Default::default()
        });
        let id = p
            .state
            .items()
            .iter()
            .find(|i| i.kind == 337 && i.place.is_some_and(|s| s.page < 8))
            .unwrap()
            .id;
        p.set_mode(Mode::Closed);
        p.actor.inventory.fixture_select(Some(id));
        d.sync_equipment(&mut preview, 0, &life).unwrap();
        assert_eq!(preview.equip_duration(), Some(28));
        let hold = preview.held_pose(29);
        d.secondary_button(true, &life);
        let mut starts = Vec::new();
        let mut previous = 0;
        let mut drinking = false;
        let mut opened = false;
        let mut retried = false;
        for tick in 1..=310 {
            // The imported ray is fixed, so run the same hands phases as
            // Session::advance_player while supplying that ray directly.
            let mut hands = d.hands().unwrap();
            hands.begin_tick(&life);
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            let f = life.input_frame();
            let aim = if f < 9 {
                miss.unwrap()
            } else {
                shallow.unwrap()
            };
            let events = hands.step(&mut life, tick, false, Some(aim));
            d.present_inventory(tick, events, Some(&mut preview))
                .unwrap();
            preview.sample_pose(tick, 0.5).unwrap();
            let p = &d.active.as_deref().unwrap().0;
            let item = p.state.item(id).unwrap();
            assert_eq!(p.selected(), Some(id));
            assert_eq!(p.held(), Some(id));
            assert_eq!(
                item.water,
                if (fill..drink).contains(&f) {
                    WaterKind::Salty
                } else {
                    WaterKind::Empty
                },
                "{profile} {cursor:?} frame {f}"
            );
            assert_eq!(p.message.as_ref().unwrap().text, refill::label(item.water));
            if f >= fill {
                assert_eq!(item.quality, 100);
            }
            let v = life.vitals();
            assert_eq!(
                (v.water, v.immunity),
                if f < done { (99, 100) } else { (100, 74) },
                "{profile} {cursor:?} frame {f}"
            );
            let sounds = p
                .sounds
                .events
                .iter()
                .filter(|e| e.cue == Cue::Use { fixed_pitch: false })
                .count();
            assert_eq!(sounds, usize::from(f >= drink));
            assert_eq!(
                d.using_item(),
                (fill..ready).contains(&f) || (drink..done).contains(&f),
                "{profile} {cursor:?} frame {f}"
            );
            if previous != f && d.using_item() && (f == fill || f == drink) {
                starts.push(f);
            }
            previous = f;
            if with_cursor && !opened && f == 8 {
                // The old hold just missed. Only a distinct press before
                // opening the cursor may be pending for frame 9.
                if cursor == Cursor::PressThenOpen {
                    d.secondary_button(false, &life);
                    d.secondary_button(true, &life);
                    d.secondary_button(false, &life);
                }
                assert!(d.active.as_deref_mut().unwrap().0.open_key(KeyG));
                d.release_latches();
                opened = true;
            }
            if cursor == Cursor::OpenThenRetry && f == 9 && !retried {
                assert!(d.open());
                assert!(starts.is_empty());
                d.secondary_button(false, &life);
                d.active.as_deref_mut().unwrap().0.key(KeyG, None, false);
                assert!(!d.open());
                d.resume_buttons(&life);
                d.secondary_button(true, &life);
                d.secondary_button(false, &life);
                retried = true;
            }
            if f == ready && !drinking {
                d.secondary_button(false, &life);
                if cursor == Cursor::PressThenOpen {
                    d.active.as_deref_mut().unwrap().0.key(KeyG, None, false);
                    assert!(!d.open());
                    d.resume_buttons(&life);
                }
                d.primary_button(true, &life);
                if with_cursor {
                    assert!(d.active.as_deref_mut().unwrap().0.open_key(KeyG));
                    d.release_latches();
                }
                drinking = true;
            }
            if f == drink {
                d.primary_button(false, &life);
                if interrupt {
                    interrupt_drink(&mut d, &mut preview, &mut life, tick, hold);
                    break;
                }
            }
        }
        assert_eq!(retried, cursor == Cursor::OpenThenRetry);
        assert_eq!(starts, [fill, drink]);
    }
}

fn interrupt_drink(
    d: &mut Dashboard,
    preview: &mut crate::Preview,
    life: &mut Life,
    start: u64,
    hold: [(usize, u64); 2],
) {
    use native_engine::{
        Player, Simulator, World,
        simulation::{PlayerTick, Session},
    };
    let mut gestures = preview.take_gesture_controller().unwrap_or_default();
    let mut world = World::demo(7, 0);
    world.obstacles.clear();
    world.tick = start;
    let sim = Simulator::new(1).unwrap();
    let mut player = Player::spawn([0.; 3]);
    let p = &d.active.as_deref().unwrap().0;
    let id = p.held().unwrap();
    let item = p.state.item(id).unwrap();
    assert!(p.using.is_some());
    assert_eq!(item.water, WaterKind::Empty);
    let sounds = p.sounds.events.len();
    let drink = preview.held_pose(start);
    for i in 0..2 {
        assert_ne!(drink[i].0, hold[i].0);
    }
    life.damage(100, false);
    for tick in start + 1..=start + 150 {
        let respawn = tick == start + 2;
        if respawn {
            assert!(
                d.respawn(
                    &mut player,
                    life,
                    &mut gestures,
                    [0.; 3],
                    DropWorld::default()
                )
                .unwrap()
            );
            preview.reset_life_pose();
        }
        let turn = PlayerTick {
            lean: None,
            tick,
            input: Default::default(),
            ladder: Default::default(),
            desired: Default::default(),
            direction: Vec3::NEG_Z,
            world: &mut world,
            simulator: &sim,
            scene: Default::default(),
            attached: false,
        }
        .for_respawn(respawn);
        let done = Session::advance_player(turn, &mut player, life, &mut gestures, d.hands(), None)
            .unwrap();
        preview
            .present_gesture(done.gestures.before, false, tick - 1)
            .unwrap();
        d.present_inventory(tick, done.hands.unwrap(), Some(preview))
            .unwrap();
        preview
            .present_gesture(done.gestures.after, true, tick)
            .unwrap();
        preview
            .resolve_pose(&done.movement.motion, tick, done.input.wish_direction, 0.)
            .unwrap();
        let p = &d.active.as_deref().unwrap().0;
        assert!(p.using.is_none());
        assert_eq!(p.held(), Some(id));
        assert_eq!(p.state.item(id), Some(item));
        assert_eq!(p.sounds.events.len(), sounds);
        if life.alive() {
            assert_eq!(
                preview.held_pose(tick),
                hold,
                "body and hands at tick {tick}"
            );
        }
    }
}
