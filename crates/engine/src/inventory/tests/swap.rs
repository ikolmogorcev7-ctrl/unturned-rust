use super::*;

fn exchange(moving: ItemId, other: ItemId, turn: u8) -> Action {
    Action::Swap {
        moving,
        other,
        turn,
    }
}

#[test]
fn the_corner_selects_one_item_and_the_exchange_snaps_to_its_origin() {
    let mut inv = seed([8, 3]);
    // The corner is empty but the second cell overlaps item 2.
    assert_eq!(inv.drag_action(1, at(2, 2, 0, 0)), Err(Reject::Occupied));
    let action = inv.drag_action(2, at(2, 1, 0, 3)).unwrap();
    assert_eq!(action, exchange(2, 1, 3));
    assert_eq!(inv.apply(0, action), Ok(2));
    assert_eq!(inv.item(2).unwrap().place, Some(at(2, 0, 0, 3)));
    assert_eq!(inv.item(1).unwrap().place, Some(at(2, 3, 0, 0)));
    let before = inv.clone();
    assert_eq!(inv.apply(0, action), Err(Reject::Stale));
    assert_eq!(inv, before);
    reject(&mut inv, exchange(1, 1, 0), Reject::InvalidData);
    reject(&mut inv, exchange(1, 2, 4), Reject::InvalidData);
    reject(&mut inv, exchange(99, 2, 0), Reject::UnknownItem);
    inv.apply(1, Action::Move(2, at(8, 0, 0, 0))).unwrap();
    reject(&mut inv, exchange(1, 2, 0), Reject::InvalidData);
    reject(&mut inv, exchange(2, 1, 0), Reject::InvalidData);
    assert_eq!(inv.drag_action(2, at(2, 4, 0, 0)), Err(Reject::Occupied));
}

#[test]
fn returning_item_gets_one_quarter_turn_and_no_free_cell_search() {
    for y in 0..3 {
        let mut inv = seed([8, 3]);
        inv.apply(0, Action::Move(2, at(2, 4, y, 0))).unwrap();
        let action = exchange(2, 1, 2);
        if y == 2 {
            reject(&mut inv, action, Reject::OutOfBounds);
        } else {
            inv.apply(1, action).unwrap();
            assert_eq!(inv.item(1).unwrap().place, Some(at(2, 4, y, 1)));
            assert_eq!(inv.item(2).unwrap().place, Some(at(2, 0, 0, 2)));
        }
    }
}

#[test]
fn only_the_displaced_footprint_is_vacated_and_self_cancels() {
    let mut inv = seed([8, 3]);
    inv.apply(0, Action::Move(2, at(2, 2, 0, 0))).unwrap();
    let action = inv.drag_action(1, at(2, 1, 0, 0)).unwrap();
    let before = inv.clone();
    assert_eq!(inv.apply(1, action), Ok(1));
    assert_eq!(inv, before);
    inv.apply(1, Action::Move(2, at(2, 0, 1, 0))).unwrap();
    // Returning 2x1 covers a third item, rotating it hits the other one.
    let mut blocker = inv.item(2).unwrap();
    blocker.id = 3;
    blocker.place = Some(at(2, 1, 1, 0));
    let second = Item {
        id: 4,
        place: Some(at(2, 0, 2, 0)),
        ..blocker
    };
    let mut inv = Inventory::new(
        inv.hands(),
        inv.nearby(),
        inv.definitions.values().copied(),
        vec![inv.item(1).unwrap(), inv.item(2).unwrap(), blocker, second],
    )
    .unwrap();
    reject(&mut inv, exchange(2, 1, 0), Reject::Occupied);
}

#[test]
fn identical_flasks_retain_their_own_payload_and_order_of_unaffected_items() {
    let flask = Definition {
        flask: Some(refill::Flask { clean_water: 35 }),
        ..def(1, [1, 1])
    };
    let a = Item {
        id: 7,
        kind: 1,
        water: WaterKind::Clean,
        quality: 100,
        fill_percent: 66,
        place: Some(at(2, 0, 0, 0)),
    };
    let b = Item {
        id: 11,
        water: WaterKind::Dirty,
        quality: 0,
        fill_percent: 99,
        place: Some(at(3, 2, 0, 0)),
        ..a
    };
    let bag = Item {
        id: 4,
        kind: 2,
        water: WaterKind::Empty,
        place: None,
        ..a
    };
    let spare = Item {
        id: 3,
        place: Some(at(2, 1, 0, 0)),
        ..a
    };
    let storage = Definition {
        storage: Some(grid(3, [3, 2])),
        ..def(2, [2, 2])
    };
    let mut inv = Inventory::new(
        grid(2, [5, 3]),
        grid(8, [8, 3]),
        [flask, storage],
        vec![bag, b, spare, a],
    )
    .unwrap();
    reject(&mut inv, exchange(a.id, bag.id, 0), Reject::InvalidData);
    inv.apply(0, exchange(a.id, b.id, 0)).unwrap();
    assert_eq!(
        inv.items(),
        &[
            bag,
            spare,
            Item {
                place: b.place,
                ..a
            },
            Item {
                place: a.place,
                ..b
            }
        ]
    );
}

#[test]
fn new_footprints_must_not_share_an_old_empty_cell() {
    let a = Item {
        id: 1,
        kind: 1,
        quality: 100,
        water: WaterKind::Empty,
        fill_percent: 100,
        place: Some(at(2, 0, 2, 1)),
    };
    let b = Item {
        id: 2,
        place: Some(at(2, 2, 0, 0)),
        ..a
    };
    let mut inv = Inventory::new(
        grid(2, [8, 7]),
        grid(8, [8, 3]),
        [def(1, [3, 2])],
        vec![a, b],
    )
    .unwrap();
    assert_eq!(inv.drag_action(1, at(2, 2, 0, 1)), Err(Reject::Occupied));
    reject(&mut inv, exchange(1, 2, 1), Reject::Occupied);
}

#[test]
fn snapping_to_the_actual_origin_can_clear_a_second_obstacle() {
    // At x=1 the initial 3x2 preview touches both items. Once snapped
    // to the 2x2 at x=0, only a blocker at x=2 should prevent a swap.
    let bag = Item {
        id: 1,
        kind: 1,
        quality: 100,
        water: WaterKind::Empty,
        fill_percent: 100,
        place: None,
    };
    let shirt = Item {
        id: 2,
        kind: 2,
        place: Some(at(3, 0, 0, 0)),
        ..bag
    };
    let flask = Item {
        id: 3,
        kind: 3,
        place: Some(at(2, 0, 0, 0)),
        ..bag
    };
    for x in [2, 3] {
        let water = Item {
            id: 4,
            kind: 4,
            place: Some(at(2, x, 0, 0)),
            ..bag
        };
        let mut inv = Inventory::new(
            grid(2, [5, 3]),
            grid(8, [8, 3]),
            [
                Definition {
                    storage: Some(grid(3, [7, 4])),
                    ..def(1, [2, 2])
                },
                def(2, [3, 2]),
                def(3, [2, 2]),
                def(4, [1, 1]),
            ],
            vec![bag, shirt, flask, water],
        )
        .unwrap();
        let action = inv.drag_action(shirt.id, at(2, 1, 0, 0));
        if x == 2 {
            assert_eq!(action, Err(Reject::Occupied));
            reject(&mut inv, exchange(shirt.id, flask.id, 0), Reject::Occupied);
        } else {
            inv.apply(0, action.unwrap()).unwrap();
            assert_eq!(inv.item(shirt.id).unwrap().place, flask.place);
            assert_eq!(inv.item(flask.id).unwrap().place, shirt.place);
        }
        assert_eq!(inv.item(water.id), Some(water));
    }
}

#[test]
fn lookup_uses_temporary_rotation_and_the_first_matching_jar() {
    let a = Item {
        id: 1,
        kind: 1,
        quality: 100,
        water: WaterKind::Empty,
        fill_percent: 100,
        place: Some(at(2, 0, 0, 1)),
    };
    let b = Item {
        id: 2,
        kind: 2,
        place: Some(at(2, 2, 0, 0)),
        ..a
    };
    let mut inv = Inventory::new(
        grid(2, [5, 3]),
        grid(8, [8, 3]),
        [def(1, [3, 2]), def(2, [1, 1])],
        vec![a, b],
    )
    .unwrap();
    let target = at(2, 2, 0, 2);
    let cancel = inv.drag_action(1, target).unwrap();
    inv.apply(0, cancel).unwrap();
    assert_eq!(inv.revision(), 0);
    // Rotate in place without changing the footprint. A is now after B.
    inv.apply(0, Action::Move(1, at(2, 0, 0, 3))).unwrap();
    let action = inv.drag_action(1, target).unwrap();
    assert_eq!(action, exchange(1, 2, 2));
    inv.apply(1, action).unwrap();
    assert_eq!(inv.item(1).unwrap().place, Some(target));
}
