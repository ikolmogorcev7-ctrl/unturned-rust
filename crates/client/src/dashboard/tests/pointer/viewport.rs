//! Input through the visible part of a scrollable inventory. Hit tests
//! use the viewport, while drag offsets belong to the full item.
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
fn partial_milk_can_be_grabbed_from_either_visible_half() {
    for (milk, dy, y, top, _) in edges() {
        let mut p = inventory([1280, 720], 1., milk);
        let before = p.state.clone();
        scroll(&mut p, [465., y], dy);
        assert_eq!(bounds(&p, MILK), [441., top, 48., 98.]);
        // Both points lie inside the SDK mask and the original button.
        assert!((80.0..700.).contains(&y) && (top..top + 98.).contains(&y));
        assert_eq!(p.hover(), Some(MILK));
        click(&mut p, 465., y);
        let drag = p.drag.unwrap();
        assert_eq!(drag.id, MILK);
        assert_eq!(
            drag.grab,
            if milk.page == 2 {
                [0.5, 1.5]
            } else {
                [0.5, 0.5]
            }
        );
        assert!(p.context.is_none());
        assert_eq!(
            p.sounds.events,
            [ItemEvent {
                kind: 462,
                cue: Cue::Inventory
            }]
        );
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
fn a_partial_grid_cell_still_accepts_a_swap_in_the_visible_area() {
    // At 699 the underlying row is 5, at 80 it is 0. Both contain milk.
    for (milk, dy, y) in [(at(3, [0, 4]), 0., 699.), (at(2, [0, 0]), 100., 80.)] {
        let mut p = inventory([1280, 720], 1., milk);
        let before = p.state.clone();
        click(&mut p, 615., 175.);
        scroll(&mut p, [465., y], dy);
        let cell = if milk.page == 2 { [0, 0] } else { [0, 5] };
        assert_eq!(
            p.target(),
            Some((
                at(milk.page, cell),
                Ok(Action::Swap {
                    moving: CLOTH,
                    other: MILK,
                    turn: 0
                })
            ))
        );
        assert_eq!(p.state, before);
        click(&mut p, 465., y);
        assert_eq!(p.state.item(CLOTH).unwrap().place, Some(milk));
        assert_eq!(p.state.item(MILK).unwrap().place, Some(at(2, [3, 0])));
        placed_once(&mut p, 66);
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
fn the_cut_edge_does_not_hide_the_visible_part_of_a_button() {
    // Probe the same visible point with the far edge just touching, then
    // slightly beyond the viewport.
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
        assert_eq!(p.hover(), Some(MILK));
        let outside = if milk.page == 2 {
            p.layout.top() - 0.25
        } else {
            p.layout.bottom()
        };
        p.cursor = Some([cursor[0], outside]);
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
fn scaled_partial_pickup_uses_the_original_item_pivot() {
    for (milk, _, y, cell) in scaled_pickups() {
        let mut p = inventory([1280, 720], 1.25, milk);
        let before = p.state.clone();
        scroll(&mut p, [581.25, y], 125.);
        let top = if milk.page == 2 { 63.75 } else { 638.75 };
        assert_eq!(bounds(&p, MILK), [551.25, top, 60., 122.5]);
        assert_eq!((p.layout.top(), p.layout.bottom()), (100., 695.));
        for (x, expected) in [
            (551., None),
            (551.25, Some(MILK)),
            (611., Some(MILK)),
            (611.25, None),
        ] {
            p.cursor = Some([x, y]);
            assert_eq!(p.hover(), expected);
        }
        let (last, outside) = if milk.page == 2 {
            (100., 99.75)
        } else {
            (694.75, 695.)
        };
        for (y, expected) in [(last, Some(MILK)), (outside, None)] {
            p.cursor = Some([581.25, y]);
            assert_eq!(p.hover(), expected);
        }
        click(&mut p, 581.25, y);
        assert_eq!(
            p.drag.unwrap().grab,
            if milk.page == 2 {
                [0.5, 1.5]
            } else {
                [0.5, 0.5]
            }
        );
        p.cursor = Some([706.25, 543.75]);
        move_milk(&mut p, &before, at(3, cell));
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
fn column_limits_include_the_same_end_margin_after_each_new_row() {
    let mut p = columns();
    for (rows, limit) in [(14, 180.), (15, 230.), (16, 280.)] {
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
        assert_eq!(p.layout.limit, [90., limit]);
        scroll(&mut p, [565., 225.], 2000.);
        scroll(&mut p, [1375., 500.], 2000.);
        assert_eq!(p.layout.scroll, [90., limit]);
        let last = p.layout.sections[2].body;
        assert_eq!(last.y + last.height, 670.);
    }
    scroll(&mut p, [565., 225.], -2000.);
    assert_eq!(p.layout.scroll, [0., 280.]);
    scroll(&mut p, [1375., 500.], -2000.);
    assert_eq!(p.layout.scroll, [0., 0.]);
}

#[test]
fn a_grid_wheel_step_moves_forty_logical_pixels() {
    for (scale, step, limit) in [(1., 40., 350.), (1.25, 50., 617.5)] {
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
fn background_and_scrollbar_gaps_do_not_scroll_the_inventory() {
    wheel_at(
        &[[200., 250.], [470., 40.], [1140., 250.], [1146., 650.]],
        [0., 0.],
    );
    wheel_at(
        &[
            [1170., 250.],
            [1200., 700.],
            [1200., 700.5],
            [1875., 250.],
            [1881., 650.],
        ],
        [0., 0.],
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
fn the_last_cell_stays_clear_of_the_thumb_before_columns_can_split() {
    // Even at 1662 px the column is still 0.25 px short of the full
    // 500 px grid and the 12.5 px gutter together.
    for width in [1613, 1620, 1637, 1638, 1662] {
        let mut p = last_cell(width);
        assert!(!p.layout.split);
        let bar = p.layout.scrollbar(0).unwrap();
        assert!(bar.track.x - 12.5 >= 1050.);
        let cursor = [1048.5, 543.75];
        assert!(!bar.thumb.contains(cursor));
        p.cursor = Some(cursor);
        assert_eq!(p.hover(), Some(CLOTH));
        p.mouse(Left, true);
        assert!(p.scrolling.is_none());
        release(&mut p, Left, cursor[0], cursor[1]);
        assert_eq!(p.drag.unwrap().id, CLOTH);
        assert!(p.scrolling.is_none());
        assert_eq!(p.sounds.events.len(), 3);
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

#[test]
fn a_grid_can_receive_a_drop_on_its_last_pixel_even_outside_the_item_button() {
    // The one-unit padding belongs to the item button. SleekItems handles
    // clicks over the full footprint of the underlying grid.
    for (dy, y, goal) in [(119., 80.5, at(2, [1, 0])), (11., 699.5, at(3, [1, 6]))] {
        let mut p = inventory([1280, 720], 1., at(3, [0, 4]));
        click(&mut p, 615., 175.);
        scroll(&mut p, [515., y], dy);
        assert_eq!(p.target(), Some((goal, Ok(Action::Move(CLOTH, goal)))));
        click(&mut p, 515., y);
        placed_once(&mut p, 66);
        assert_eq!(p.state.item(CLOTH).unwrap().place, Some(goal));
        assert_eq!(p.hover(), None);
        scroll(&mut p, [515., y], if goal.page == 2 { -25. } else { 25. });
        assert_eq!(p.hover(), Some(CLOTH));
    }
}

#[test]
fn rotating_a_partial_pickup_uses_the_original_height_at_every_turn() {
    use winit::keyboard::KeyCode::KeyR;
    for grab_before_scroll in [false, true] {
        let mut p = inventory([1280, 720], 1., at(2, [0, 0]));
        let initial = p.state.clone();
        if grab_before_scroll {
            click(&mut p, 465., 225.);
        }
        scroll(&mut p, [465., 105.], 120.);
        assert_eq!(p.layout.scroll[0], 120.);
        if !grab_before_scroll {
            click(&mut p, 465., 105.);
        }
        assert_eq!(p.drag.unwrap().grab, [0.5, 1.5]);
        for (i, pivot) in [[0.5, 0.5], [0.5, 0.5], [1.5, 0.5], [0.5, 1.5]]
            .into_iter()
            .enumerate()
        {
            p.key(KeyR, None, false);
            p.key(KeyR, None, true);
            let d = p.drag.unwrap();
            assert_eq!(d.id, MILK);
            assert_eq!(d.turn, ((i + 1) % 4) as u8);
            assert_eq!(d.grab, pivot);
            assert_eq!(p.sounds.events.len(), i + 2);
            assert_eq!(p.state, initial);
        }
        p.key(Escape, None, false);
        assert!(p.drag.is_none());
        assert_eq!(p.state, initial);
    }
}

#[test]
fn the_exact_dividing_line_stays_in_the_second_row_after_pixel_scrolling() {
    // At 105 px this box starts at y=45. Converting the delta into cells
    // and back used to yield 104.99999, changing which half was grabbed.
    for delta in [
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0., -105.)),
        MouseScrollDelta::LineDelta(0., -2.625),
    ] {
        for (y, row) in [(94.75, 2), (95., 1), (95.25, 1)] {
            let mut p = inventory([1280, 720], 1., at(2, [0, 0]));
            let initial = p.state.clone();
            p.cursor = Some([465., y]);
            p.wheel(delta);
            assert_eq!(p.hover(), Some(MILK));
            click(&mut p, 465., y);
            p.cursor = Some([565., 430.]);
            move_milk(&mut p, &initial, at(3, [2, row]));
        }
    }
}

#[test]
fn one_scroll_or_several_at_the_same_position_drop_into_the_same_row() {
    // Landing on the seam y=100 must grab the second half even after
    // multiple fractional scroll events including a reversal.
    for path in [
        &[100.0][..],
        &[45.2, 54.8],
        &[1.4, 98.6],
        &[45.2, 54.8, 45.2, -45.2],
    ] {
        let mut p = inventory([1280, 720], 1., at(2, [0, 0]));
        let initial = p.state.clone();
        for &step in path {
            scroll(&mut p, [465., 100.], step);
        }
        assert_eq!(p.layout.scroll[0], 100., "{path:?}");
        click(&mut p, 465., 100.);
        let grab = p.drag.as_ref().unwrap().grab;
        p.cursor = Some([565., 125.]);
        let goal = at(2, [2, 0]);
        let choice = p.target();
        assert_eq!(&p.state, &initial);
        click(&mut p, 565., 125.);
        assert_eq!(
            p.state.item(MILK).unwrap().place,
            Some(goal),
            "{path:?}, grab {grab:?}"
        );
        assert_eq!(choice, Some((goal, Ok(Action::Move(MILK, goal)))));
        assert_eq!(grab, [0.5, 1.]);
        placed_once(&mut p, 462);
    }
}

#[test]
fn moving_the_handle_back_and_forth_keeps_headers_and_cells_at_their_absolute_offsets() {
    for scale in [1., 1.25] {
        let mut p = inventory([1280, 720], scale, at(2, [0, 0]));
        let origin = p.layout.sections.clone();
        let bar = p.layout.scrollbar(0).unwrap();
        let x = bar.thumb.x + 5.;
        let y = bar.thumb.y + 3.;
        down(&mut p, x, y);
        assert!(p.scrolling.is_some());
        for delta in [17.1, 52.3, 1.8, 53., 200., 35.5, 0.] {
            p.cursor = Some([x, y + delta]);
            p.move_slider();
            for (s, base) in p.layout.sections.iter().zip(&origin) {
                let d = p.layout.scroll[0];
                assert_eq!(
                    [s.header.y, s.body.y],
                    [base.header.y - d, base.body.y - d],
                    "scale {scale}, delta {delta}, page {}",
                    s.grid.page
                );
            }
        }
        release(&mut p, MouseButton::Left, x, y);
        assert!(p.scrolling.is_none());
        assert_eq!(p.layout.scroll, [0., 0.]);
        assert_eq!(p.state.revision(), 0);
    }
}
