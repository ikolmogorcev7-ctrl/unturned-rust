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
        p.quick.selected = Some(item.id);
        d.sync_equipment(&mut preview, 0, &life).unwrap();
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
#[ignore = "local extended profiles with ordinary baseline use bindings"]
fn local_can_catalogue_excludes_partial_effects() {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    for name in ["extended-inventory", "extended-normal"] {
        let path = dir.join(name).join("inventory.json");
        let bytes = read_input(&path, "self-use catalogue", MAX_INVENTORY_BYTES, None).unwrap();
        let profile: Profile = serde_json::from_slice(&bytes).unwrap();
        let (_, catalog) = profile.build().unwrap();
        assert_eq!(catalog.len(), 181);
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
            if timed { 155 } else { 142 }
        );
        assert_eq!(
            catalog
                .values()
                .filter(|e| e.details.refill.is_some())
                .count(),
            4
        );
        for id in [1510, 1706, 1931, 1975] {
            assert!(catalog[&id].details.treatment.is_none());
        }
    }
}
