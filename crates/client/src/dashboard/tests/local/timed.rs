//! Isolated sample profile containing the canonical heater and two Vision
//! strengths, both direct and child-rendered models. No device is opened.
use super::*;
use native_engine::life::{Life, Temperature};

#[test]
#[ignore = "local timed kit with the three items already in inventory"]
fn local_timed_use_clocks_and_bindings() {
    for name in ["inventory", "normal"] {
        for (kind, finish, vision, warmth) in
            [(70, 36, 10u8, 0u32), (273, 36, 40, 0), (1129, 28, 0, 250)]
        {
            let (mut d, mut preview) = load_with_preview(&format!("{name}/inventory.json"), 42);
            let mut life = Life::default();
            let p = &mut d.active.as_deref_mut().unwrap().0;
            let item = *p
                .state
                .items()
                .iter()
                .find(|e| e.kind == kind && e.place.is_some_and(|p| p.page < 8))
                .unwrap();
            let card = &p.catalog[&kind].details;
            assert_eq!(card.warmth_seconds(), if warmth > 0 { 20 } else { 0 });
            p.set_mode(Mode::Closed);
            p.actor.inventory.fixture_select(Some(item.id));
            d.sync_equipment(&mut preview, 0, &life).unwrap();
            assert_eq!(preview.equip_duration(), Some(28));
            d.primary_button(true, &life);
            let mut started = None;
            let end = finish + u64::from(warmth).max(u64::from(vision) * 13);
            for tick in 1..=5 * end {
                life.begin_tick(Default::default(), Default::default());
                life.finish_tick(false, false, None);
                let frame = life.input_frame();
                let was_using = d.using_item();
                d.advance_use(&mut life, tick, false, None, Some(&mut preview))
                    .unwrap();
                if !was_using && d.using_item() {
                    assert!(started.replace(frame).is_none());
                    d.primary_button(false, &life);
                }
                if frame <= finish + 1 {
                    d.sync_equipment(&mut preview, tick, &life).unwrap();
                    preview.sample_pose(tick, 0.5).unwrap();
                }
                let p = &d.active.as_deref().unwrap().0;
                let done = frame >= finish;
                assert_eq!(
                    p.state.item(item.id).is_none(),
                    done,
                    "{name} #{kind} frame {frame}"
                );
                let age = frame.saturating_sub(finish) as u32;
                assert_eq!(
                    life.warmth(),
                    if done { warmth.saturating_sub(age) } else { 0 }
                );
                assert_eq!(
                    life.vision().remaining,
                    if done {
                        vision.saturating_sub((age / 13) as u8)
                    } else {
                        0
                    }
                );
                assert_eq!(
                    life.vitals().temperature,
                    if age > 0 && age < warmth {
                        Temperature::Warm
                    } else {
                        Temperature::None
                    }
                );
                if frame >= end {
                    break;
                }
            }
            assert_eq!(life.input_frame(), end);
            assert_eq!(started, Some(7));
            assert_eq!(life.vision().revision, if vision > 0 { 2 } else { 0 });
            let p = &d.active.as_deref().unwrap().0;
            assert_eq!(
                p.sounds
                    .events
                    .iter()
                    .filter(|e| matches!(e.cue, Cue::Use { .. }))
                    .count(),
                1
            );
            println!("{name} #{kind}: start 7, finish {finish}, expiry {end}");
        }
    }
}
