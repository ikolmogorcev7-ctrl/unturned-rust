use super::*;
use native_engine::life::Life;

#[test]
#[ignore = "local inventory and validated durations, no window or audio"]
fn local_selection_and_use_match_with_or_without_a_character() {
    let replay = |with_view: bool| {
        let (mut d, preview, _menu) = local::load_with_menu("inventory/inventory.json", 42);
        let mut view = with_view.then_some(preview);
        let mut life = Life::default();
        life.apply(native_engine::life::Effect {
            food: -80,
            health: -60,
            ..Default::default()
        });
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.set_mode(Mode::Closed);
        let id = p
            .state
            .items()
            .iter()
            .find(|i| i.kind == 13 && i.place.is_some_and(|p| p.page < 8))
            .unwrap()
            .id;
        p.try_draw(id);
        d.step_equipment(view.as_mut(), 0, &life).unwrap();
        d.primary_button(true, &life);
        let mut history = Vec::new();
        for tick in 1..=380 {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            let events = d.hands().unwrap().step(&mut life, tick, false, None);
            if with_view {
                d.present_inventory(tick, events, view.as_mut()).unwrap();
            }
            if d.using_item() {
                d.primary_button(false, &life);
            }
            let p = &d.active.as_deref().unwrap().0;
            assert_eq!(p.state.item(id).is_none(), life.input_frame() >= 76);
            history.push((
                p.in_hand,
                p.equip_complete,
                d.using_item(),
                p.state.revision(),
                life.vitals(),
            ));
        }
        assert_eq!(life.vitals().food, 75);
        history
    };
    assert_eq!(replay(false), replay(true));
}

#[test]
#[ignore = "local equipment and animation profile, no window or audio"]
fn local_ladder_clears_draw_and_pending_use_on_the_first_frame() {
    let (mut d, mut preview, _menu) = local::load_with_menu("inventory/inventory.json", 42);
    let mut life = Life::default();
    let mut start = 0;
    for (kind, key) in [(13, Digit3), (363, Digit1), (97, Digit2), (337, Digit3)] {
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.set_mode(Mode::Closed);
        let item = *p.state.items().iter().find(|i| i.kind == kind).unwrap();
        let revision = p.state.revision();
        if key == Digit3 {
            p.quick.assign(0, item.id);
        }
        let binding = p.quick.key(item.id).unwrap();
        p.try_draw(item.id);
        d.sync_equipment(&mut preview, start, &life).unwrap();
        assert_eq!(d.active.as_deref().unwrap().0.in_hand, Some(item.id));
        d.primary_button(true, &life);
        d.secondary_button(true, &life);
        for offset in 1..=12 {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            let tick = start + offset;
            let events = d.hands().unwrap().step(&mut life, tick, offset <= 6, None);
            d.present_inventory(tick, events, Some(&mut preview))
                .unwrap();
            assert!(!d.hands_busy());
            assert!(!d.using_item());
            let p = &mut d.active.as_deref_mut().unwrap().0;
            assert_eq!(p.state.revision(), revision);
            assert_eq!(p.state.item(item.id), Some(item));
            assert_eq!(p.quick.key(item.id), Some(binding));
            if offset <= 6 {
                assert!(p.select_key(key));
                assert!(!p.hands_busy());
            }
        }
        start += 12;
    }
}
