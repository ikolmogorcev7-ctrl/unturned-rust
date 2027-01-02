//! Opt-in end-to-end check with the local launch kit and a real audio output.
//! No private profile data or application window needed by regular CI.
mod can;
mod exchanges;
mod extension;
mod flask;
mod moved;
mod resume;
mod timed;
use super::*;
use clap::Parser;
use glam::Vec3;
use std::path::PathBuf;

pub(crate) fn held_test_preview() -> crate::Preview {
    load_with_preview("inventory/inventory.json", 42).1
}

fn load(profile: &str, seed: u64) -> Dashboard {
    load_with_preview(profile, seed).0
}

fn load_with_preview(profile: &str, seed: u64) -> (Dashboard, crate::Preview) {
    let (dashboard, preview, _) = load_with_menu(profile, seed);
    (dashboard, preview)
}

pub(crate) fn profile_args(profile: &str, seed: u64) -> Args {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let mut argv = vec![
        "check".to_owned(),
        "--player-view".into(),
        "right".into(),
        "--character-live".into(),
        "--loot-seed".into(),
        seed.to_string(),
    ];
    for (flag, file) in [
        ("character-preview", "player/preview.json"),
        ("gesture-theme", "ui/player.json"),
        ("inventory-profile", profile),
    ] {
        let path = if flag == "gesture-theme" {
            std::env::var_os("NATIVE_TEST_THEME")
                .map(PathBuf::from)
                .unwrap_or_else(|| dir.join(file))
        } else {
            dir.join(file)
        };
        let sha = native_assets::source::sha256(&std::fs::read(&path).unwrap());
        argv.extend([
            format!("--{flag}"),
            path.display().to_string(),
            format!("--{flag}-sha256"),
            sha,
        ]);
    }
    Args::try_parse_from(argv).unwrap()
}

pub(crate) fn load_with_menu(profile: &str, seed: u64) -> (Dashboard, crate::Preview, Menu) {
    let args = profile_args(profile, seed);
    let mut preview = crate::Preview::prepare(&args).unwrap();
    let mut menu = Menu::load(&args, preview.as_mut()).unwrap();
    let dashboard = Dashboard::load(&args, &mut menu, preview.as_mut()).unwrap();
    (dashboard, preview.unwrap(), menu)
}

#[test]
#[ignore = "requires NATIVE_INTERACTION_PROFILE for the dashboard"]
fn local_respawn_after_inventory_or_chat_restores_capture_without_button_replay() {
    use native_engine::{Player, ground::DropWorld, life::Life};
    use winit::keyboard::KeyCode;
    let (mut d, _, mut menu) = load_with_menu("inventory/inventory.json", 42);
    for key in [KeyCode::Tab, KeyCode::Enter] {
        for captured in [true, false] {
            let mut inputs = crate::platform_input::Inputs::default();
            let mut player = Player::spawn([0.; 3]);
            let mut life = Life::default();
            let mut gestures = Default::default();
            d.primary_button(true, &life);
            d.secondary_button(true, &life);
            let panel = &mut d.active.as_deref_mut().unwrap().0;
            assert!(!panel.actor.buttons.idle());
            assert!(panel.open_key(key));
            d.restore = captured;
            assert!(d.open());
            life.damage(100, false);
            d.update_vitals(life.vitals());
            inputs.closed_on_death(d.take_restore(), menu.close());
            assert!(!d.open());
            assert!(!d.take_restore());
            let wall = vec![native_engine::Aabb {
                min: [-1., 0., -1.],
                max: [1., 3., 1.],
            }];
            let blocked = DropWorld {
                boxes: &wall,
                ..Default::default()
            };
            assert!(
                d.respawn(&mut player, &mut life, &mut gestures, [0.; 3], blocked)
                    .is_err()
            );
            inputs.closed_on_death(d.take_restore(), menu.close());
            assert!(
                d.respawn(
                    &mut player,
                    &mut life,
                    &mut gestures,
                    [0.; 3],
                    DropWorld::default()
                )
                .unwrap()
            );
            assert_eq!(inputs.take_recapture(true), captured);
            assert!(d.active.as_deref().unwrap().0.actor.buttons.idle());
            assert!(!inputs.take_recapture(true));
        }
    }
    // PlayerDashboardUI.close keeps the selected tab. Whether the
    // dashboard was still open or sliding away cannot change that.
    let mut stale = vec![];
    for (key, index) in [(KeyG, 0), (KeyY, 1), (KeyU, 2), (KeyM, 3)] {
        for close in [true, false] {
            let mut player = Player::spawn([0.; 3]);
            let mut life = Life::default();
            let mut gestures = Default::default();
            d.update_vitals(life.vitals());
            let panel = &mut d.active.as_deref_mut().unwrap().0;
            assert!(panel.open_key(key));
            panel
                .motion
                .advance(Instant::now() + Duration::from_secs(1), true);
            assert!(panel.motion.visible());
            if close {
                panel.key(Tab, None, false);
            }
            assert_eq!(panel.mode == Mode::Closed, close);
            life.damage(100, false);
            d.update_vitals(life.vitals());
            assert!(!d.open());
            assert!(
                d.respawn(
                    &mut player,
                    &mut life,
                    &mut gestures,
                    [0.; 3],
                    DropWorld::default()
                )
                .unwrap()
            );
            d.update_vitals(life.vitals());
            let panel = &mut d.active.as_deref_mut().unwrap().0;
            let visible = panel.motion.visible();
            assert!(panel.open_key(Tab));
            let opened = panel.motion.selected;
            eprintln!("after respawn {key:?} closed={close} visible={visible} selected={opened}");
            if visible || opened != index {
                stale.push((key, close, visible, opened));
            }
            assert!(panel.actor.buttons.idle());
            panel.key(Tab, None, false);
        }
    }
    assert!(stale.is_empty(), "stale page or animation: {stale:?}");
}

#[test]
#[ignore = "requires NATIVE_INTERACTION_PROFILE with self-use clips for drinks and medicine"]
fn local_consumable_clips_start_and_finish_on_input_frames() {
    use native_engine::life::{Effect, Life};
    for profile in ["inventory/inventory.json", "normal/inventory.json"] {
        for (kind, periods, gain, healing) in [
            (14, 38, 55, 0),
            (462, 29, 60, 0),
            (95, 29, 0, 15),
            (15, 21, 0, 75),
        ] {
            let (mut d, mut preview) = load_with_preview(profile, 42);
            let mut life = Life::default();
            life.apply(Effect {
                food: -90,
                water: -90,
                health: -80,
                ..Default::default()
            });
            let p = &mut d.active.as_deref_mut().unwrap().0;
            let item = *p
                .state
                .items()
                .iter()
                .find(|i| i.kind == kind && i.place.is_some_and(|place| place.page < 8))
                .unwrap();
            p.set_mode(Mode::Closed);
            p.actor.inventory.fixture_select(Some(item.id));
            d.sync_equipment(&mut preview, 0, &life).unwrap();
            assert_eq!(preview.equip_duration(), Some(28));
            d.primary_button(true, &life);
            let mut starts = Vec::new();
            for tick in 1..=230 {
                life.begin_tick(Default::default(), Default::default());
                life.finish_tick(false, false, None);
                let before = d.using_item();
                d.advance_use(&mut life, tick, false, None, Some(&mut preview))
                    .unwrap();
                if !before && d.using_item() {
                    starts.push(life.input_frame());
                    d.primary_button(false, &life);
                }
                d.sync_equipment(&mut preview, tick, &life).unwrap();
                preview.sample_pose(tick, 0.5).unwrap();
                let p = &d.active.as_deref().unwrap().0;
                let done = life.input_frame() >= 7 + periods;
                assert_eq!(
                    p.state.item(item.id).is_none(),
                    done,
                    "{profile} {kind} {tick}"
                );
                let restored = (gain as f32 * (f32::from(item.quality) / 100.)) as u8;
                let v = life.vitals();
                assert_eq!(v.water, 10 + if done { restored } else { 0 });
                assert_eq!(v.health, 20 + if done { healing } else { 0 });
            }
            assert_eq!(starts, [7]);
            let p = &d.active.as_deref().unwrap().0;
            assert_eq!(
                p.sounds
                    .events
                    .iter()
                    .filter(|e| matches!(e.cue, Cue::Use { .. }))
                    .count(),
                1
            );
            println!(
                "{profile} {kind} Q{} start 7 duration {periods}",
                item.quality
            );
        }
    }
}

fn sync(d: &mut Dashboard, feet: Vec3) {
    d.commit_item_input(
        1,
        true,
        &native_engine::Player::spawn(feet.into()),
        Default::default(),
    );
    d.sync_ground(
        feet,
        feet + Vec3::Y * 1.6,
        0.,
        false,
        |base, offset, _| base + offset,
        |_, _| true,
    )
    .unwrap();
}

fn loot(d: &Dashboard) -> Vec<Item> {
    d.drops().map(|b| d.ground_item(b.id).unwrap()).collect()
}

#[test]
#[ignore = "requires the local Tutorial and Normal inventory profiles"]
fn local_releasing_the_same_cell_keeps_the_loaded_items_in_place() {
    let mut moved = Vec::new();
    for profile in ["inventory/inventory.json", "normal/inventory.json"] {
        for (scale, id, x, y, kind, source) in [
            (1.1, 5, 539., 193., 462, (2, [0, 0], 1)),
            (1.1, 12, 539., 303., 333, (2, [0, 2], 0)),
            (1.1, 14, 649., 506., 337, (3, [2, 0], 0)),
            (1.4, 5, 686., 245., 462, (2, [0, 0], 1)),
            (1.4, 14, 826., 644., 337, (3, [2, 0], 0)),
        ] {
            let mut d = load(profile, 42);
            let p = &mut d.active.as_deref_mut().unwrap().0;
            p.layout = Layout::new([1920, 1080], scale, &p.state);
            assert!(p.open_key(Tab));
            p.motion
                .advance(Instant::now() + Duration::from_secs(1), true);
            sync(&mut d, Vec3::ZERO);
            let p = &mut d.active.as_deref_mut().unwrap().0;
            assert_eq!(p.layout.scale, scale);
            let before = p.state.clone();
            let item = before.item(id).unwrap();
            let pos = item.place.unwrap();
            assert_eq!((item.kind, (pos.page, pos.cell, pos.turn)), (kind, source));
            p.cursor = Some([x, y]);
            assert_eq!(p.hover(), Some(id));
            click_before_tick(p, x, y);
            let drag = p.drag.unwrap();
            assert_eq!((drag.id, drag.turn), (id, pos.turn));
            assert_eq!(p.state, before);
            click_before_tick(p, x, y);
            assert!(p.pending_item.is_none());
            p.test_tick();
            let after = p.state.item(id).unwrap().place.unwrap();
            let versions = (before.gameplay_revision(), p.state.gameplay_revision());
            println!(
                "{profile} scale={scale} id={id} xy=({x},{y}) grab={:?} {:?} -> {:?} revision={versions:?}",
                drag.grab, pos.cell, after.cell
            );
            assert!(p.drag.is_none() && p.notice.is_none());
            assert_eq!(
                p.sounds.events,
                [ItemEvent {
                    kind,
                    cue: Cue::Inventory
                }; 2]
            );
            if before != p.state {
                moved.push((profile, scale, id, pos, after, versions));
            }
        }
    }
    assert!(moved.is_empty(), "{moved:?}");
}

#[test]
#[ignore = "requires the local Tutorial and Normal inventory profiles"]
fn local_a_full_turn_of_an_already_rotated_carton_returns_to_the_initial_grab() {
    let mut failures = Vec::new();
    let seam = 588_f32;
    for profile in ["inventory/inventory.json", "normal/inventory.json"] {
        for (x, col) in [(seam.next_down(), 2), (seam, 2), (seam.next_up(), 1)] {
            for turns in [0, 4] {
                let mut d = load(profile, 42);
                let p = &mut d.active.as_deref_mut().unwrap().0;
                p.layout = Layout::new([1920, 1080], 1.2, &p.state);
                assert!(p.open_key(Tab));
                p.motion
                    .advance(Instant::now() + Duration::from_secs(1), true);
                sync(&mut d, Vec3::ZERO);
                let p = &mut d.active.as_deref_mut().unwrap().0;
                let before = p.state.item(5).unwrap();
                assert_eq!((before.kind, before.place.unwrap().turn), (462, 1));
                let revision = p.state.gameplay_revision();
                click_before_tick(p, x, 210.);
                let start = p.drag.unwrap().grab;
                for _ in 0..turns {
                    p.key(KeyR, None, false);
                }
                let drag = p.drag.unwrap();
                assert_eq!((drag.id, drag.turn), (5, 1));
                click(p, 678., 270.);
                assert!(p.drag.is_none() && p.notice.is_none());
                assert_eq!(
                    p.sounds.events,
                    vec![
                        ItemEvent {
                            kind: 462,
                            cue: Cue::Inventory
                        };
                        turns + 2
                    ]
                );
                assert_eq!(p.state.gameplay_revision(), revision + 1);
                let after = p.state.item(5).unwrap().place.unwrap();
                assert_eq!((after.page, after.turn), (2, 1));
                if start != drag.grab || after.cell != [col, 1] {
                    failures.push((profile, x, turns, start, drag.grab, after.cell));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
#[ignore = "requires the local Tutorial and Normal inventory profiles"]
fn local_maplestrike_rotates_over_three_rows_but_lands_in_its_original_orientation() {
    for profile in ["inventory/inventory.json", "normal/inventory.json"] {
        let mut d = load(profile, 42);
        let old = d.drops().count();
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.layout = Layout::new([1920, 720], 1., &p.state);
        assert!(p.open_key(Tab));
        p.motion
            .advance(Instant::now() + Duration::from_secs(1), true);
        sync(&mut d, Vec3::ZERO);
        let p = &mut d.active.as_deref_mut().unwrap().0;
        let item = p.state.item(9).unwrap();
        let revision = p.state.gameplay_revision();
        assert_eq!((item.kind, item.place.unwrap().page), (363, 0));
        assert_eq!(revision, 5);
        assert_eq!(p.state.definition(item.kind).unwrap().footprint(1), [2, 4]);
        let target = *p.layout.sections.last().unwrap();
        assert_eq!((target.grid.page, target.grid.size), (8, [8, 3]));
        // First weapon slot. The pointer copy becomes two by four.
        p.cursor = Some([145., 625.]);
        assert_eq!(p.hover(), Some(9));
        click_before_tick(p, 145., 625.);
        assert_eq!(p.drag.map(|d| d.grab), Some([2., 1.]));
        p.key(KeyR, None, false);
        assert_eq!(p.drag.map(|d| d.grab), Some([1., 2.]));
        assert_eq!(p.drag.map(|v| (v.id, v.turn)), Some((9, 1)));
        assert_eq!(p.state.item(9), Some(item));
        assert_eq!([target.body.x + 25., target.body.y + 25.], [1200., 175.]);
        click_before_tick(p, 1200., 175.);
        assert!(p.drag.is_none());
        assert_eq!(p.state.gameplay_revision(), revision);
        sync(&mut d, Vec3::ZERO);
        let anchor = d.drop_body(9).unwrap().anchor;
        assert!(anchor.distance(Vec3::new(-4. / 48., 0., -21. / 48.)) < 1e-6);
        assert_eq!(d.drops().count(), old + 1);
        for repeat in 0..=2 {
            let p = &mut d.active.as_deref_mut().unwrap().0;
            let loose = p.state.item(9).unwrap();
            let pos = loose.place.unwrap();
            assert_eq!((pos.page, pos.cell, pos.turn), (8, [0, 0], 0));
            assert_eq!(
                loose,
                Item {
                    place: Some(pos),
                    ..item
                }
            );
            assert_eq!(p.state.gameplay_revision(), revision + 1);
            assert_eq!(p.layout.sections.last().unwrap().grid.size, [8, 5]);
            let sounds = std::mem::take(&mut p.sounds.events);
            if repeat == 0 {
                assert!(sounds.iter().all(|e| e.kind == 363));
                assert_eq!(
                    sounds.iter().map(|e| e.cue).collect::<Vec<_>>(),
                    [
                        Cue::Inventory,
                        Cue::Inventory,
                        Cue::Inventory,
                        Cue::World(anchor)
                    ]
                );
            } else {
                assert!(sounds.is_empty());
            }
            assert!(!p.pickup_gesture);
            if repeat < 2 {
                p.key(Tab, None, false);
                assert!(p.open_key(Tab));
                sync(&mut d, Vec3::ZERO);
                assert_eq!(d.drops().count(), old + 1);
            }
        }
        println!(
            "{profile} item 9 kind 363 slot 0, preview 2x4 over 8x3, placed 4x2 on 8x5 at {anchor:?}"
        );
    }
}

#[test]
#[ignore = "requires local Tutorial and Normal kit, movement bank and audio device"]
fn local_interaction_round_trip() {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let bank = PathBuf::from(std::env::var_os("NATIVE_MOVEMENT_BANK").unwrap());
    let manifest = dir.join("inventory/interactions.json");
    let hash = native_assets::source::sha256(&std::fs::read(&manifest).unwrap());
    let mut d = load("normal/inventory.json", 42);
    let initial = loot(&d);
    let rules = std::fs::read(dir.join("normal/rules.json")).unwrap();
    let scenario = native_engine::inventory::actor::Scenario::load(&rules).unwrap();
    let expected = scenario.rules().spawns().unwrap();
    assert!(
        initial
            .iter()
            .map(|item| item.kind)
            .eq(expected.iter().map(|spawn| spawn.kind)),
        "ground items must match the numeric profile in spawn order"
    );
    assert_eq!(initial, loot(&load("normal/inventory.json", 42)));
    assert_ne!(initial, loot(&load("normal/inventory.json", 888)));
    assert!(
        loot(&load("inventory/inventory.json", 42))
            .iter()
            .all(|i| i.quality == 100)
    );
    println!("seed 42 {initial:?}");
    let can = initial.iter().find(|i| i.kind == 28).unwrap();
    assert_eq!(can.fill_percent, 0);
    let mut audio = crate::audio::Playback::load(&bank, 42, Some((&manifest, &hash))).unwrap();
    assert!(audio.report().startup_error.is_none());
    let id = can.id;
    let feet = d.drop_body(id).unwrap().anchor;
    let listener = (feet + Vec3::Y * 1.6).to_array();
    d.active.as_deref_mut().unwrap().0.set_mode(Mode::Inventory);
    sync(&mut d, feet);
    d.drain_sounds(Some(&mut audio), listener, feet.to_array());
    assert_eq!(audio.report().interactions.unwrap().scheduled, 0);
    let start = d.drop_body(id).unwrap().pivot.y - feet.y;
    assert!((start - 0.75).abs() < 0.001, "pivot {start}");
    let floor = [native_engine::Aabb {
        min: [-100., feet.y - 1., -100.],
        max: [100., feet.y, 100.],
    }];
    let world = native_engine::ground::DropWorld {
        boxes: &floor,
        ..Default::default()
    };
    for _ in 0..10 {
        d.step_drops(world);
    }
    assert!(d.drop_body(id).unwrap().pivot.y - feet.y < start);
    d.pickup(id, true);
    d.pickup(id, true);
    sync(&mut d, feet);
    assert!(d.drop_body(id).is_none());
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(p.state.item(id).unwrap().quality, can.quality);
    p.set_mode(Mode::Inventory);
    p.apply(
        p.state.revision(),
        Action::Transfer(id, p.state.nearby().page),
    );
    sync(&mut d, feet);
    let body = *d.drop_body(id).unwrap();
    assert!((body.pivot.y - body.anchor.y - 0.75).abs() < 0.001);
    for _ in 0..180 {
        d.step_drops(world);
        sync(&mut d, feet);
    }
    let rest = d.drop_body(id).unwrap();
    println!("canister after release {rest:?}");
    assert!((rest.rotation * Vec3::Y).y > 0.999);
    assert!((rest.base.y - feet.y).abs() < 0.002);
    assert!(rest.base.distance(body.anchor) < 0.25);
    sync(&mut d, feet + Vec3::X * 10.);
    sync(&mut d, feet);
    let item = d.ground_item(id).unwrap();
    assert_eq!((item.quality, item.fill_percent), (can.quality, 0));
    d.pickup(id, false);
    sync(&mut d, feet);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    let recovered = p.state.item(id).unwrap();
    assert_eq!(
        (recovered.quality, recovered.fill_percent),
        (can.quality, 0)
    );
    assert_eq!(
        p.sounds.events.iter().map(|e| e.cue).collect::<Vec<_>>(),
        [
            Cue::World(feet),
            Cue::World(body.anchor),
            Cue::World(body.anchor)
        ]
    );
    for _ in 0..2 {
        d.drain_sounds(Some(&mut audio), listener, feet.to_array());
    }
    for _ in 0..100 {
        if audio.report().output.unwrap().completed_voices >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let report = audio.report();
    println!("{}", serde_json::to_string(&report).unwrap());
    assert_eq!(report.interactions.unwrap().scheduled, 3);
    let output = report.output.unwrap();
    assert!(output.non_silent_frames > 0 && output.completed_voices == 3 && !output.failed);
    assert_eq!(
        output.backend_errors + output.queue_overflows + output.mixer_rejected_commands,
        0
    );
}

#[test]
#[ignore = "requires local interaction kit and its Tutorial collision scene"]
fn local_interaction_static_world() {
    use native_engine::{
        Aabb, collision::StaticTriangleScene, ground::DropWorld, terrain::HeightField,
    };
    let mut d = load("normal/inventory.json", 42);
    let bytes = std::fs::read(std::env::var_os("NATIVE_INTERACTION_SCENE").unwrap()).unwrap();
    d.verify_map(Some(&bytes)).unwrap();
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
    let terrain = HeightField::new(t.origin, t.spacing, t.dimensions, t.heights).unwrap();
    let triangles = StaticTriangleScene::new(cache.triangle_colliders).unwrap();
    let world = DropWorld {
        boxes: &boxes,
        terrain: Some(&terrain),
        triangles: Some(&triangles),
    };
    for _ in 0..240 {
        d.step_drops(world);
    }
    for body in d.drops() {
        let kind = d.ground_item(body.id).unwrap().kind;
        println!("spawn {kind} {body:?}");
        assert!((body.base.y - body.anchor.y).abs() < 0.01);
        if kind == 28 {
            assert!((body.rotation * Vec3::Y).y > 0.999);
        }
    }
    let panel = &d.active.as_ref().unwrap().0;
    let g = panel.ground.as_ref().unwrap();
    // Pin the original fixture and both full catalogue generations. An
    // extra shape cannot stand in for a missing definition with another ID.
    let expected = if panel.catalog.contains_key(&1928) {
        183
    } else if panel.catalog.contains_key(&1975) {
        181
    } else {
        19
    };
    assert_eq!(panel.catalog.len(), expected);
    assert_eq!(g.shapes.len(), expected);
    for kind in panel.catalog.keys() {
        assert!(g.shapes.contains_key(kind), "missing ground shape {kind}");
    }
    check_static_drops(g, Some(world));
}

fn check_static_drops(g: &ground::Ground, table: Option<native_engine::ground::DropWorld<'_>>) {
    use native_engine::{Aabb, ground::DropWorld};
    let run = |kind, id, p: Vec3, yaw, scene| {
        let m = g.shapes[&kind];
        let mut f = m.spawn(id, p, yaw, 0);
        let mut tick = 0;
        while tick < 360 && !f.step(m, scene) {
            tick += 1;
        }
        let b = f.body(id, m);
        assert!(tick < 360, "{kind} {id} {f:?}");
        let h = ((b.rotation * m.orientation).conjugate() * Vec3::Y)
            .abs()
            .dot(m.half);
        let center = b.base + b.rotation * m.center;
        assert!(b.hit(center + Vec3::Y * 2., -Vec3::Y, 3.).is_some());
        (tick, center, center.y - h)
    };
    let floor = [Aabb {
        min: [-10., -1., -10.],
        max: [10., 0., 10.],
    }];
    for &kind in g.shapes.keys() {
        let mut slowest = 0;
        for id in 1..=16 {
            let (ticks, _, bottom) = run(
                kind,
                id,
                Vec3::ZERO,
                id as f32 * 0.72,
                DropWorld {
                    boxes: &floor,
                    ..Default::default()
                },
            );
            assert!(bottom.abs() < 0.002, "{kind} {id} {bottom}");
            slowest = slowest.max(ticks);
        }
        println!("floor {kind} 16 releases, asleep by tick {slowest}");
    }
    let Some(world) = table else {
        return;
    };
    // Same physical Tutorial table as the gas can spawn. Move the anchor
    // across its front edge, with the can's wide axis facing out.
    for offset in [-0.12, 0.12] {
        let at = Vec3::new(4.325, 35.012836, 4.039206 + offset);
        let (tick, c, bottom) = run(28, 17, at, 4.68, world);
        println!("table offset {offset}, sleep {tick}, center {c:?}, bottom {bottom}");
        let expected = if offset < 0. { at.y } else { 33.82534 };
        assert!((bottom - expected).abs() < 0.002);
    }
}

/// Load the intersection through the actual dashboard, then validate the
/// complete static catalogue without claiming full UI art or held models.
#[test]
#[ignore = "requires NATIVE_INTERACTION_PROFILE with extended inventory overlays"]
fn local_consumable_ground_and_font() {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    for name in ["inventory", "normal"] {
        let mut dashboard = load(&format!("{name}/inventory.json"), 42);
        let (panel, font) = dashboard.active.as_deref_mut().unwrap();
        let glyph = font.get('è');
        assert!(font.covers("Salmon Meunière"));
        assert!(glyph.distance_scale > 0.);
        assert_eq!(glyph.region[2..], [63, 86]);
        let path = dir.join(format!("extended-{name}/inventory.json"));
        let data = read_input(&path, "test catalogue", MAX_INVENTORY_BYTES, None).unwrap();
        let profile: Profile = serde_json::from_slice(&data).unwrap();
        let key = profile.ground_sha256.clone().unwrap();
        let (state, catalog) = profile.build().unwrap();
        let rewards = catalog.contains_key(&1928);
        let definitions = if rewards { 183 } else { 181 };
        assert_eq!(catalog.len(), definitions);
        assert!(catalog.values().all(|e| font.covers(&e.name)));
        assert_eq!(catalog[&1975].name, "Salmon Meunière");
        assert_eq!(catalog[&13].details.health, 10);
        // Keep the earlier profiles valid while checking exact action
        // counts for each generation of the local test data.
        let expected = match (
            catalog[&13].details.treatment.is_some(),
            catalog[&1129].details.treatment.is_some(),
        ) {
            (false, false) => 5,
            (true, false) => 142,
            (true, true) if rewards => 164,
            (true, true) => 155,
            (false, true) => panic!("missing baseline food binding"),
        };
        assert_eq!(
            catalog
                .values()
                .filter(|e| e.details.treatment.is_some())
                .count(),
            expected
        );
        let mut combined = Panel::new(state, catalog);
        let mut portrait = panel.portrait.take().unwrap();
        portrait.ground_models = panel.ground.as_mut().unwrap().models.take();
        combined.portrait = Some(portrait);
        let map = ground::Ground::bind(
            &path,
            &key,
            &mut combined,
            Some(42),
            ground::GroundLoad::Local,
        )
        .unwrap();
        assert_eq!(map.shapes.len(), definitions);
        assert_eq!(map.bodies.len(), 5);
        if name == "inventory" {
            check_static_drops(&map, None);
        }
        assert!(map.shapes.values().all(|shape| {
            shape.half.min_element() > 0. && shape.center.is_finite() && shape.pivot.is_finite()
        }));
        eprintln!(
            "{name}: {} shapes, {} active map spawns",
            map.shapes.len(),
            map.bodies.len()
        );
    }
}

#[test]
#[ignore = "local character profile with a can, bandage, pistol and rifle"]
fn local_equipment_switches_reuse_the_hand_stream() {
    for name in ["inventory", "normal"] {
        let (_, mut preview) = load_with_preview(&format!("{name}/inventory.json"), 42);
        preview.check_equipment_switches();
    }
}

// Local views of the same swap as the Alpha Valley inventory check.
// Resolve the cells from the actual loadout, independent of the item order.
#[test]
#[ignore = "local Tutorial + Normal catalogue with beans and bottled water in Hands"]
fn local_food_water_swap_preserves_both_instances() {
    for profile in ["inventory/inventory.json", "normal/inventory.json"] {
        let mut d = load(profile, 42);
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.layout = Layout::new([1440, 810], 1., &p.state);
        p.set_mode(Mode::Inventory);
        p.motion
            .advance(Instant::now() + Duration::from_secs(2), true);
        let [can, water] = [13, 14].map(|kind| {
            *p.state
                .items()
                .iter()
                .find(|i| i.kind == kind && i.place.is_some_and(|a| a.page == p.state.hands().page))
                .unwrap()
        });
        let positions = [can, water].map(|item| {
            let r = p.layout.item(item, &p.catalog).unwrap();
            (r.x + r.width * 0.5, r.y + r.height * 0.5)
        });
        p.actor.inventory.fixture_hand(Some(can.id));
        p.actor.inventory.fixture_select(Some(can.id));
        p.actor.inventory.fixture_mut().equip_complete = true;
        let count = p.state.items().len();
        let rev = p.state.revision();
        for step in 1..=2 {
            for (x, y) in positions {
                click(p, x, y);
            }
            assert!(p.drag.is_none());
            assert_eq!(p.mode, Mode::Inventory);
            assert_eq!(p.state.revision(), rev + step);
            assert_eq!(p.state.items().len(), count);
            assert_eq!(p.selected(), None);
            let [a, b] = if step == 1 {
                [water.place, can.place]
            } else {
                [can.place, water.place]
            };
            assert_eq!(p.state.item(can.id), Some(Item { place: a, ..can }));
            assert_eq!(p.state.item(water.id), Some(Item { place: b, ..water }));
            assert_eq!(p.sounds.events.len(), 2 * step as usize);
            p.commit_selection(Instant::now());
            assert_eq!(p.held(), None);
        }
    }
}
