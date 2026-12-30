//! Scrolled inventory input on the real panel. Counterexamples pin the
//! observed failure on the assignment base for the subsequent client fix.
use super::*;
use winit::{dpi::PhysicalPosition, event::MouseScrollDelta};

const MILK: ItemId = 1;
const CLOTH: ItemId = 2;

fn at(page: u8, cell: Size) -> Place {
    Place {
        page,
        cell,
        turn: 0,
    }
}

fn inventory(size: [u32; 2], scale: f32, milk: Place) -> Panel {
    let mut profile = serde_json::from_str::<Profile>(r#"{
        "schema":1,"font_sha256":"test",
        "hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[
            {"name":"Milk Box","icon":"milk","definition":{"id":462,"size":[1,2]}},
            {"name":"Cloth","icon":"cloth","definition":{"id":66,"size":[1,1]}},
            {"name":"Alicepack","icon":"pack","definition":{"id":253,"size":[2,2],"storage":{"page":3,"size":[8,7]}}}
        ],
        "items":[
            {"id":1,"kind":462,"place":{"page":3,"cell":[0,4]}},
            {"id":2,"kind":66,"place":{"page":2,"cell":[3,0]}},
            {"id":3,"kind":253}
        ]
    }"#).unwrap();
    profile.items[0].place = Some(milk);
    let (state, catalog) = profile.build().unwrap();
    let mut p = Panel::new(state, catalog);
    p.layout = Layout::new(size, scale, &p.state);
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(1), true);
    assert_eq!(p.layout.scale, scale);
    assert_eq!(p.state.revision(), 0);
    assert_eq!(p.state.item(MILK).unwrap().place, Some(milk));
    assert_eq!(p.state.item(CLOTH).unwrap().place, Some(at(2, [3, 0])));
    p
}

fn scroll(p: &mut Panel, cursor: [f32; 2], pixels: f64) {
    p.cursor = Some(cursor);
    p.wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0., -pixels,
    )));
}

fn bounds(p: &Panel, id: ItemId) -> [f32; 4] {
    let r = p
        .layout
        .item(p.state.item(id).unwrap(), &p.catalog)
        .unwrap();
    [r.x, r.y, r.width, r.height]
}

fn placed_once(p: &mut Panel, kind: DefinitionId) {
    assert!(p.drag.is_none() && p.notice.is_none());
    assert_eq!(p.state.revision(), 1);
    let after = p.state.clone();
    assert_eq!(
        p.sounds.events,
        [ItemEvent {
            kind,
            cue: Cue::Inventory
        }; 2]
    );
    p.mouse(Left, false);
    p.test_tick();
    assert_eq!(p.state, after);
    assert_eq!(p.sounds.events.len(), 2);
}

fn edges() -> [(Place, f64, f32, f32, Size); 2] {
    // Source, scroll, cursor Y, button top, cell under the cloth.
    [
        (at(3, [0, 4]), 0., 635., 611., [0, 4]),
        (at(2, [0, 0]), 100., 125., 51., [0, 1]),
    ]
}

#[test]
fn counterexample_partial_milk_does_not_accept_a_pickup() {
    for (milk, dy, y, top, _) in edges() {
        let mut p = inventory([1280, 720], 1., milk);
        let before = p.state.clone();
        scroll(&mut p, [465., y], dy);
        assert_eq!(bounds(&p, MILK), [441., top, 48., 98.]);
        // Both points lie inside the SDK mask and the original button.
        assert!((80.0..700.).contains(&y) && (top..top + 98.).contains(&y));
        assert_eq!(p.hover(), None);
        click(&mut p, 465., y);
        assert!(p.drag.is_none() && p.context.is_none() && p.sounds.events.is_empty());
        assert_eq!(p.state, before);
    }
}

#[test]
fn cloth_swaps_with_partial_milk_at_its_original_cell_from_either_half() {
    for (milk, dy, y, top, cell) in edges() {
        let mut p = inventory([1280, 720], 1., milk);
        let before = p.state.clone();
        click(&mut p, 615., 175.);
        let drag = p.drag.unwrap();
        assert_eq!((drag.id, drag.grab), (CLOTH, [0.5, 0.5]));
        scroll(&mut p, [465., y], dy);
        assert_eq!(bounds(&p, MILK), [441., top, 48., 98.]);
        let (over, plan) = p.target().unwrap();
        assert_eq!(over, at(milk.page, cell));
        assert!(matches!(
            plan,
            Ok(Action::Swap {
                moving: CLOTH,
                other: MILK,
                turn: 0
            })
        ));
        down(&mut p, 465., y);
        assert_eq!(p.state, before);
        release(&mut p, Left, 465., y);
        assert_eq!(p.state.item(CLOTH).unwrap().place, Some(milk));
        assert_eq!(p.state.item(MILK).unwrap().place, Some(at(2, [3, 0])));
        placed_once(&mut p, 66);
    }
}

#[test]
fn counterexample_cell_cut_by_the_mask_keeps_cloth_on_the_cursor() {
    // At 699 the underlying row is 5, at 80 it is 0. Both contain milk.
    for (milk, dy, y) in [(at(3, [0, 4]), 0., 699.), (at(2, [0, 0]), 100., 80.)] {
        let mut p = inventory([1280, 720], 1., milk);
        let before = p.state.clone();
        click(&mut p, 615., 175.);
        scroll(&mut p, [465., y], dy);
        assert!(p.target().is_none());
        click(&mut p, 465., y);
        assert_eq!(p.drag.unwrap().id, CLOTH);
        assert_eq!(p.state, before);
        assert_eq!(p.sounds.events.len(), 1);
    }
}

#[test]
fn clicking_the_backdrop_outside_the_mask_drops_instead_of_swapping() {
    for (milk, dy, y) in [(at(3, [0, 4]), 0., 700.), (at(2, [0, 0]), 100., 79.)] {
        let mut p = inventory([1280, 720], 1., milk);
        click(&mut p, 615., 175.);
        scroll(&mut p, [465., y], dy);
        assert!(p.hover().is_none() && p.target().is_none());
        click(&mut p, 465., y);
        assert_eq!(p.state.item(CLOTH).unwrap().place.unwrap().page, 8);
        assert_eq!(p.state.item(MILK).unwrap().place, Some(milk));
        placed_once(&mut p, 66);
    }
}

fn move_milk(p: &mut Panel, before: &Inventory, goal: Place) {
    assert_eq!(p.target(), Some((goal, Ok(Action::Move(MILK, goal)))));
    assert_eq!(&p.state, before);
    let [x, y] = p.cursor.unwrap();
    click(p, x, y);
    assert_eq!(p.state.item(MILK).unwrap().place, Some(goal));
    assert_eq!(p.state.item(CLOTH).unwrap().place, Some(at(2, [3, 0])));
    placed_once(p, 462);
}

#[test]
fn counterexample_hover_requires_the_entire_button_even_at_a_fractional_boundary() {
    // Probe the same visible point with the far edge just touching, then
    // slightly beyond the viewport. Keep out of the 0.1 px tolerance.
    for (milk, scale, contact, extra, y) in [
        (at(2, [0, 0]), 1., 71., 1., 80.),
        (at(3, [0, 4]), 1., 9., -1., 699.75),
        (at(2, [0, 0]), 1.25, 88.75, 0.25, 100.),
        (at(3, [0, 4]), 1.25, 191.25, -0.25, 694.75),
    ] {
        let mut p = inventory([1280, 720], scale, milk);
        let cursor = [465. * scale, y];
        scroll(&mut p, cursor, contact);
        assert_eq!(p.hover(), Some(MILK));
        scroll(&mut p, cursor, extra);
        assert_eq!(p.hover(), None);
        scroll(&mut p, cursor, -extra);
        assert_eq!(p.hover(), Some(MILK));
    }
}

#[test]
fn touches_both_edges_and_moves_from_the_original_grab_after_scrolling() {
    for (milk, dy, y, grab, goal) in [
        (at(2, [0, 0]), 71., 154., [0.5, 1.5], at(3, [2, 1])),
        (at(3, [0, 4]), 9., 626., [0.5, 0.5], at(3, [2, 2])),
    ] {
        let mut p = inventory([1280, 720], 1., milk);
        let before = p.state.clone();
        scroll(&mut p, [465., y], dy);
        let [_, top, _, height] = bounds(&p, MILK);
        assert_eq!(
            (top, top + height),
            if milk.page == 2 {
                (80., 178.)
            } else {
                (602., 700.)
            }
        );
        assert_eq!(p.hover(), Some(MILK));
        click(&mut p, 465., y);
        assert_eq!(p.drag.unwrap().grab, grab);
        scroll(&mut p, [565., 535.], -dy);
        assert_eq!(p.layout.scroll, [0., 0.]);
        move_milk(&mut p, &before, goal);
    }
}

fn scaled_pickups() -> [(Place, f64, f32, Size); 2] {
    // Milk cut at the top: grab its second cell. At the bottom: its first.
    [
        (at(2, [0, 0]), 0., 156.25, [2, 1]),
        (at(3, [0, 4]), 200., 668.75, [2, 2]),
    ]
}

#[test]
fn scaled_full_pickup_keeps_the_same_pivot_after_scrolling_in_either_direction() {
    for (milk, start, y, cell) in scaled_pickups() {
        let mut p = inventory([1280, 720], 1.25, milk);
        let before = p.state.clone();
        let initial = y + (125. - start) as f32;
        scroll(&mut p, [581.25, initial], start);
        assert_eq!(p.hover(), Some(MILK));
        click(&mut p, 581.25, initial);
        let grab = if milk.page == 2 {
            [0.5, 1.5]
        } else {
            [0.5, 0.5]
        };
        assert_eq!(p.drag.unwrap().grab, grab);
        scroll(&mut p, [706.25, 543.75], 125. - start);
        assert_eq!(p.layout.scroll, [125., 0.]);
        assert_eq!(p.drag.unwrap().grab, grab);
        let goal = at(3, cell);
        move_milk(&mut p, &before, goal);
    }
}

#[test]
fn counterexample_scaled_partial_pickup_loses_both_equivalent_pivots() {
    for (milk, _, y, _) in scaled_pickups() {
        let mut p = inventory([1280, 720], 1.25, milk);
        let before = p.state.clone();
        scroll(&mut p, [581.25, y], 125.);
        let top = if milk.page == 2 { 63.75 } else { 638.75 };
        assert_eq!(bounds(&p, MILK), [551.25, top, 60., 122.5]);
        assert_eq!((p.layout.top(), p.layout.bottom()), (100., 695.));
        assert_eq!(p.hover(), None);
        click(&mut p, 581.25, y);
        assert!(p.drag.is_none() && p.sounds.events.is_empty());
        assert_eq!(p.state, before);
    }
}

fn columns() -> Panel {
    let mut p = inventory([1920, 720], 1., at(3, [0, 4]));
    // 15 + 56 personal cells less three in use, then eleven full ground rows.
    let grant = p
        .actor
        .inventory
        .fixture_mut()
        .state
        .give_or_drop(0, 66, 156)
        .unwrap();
    assert_eq!((grant.carried, grant.dropped), (68, 88));
    p.layout.refresh_open(&p.actor.state);
    assert!(p.layout.split);
    assert_eq!(p.layout.sections[2].grid.size, [8, 14]);
    p
}

#[test]
fn counterexample_column_limits_omit_twenty_pixels_as_nearby_grows() {
    let mut p = columns();
    for (rows, limit) in [(14, 160.), (15, 210.), (16, 260.)] {
        if rows > 14 {
            let revision = p.state.revision();
            let grant = p
                .actor
                .inventory
                .fixture_mut()
                .state
                .give_or_drop(revision, 66, 8)
                .unwrap();
            assert_eq!(grant.dropped, 8);
            let old = p.layout.scroll;
            p.layout.refresh_open(&p.actor.state);
            assert_eq!(p.layout.scroll, old);
        }
        assert_eq!(p.layout.sections[2].grid.size, [8, rows]);
        assert_eq!(p.layout.limit, [70., limit]);
        scroll(&mut p, [565., 225.], 2000.);
        scroll(&mut p, [1375., 500.], 2000.);
        assert_eq!(p.layout.scroll, [70., limit]);
        let last = p.layout.sections[2].body;
        assert_eq!(last.y + last.height, 690.); // SDK bottom = 670
    }
    scroll(&mut p, [565., 225.], -2000.);
    assert_eq!(p.layout.scroll, [0., 260.]);
    scroll(&mut p, [1375., 500.], -2000.);
    assert_eq!(p.layout.scroll, [0., 0.]);
}

#[test]
fn counterexample_grid_wheel_uses_a_cell_instead_of_forty_logical_pixels() {
    for (scale, step, limit) in [(1., 50., 330.), (1.25, 62.5, 592.5)] {
        let mut p = inventory([1280, 720], scale, at(3, [0, 4]));
        p.cursor = Some([565. * scale, 225. * scale]);
        p.wheel(MouseScrollDelta::LineDelta(0., -1.));
        assert_eq!(p.layout.scroll, [step, 0.]);
        p.wheel(MouseScrollDelta::LineDelta(0., 1.));
        assert_eq!(p.layout.scroll, [0., 0.]);
        scroll(&mut p, [565. * scale, 225. * scale], 2000.);
        assert_eq!(p.layout.scroll, [limit, 0.]);
    }
}

fn wheel_at(points: &[[f32; 2]], expected: [f32; 2]) {
    for &cursor in points {
        let mut p = columns();
        assert_eq!(p.layout.scroll, [0., 0.]);
        scroll(&mut p, cursor, 1.);
        assert_eq!(p.layout.scroll, expected, "cursor {cursor:?}");
    }
}

#[test]
fn wheel_over_content_thumbs_and_narrow_tracks_moves_only_the_owner() {
    wheel_at(
        &[
            [565., 225.],
            [640., 585.],
            [1000., 250.],
            [1146., 250.],
            [1155., 650.],
        ],
        [1., 0.],
    );
    wheel_at(
        &[
            [1375., 500.],
            [1700., 250.],
            [1881., 250.],
            [1890., 650.],
            [1200., 699.5],
        ],
        [0., 1.],
    );
}

#[test]
fn counterexample_wheel_routes_background_and_scrollbar_gaps_by_x_alone() {
    wheel_at(
        &[[200., 250.], [470., 40.], [1140., 250.], [1146., 650.]],
        [1., 0.],
    );
    wheel_at(
        &[
            [1170., 250.],
            [1200., 700.],
            [1200., 700.5],
            [1875., 250.],
            [1881., 650.],
        ],
        [0., 1.],
    );
}

#[test]
fn open_card_absorbs_wheel_over_either_column_even_at_the_description_limit() {
    for cursor in [
        [650., 125.],
        [650., 195.],
        [1155., 250.],
        [1375., 500.],
        [1890., 250.],
    ] {
        let mut p = columns();
        p.cursor = Some([615., 175.]);
        right_click(&mut p);
        assert_eq!(p.context.unwrap().0, CLOTH);
        // Inject only a long description height. The actual card owns wheel input.
        p.card_scroll.views[0].resize(250.);
        for _ in 0..2 {
            scroll(&mut p, cursor, 120.);
            p.card_frame();
            assert_eq!(p.layout.scroll, [0., 0.]);
            assert_eq!(
                p.card_scroll.views[0].offset,
                if cursor == [650., 125.] { 100. } else { 0. }
            );
        }
    }
}

fn last_cell(width: u32) -> Panel {
    let mut p = inventory([width, 900], 1.25, at(3, [0, 4]));
    click(&mut p, 768.75, 218.75);
    click(&mut p, 1018.75, 543.75);
    assert_eq!(p.state.item(CLOTH).unwrap().place, Some(at(3, [7, 0])));
    placed_once(&mut p, 66);
    assert_eq!(bounds(&p, CLOTH), [988.75, 513.75, 60., 60.]);
    p
}

#[test]
fn counterexample_thumb_intercepts_last_cell_when_columns_split_too_early() {
    // Even at 1662 px the column is still 0.25 px short of the full
    // 500 px grid and the 12.5 px gutter together.
    let narrow = last_cell(1662);
    assert!(narrow.layout.split);
    assert_eq!(narrow.layout.scrollbar(0).unwrap().track.x - 12.5, 1049.75);
    for (width, track_x) in [(1613, 1037.75), (1620, 1041.25)] {
        let mut p = last_cell(width);
        assert!(p.layout.split);
        let bar = p.layout.scrollbar(0).unwrap();
        assert_eq!(bar.track.x, track_x);
        let cursor = [1048.5, 543.75];
        assert!(bar.thumb.contains(cursor));
        p.cursor = Some(cursor);
        assert_eq!(p.hover(), Some(CLOTH));
        p.mouse(Left, true);
        assert_eq!(p.scrolling.unwrap().0, 0);
        release(&mut p, Left, cursor[0], cursor[1]);
        assert!(p.drag.is_none() && p.scrolling.is_none());
        assert_eq!(p.sounds.events.len(), 2);
        assert_eq!(p.state.revision(), 1);
    }
}

#[test]
fn last_cell_and_thumb_are_independent_with_enough_space() {
    for (width, split) in [(1612, false), (1663, true)] {
        let mut p = last_cell(width);
        assert_eq!(p.layout.split, split);
        let bar = p.layout.scrollbar(0).unwrap();
        assert!(bar.track.x >= 1050. + 12.5);
        down(&mut p, 1048.5, 543.75);
        assert!(p.scrolling.is_none());
        release(&mut p, Left, 1048.5, 543.75);
        assert_eq!(p.drag.unwrap().id, CLOTH);
        p.key(Escape, None, false);
        down(&mut p, bar.thumb.x + 1., 543.75);
        assert_eq!(p.scrolling.unwrap().0, 0);
        assert!(p.drag.is_none());
        release(&mut p, Left, bar.thumb.x + 1., 543.75);
        assert!(p.scrolling.is_none());
        assert_eq!(p.state.revision(), 1);
    }
}
