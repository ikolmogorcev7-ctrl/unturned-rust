mod local;
use super::*;

fn entry(id: ItemId, kind: DefinitionId, place: Option<Place>) -> Item {
    Item {
        id,
        kind,
        place,
        quality: 49,
        water: WaterKind::Empty,
        fill_percent: 100,
    }
}

fn setup(size: Size, items: Vec<Item>) -> Inventory {
    Inventory::new(
        grid(2, size),
        grid(8, [8, 3]),
        [
            def(1, [2, 2]),
            def(2, [2, 1]),
            def(3, [1, 1]),
            Definition {
                storage: Some(grid(3, [7, 4])),
                ..def(4, [2, 2])
            },
            Definition {
                storage: Some(grid(7, [4, 4])),
                ..def(5, [1, 1])
            },
        ],
        items,
    )
    .unwrap()
}

#[test]
fn no_retry_after_removal_and_no_use_of_open_storage() {
    let source = at(2, 0, 0, 3);
    let mut inv = setup(
        [2, 2],
        vec![
            entry(1, 1, Some(source)),
            entry(2, 5, None),
            entry(3, 1, Some(at(7, 1, 1, 0))),
        ],
    );
    let first = inv.consume_with_return(1, 1, Some(2)).unwrap();
    let bowl = first.reward.unwrap();
    assert_eq!(inv.revision(), 1);
    assert_eq!((bowl.id, bowl.quality), (4, 100));
    assert_eq!(first.item.quality, 49);
    assert_eq!(inv.ground_item(4), Some(bowl));
    assert_eq!(inv.item(4), None);
    assert_eq!(first.replacement, None);
    assert_eq!(inv.item(3).unwrap().place, Some(at(7, 1, 1, 0)));
    assert_eq!(
        inv.consume_with_return(1, 1, Some(2)),
        Err(Reject::UnknownItem)
    );
    assert_eq!(inv.revision(), 1);
    assert!(inv.refresh_nearby(|_| true).unwrap());
    assert_eq!(inv.item(4).unwrap().place, Some(at(8, 0, 0, 0)));
    assert!(inv.consume_with_return(3, 1, Some(3)).is_err());
    inv.apply(inv.revision(), Action::Move(3, source)).unwrap();
    let last = inv.consume_with_return(3, 1, Some(3)).unwrap();
    assert_eq!(last.replacement, None);
    assert_eq!(inv.ground_items().count(), 2);
    assert_eq!(last.reward.unwrap().id, 5);
}

#[test]
fn rotated_hands_win_before_pack_then_next_copy_creates_space() {
    let source = at(2, 0, 0, 2);
    let mut inv = setup(
        [3, 2],
        vec![
            entry(1, 1, Some(source)),
            entry(2, 4, None),
            entry(3, 1, Some(at(3, 0, 0, 1))),
        ],
    );
    let first = inv.consume_with_return(1, 1, Some(2)).unwrap();
    assert_eq!(first.reward.unwrap().place, Some(at(2, 2, 0, 1)));
    assert_eq!(first.replacement, Some(3));
    assert_eq!(inv.item(3).unwrap().place, Some(source));
    let second = inv.consume_with_return(3, 1, Some(2)).unwrap();
    assert_eq!(second.reward.unwrap().place, Some(at(3, 0, 0, 0)));
    assert_eq!(inv.revision(), 2);
    assert_eq!(inv.ground_items().count(), 0);
}

#[test]
fn return_rejects_bad_inputs_atomically_and_honors_the_page_item_cap() {
    let mut items = vec![entry(1, 1, Some(at(2, 0, 0, 0))), entry(2, 4, None)];
    for n in 0..199 {
        items.push(entry(n + 3, 3, Some(at(2, n % 16, 2 + n / 16, 0))));
    }
    let mut inv = setup([16, 16], items);
    for (id, kind, reward) in [(1, 1, 1), (1, 1, 99), (1, 3, 2), (1, 1, 4), (2, 4, 2)] {
        let saved = inv.clone();
        assert!(inv.consume_with_return(id, kind, Some(reward)).is_err());
        assert_eq!(inv, saved);
    }
    inv.next_id = u32::MAX;
    let saved = inv.clone();
    assert_eq!(inv.consume_with_return(1, 1, Some(2)), Err(Reject::Full));
    assert_eq!(inv, saved);
    inv.next_id = 202;
    inv.item_limit = inv.items.len();
    let first = inv.consume_with_return(1, 1, Some(2)).unwrap();
    assert_eq!(first.reward.unwrap().place, Some(at(3, 0, 0, 0)));
    assert_eq!(first.replacement, None);
    assert_eq!(inv.items.len(), inv.item_limit);
}

#[test]
fn unplaced_state_survives_overflow_and_pickup_without_a_worn_page() {
    for (state, size) in [
        (InitialState::Empty, 0),
        (InitialState::Storage, 17),
        (InitialState::Display, 21),
    ] {
        let mut inv = Inventory::new(
            grid(2, [1, 1]),
            grid(8, [8, 3]),
            [
                def(1, [1, 1]),
                Definition {
                    initial_state: state,
                    ..def(2, [1, 1])
                },
            ],
            vec![entry(1, 1, Some(at(2, 0, 0, 0)))],
        )
        .unwrap();
        let it = inv
            .consume_with_return(1, 1, Some(2))
            .unwrap()
            .reward
            .unwrap();
        assert_eq!(inv.ground_item(it.id), Some(it));
        inv.refresh_nearby(|_| true).unwrap();
        inv.apply(inv.revision(), Action::Pickup(it.id)).unwrap();
        let carried = inv.item(it.id).unwrap();
        assert_eq!(carried.place, Some(at(2, 0, 0, 0)));
        assert_eq!(
            inv.definition(carried.kind).unwrap().initial_state.bytes(),
            vec![0; size]
        );
        assert!(inv.grid(3).is_none());
    }
}

#[test]
fn exhaust_three_by_three_for_each_container() {
    // All personal cells except a 3x3 area and the occupied meal are blocked.
    for masked in 0..512u16 {
        let mut items = vec![
            entry(1, 1, Some(at(2, 3, 0, 0))),
            entry(2, 2, Some(at(2, 3, 2, 0))),
        ];
        let mut space = Vec::new();
        for n in 0..9 {
            let (x, y) = (n % 3, n / 3);
            if masked & (1 << n) == 0 {
                space.push([x, y]);
            } else {
                items.push(entry(n + 3, 3, Some(at(2, x, y, 0))));
            }
        }
        let bowl = [(0, 1, 0), (1, 0, 1)]
            .into_iter()
            .find_map(|(rot, dx, dy)| {
                space
                    .iter()
                    .find(|&&[x, y]| space.contains(&[x + dx, y + dy]))
                    .map(|&[x, y]| at(2, x, y, rot))
            });
        let plate = space.first().map(|&[x, y]| at(2, x, y, 0));
        for (kind, expected) in [(2, bowl), (3, plate)] {
            let mut inv = setup([5, 3], items.clone());
            let reward = inv
                .consume_with_return(1, 1, Some(kind))
                .unwrap()
                .reward
                .unwrap();
            assert_eq!(inv.item(reward.id).and_then(|i| i.place), expected);
            assert_eq!(inv.ground_item(reward.id).is_some(), expected.is_none());
            assert_eq!(inv.items().len() + inv.distant.len(), items.len());
        }
    }
}
