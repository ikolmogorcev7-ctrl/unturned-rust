use super::*;

fn crowded(extra_page: bool) -> Inventory {
    let mut items: Vec<_> = (0..199)
        .map(|i| Item {
            id: i + 1,
            kind: 1,
            quality: 73,
            water: Default::default(),
            fill_percent: 37,
            place: Some(at(2, i % 16, i / 16, 0)),
        })
        .collect();
    let bag = Definition {
        storage: Some(grid(3, [3, 2])),
        ..def(2, [1, 1])
    };
    if extra_page {
        items.push(Item {
            id: 200,
            kind: 2,
            place: None,
            quality: 50,
            water: Default::default(),
            fill_percent: 100,
        });
    }
    Inventory::new(
        grid(2, [16, 16]),
        grid(8, [8, 5]),
        [def(1, [1, 1]), bag],
        items,
    )
    .unwrap()
}

#[test]
fn automatic_pickup_skips_a_page_with_two_hundred_entries_even_if_it_has_space() {
    for bag in [false, true] {
        let mut inv = crowded(bag);
        let last = inv.spawn_ground(0, 1, 41, 81).unwrap();
        let extra = inv.spawn_ground(1, 1, 21, 51).unwrap();
        inv.take_ground(last, None).unwrap();
        assert_eq!(inv.item(last).unwrap().place, Some(at(2, 7, 12, 0)));
        if bag {
            inv.take_ground(extra, None).unwrap();
            assert_eq!(inv.item(extra).unwrap().place, Some(at(3, 0, 0, 0)));
        } else {
            let old = inv.clone();
            assert_eq!(inv.take_ground(extra, None), Err(Reject::Full));
            assert_eq!(inv, old);
        }
    }
}

#[test]
fn requested_cell_of_a_full_page_does_not_redirect_to_an_empty_bag() {
    for projected in [false, true] {
        let mut inv = crowded(true);
        let last = inv.spawn_ground(0, 1, 41, 81).unwrap();
        let extra = inv.spawn_ground(1, 1, 21, 51).unwrap();
        if projected {
            inv.refresh_nearby(|_| true).unwrap();
        }
        inv.take_ground(last, Some(at(2, 15, 15, 3))).unwrap();
        assert_eq!(inv.gameplay_revision(), 3);
        assert_eq!(inv.item(last).unwrap().place, Some(at(2, 15, 15, 3)));
        let old = inv.clone();
        assert_eq!(
            inv.take_ground(extra, Some(at(2, 7, 12, 0))),
            Err(Reject::Full)
        );
        assert_eq!(inv, old);
        inv.take_ground(extra, Some(at(3, 2, 1, 2))).unwrap();
        assert_eq!(inv.item(extra).unwrap().place, Some(at(3, 2, 1, 2)));
        assert_eq!(inv.gameplay_revision(), 4);
    }
}

#[test]
fn an_explicit_ground_move_preserves_the_order_used_to_replace_a_spent_item() {
    let mut host =
        Inventory::new(grid(2, [5, 3]), grid(8, [5, 3]), [def(1, [2, 1])], vec![]).unwrap();
    for quality in [11, 22, 33] {
        host.spawn_ground(host.revision(), 1, quality, 81).unwrap();
    }
    let mut local = host.clone();
    assert!(local.refresh_nearby(|_| true).unwrap());
    // Compare with the original local move, which starts from visible cells.
    for (i, (id, to)) in [
        (1, at(2, 3, 1, 1)),
        (3, at(2, 0, 1, 2)),
        (2, at(2, 0, 0, 0)),
    ]
    .into_iter()
    .enumerate()
    {
        host.take_ground(id, Some(to)).unwrap();
        local.apply(local.revision(), Action::Move(id, to)).unwrap();
        let carried = local
            .items()
            .iter()
            .copied()
            .filter(|v| !local.is_ground(v))
            .collect::<Vec<_>>();
        assert_eq!(host.items(), carried);
        assert_eq!(host.gameplay_revision(), 4 + i as u64);
        assert_eq!(local.gameplay_revision(), host.gameplay_revision());
        assert_eq!(local.revision(), host.revision() + 1);
    }
    assert_eq!(host.consume(1, 1).unwrap().1, Some(3));
    assert_eq!(local.consume(1, 1).unwrap().1, Some(3));
    assert_eq!(host.items(), local.items());
    let first = host.item(3).unwrap();
    assert_eq!(
        (first.quality, first.fill_percent, first.place),
        (33, 81, Some(at(2, 3, 1, 1)))
    );
}

#[test]
fn invalid_rotation_and_a_reserved_ground_page_cannot_become_weapons() {
    let weapon = Definition {
        slot: Slot::Any,
        ..def(1, [2, 1])
    };
    let mut inv = Inventory::new(grid(2, [4, 3]), grid(8, [4, 3]), [weapon], vec![]).unwrap();
    let id = inv.spawn_ground(0, 1, 100, 100).unwrap();
    for place in [
        at(0, 0, 0, 4),
        at(0, 1, 0, 1),
        at(1, 0, 1, 1),
        at(8, 0, 0, 1),
    ] {
        let old = inv.clone();
        assert!(inv.take_ground(id, Some(place)).is_err());
        assert_eq!(inv, old);
    }
    for page in [0, 1] {
        let mut fresh = inv.clone();
        fresh.take_ground(id, Some(at(page, 0, 0, 3))).unwrap();
        assert_eq!(fresh.weapon(page).unwrap().place, Some(at(page, 0, 0, 0)));
    }
    // A standalone catalog can choose a different Nearby page number.
    let mut inv =
        Inventory::new(grid(2, [4, 3]), grid(1, [4, 3]), [def(1, [2, 1])], vec![]).unwrap();
    inv.spawn_ground(0, 1, 100, 100).unwrap();
    let old = inv.clone();
    assert!(inv.take_ground(1, Some(at(1, 0, 0, 1))).is_err());
    assert_eq!(inv, old);
}
