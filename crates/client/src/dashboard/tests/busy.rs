use super::*;
use native_engine::life::{Consumable, Effect, Life};

fn busy() -> (Panel, Life) {
    let mut p = panel_with(|entries| entries[1].details.usable = true);
    let mut life = Life::default();
    life.apply(Effect {
        food: -80,
        ..Default::default()
    });
    p.actor.inventory.fixture_hand(Some(2));
    p.actor.inventory.fixture_mut().equip_complete = true;
    p.actor.inventory.fixture_select(Some(2));
    p.start_use(medical::Use::new(
        p.state.item(2).unwrap(),
        life.input_frame(),
        322,
        medical::Completion::Consume(
            Consumable {
                food: 55,
                ..Default::default()
            },
            None,
        ),
    ));
    (p, life)
}

fn finish(p: &mut Panel, life: &mut Life) {
    for _ in 0..380 {
        life.begin_tick(Default::default(), Default::default());
        life.finish_tick(false, false, None);
        p.advance_use(life);
    }
    assert!(p.using.is_none());
    assert!(p.state.item(2).is_none());
    assert_eq!(life.vitals().food, 75);
}

#[test]
fn busy_item_allows_another_move_and_consumes_only_once() {
    let (mut p, mut life) = busy();
    click(&mut p, 465., 175.);
    assert_eq!(p.drag.unwrap().id, 1);
    click(&mut p, 515., 175.);
    assert_eq!(p.state.item(1).unwrap().place.unwrap().cell, [1, 0]);
    assert_eq!(p.selected(), Some(2));
    assert_eq!(p.mode, Mode::Inventory);
    assert_eq!(p.state.revision(), 1);
    finish(&mut p, &mut life);
    assert_eq!(p.state.revision(), 2);
    assert_eq!(p.state.item(1).unwrap().place.unwrap().cell, [1, 0]);
}

#[test]
fn busy_item_refuses_move_drop_and_both_ends_of_exchange_after_release() {
    for (from, to) in [(615., 665.), (465., 615.), (615., 465.)] {
        let (mut p, mut life) = busy();
        let before = p.state.clone();
        click(&mut p, from, 175.);
        assert!(p.drag.is_some());
        click(&mut p, to, 175.);
        assert!(p.drag.is_none());
        assert_eq!(p.state, before);
        assert_eq!(p.sounds.events.len(), 3);
        p.control = true;
        click(&mut p, 615., 175.);
        assert_eq!(p.state, before);
        assert_eq!(p.selected(), Some(2));
        finish(&mut p, &mut life);
    }
}

#[test]
fn busy_item_keeps_a_card_or_drag_only_if_its_target_survived_unchanged() {
    for x in [465., 615.] {
        let (mut p, mut life) = busy();
        p.cursor = Some([x, 175.]);
        right_click(&mut p);
        assert!(p.context.is_some());
        finish(&mut p, &mut life);
        assert_eq!(p.context.map(|c| c.0), (x == 465.).then_some(1));
        let (mut p, mut life) = busy();
        click(&mut p, x, 175.);
        assert!(p.drag.is_some());
        finish(&mut p, &mut life);
        assert_eq!(p.drag.map(|d| d.id), (x == 465.).then_some(1));
        if x == 465. {
            click(&mut p, 515., 175.);
            assert_eq!(p.state.item(1).unwrap().place.unwrap().cell, [1, 0]);
        }
    }
}

#[test]
fn busy_item_blocks_removing_its_container_and_changing_the_selection() {
    let (mut p, _) = busy();
    // Set up the held instance in the worn bag.
    p.actor
        .inventory
        .fixture_mut()
        .state
        .apply(
            0,
            Action::Move(
                2,
                Place {
                    page: 3,
                    cell: [0, 0],
                    turn: 0,
                },
            ),
        )
        .unwrap();
    let snapshot = p.state.clone();
    p.apply(1, Action::Remove(3));
    p.test_tick();
    assert_eq!(p.state, snapshot);
    p.check_action(2);
    p.test_tick();
    assert_eq!(p.selected(), Some(2));
    p.catalog.get_mut(&21).unwrap().details.usable = true;
    p.check_action(1);
    p.test_tick();
    assert_eq!(p.selected(), Some(2));
    assert!(p.using.is_some());
}

#[test]
fn busy_item_allows_moving_a_duplicate_but_cancels_its_drag_on_replacement() {
    let (mut p, mut life) = busy();
    let occupied = p.state.item(2).unwrap().place;
    let spare = p
        .actor
        .inventory
        .fixture_mut()
        .state
        .apply(0, Action::Give(22))
        .unwrap();
    let cell = p
        .layout
        .item(p.state.item(spare).unwrap(), &p.catalog)
        .unwrap();
    click(&mut p, cell.x + 25., cell.y + 25.);
    assert_eq!(p.drag.unwrap().id, spare);
    click(&mut p, 665., 175.);
    assert_eq!(p.state.item(spare).unwrap().place.unwrap().cell, [4, 0]);
    assert_eq!(p.selected(), Some(2));

    click(&mut p, 665., 175.);
    assert_eq!(p.drag.unwrap().id, spare);
    finish(&mut p, &mut life);
    assert!(p.drag.is_none());
    assert_eq!(p.state.item(spare).unwrap().place, occupied);
    assert_eq!(p.selected(), Some(spare));
    assert_eq!(p.state.revision(), 3);
}

#[test]
fn busy_card_keeps_selection_when_drop_or_dequip_is_refused() {
    for index in 0..2 {
        let (mut p, mut life) = busy();
        p.cursor = Some([615., 175.]);
        right_click(&mut p);
        let selection = p.context.unwrap();
        let button = p.selection_card(selection.0, selection.1).buttons[index];
        click(&mut p, button.x + 5., button.y + 5.);
        assert_eq!(p.context, Some(selection));
        assert_eq!(p.mode, Mode::Inventory);
        assert_eq!(p.selected(), Some(2));
        assert_eq!(p.state.revision(), 0);
        finish(&mut p, &mut life);
        assert!(p.context.is_none());
    }
}

#[test]
fn busy_hotkey_clears_without_a_card_even_while_carrying_an_item() {
    let (mut p, mut life) = busy();
    p.cursor = Some([615., 175.]);
    right_click(&mut p);
    p.key(Digit3, None, false);
    p.test_tick();
    assert_eq!(p.quick().key(2), Some("3"));
    click(&mut p, 465., 175.);
    p.key(Digit3, None, false);
    p.test_tick();
    assert_eq!(p.quick().key(2), None);
    assert_eq!(p.drag.unwrap().id, 1);
    assert_eq!(p.selected(), Some(2));
    finish(&mut p, &mut life);
}
