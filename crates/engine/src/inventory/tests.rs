mod placement;
mod projection;
mod returns;
mod swap;
use super::*;
fn at(page: Page, x: u32, y: u32, turn: u8) -> Place {
    Place {
        page,
        cell: [x, y],
        turn,
    }
}
fn def(id: u16, size: Size) -> Definition {
    Definition {
        id,
        size,
        storage: None,
        slot: Slot::None,
        flask: None,
        initial_state: InitialState::Empty,
    }
}
fn grid(page: Page, size: Size) -> Grid {
    Grid { page, size }
}
fn seed(nearby: Size) -> Inventory {
    Inventory::new(
        grid(2, [5, 3]),
        grid(8, nearby),
        [
            def(1, [2, 1]),
            def(2, [1, 1]),
            Definition {
                storage: Some(grid(3, [3, 2])),
                ..def(3, [2, 2])
            },
        ],
        vec![
            Item {
                quality: 100,
                water: Default::default(),
                fill_percent: 100,
                id: 1,
                kind: 1,
                place: Some(at(2, 0, 0, 0)),
            },
            Item {
                quality: 100,
                water: Default::default(),
                fill_percent: 100,
                id: 2,
                kind: 2,
                place: Some(at(2, 3, 0, 0)),
            },
        ],
    )
    .unwrap()
}
fn reject(inv: &mut Inventory, action: Action, error: Reject) {
    let before = inv.clone();
    assert_eq!(inv.apply(inv.revision(), action), Err(error));
    assert_eq!(*inv, before);
}
#[test]
fn own_cells_overlap_but_failed_or_replayed_moves_never_mutate() {
    let mut inv = seed([8, 5]);
    let command = Action::Move(1, at(2, 1, 0, 0));
    assert_eq!(inv.apply(0, command), Ok(1));
    let before = inv.clone();
    assert_eq!(inv.apply(0, command), Err(Reject::Stale));
    assert_eq!(inv.apply(1, command), Ok(1));
    assert_eq!(inv, before);
    assert_eq!(inv.items().len(), 2);
    reject(&mut inv, Action::Move(1, at(2, 2, 0, 0)), Reject::Occupied);
    reject(
        &mut inv,
        Action::Move(1, at(2, 4, 0, 0)),
        Reject::OutOfBounds,
    );
    reject(
        &mut inv,
        Action::Move(1, at(2, 255, 1, 0)),
        Reject::OutOfBounds,
    );
    reject(
        &mut inv,
        Action::Move(1, at(2, 1, 0, 4)),
        Reject::OutOfBounds,
    );
    reject(
        &mut inv,
        Action::Move(7, at(2, 1, 0, 0)),
        Reject::UnknownItem,
    );
    reject(
        &mut inv,
        Action::Move(1, at(3, 0, 0, 0)),
        Reject::InactivePage,
    );
    inv.apply(1, Action::Move(1, at(2, 4, 1, 1))).unwrap();
    reject(
        &mut inv,
        Action::Move(1, at(2, 4, 2, 3)),
        Reject::OutOfBounds,
    );
    inv.apply(2, Action::Move(2, at(8, 4, 1, 0))).unwrap();
    reject(&mut inv, Action::Move(1, at(8, 4, 1, 1)), Reject::Occupied);
    inv.apply(3, Action::Move(1, at(2, 0, 0, 2))).unwrap();
}
#[test]
fn removing_and_rewearing_does_not_duplicate_or_hide_contents() {
    let mut inv = seed([8, 5]);
    let gear = inv.apply(0, Action::Give(3)).unwrap();
    assert_eq!(inv.grid(3), Some(grid(3, [3, 2])));
    inv.apply(1, Action::Transfer(1, 3)).unwrap();
    inv.apply(2, Action::Remove(gear)).unwrap();
    assert_eq!(inv.grid(3), None);
    assert_eq!(inv.item(1).unwrap().place.unwrap().page, 8);
    assert_eq!(inv.item(gear).unwrap().place.unwrap().page, 2);
    inv.apply(3, Action::Wear(gear)).unwrap();
    let extra = inv.apply(4, Action::Give(3)).unwrap();
    assert_ne!(extra, gear);
    inv.apply(5, Action::Wear(extra)).unwrap();
    assert!(inv.item(gear).unwrap().place.is_some());
    assert!(inv.item(extra).unwrap().place.is_none());
    inv.apply(6, Action::Transfer(1, 2)).unwrap();
    assert_eq!(inv.items().len(), 4);
}
#[test]
fn removal_is_atomic_if_the_last_displaced_item_wont_fit() {
    let mut inv = seed([2, 1]);
    let gear = inv.apply(0, Action::Give(3)).unwrap();
    inv.apply(1, Action::Transfer(1, 3)).unwrap();
    inv.apply(2, Action::Transfer(2, 3)).unwrap();
    reject(&mut inv, Action::Remove(gear), Reject::Full);
    reject(
        &mut inv,
        Action::Move(gear, at(3, 1, 0, 0)),
        Reject::InvalidData,
    );
    reject(&mut inv, Action::Wear(1), Reject::NotWearable);
}
#[test]
fn give_checks_space_kind_and_unique_instances() {
    let mut inv = seed([8, 5]);
    reject(&mut inv, Action::Give(0), Reject::UnknownDefinition);
    for r in 0..12 {
        assert_eq!(inv.apply(r, Action::Give(2)), Ok(r as u32 + 3));
    }
    reject(&mut inv, Action::Give(1), Reject::Full);
    reject(&mut inv, Action::Give(2), Reject::Full);
    assert_eq!(inv.items().len(), 14);
}
#[test]
fn profile_rejects_bad_shapes_duplicate_ids_and_overlaps() {
    let a = grid(2, [5, 3]);
    let b = grid(8, [8, 5]);
    let item = Item {
        quality: 100,
        water: Default::default(),
        fill_percent: 100,
        id: 1,
        kind: 1,
        place: Some(at(2, 0, 0, 0)),
    };
    for size in [[0, 2], [2, 0], [17, 1]] {
        assert!(Inventory::new(a, b, [def(1, size)], vec![]).is_err());
    }
    let d = def(1, [2, 1]);
    assert!(Inventory::new(a, b, [d, d], vec![]).is_err());
    assert!(Inventory::new(a, a, [d], vec![]).is_err());
    for bad in [
        item,
        Item { id: 2, ..item },
        Item {
            quality: 100,
            water: Default::default(),
            fill_percent: 100,
            id: 3,
            place: None,
            ..item
        },
        Item {
            quality: 100,
            water: Default::default(),
            fill_percent: 100,
            id: 4,
            kind: 2,
            ..item
        },
    ] {
        assert!(Inventory::new(a, b, [d], vec![item, bad]).is_err());
    }
}

#[test]
#[ignore = "manual release inventory operation timing"]
fn timing() {
    let mut inv = seed([8, 5]);
    inv.apply(0, Action::Give(3)).unwrap();
    for _ in 0..10 {
        inv.apply(inv.revision(), Action::Give(2)).unwrap();
    }
    inv.apply(inv.revision(), Action::Move(1, at(8, 0, 0, 0)))
        .unwrap();
    let start = std::time::Instant::now();
    for i in 0..100_000 {
        let p = at(8, (i % 2) as u32, 0, 0);
        std::hint::black_box(inv.apply(inv.revision(), Action::Move(1, p))).unwrap();
    }
    eprintln!(
        "100k moves {:?}, items {}, inventory {} bytes, item {} bytes",
        start.elapsed(),
        inv.items().len(),
        size_of::<Inventory>(),
        size_of::<Item>()
    );
}

#[test]
fn replacing_a_bag_from_inside_keeps_positions_and_only_spills_overflow() {
    let make = |nearby| {
        Inventory::new(
            grid(2, [2, 2]),
            grid(8, nearby),
            [
                def(1, [2, 1]),
                Definition {
                    storage: Some(grid(3, [5, 3])),
                    ..def(2, [2, 2])
                },
                Definition {
                    storage: Some(grid(3, [1, 2])),
                    ..def(3, [2, 2])
                },
            ],
            vec![
                Item {
                    quality: 100,
                    water: Default::default(),
                    fill_percent: 100,
                    id: 1,
                    kind: 2,
                    place: None,
                },
                Item {
                    quality: 100,
                    water: Default::default(),
                    fill_percent: 100,
                    id: 2,
                    kind: 1,
                    place: Some(at(3, 0, 0, 1)),
                },
                Item {
                    quality: 100,
                    water: Default::default(),
                    fill_percent: 100,
                    id: 3,
                    kind: 1,
                    place: Some(at(3, 3, 2, 2)),
                },
                Item {
                    quality: 100,
                    water: Default::default(),
                    fill_percent: 100,
                    id: 4,
                    kind: 3,
                    place: Some(at(3, 1, 0, 0)),
                },
            ],
        )
        .unwrap()
    };
    reject(&mut make([1, 1]), Action::Wear(4), Reject::Full);
    let mut inv = make([8, 3]);
    inv.apply(0, Action::Wear(4)).unwrap();
    assert_eq!(inv.grid(3), Some(grid(3, [1, 2])));
    assert_eq!(inv.item(2).unwrap().place, Some(at(3, 0, 0, 1)));
    assert_eq!(inv.item(3).unwrap().place.unwrap().page, 8);
    assert_eq!(inv.item(1).unwrap().place.unwrap().page, 2);
    assert_eq!(inv.item(4).unwrap().place, None);
    assert_eq!(inv.items().len(), 4);
}

#[test]
fn automatic_pickup_fills_only_empty_slots_and_preserves_full_bag() {
    let mut inv = seed([8, 3]);
    let worn = inv.apply(0, Action::Give(3)).unwrap();
    inv.apply(1, Action::Move(2, at(3, 0, 0, 1))).unwrap();
    let extra = inv.apply(2, Action::Give(3)).unwrap();
    inv.apply(3, Action::Transfer(extra, 8)).unwrap();
    inv.apply(4, Action::Transfer(extra, 2)).unwrap();
    assert_eq!(inv.item(worn).unwrap().place, None);
    assert_eq!(inv.item(2).unwrap().place, Some(at(3, 0, 0, 1)));
    assert_ne!(inv.item(extra).unwrap().place.unwrap().page, 8);
    inv.apply(5, Action::Transfer(extra, 8)).unwrap();
    inv.apply(6, Action::Remove(worn)).unwrap();
    inv.apply(7, Action::Transfer(extra, 2)).unwrap();
    assert_eq!(inv.item(extra).unwrap().place, None);
    assert_eq!(inv.worn().count(), 1);
    assert_eq!(inv.items().len(), 4);
}

#[test]
fn pickup_with_no_space_and_drop_to_full_ground_are_atomic() {
    let mut inv = Inventory::new(
        grid(2, [1, 1]),
        grid(8, [1, 1]),
        [def(1, [1, 1])],
        vec![
            Item {
                quality: 100,
                water: Default::default(),
                fill_percent: 100,
                id: 1,
                kind: 1,
                place: Some(at(2, 0, 0, 0)),
            },
            Item {
                quality: 100,
                water: Default::default(),
                fill_percent: 100,
                id: 2,
                kind: 1,
                place: Some(at(8, 0, 0, 0)),
            },
        ],
    )
    .unwrap();
    reject(&mut inv, Action::Transfer(2, 2), Reject::Full);
    reject(&mut inv, Action::Transfer(1, 8), Reject::Full);
}

#[test]
fn grant_uses_personal_storage_then_ground_in_a_single_revision() {
    let mut inv = seed([8, 5]);
    let issued = inv.give_or_drop(0, 2, 16).unwrap();
    assert_eq!(
        issued,
        Grant {
            first_id: 3,
            carried: 12,
            dropped: 4
        }
    );
    assert_eq!(inv.revision(), 1);
    assert_eq!(inv.items().len(), 18);
    for id in 3..19 {
        let place = inv.item(id).unwrap().place.unwrap();
        assert_eq!(place.page, if id < 15 { 2 } else { 8 });
        assert_eq!(inv.can_move(id, place), Ok(()));
    }
    let before = inv.clone();
    assert_eq!(inv.give_or_drop(0, 2, 1), Err(Reject::Stale));
    assert_eq!(inv, before);
    let extra = inv.give_or_drop(1, 1, 1).unwrap();
    assert_eq!((extra.first_id, extra.carried, extra.dropped), (19, 0, 1));
    assert_eq!(inv.item(19).unwrap().place.unwrap().page, 8);
}

#[test]
fn grant_equips_only_the_first_copy_and_uses_the_new_bag() {
    let mut inv = seed([8, 5]);
    let grant = inv.give_or_drop(0, 3, 2).unwrap();
    assert_eq!(grant.carried, 2);
    assert_eq!(inv.worn().count(), 1);
    assert!(inv.item(grant.first_id).unwrap().place.is_none());
    assert!(inv.item(grant.first_id + 1).unwrap().place.is_some());
    let goods = inv.give_or_drop(1, 2, 15).unwrap();
    assert_eq!((goods.carried, goods.dropped), (14, 1));
    assert_eq!(
        inv.item(goods.first_id + 13).unwrap().place.unwrap().page,
        3
    );
}

#[test]
fn failed_grant_never_leaves_a_partial_batch_or_consumes_ids() {
    let mut inv = seed([1, 1]);
    let before = inv.clone();
    for (kind, count, expected) in [
        (2, 0, Reject::InvalidData),
        (77, 1, Reject::UnknownDefinition),
        (2, u16::MAX, Reject::Full),
        (2, 14, Reject::Full),
        (3, 10, Reject::Full),
    ] {
        assert_eq!(inv.give_or_drop(0, kind, count), Err(expected));
        assert_eq!(inv, before);
    }
    assert_eq!(inv.give_or_drop(0, 2, 13).unwrap().first_id, 3);
    inv.next_id = u32::MAX - 1;
    let full = inv.clone();
    assert_eq!(inv.give_or_drop(1, 2, 2), Err(Reject::Full));
    assert_eq!(inv, full);
}

#[test]
fn growing_ground_supports_large_batches_rotated_items_and_holes() {
    let mut inv = seed([8, 3]).with_growing_nearby();
    let bags = inv.give_or_drop(0, 3, 1000).unwrap();
    assert_eq!(bags.carried + bags.dropped, 1000);
    assert!(inv.item(1002).unwrap().place.unwrap().cell[1] > 255);
    let mut cells = std::collections::BTreeSet::new();
    for item in inv.items() {
        if let Some(p) = item.place {
            let [w, h] = inv.definition(item.kind).unwrap().footprint(p.turn);
            for y in p.cell[1]..p.cell[1] + h {
                for x in p.cell[0]..p.cell[0] + w {
                    assert!(cells.insert((p.page, x, y)));
                }
            }
        }
    }
    let mut narrow = seed([1, 1]).with_growing_nearby();
    let grant = narrow.give_or_drop(0, 1, 100).unwrap();
    assert!(grant.dropped > 90);
    let first = grant.first_id + u32::from(grant.carried);
    assert_eq!(narrow.item(first).unwrap().place, Some(at(8, 0, 0, 1)));
    narrow
        .apply(1, Action::Move(first, at(8, 0, 210, 1)))
        .unwrap();
    let grant = narrow.give_or_drop(2, 1, 1).unwrap();
    assert_eq!(
        narrow.item(grant.first_id).unwrap().place,
        Some(at(8, 0, 0, 1))
    );
}

#[test]
fn ground_row_mask_handles_full_width_and_rejects_impossible_shapes() {
    let mut inv = Inventory::new(
        grid(2, [1, 1]),
        grid(8, [16, 3]),
        [def(1, [16, 1])],
        Vec::new(),
    )
    .unwrap();
    let grant = inv.give_or_drop(0, 1, 3).unwrap();
    assert_eq!(grant.dropped, 3);
    assert_eq!(inv.item(3).unwrap().place, Some(at(8, 0, 2, 0)));
    let mut narrow = seed([1, 1]).with_growing_nearby();
    let before = narrow.clone();
    assert_eq!(narrow.give_or_drop(0, 3, 20), Err(Reject::Full));
    assert_eq!(narrow, before);
    assert_eq!(
        narrow.give_or_drop(0, 2, MAX_LOCAL_ITEMS as u16),
        Err(Reject::Full)
    );
    assert_eq!(narrow, before);
}

#[test]
fn full_local_budget_fits_a_single_column_of_tallest_items() {
    let mut inv = Inventory::new(
        grid(2, [1, 1]),
        grid(8, [1, 3]),
        [def(1, [1, MAX_SIDE])],
        Vec::new(),
    )
    .unwrap()
    .with_growing_nearby();
    assert_eq!(MAX_LOCAL_ITEMS, 16_384);
    let grant = inv.give_or_drop(0, 1, 16_384).unwrap();
    assert_eq!((grant.carried, grant.dropped), (0, 16_384));
    for (index, item) in inv.items().iter().enumerate() {
        assert_eq!(item.place, Some(at(8, 0, index as u32 * MAX_SIDE, 0)));
    }
    let last = inv.items().last().unwrap();
    assert_eq!(last.place.unwrap().cell[1], 262_128);
    assert_eq!(inv.can_move(last.id, last.place.unwrap()), Ok(()));
    assert_eq!(
        inv.can_move(last.id, at(8, 0, 262_129, 0)),
        Err(Reject::OutOfBounds)
    );
    assert_eq!(
        inv.can_move(last.id, at(8, 0, u32::MAX, 0)),
        Err(Reject::OutOfBounds)
    );
    let before = inv.clone();
    assert_eq!(inv.give_or_drop(1, 1, 1), Err(Reject::Full));
    assert_eq!(inv, before);
}

#[test]
fn weapon_placement_is_exclusive_and_condition_follows_the_instance() {
    let make = |slot, id| Definition {
        slot,
        ..def(id, [2, 1])
    };
    let mut state = Inventory::new(
        grid(2, [5, 3]),
        grid(8, [8, 3]),
        [
            make(Slot::Primary, 1),
            make(Slot::Secondary, 2),
            def(3, [1, 1]),
            make(Slot::Any, 4),
        ],
        vec![Item {
            id: 1,
            kind: 1,
            place: Some(at(8, 0, 0, 0)),
            quality: 37,
            water: Default::default(),
            fill_percent: 100,
        }],
    )
    .unwrap();
    assert!(state.can_move(1, at(1, 0, 0, 0)).is_err());
    state.apply(0, Action::Transfer(1, 2)).unwrap();
    assert_eq!(state.weapon(0).unwrap().quality, 37);
    state.give_or_drop(1, 2, 2).unwrap();
    assert_eq!(state.weapon(1).unwrap().quality, 100);
    assert_eq!(state.weapon(1).unwrap().id, 2);
    assert_eq!(state.can_move(3, at(0, 0, 0, 0)), Err(Reject::Occupied));
    state.apply(2, Action::Transfer(1, 8)).unwrap();
    state.apply(3, Action::Move(3, at(0, 0, 0, 0))).unwrap();
    assert_eq!(state.weapon(0).unwrap().id, 3);
    state.apply(4, Action::Transfer(3, 2)).unwrap();
    state.apply(5, Action::Give(3)).unwrap();
    assert!(state.can_move(4, at(0, 0, 0, 0)).is_err());
    state.apply(6, Action::Give(4)).unwrap();
    assert_eq!(state.weapon(0).unwrap().kind, 4);
    assert_eq!(state.item(1).unwrap().quality, 37);
}

#[test]
fn reservoir_is_independent_of_condition_and_grants_are_full_even_on_the_ground() {
    let mut item = Item {
        id: 1,
        kind: 1,
        quality: 39,
        water: Default::default(),
        fill_percent: 17,
        place: Some(at(2, 0, 0, 0)),
    };
    let create = |i| Inventory::new(grid(2, [1, 1]), grid(8, [8, 3]), [def(1, [1, 1])], vec![i]);
    let mut inv = create(item).unwrap();
    let grant = inv.give_or_drop(0, 1, 2).unwrap();
    assert_eq!(grant.dropped, 2);
    assert_eq!(inv.item(1), Some(item));
    assert!(
        inv.items()
            .iter()
            .skip(1)
            .all(|i| i.quality == 100 && i.fill_percent == 100)
    );
    item.fill_percent = 101;
    assert_eq!(create(item), Err(Reject::InvalidData));
    item.fill_percent = 0;
    item.quality = 101;
    assert_eq!(create(item), Err(Reject::InvalidData));
}

#[test]
fn world_ray_and_nearby_transfer_use_identical_placement_for_mixed_items() {
    let mut inv = Inventory::new(
        grid(2, [3, 2]),
        grid(8, [8, 3]),
        [
            Definition {
                slot: Slot::Secondary,
                ..def(101, [2, 1])
            },
            Definition {
                slot: Slot::Primary,
                ..def(102, [3, 1])
            },
            Definition {
                storage: Some(grid(3, [1, 2])),
                ..def(103, [2, 2])
            },
            def(104, [2, 1]),
        ],
        vec![],
    )
    .unwrap()
    .with_growing_nearby();
    // Secondary, primary, clothing, spare clothing, supplies, then a
    // slotted weapon stored rotated in the bag because both slots are full.
    for (kind, page) in [
        (101, Some(1)),
        (102, Some(0)),
        (103, None),
        (103, Some(2)),
        (104, Some(2)),
        (101, Some(3)),
    ] {
        let id = inv.spawn_ground(inv.revision(), kind, 53, 12).unwrap();
        let mut ray = inv.clone();
        ray.apply(ray.revision(), Action::Pickup(id)).unwrap();
        assert!(inv.refresh_nearby(|_| true).unwrap());
        let mut visible_ray = inv.clone();
        visible_ray
            .apply(inv.revision(), Action::Pickup(id))
            .unwrap();
        inv.apply(inv.revision(), Action::Transfer(id, 2)).unwrap();
        assert_eq!(visible_ray, inv);
        assert_eq!(ray.items(), inv.items());
        assert_eq!(inv.ground_items().count(), 0);
        let item = inv.item(id).unwrap();
        assert_eq!(item.place.map(|p| p.page), page);
        assert_eq!((item.quality, item.fill_percent), (53, 12));
        reject(&mut inv, Action::Pickup(id), Reject::InvalidData);
    }
    assert_eq!(inv.item(6).unwrap().place, Some(at(3, 0, 0, 1)));
    let id = inv.spawn_ground(inv.revision(), 104, 7, 0).unwrap();
    reject(&mut inv, Action::Pickup(id), Reject::Full);
    assert_eq!(inv.ground_items().next().unwrap().id, id);
    assert!(inv.refresh_nearby(|_| true).unwrap());
    reject(&mut inv, Action::Pickup(id), Reject::Full);
    reject(&mut inv, Action::Transfer(id, 2), Reject::Full);
}

#[test]
fn visibility_changes_keep_identity_and_reject_stale_drag_or_replayed_pickup() {
    let mut inv = seed([8, 3]);
    let id = inv.spawn_ground(0, 1, 36, 61).unwrap();
    assert!(inv.item(id).is_none());
    reject(&mut inv, Action::Transfer(id, 2), Reject::UnknownItem);
    reject(&mut inv, Action::Pickup(100), Reject::UnknownItem);
    inv.refresh_nearby(|_| true).unwrap();
    let target = at(8, 7, 1, 3);
    inv.apply(2, Action::Move(id, target)).unwrap();
    let old = inv.clone();
    assert!(!inv.refresh_nearby(|_| true).unwrap());
    assert_eq!(inv, old);
    let other = inv.spawn_ground(3, 2, 51, 92).unwrap();
    inv.refresh_nearby(|_| true).unwrap();
    assert_eq!(inv.item(id).unwrap().place, Some(target));
    inv.refresh_nearby(|n| n == other).unwrap();
    let before = inv.clone();
    assert_eq!(inv.apply(5, Action::Transfer(id, 2)), Err(Reject::Stale));
    assert_eq!(inv, before);
    assert!(inv.item(id).is_none());
    assert_eq!(inv.ground_items().count(), 2);
    inv.apply(6, Action::Pickup(id)).unwrap();
    let carried = inv.item(id).unwrap();
    assert_eq!((carried.quality, carried.fill_percent), (36, 61));
    assert_eq!(inv.ground_items().next().unwrap().id, other);
    assert_eq!(inv.apply(6, Action::Pickup(id)), Err(Reject::Stale));
    inv.apply(7, Action::Transfer(id, 8)).unwrap();
    assert_eq!(inv.ground_items().count(), 2);
    assert!(!inv.refresh_nearby(|_| true).unwrap());
    assert_eq!(inv.item(id).unwrap().quality, 36);
}

#[test]
fn invalid_spawn_and_failed_projection_preserve_both_sides_and_counters() {
    let mut inv = seed([1, 1]);
    let before = inv.clone();
    for (revision, kind, quality, fill, reason) in [
        (1, 1, 1, 1, Reject::Stale),
        (0, 4, 1, 1, Reject::UnknownDefinition),
        (0, 1, 101, 1, Reject::InvalidData),
        (0, 1, 1, 101, Reject::InvalidData),
    ] {
        assert_eq!(inv.spawn_ground(revision, kind, quality, fill), Err(reason));
        assert_eq!(inv, before);
    }
    let old = inv.spawn_ground(0, 2, 99, 100).unwrap();
    inv.refresh_nearby(|_| true).unwrap();
    let new = inv.spawn_ground(2, 2, 100, 0).unwrap();
    let extra = inv.spawn_ground(3, 2, 75, 0).unwrap();
    let before = inv.clone();
    assert_eq!(inv.refresh_nearby(|id| id != old), Err(Reject::Full));
    assert_eq!(inv, before);
    assert!(inv.refresh_nearby(|id| id == new).unwrap());
    assert_eq!(inv.item(new).unwrap().place, Some(at(8, 0, 0, 0)));
    assert!(inv.item(old).is_none() && inv.item(extra).is_none());
    assert_eq!(inv.ground_items().count(), 3);
}

#[test]
fn leaving_and_returning_with_sixteen_thousand_items_respects_shared_budget() {
    let mut inv = Inventory::new(
        grid(2, [1, 1]),
        grid(8, [1, 3]),
        [def(1, [1, MAX_SIDE]), def(2, [1, MAX_SIDE])],
        vec![],
    )
    .unwrap()
    .with_growing_nearby();
    for i in 0..MAX_LOCAL_ITEMS {
        let kind = if i % 2 == 0 { 1 } else { 2 };
        inv.spawn_ground(inv.revision(), kind, 48, 37).unwrap();
    }
    let rev = inv.revision();
    assert_eq!(inv.give_or_drop(rev, 1, 1), Err(Reject::Full));
    assert_eq!(inv.spawn_ground(rev, 1, 0, 0), Err(Reject::Full));
    for visible in [true, false, true] {
        let mut queries = 0;
        assert!(
            inv.refresh_nearby(|_| {
                queries += 1;
                visible
            })
            .unwrap()
        );
        assert_eq!(queries, MAX_LOCAL_ITEMS);
        assert_eq!(inv.ground_items().count(), MAX_LOCAL_ITEMS);
        assert_eq!(inv.items().len(), if visible { MAX_LOCAL_ITEMS } else { 0 });
    }
    for (n, item) in inv.items().iter().enumerate() {
        assert_eq!(item.place, Some(at(8, 0, n as u32 * MAX_SIDE, 0)));
        assert_eq!(item.id, n as u32 + 1);
        assert_eq!((item.quality, item.fill_percent), (48, 37));
    }
}

#[test]
fn slot_weapon_swaps_at_the_source_cell_rotates_and_falls_back_atomically() {
    fn setup(hands: Size, slot: Slot) -> Inventory {
        let item = |id, kind, page| Item {
            id,
            kind,
            quality: 41,
            fill_percent: 100,
            water: Default::default(),
            place: Some(at(page, 0, 0, 0)),
        };
        Inventory::new(
            grid(2, hands),
            grid(8, [5, 3]),
            [
                Definition {
                    slot,
                    ..def(1, [1, 1])
                },
                Definition {
                    slot: Slot::Secondary,
                    ..def(2, [3, 1])
                },
                Definition {
                    slot: Slot::Primary,
                    ..def(3, [2, 1])
                },
            ],
            vec![item(1, 1, 2), item(2, 2, 1), item(3, 3, 0), item(4, 1, 8)],
        )
        .unwrap()
    }
    for (size, slot, page, displaced, rotation) in [
        ([3, 3], Slot::Secondary, 1, 2, 0),
        ([1, 3], Slot::Secondary, 1, 2, 1),
        ([2, 1], Slot::Secondary, 0, 3, 0),
        ([1, 2], Slot::Primary, 0, 3, 1),
    ] {
        let mut inv = setup(size, slot);
        assert_eq!(inv.apply(0, Action::SlotWeapon(1)), Ok(1));
        assert_eq!(inv.weapon(page).unwrap().id, 1);
        assert_eq!(
            inv.item(displaced).unwrap().place,
            Some(at(2, 0, 0, rotation))
        );
        assert_eq!(inv.revision(), 1);
        let before = inv.clone();
        assert_eq!(
            inv.apply(0, Action::SlotWeapon(displaced)),
            Err(Reject::Stale)
        );
        assert_eq!(
            inv.apply(1, Action::SlotWeapon(4)),
            Err(Reject::InvalidData)
        );
        assert_eq!(before, inv);
    }
    let mut inv = setup([1, 1], Slot::Secondary);
    let before = inv.clone();
    assert_eq!(inv.apply(0, Action::SlotWeapon(1)), Err(Reject::Full));
    assert_eq!(before, inv);
    inv.apply(0, Action::Transfer(2, 8)).unwrap();
    inv.apply(1, Action::SlotWeapon(1)).unwrap();
    assert_eq!(inv.weapon(1).unwrap().id, 1);
}

#[test]
fn nearby_restoration_agrees_with_ordinary_placement_for_every_footprint() {
    // Every legal definition size, orientation and cell of a full-width
    // page, including its first invalid column and row. Keep earlier valid
    // placements so a failed insert must not reserve any part of a cell.
    for width in 1..=MAX_SIDE {
        for height in 1..=MAX_SIDE {
            let item = def(1, [width, height]);
            let mut inv =
                Inventory::new(grid(2, [1, 1]), grid(8, [MAX_SIDE; 2]), [item], vec![]).unwrap();
            let mut saved = GroundSlots::new(&inv, []);
            for y in 0..=MAX_SIDE {
                for x in 0..=MAX_SIDE {
                    for i in 0..4 {
                        let p = at(8, x, y, ((x + y + i) % 4) as u8);
                        let expected = inv.check(None, item, p);
                        assert_eq!(saved.restore_cell(item, p), expected, "{item:?} {p:?}");
                        if expected.is_ok() {
                            inv.items.push(Item {
                                id: inv.items.len() as ItemId + 1,
                                kind: item.id,
                                quality: 100,
                                fill_percent: 100,
                                water: Default::default(),
                                place: Some(p),
                            });
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn last_nearby_row_accepts_the_high_bit_and_a_full_width_mask() {
    let inv = seed([MAX_SIDE, 1]).with_growing_nearby();
    let mut saved = GroundSlots::new(&inv, []);
    let full = def(1, [MAX_SIDE, 1]);
    let dot = def(2, [1, 1]);
    let last = at(8, MAX_SIDE - 1, MAX_LOCAL_ROWS - 1, 0);
    assert_eq!(saved.restore_cell(dot, last), Ok(()));
    assert_eq!(
        saved.restore_cell(full, at(8, 0, MAX_LOCAL_ROWS - 1, 2)),
        Err(Reject::Occupied)
    );
    assert_eq!(
        saved.restore_cell(full, at(8, 0, MAX_LOCAL_ROWS - 2, 2)),
        Ok(())
    );
    assert_eq!(
        saved.restore_cell(dot, at(8, 0, MAX_LOCAL_ROWS - 1, 0)),
        Ok(())
    );
    assert_eq!(
        saved.restore_cell(dot, at(8, 0, MAX_LOCAL_ROWS, 0)),
        Err(Reject::OutOfBounds)
    );
}

#[test]
fn nearby_visits_only_the_previous_projection_and_index_hits() {
    for distant in [1_000, 10_000] {
        let mut inv = Inventory::new(grid(2, [1, 1]), grid(8, [4, 3]), [def(1, [1, 1])], vec![])
            .unwrap()
            .with_growing_nearby();
        for _ in 0..(12 + distant) {
            inv.spawn_ground(inv.revision(), 1, 100, 0).unwrap();
        }
        let visible = (1..=12).rev().collect();
        let mut visits = 0;
        assert!(inv.project_ids(&visible, |_| visits += 1).unwrap());
        assert_eq!(visits, 12);
        let before = inv.clone();
        let mut visits = 0;
        assert!(!inv.project_ids(&visible, |_| visits += 1).unwrap());
        assert_eq!(visits, 24);
        assert_eq!(inv, before);
        let mut visits = 0;
        assert!(
            inv.project_ids(&(2..=13).collect(), |_| visits += 1)
                .unwrap()
        );
        assert_eq!(visits, 24);
        assert_eq!(inv.item(13).unwrap().place, before.item(1).unwrap().place);
        assert_eq!(inv.item(2), before.item(2));
    }
}
