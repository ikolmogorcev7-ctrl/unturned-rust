//! A large scrollable page can have plenty of rows free without having
//! space for the next arrival in one piece.
use super::*;
use crate::inventory::ground::Arrivals;

mod release;

fn inventory(grow: bool) -> Inventory {
    let base = Inventory::new(
        grid(2, [16, 16]),
        grid(8, [8, 16]),
        [def(1, [8, 16]), def(2, [8, 15])],
        vec![],
    )
    .unwrap();
    if grow {
        base.with_growing_nearby()
    } else {
        base
    }
}

fn page(count: usize, grow: bool) -> Inventory {
    let mut inv = inventory(grow);
    for id in 1..=count as u32 {
        let kind = if id == 3 { 2 } else { 1 };
        assert_eq!(inv.spawn_ground(inv.revision(), kind, 57, 81), Ok(id));
    }
    inv
}

fn rows(inv: &Inventory) -> [Option<u32>; 4] {
    [1, 2, 3, 4].map(|id| inv.item(id).and_then(|i| i.place).map(|p| p.cell[1]))
}
fn visible(step: usize, id: ItemId) -> bool {
    match step {
        1 => id != 1 && id != 3,
        2 => id != 1,
        _ => true,
    }
}
fn check(inv: &Inventory, step: usize, count: usize) {
    let expected = match step {
        1 => [None, Some(16), None, Some(47)],
        2 => [None, Some(16), Some(0), Some(47)],
        _ => [Some(0), Some(16), Some(32), Some(47)],
    };
    assert_eq!(rows(inv), expected);
    assert_eq!(
        inv.items().len(),
        count
            - match step {
                1 => 2,
                2 => 1,
                _ => 0,
            }
    );
    assert_eq!(
        inv.revision(),
        inv.gameplay_revision() + 1 + (step.min(3) as u64)
    );
    let end = inv.item(count as u32).unwrap();
    assert_eq!(end.place, Some(at(8, 0, (count as u32 - 1) * 16 - 1, 0)));
    if step == 0 || step >= 3 {
        for (i, item) in inv.items().iter().enumerate() {
            let row = i as u32 * 16 - u32::from(i > 2);
            assert_eq!(item.id, i as u32 + 1);
            assert_eq!(item.place, Some(at(8, 0, row, 0)));
            assert_eq!((item.quality, item.fill_percent), (57, 81));
        }
    }
}

#[test]
fn the_scrollable_world_recovers_when_only_separate_short_gaps_remain() {
    let count = MAX_LOCAL_ITEMS;
    let mut inv = page(count, true);
    let version = inv.gameplay_revision();
    for step in 0..=4 {
        let result = inv.refresh_nearby(|id| visible(step, id));
        assert_eq!(result, Ok(step != 4), "world step {step}");
        check(&inv, step, count);
        assert_eq!(inv.gameplay_revision(), version);
        assert_eq!(inv.instance_count(), count);
    }
}

#[test]
fn a_new_personal_copy_recovers_from_the_same_fragmented_rows_once() {
    let count = MAX_LOCAL_ITEMS;
    let source = page(count, true);
    let mut grid = NearbyGrid::default();
    for step in 0..=4 {
        let mut actor = inventory(true);
        let seen = source
            .ground_items()
            .filter(|item| visible(step, item.id))
            .map(|item| (item.id, (item, 0)))
            .collect();
        assert_eq!(
            grid.arrange(&mut actor, seen),
            Ok(()),
            "picture step {step}"
        );
        check(&actor, step, count);
        assert_eq!(actor.gameplay_revision(), 0);
    }
}

#[test]
fn a_bounded_grid_still_reports_full_and_both_histories_can_retry() {
    let mut world = page(2, false);
    let mut grid = NearbyGrid::default();
    for (both, expected) in [
        (false, Ok(true)),
        (true, Err(Reject::Full)),
        (false, Ok(false)),
    ] {
        let before = world.clone();
        let show = |id| both || id == 2;
        assert_eq!(world.refresh_nearby(show), expected);
        if expected.is_err() {
            assert_eq!(before, world);
        }
        let mut actor = inventory(false);
        let seen = world
            .ground_items()
            .filter(|item| show(item.id))
            .map(|item| (item.id, (item, 0)))
            .collect();
        assert_eq!(grid.arrange(&mut actor, seen), expected.map(|_| ()));
        if expected.is_ok() {
            assert_eq!(actor.items(), world.items());
            assert_eq!(actor.revision(), 1);
        } else {
            assert_eq!(actor, inventory(false));
        }
    }
}

#[test]
fn rebuilding_the_large_visible_page_never_sorts_or_moves_a_carried_instance() {
    let mut world = inventory(true);
    for id in 1..=MAX_LOCAL_ITEMS as u32 {
        let kind = if matches!(id, 3 | 5 | 7) { 2 } else { 1 };
        assert_eq!(world.spawn_ground(world.revision(), kind, 57, 81), Ok(id));
    }
    let mut history = NearbyGrid::default();
    let mut personal = inventory(true);
    let list = |inv: &Inventory, pass| {
        inv.ground_items()
            .filter(|i| visible(pass, i.id))
            .map(|i| (i.id, (i, 0)))
            .collect()
    };
    let mut initial = personal.clone();
    history.arrange(&mut initial, list(&world, 0)).unwrap();
    world.refresh_nearby(|_| true).unwrap();
    for (id, x) in [(7, 0), (5, 8)] {
        let place = Some(at(2, x, 0, 0));
        world.take_ground(id, place).unwrap();
        personal.items.push(world.item(id).unwrap());
    }
    personal.next_id = 8;
    let version = world.gameplay_revision();
    for pass in 1..=4 {
        let mut picture = personal.clone();
        let seen = list(&world, pass);
        assert_eq!(
            world.refresh_nearby(|id| visible(pass, id)),
            Ok(pass < 4),
            "stage {pass}"
        );
        history.arrange(&mut picture, seen).unwrap();
        for inv in [&world, &picture] {
            let held: Vec<_> = inv
                .items()
                .iter()
                .filter(|i| !inv.is_ground(i))
                .copied()
                .collect();
            assert_eq!(held, personal.items());
            assert_eq!(held.iter().map(|i| i.id).collect::<Vec<_>>(), [7, 5]);
            assert_eq!(rows(inv), rows(&world));
        }
        assert_eq!(world.gameplay_revision(), version);
        assert_eq!(world.instance_count(), MAX_LOCAL_ITEMS);
        assert_eq!(picture.revision(), 1 + pass.min(3) as u64);
        if pass >= 3 {
            assert_eq!(rows(&world), [Some(0), Some(16), Some(32), Some(47)]);
            assert_eq!(world.items(), picture.items());
        }
    }
}

#[test]
fn reopening_packs_only_visible_ground_and_changes_the_view_once() {
    let mut inv = seed([8, 3]).with_growing_nearby();
    let carried = inv.items().to_vec();
    let [a, b, c] =
        [11, 22, 33].map(|quality| inv.spawn_ground(inv.revision(), 2, quality, 72).unwrap());
    assert!(inv.refresh_nearby(|id| id != c).unwrap());
    assert!(inv.refresh_nearby(|id| id == b).unwrap());
    let saved = inv.clone();
    assert_eq!(inv.item(b).unwrap().place, Some(at(8, 1, 0, 0)));
    let ids = [b, c].into_iter().collect();
    assert!(inv.project_cells(&ids, Arrivals::Reopen, |_| {}).unwrap());
    assert_eq!(inv.revision(), saved.revision() + 1);
    assert_eq!(inv.gameplay_revision(), saved.gameplay_revision());
    assert_eq!(&inv.items()[..carried.len()], &carried);
    assert!(inv.item(a).is_none());
    assert_eq!(inv.ground_item(a), saved.ground_item(a));
    for (id, x) in [(b, 0), (c, 1)] {
        let old = saved.ground_item(id).unwrap();
        assert_eq!(
            inv.item(id),
            Some(Item {
                place: Some(at(8, x, 0, 0)),
                ..old
            })
        );
    }
    let full = inv.clone();
    assert!(!inv.project_cells(&ids, Arrivals::Reopen, |_| {}).unwrap());
    assert_eq!(inv, full);
}

#[test]
fn reopening_a_bounded_page_can_keep_an_existing_fit_and_reject_a_real_overflow() {
    // In a 3x2 grid two single cells in the first row block the square.
    // The square first leaves a full column, so the existing layout fits.
    let mut inv = seed([3, 2]);
    let [a, b, square, extra] =
        [2, 2, 3, 2].map(|kind| inv.spawn_ground(inv.revision(), kind, 46, 15).unwrap());
    let all = [a, b, square].into_iter().collect();
    let mut empty = inv.clone();
    assert_eq!(
        empty.project_cells(&all, Arrivals::Reopen, |_| {}),
        Err(Reject::Full)
    );
    assert_eq!(empty, inv);
    assert!(inv.refresh_nearby(|id| id == square).unwrap());
    assert!(inv.refresh_nearby(|id| id != extra).unwrap());
    let saved = inv.clone();
    assert!(!inv.project_cells(&all, Arrivals::Reopen, |_| {}).unwrap());
    assert_eq!(inv, saved);
    let mut overflow = all;
    overflow.insert(extra);
    assert_eq!(
        inv.project_cells(&overflow, Arrivals::Reopen, |_| {}),
        Err(Reject::Full)
    );
    assert_eq!(inv, saved);
    let fewer = [b, square].into_iter().collect();
    assert!(inv.project_cells(&fewer, Arrivals::Reopen, |_| {}).unwrap());
    assert_eq!(inv.revision(), saved.revision() + 1);
    assert_eq!(inv.item(b).unwrap().place, Some(at(8, 0, 0, 0)));
    assert_eq!(inv.item(square).unwrap().place, Some(at(8, 1, 0, 0)));
}

#[test]
fn a_new_visit_can_fit_a_square_that_would_not_fit_the_existing_gaps() {
    let mut inv = seed([3, 2]);
    let [square, a, b] =
        [3, 2, 2].map(|kind| inv.spawn_ground(inv.revision(), kind, 46, 15).unwrap());
    assert!(inv.refresh_nearby(|id| id != square).unwrap());
    let saved = inv.clone();
    let all = [square, a, b].into_iter().collect();
    assert_eq!(
        inv.project_cells(&all, Arrivals::Continue, |_| {}),
        Err(Reject::Full)
    );
    assert_eq!(inv, saved);
    assert!(inv.project_cells(&all, Arrivals::Reopen, |_| {}).unwrap());
    assert_eq!(inv.revision(), saved.revision() + 1);
    assert_eq!(inv.gameplay_revision(), saved.gameplay_revision());
    for (id, x, y) in [(square, 0, 0), (a, 2, 0), (b, 2, 1)] {
        assert_eq!(inv.item(id).unwrap().place, Some(at(8, x, y, 0)));
    }
}
