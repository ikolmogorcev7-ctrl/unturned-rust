use super::*;

#[test]
fn exchange_keeps_inventory_open_and_stows_either_selected_item() {
    for held in [None, Some(1), Some(2)] {
        let mut p = panel_with(|items| {
            items[0].details.usable = true;
            items[1].details.usable = true;
        });
        assert!(p.actor.inventory.bind_slot(0, Some(1)));
        assert!(p.actor.inventory.bind_slot(1, Some(2)));
        p.actor.inventory.fixture_select(held);
        click(&mut p, 465., 175.);
        p.cursor = Some([615., 175.]);
        assert!(matches!(
            p.target(),
            Some((
                _,
                Ok(Action::Swap {
                    moving: 1,
                    other: 2,
                    turn: 1
                })
            ))
        ));
        click(&mut p, 615., 175.);
        assert!(p.drag.is_none());
        assert_eq!(p.mode, Mode::Inventory);
        assert!(p.notice.is_none());
        assert_eq!(p.state.revision(), 1);
        assert_eq!(p.state.item(2).unwrap().place.unwrap().cell, [0, 0]);
        assert_eq!(p.state.item(1).unwrap().place.unwrap().cell, [3, 0]);
        assert_eq!(p.selected(), None);
        assert_eq!(p.quick().bindings().count(), 0);
        assert_eq!(p.sounds.events.len(), 2);
    }
}

#[test]
fn shortcut_follows_the_cell_through_rotation_but_not_a_drag_to_empty_space() {
    let mut p = panel_with(|items| {
        items[0].details.usable = true;
        items[1].details.usable = true;
    });
    assert!(p.actor.inventory.bind_slot(0, Some(2)));
    click(&mut p, 615., 175.);
    p.key(KeyR, None, false);
    click(&mut p, 615., 175.);
    assert_eq!(p.state.item(2).unwrap().place.unwrap().turn, 1);
    assert_eq!(p.quick().key(2), Some("3"));
    click(&mut p, 615., 175.);
    click(&mut p, 665., 175.);
    assert_eq!(p.state.item(2).unwrap().place.unwrap().cell, [4, 0]);
    assert_eq!(p.quick().key(2), None);
}

#[test]
fn identical_kinds_preserve_bound_addresses_and_unrelated_selection() {
    let mut p = panel_with(|items| {
        items[0].details.usable = true;
        items[1].details.usable = true;
    });
    let copy = p
        .actor
        .inventory
        .fixture_mut()
        .state
        .apply(0, Action::Give(22))
        .unwrap();
    let r = p
        .layout
        .item(p.state.item(copy).unwrap(), &p.catalog)
        .unwrap();
    assert!(p.actor.inventory.bind_slot(0, Some(2)));
    assert!(p.actor.inventory.bind_slot(1, Some(copy)));
    p.actor.inventory.fixture_select(Some(1));
    click(&mut p, 615., 175.);
    click(&mut p, r.x + 10., r.y + 10.);
    assert_eq!(p.state.revision(), 2);
    assert_eq!(p.quick().key(copy), Some("3"));
    assert_eq!(p.quick().key(2), Some("4"));
    assert_eq!(p.selected(), Some(1));
}

#[test]
fn occupied_nearby_cells_never_exchange_with_carried_items() {
    let mut p = panel();
    p.apply(0, p.quick_transfer(2));
    p.test_tick();
    let old = p.state.clone();
    let ground = p.layout.item(p.state.item(2).unwrap(), &p.catalog).unwrap();
    click(&mut p, ground.x + 10., ground.y + 10.);
    click(&mut p, 465., 175.);
    assert_eq!(p.state, old);
    assert!(p.drag.is_none());
    click(&mut p, 465., 175.);
    click(&mut p, ground.x + 10., ground.y + 10.);
    assert!(p.drag.is_none());
    assert_eq!(p.state.item(2), old.item(2));
    assert_eq!(p.state.item(1).unwrap().place.unwrap().page, 8);
}

#[test]
fn occupied_weapon_slot_uses_the_requested_slot_and_draws_the_incoming_weapon() {
    let mut p = weapon_panel();
    p.apply(0, Action::SlotWeapon(1));
    p.test_tick();
    click(&mut p, 615., 175.);
    let r = p.layout.slots()[0];
    click(&mut p, r.x + 5., r.y + 5.);
    assert_eq!(p.state.weapon(0).unwrap().id, 2);
    assert_eq!(p.state.weapon(1), None);
    assert_eq!(p.state.item(1).unwrap().place.unwrap().cell, [3, 0]);
    assert_eq!(p.selected(), Some(2));
    assert_eq!(p.mode, Mode::Closed);
}

#[test]
fn between_occupied_slots_the_current_slot_wins_before_exchange() {
    let mut p = weapon_panel();
    p.apply(0, Action::SlotWeapon(1));
    p.test_tick();
    p.apply(1, Action::SlotWeapon(2));
    p.test_tick();
    let before = p.state.clone();
    let [primary, secondary] = p.layout.slots();
    click(
        &mut p,
        secondary.x + secondary.width * 0.5,
        secondary.y + secondary.height * 0.5,
    );
    assert_eq!(p.drag.unwrap().id, 2);
    click(&mut p, primary.x + 10., primary.y + 10.);
    assert_eq!(p.state, before);
    assert!(p.drag.is_none());
    assert_eq!(p.selected(), Some(2));
    assert_eq!(p.mode, Mode::Closed);
}
