use super::*;
use native_engine::life::{Effect, Life};

#[test]
#[ignore = "local moving-item kit and separate hook-relative vertex reference"]
fn local_can_uses_hand_clock_then_consumes_once() {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let reference = std::fs::read(dir.join("can-oracle.bin")).unwrap();
    assert_eq!(
        native_assets::source::sha256(&reference),
        "fc712e151abeb874c9a7a7238b3107a405391300952244c006e06eb135712b92"
    );
    for name in ["inventory", "normal"] {
        let (mut d, mut preview) = load_with_preview(&format!("{name}/inventory.json"), 42);
        let mut life = Life::default();
        life.apply(Effect {
            food: -80,
            water: -50,
            health: -60,
            ..Default::default()
        });
        let p = &mut d.active.as_deref_mut().unwrap().0;
        let item = *p
            .state
            .items()
            .iter()
            .find(|e| e.kind == 13 && e.place.is_some_and(|p| p.page < 8))
            .unwrap();
        assert_eq!(item.quality, 100);
        p.set_mode(Mode::Closed);
        p.actor.inventory.fixture_select(Some(item.id));
        d.sync_equipment(&mut preview, 0, &life).unwrap();
        preview.wait_for_held_probe();
        assert_eq!(preview.equip_duration(), Some(30));
        d.primary_button(true, &life);
        let mut started = None;
        let mut frames = 0;
        let mut worst = 0f32;
        for tick in 0..=380 {
            if tick > 0 {
                life.begin_tick(Default::default(), Default::default());
                life.finish_tick(false, false, None);
                let before = d.using_item();
                d.advance_use(&mut life, tick, false, None, Some(&mut preview))
                    .unwrap();
                if !before && d.using_item() {
                    assert_eq!(life.input_frame(), 8);
                    assert!(started.replace(tick).is_none());
                    d.primary_button(false, &life);
                }
                d.sync_equipment(&mut preview, tick, &life).unwrap();
            }
            preview.sample_pose(tick, 0.5).unwrap();
            preview.sample_pose(tick, 1.).unwrap();
            let elapsed = started.map_or(tick, |s| tick - s);
            if elapsed <= if started.is_some() { 322 } else { 30 } {
                worst = worst.max(preview.check_can_pose(&reference, frames, elapsed as f32));
                frames += 1;
            }
            let p = &d.active.as_deref().unwrap().0;
            let done = life.input_frame() >= 76;
            assert_eq!(p.state.item(item.id).is_none(), done, "{name} at {tick}");
            assert_eq!(life.vitals().food, if done { 75 } else { 20 });
            assert_eq!(life.vitals().health, if done { 50 } else { 40 });
            assert_eq!(life.vitals().water, 50);
        }
        assert_eq!(frames, 354);
        let p = &d.active.as_deref().unwrap().0;
        assert_eq!(
            p.sounds
                .events
                .iter()
                .filter(|e| e.cue == Cue::Use { fixed_pitch: true })
                .count(),
            1
        );
        assert!(!d.using_item());
        eprintln!("{name}: {frames} poses including endpoints, max component error {worst} m");
    }
}

#[test]
#[ignore = "CONTENT-066 input order with the real can and hand animations"]
fn local_can_only_starts_from_a_gameplay_press() {
    // At frame 7 the can has just become usable. Each sequence fits
    // between this point and the next equipment frame.
    for (sequence, starts) in [
        ("captured-before-menu", true),
        ("menu-first", false),
        ("held-menu-close", true),
        ("focus-lost", false),
    ] {
        let (mut d, mut preview) = load_with_preview("inventory/inventory.json", 42);
        let mut life = Life::default();
        life.apply(Effect {
            food: -80,
            water: -80,
            health: -80,
            ..Default::default()
        });
        let p = &mut d.active.as_deref_mut().unwrap().0;
        let id = p
            .state
            .items()
            .iter()
            .find(|i| i.kind == 13 && i.place.is_some_and(|at| at.page < 8))
            .unwrap()
            .id;
        p.set_mode(Mode::Closed);
        p.actor.inventory.fixture_select(Some(id));
        d.sync_equipment(&mut preview, 0, &life).unwrap();
        for tick in 1..=380 {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            d.advance_use(&mut life, tick, false, None, Some(&mut preview))
                .unwrap();
            d.sync_equipment(&mut preview, tick, &life).unwrap();
            let frame = life.input_frame();
            if tick == 34 {
                assert_eq!(frame, 7);
                if matches!(sequence, "captured-before-menu" | "focus-lost") {
                    d.primary_button(true, &life);
                }
                assert!(d.active.as_deref_mut().unwrap().0.open_key(KeyG));
                d.release_latches();
                match sequence {
                    "menu-first" => {
                        d.primary_button(true, &life);
                        d.primary_button(false, &life);
                    }
                    "held-menu-close" => {
                        d.primary_button(true, &life);
                        d.active.as_deref_mut().unwrap().0.key(KeyG, None, false);
                        assert!(!d.open());
                        d.resume_buttons(&life);
                    }
                    "focus-lost" => d.cancel_primary(),
                    _ => {}
                }
            }
            let p = &d.active.as_deref().unwrap().0;
            let spent = starts && frame >= 76;
            assert_eq!(
                d.using_item(),
                starts && (8..76).contains(&frame),
                "{sequence} frame {frame}"
            );
            assert_eq!(p.state.item(id).is_none(), spent, "{sequence}");
            let v = life.vitals();
            assert_eq!(
                (v.health, v.food, v.water),
                if spent { (30, 75, 20) } else { (20, 20, 20) }
            );
        }
        let p = &d.active.as_deref().unwrap().0;
        assert_eq!(
            p.sounds
                .events
                .iter()
                .filter(|e| matches!(e.cue, Cue::Use { .. }))
                .count(),
            usize::from(starts)
        );
    }
}

#[test]
#[ignore = "local extended profiles with ordinary baseline use bindings"]
fn local_can_catalogue_excludes_partial_effects() {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    for name in ["extended-inventory", "extended-normal"] {
        let path = dir.join(name).join("inventory.json");
        let bytes = read_input(&path, "self-use catalogue", MAX_INVENTORY_BYTES, None).unwrap();
        let profile: Profile = serde_json::from_slice(&bytes).unwrap();
        let (_, catalog) = profile.build().unwrap();
        let rewards = catalog.contains_key(&1928);
        assert_eq!(catalog.len(), if rewards { 183 } else { 181 });
        if rewards {
            assert_eq!(catalog[&1928].definition.initial_state.bytes(), &[0; 21]);
            assert!(catalog[&1930].definition.initial_state.bytes().is_empty());
            assert_eq!(catalog[&1938].details.warmth_seconds(), 6);
        }
        let timed = catalog[&1129].details.treatment.is_some();
        assert_eq!(
            catalog[&1129].details.warmth_seconds(),
            if timed { 20 } else { 0 }
        );
        assert_eq!(
            catalog[&70].details.treatment.as_ref().map(|t| t.vision),
            timed.then_some(10)
        );
        assert_eq!(
            catalog
                .values()
                .filter(|e| e.details.treatment.is_some())
                .count(),
            if rewards {
                164
            } else if timed {
                155
            } else {
                142
            }
        );
        assert_eq!(
            catalog
                .values()
                .filter(|e| e.details.refill.is_some())
                .count(),
            4
        );
        assert!(catalog[&1510].details.treatment.is_none());
        for id in [1706, 1931, 1938, 1942, 1943, 1946, 1974, 1975, 1978] {
            assert_eq!(
                catalog[&id]
                    .details
                    .treatment
                    .as_ref()
                    .is_some_and(|t| t.reward.is_some()),
                rewards
            );
            assert_eq!(catalog[&id].details.treatment.is_some(), rewards);
        }
    }
}

#[test]
#[ignore = "extended inventory with can, water and a free Hands cell"]
fn local_busy_can_allows_moving_water_during_use() {
    for profile in ["inventory/inventory.json", "normal/inventory.json"] {
        let (mut d, mut preview) = load_with_preview(profile, 42);
        let mut life = Life::default();
        life.apply(Effect {
            food: -80,
            health: -60,
            water: -50,
            ..Default::default()
        });
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.layout = Layout::new([1440, 810], 1., &p.state);
        let [can, water] = [13, 14].map(|kind| {
            *p.state
                .items()
                .iter()
                .find(|i| {
                    i.kind == kind && i.place.is_some_and(|at| at.page == p.state.hands().page)
                })
                .unwrap()
        });
        let rev = p.state.revision();
        p.set_mode(Mode::Closed);
        p.actor.inventory.fixture_select(Some(can.id));
        d.sync_equipment(&mut preview, 0, &life).unwrap();
        d.primary_button(true, &life);
        for tick in 1..=380 {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            d.advance_use(&mut life, tick, false, None, Some(&mut preview))
                .unwrap();
            d.sync_equipment(&mut preview, tick, &life).unwrap();
            if tick == 60 {
                d.primary_button(false, &life);
            }
            let p = &mut d.active.as_deref_mut().unwrap().0;
            match tick {
                70 => {
                    assert!(p.using.is_some());
                    assert!(p.open_key(KeyG));
                    p.motion
                        .advance(Instant::now() + Duration::from_secs(2), true);
                }
                130 => click(p, 615., 175.),
                165 => {
                    assert_eq!(p.drag.unwrap().id, water.id);
                    click(p, 565., 175.);
                    assert_eq!(p.state.revision(), rev + 1);
                    assert_eq!(p.state.item(water.id).unwrap().place.unwrap().cell, [2, 0]);
                }
                210 => {
                    click(p, 665., 175.);
                    click(p, 565., 175.);
                    assert_eq!(p.state.revision(), rev + 1);
                    assert!(p.drag.is_none());
                }
                _ => {}
            }
            if tick >= 70 {
                let spent = life.input_frame() >= 76;
                assert_eq!(p.mode, Mode::Inventory);
                assert_eq!(p.state.item(can.id).is_none(), spent);
                assert_eq!(p.using.is_none(), spent);
                assert_eq!(life.vitals().food, if spent { 75 } else { 20 });
                assert_eq!(life.vitals().health, if spent { 50 } else { 40 });
                assert_eq!(life.vitals().water, 50);
            }
        }
        let p = &d.active.as_deref().unwrap().0;
        assert_eq!(p.state.revision(), rev + 2);
        assert_eq!(p.state.item(water.id).unwrap().place.unwrap().cell, [2, 0]);
        assert_eq!(p.selected(), None);
    }
}

#[test]
#[ignore = "isolated CONTENT-063 stew profile with a matching animated character"]
fn local_steam_use_tracks_the_hand_and_stops_before_warmth_expires() {
    let path = PathBuf::from(std::env::var_os("NATIVE_STEAM_PROFILE").unwrap())
        .join("inventory/inventory.json");
    let (mut d, mut preview) = load_with_preview(path.to_str().unwrap(), 42);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    let id = p.state.items().iter().find(|e| e.kind == 1931).unwrap().id;
    let mut life = Life::default();
    p.set_mode(Mode::Closed);
    p.actor.inventory.fixture_select(Some(id));
    d.sync_equipment(&mut preview, 0, &life).unwrap();
    preview.wait_for_held_probe();
    d.primary_button(true, &life);
    let mut start = None;
    let mut seen = [0usize; 2];
    let mut critical = 0;
    for tick in 0..800 {
        if tick > 0 {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            let using = d.using_item();
            d.advance_use(&mut life, tick, false, None, Some(&mut preview))
                .unwrap();
            if !using && d.using_item() {
                assert!(start.replace(tick).is_none());
                d.primary_button(false, &life);
            }
            d.sync_equipment(&mut preview, tick, &life).unwrap();
        }
        for alpha in [0.5, 1., 1.] {
            if tick == 0 && alpha < 1. {
                continue;
            }
            preview.sample_pose(tick, alpha).unwrap();
        }
        let p = &d.active.as_deref().unwrap().0;
        let active = p.state.item(id).is_some();
        let counts = preview.check_steam_pose(tick, active);
        for (n, q) in seen.iter_mut().zip(counts) {
            *n += q;
        }
        if start.is_some_and(|s| matches!(tick - s, 600 | 608..=610)) {
            assert!(active);
            critical += 1;
        }
        if !active {
            assert_eq!(life.warmth(), 75);
            assert_eq!(p.state.items().iter().filter(|e| e.kind == 1930).count(), 1);
            assert_eq!(critical, 4);
            assert!(seen.iter().all(|q| *q > 0));
            eprintln!("stew started {start:?}, removed {tick}, projected quads {seen:?}");
            preview.check_new_steam_instances(tick + 1);
            return;
        }
    }
    panic!("still using the stew")
}
