mod changes;
mod viewport;
use super::*;
use winit::event::MouseButton;

fn release(p: &mut Panel, button: MouseButton, x: f32, y: f32) {
    p.cursor = Some([x, y]);
    p.mouse(button, false);
    p.test_tick();
}
fn held(p: &mut Panel, x: f32, y: f32) {
    p.cursor = Some([x, y]);
    p.commit_item_input(
        1,
        true,
        &native_engine::Player::spawn([0.; 3]),
        Default::default(),
    );
}

#[test]
fn dragging_from_an_item_to_the_portrait_never_starts_a_click() {
    for (size, portrait) in [([3440, 1440], [50., 310.]), ([1440, 810], [50., 166.])] {
        for button in [Left, Right] {
            let mut p = panel_with(|entries| entries[1].details.usable = true);
            p.layout = Layout::new(size, 1., &p.state);
            let before = p.state.clone();
            let [x, y] = portrait;
            assert!(p.on_image(portrait));
            p.cursor = Some([615., 175.]);
            p.mouse(button, true);
            assert!(p.sounds.events.is_empty() && p.drag.is_none() && p.context.is_none());
            release(&mut p, button, x, y);
            assert!(p.sounds.events.is_empty() && p.drag.is_none() && p.context.is_none());
            assert_eq!(p.mode, Mode::Inventory);
            click(&mut p, 615., 175.);
            assert_eq!(p.sounds.events.len(), 1);
            down(&mut p, x, y);
            assert_eq!(p.selected(), None);
            p.mouse(Left, false);
            p.test_tick();
            assert_eq!(p.selected(), Some(2));
            assert_eq!(p.sounds.events.len(), 2);
            assert_eq!(p.mode, Mode::Closed);
            assert_eq!(p.state, before);
        }
    }
}

#[test]
fn scroll_rect_cancellation_uses_held_ticks_and_physical_pixels() {
    for scale in [0.75, 1., 1.5] {
        for (dx, dy, click) in [
            (0., 0., true),
            (4., 0., true),
            (3., 3., true),
            (3., 4., false),
            (0., -5., false),
            (15., 0., false),
        ] {
            for button in [Left, Right] {
                let mut p = panel();
                p.layout = Layout::new([3440, 1440], scale, &p.state);
                let r = p.layout.item(p.state.item(2).unwrap(), &p.catalog).unwrap();
                let x = r.x + r.width * 0.5;
                let y = r.y + r.height * 0.5;
                p.cursor = Some([x, y]);
                p.mouse(button, true);
                held(&mut p, x + dx, y + dy);
                held(&mut p, x, y);
                p.mouse(button, false);
                p.test_tick();
                assert_eq!(p.drag.is_some(), click && button == Left);
                assert_eq!(p.context.is_some(), click && button == Right);
                assert_eq!(p.sounds.events.len(), usize::from(click && button == Left));
            }
        }
    }
}

#[test]
fn release_uses_one_widget_not_the_initial_pixel_or_cell() {
    let mut p = panel();
    down(&mut p, 465., 175.);
    release(&mut p, Left, 515., 175.);
    assert_eq!(p.drag.unwrap().grab, [1.5, 0.5]);
    down(&mut p, 615., 175.);
    held(&mut p, 620., 175.);
    release(&mut p, Left, 515., 175.);
    assert!(p.drag.is_some());
    down(&mut p, 465., 175.);
    release(&mut p, Left, 565., 175.);
    assert!(p.drag.is_none());
    assert_eq!(p.state.item(1).unwrap().place.unwrap().cell, [1, 0]);
    assert_eq!(p.sounds.events.len(), 2);
    p.mouse(Left, false);
    p.test_tick();
    assert_eq!(p.sounds.events.len(), 2);
}

#[test]
fn only_scroll_views_cancel_clicks_that_return_to_the_same_widget() {
    let mut p = weapon_panel();
    p.apply(0, Action::SlotWeapon(1));
    p.test_tick();
    let r = p.layout.item(p.state.item(1).unwrap(), &p.catalog).unwrap();
    let x = r.x + 4.;
    let y = r.y + 4.;
    down(&mut p, x, y);
    held(&mut p, x + 50., y + 40.);
    release(&mut p, Left, x, y);
    assert_eq!(p.drag.unwrap().id, 1);
    down(&mut p, 100., 400.);
    held(&mut p, 500., 400.);
    release(&mut p, Left, 200., 480.);
    assert_eq!(p.selected(), Some(1));
    assert_eq!(p.mode, Mode::Closed);
}

#[test]
fn a_press_does_not_survive_mode_changes_or_changed_inventory() {
    let mut p = panel();
    for change in 0..4 {
        down(&mut p, 615., 175.);
        match change {
            0 => {
                p.select(1);
                p.select(0);
            }
            1 => {
                p.set_mode(Mode::Closed);
                p.set_mode(Mode::Inventory);
            }
            2 => {
                p.pointer.clear();
            }
            _ => {
                p.apply(p.state.revision(), Action::Give(22));
                p.test_tick();
            }
        }
        p.motion
            .advance(Instant::now() + Duration::from_secs(2), true);
        release(&mut p, Left, 615., 175.);
        assert!(p.drag.is_none() && p.sounds.events.is_empty());
    }
}

#[test]
fn modifier_is_sampled_on_click_and_right_click_uses_check_action() {
    let mut p = panel();
    down(&mut p, 615., 175.);
    p.control = true;
    p.mouse(Left, false);
    p.test_tick();
    assert_eq!(p.state.item(2).unwrap().place.unwrap().page, 8);
    let r = p.layout.item(p.state.item(2).unwrap(), &p.catalog).unwrap();
    p.cursor = Some([r.x + 4., r.y + 4.]);
    right_click(&mut p);
    assert!(p.context.is_none());
    assert_eq!(p.state.item(2).unwrap().place.unwrap().page, 2);
    let r = p.layout.item(p.state.item(2).unwrap(), &p.catalog).unwrap();
    p.cursor = Some([r.x + 4., r.y + 4.]);
    p.mouse(Right, true);
    p.control = false;
    p.mouse(Right, false);
    p.test_tick();
    assert_eq!(p.context.unwrap().0, 2);
    p.key(Escape, None, false);
    assert!(p.context.is_none());

    let mut p = panel_with(|entries| entries[1].details.usable = true);
    p.cursor = Some([615., 175.]);
    p.control = true;
    right_click(&mut p);
    assert_eq!(p.selected(), Some(2));
    assert_eq!(p.mode, Mode::Closed);
    assert!(p.drag.is_none() && p.context.is_none());
}

#[test]
fn background_drop_and_cancellation_require_the_matching_handler() {
    for button in [Left, Right] {
        let mut p = panel();
        click(&mut p, 615., 175.);
        p.cursor = Some([625., 235.]);
        right_click(&mut p);
        assert!(p.drag.is_some());
        // One click cannot cross from clothing to the area or the outer background.
        for pos in [[2700., 180.], [830., 1100.]] {
            p.cursor = Some([850., 175.]);
            p.mouse(button, true);
            release(&mut p, button, pos[0], pos[1]);
            assert!(p.drag.is_some());
            assert_eq!(p.sounds.events.len(), 1);
        }
        p.cursor = Some([850., 175.]);
        p.mouse(button, true);
        assert_eq!(p.state.revision(), 0);
        p.mouse(button, false);
        p.test_tick();
        assert!(p.drag.is_none());
        assert_eq!(p.sounds.events.len(), 2);
        let page = p.state.item(2).unwrap().place.unwrap().page;
        assert_eq!(page, if button == Left { 8 } else { 2 });
    }
}

#[test]
fn card_content_intercepts_both_buttons_but_background_dismisses() {
    for button in [Left, Right] {
        let mut p = panel();
        p.cursor = Some([615., 175.]);
        right_click(&mut p);
        let (id, origin) = p.context.unwrap();
        let card = p.selection_card(id, origin);
        assert!(p.actions(id)[1].is_none());
        for r in [card.panel, card.info, card.preview, card.buttons[1]] {
            p.cursor = Some([r.x + 2., r.y + 2.]);
            p.mouse(button, true);
            p.mouse(button, false);
            p.test_tick();
            assert_eq!(p.context, Some((id, origin)));
            assert_eq!(p.state.revision(), 0);
            assert!(p.drag.is_none());
        }
        p.cursor = Some([card.panel.x - 1., card.panel.y + 2.]);
        p.mouse(button, true);
        p.mouse(button, false);
        p.test_tick();
        assert!(p.context.is_none());
    }
}

#[test]
fn actions_follow_card_width_in_both_layouts() {
    let mut p = panel();
    for scale in [0.75, 1., 1.5] {
        p.layout = Layout::new([1440, 810], scale, &p.state);
        for (size, width) in [([1, 1], 210.), ([1, 2], 210.), ([2, 1], 250.)] {
            let card = details::Card::new(&p.layout, [465., 175.], size);
            for b in card.buttons {
                assert_eq!(b.width, width * scale);
                assert!(b.contains([b.x + b.width - 1., b.y + 2.]));
                assert!(!b.contains([b.x + b.width + 1., b.y + 2.]));
            }
        }
    }
}

#[test]
fn card_button_focus_outlives_press_but_not_another_target_or_reopen() {
    use crate::dashboard::pointer::Control;
    for button in [Left, Right] {
        let mut p = panel_with(|entries| entries[1].details.usable = true);
        p.cursor = Some([615., 175.]);
        right_click(&mut p);
        let (id, origin) = p.context.unwrap();
        let [b, other, ..] = p.selection_card(id, origin).buttons;
        let action = Control::Action(id, 0);
        let pos = [b.x + 8., b.y + 8.];
        assert_eq!(p.control_sprite(action, false), 0);
        assert_eq!(p.control_sprite(action, true), 1);
        p.cursor = Some(pos);
        p.mouse(button, true);
        assert_eq!(p.control_sprite(action, false), 2);
        // The window already drew the held sprite before the tick.
        p.dirty = false;
        held(&mut p, pos[0] + 6., pos[1]);
        assert!(p.dirty);
        p.dirty = false;
        held(&mut p, pos[0] + 6., pos[1]);
        assert!(!p.dirty);
        // A scroll cancels the click and releases the pressed sprite.
        assert_eq!(p.control_sprite(action, false), 1);
        release(&mut p, button, pos[0], pos[1]);
        assert_eq!(p.context, Some((id, origin)));
        assert_eq!(p.control_sprite(action, false), 1);
        down(&mut p, other.x + 8., other.y + 8.);
        assert_eq!(p.control_sprite(action, false), 0);
        release(&mut p, Left, pos[0], pos[1]);
        assert_eq!(p.control_sprite(Control::Action(id, 1), false), 1);
        p.key(Escape, None, false);
        p.cursor = Some(origin);
        right_click(&mut p);
        assert_eq!(p.context, Some((id, origin)));
        assert_eq!(p.control_sprite(Control::Action(id, 1), false), 0);
        assert_eq!(p.state.revision(), 0);
        assert!(p.selected().is_none());
    }
}

#[test]
fn card_press_cannot_trigger_another_action_or_click_through() {
    let mut p = panel_with(|entries| entries[1].details.usable = true);
    p.cursor = Some([615., 175.]);
    right_click(&mut p);
    let (id, origin) = p.context.unwrap();
    let [equip, drop, ..] = p.selection_card(id, origin).buttons;
    down(&mut p, equip.x + 10., equip.y + 10.);
    release(&mut p, Left, drop.x + 10., drop.y + 10.);
    assert_eq!(p.context, Some((id, origin)));
    assert_eq!(p.state.revision(), 0);
    down(&mut p, 200., 350.);
    release(&mut p, Left, equip.x + 10., equip.y + 10.);
    assert_eq!(p.context, Some((id, origin)));
    assert!(p.selected().is_none());
    click(&mut p, 200., 350.);
    assert!(p.context.is_none());
}

#[test]
fn hands_and_nearby_headers_follow_equipment_readiness() {
    let mut p = panel_with(|items| items[1].details.usable = true);
    p.actor.inventory.fixture_hand(Some(2));
    p.actor.inventory.fixture_select(Some(2));
    click(&mut p, 560., 110.);
    assert_eq!(p.selected(), Some(2));
    p.actor.inventory.fixture_mut().equip_complete = true;
    down(&mut p, 560., 110.);
    held(&mut p, 560., 115.);
    release(&mut p, Left, 560., 110.);
    assert_eq!(p.selected(), Some(2));
    click(&mut p, 560., 110.);
    assert_eq!(p.selected(), None);
    click(&mut p, 2100., 110.);
    assert_eq!(p.mode, Mode::Closed);
}

#[test]
fn destination_cell_and_grabbed_cell_are_quantized_separately() {
    for size in [[3440, 1440], [1440, 810]] {
        let mut p = panel();
        p.layout = Layout::new(size, 1., &p.state);
        // Release near opposite edges of two cells. The placement cannot
        // change until the cursor actually crosses the grid line.
        click(&mut p, 592., 152.);
        click(&mut p, 489., 249.);
        assert_eq!(p.state.item(2).unwrap().place.unwrap().cell, [0, 1]);
        down(&mut p, 489., 175.);
        release(&mut p, Left, 491., 175.);
        click(&mut p, 540., 200.);
        assert_eq!(p.state.item(1).unwrap().place.unwrap().cell, [1, 1]);
    }
}

#[test]
fn all_turns_keep_the_selected_part_of_a_multicell_item_under_the_cursor() {
    for size in [[3440, 1440], [1440, 810]] {
        let p = panel();
        let layout = Layout::new(size, 1., &p.state);
        for x in [2, 25, 49, 50, 51, 99, 100, 101, 148] {
            for y in [2, 25, 49, 50, 51, 98] {
                for (turn, [a, b, w, h]) in [
                    [x, y, 3, 2],
                    [100 - y, x, 2, 3],
                    [150 - x, 100 - y, 3, 2],
                    [y, 150 - x, 2, 3],
                ]
                .into_iter()
                .enumerate()
                {
                    let grab = [a as f32 / 50., b as f32 / 50.];
                    for i in 0i32..5 {
                        for j in 0i32..3 {
                            let expected = [
                                (i - a / 50).clamp(0, 5 - w) as u32,
                                (j - b / 50).clamp(0, 3 - h) as u32,
                            ];
                            for offset in [2., 25., 48.] {
                                let cursor = [
                                    440. + 50. * i as f32 + offset,
                                    150. + 50. * j as f32 + offset,
                                ];
                                let dest = layout
                                    .placement(cursor, [w as u32, h as u32], grab, turn as u8)
                                    .unwrap();
                                assert_eq!(dest.cell, expected);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_grid_too_short_for_a_rotated_item_keeps_it_on_the_cursor() {
    let mut p = panel();
    p.catalog.get_mut(&21).unwrap().definition.size = [1, 4];
    let mut bottle = p.state.item(2).unwrap();
    bottle.place.as_mut().unwrap().cell = [4, 0];
    // Profile validation uses the original, bounded Nearby grid.
    p.actor.inventory.fixture_mut().state = Inventory::new(
        p.state.hands(),
        Grid {
            size: [8, 3],
            ..p.state.nearby()
        },
        p.catalog.values().map(|e| e.definition),
        vec![p.state.item(1).unwrap(), bottle, p.state.item(3).unwrap()],
    )
    .unwrap();
    click(&mut p, 465., 175.);
    p.key(KeyR, None, false);
    click(&mut p, 515., 225.);
    assert_eq!(p.state.revision(), 0);
    assert_eq!(p.drag.unwrap().turn, 2);
    assert_eq!(p.sounds.events.len(), 2);
    p.key(Escape, None, false);
    assert_eq!(p.sounds.events.len(), 3);
}

#[test]
fn card_anchor_truncates_after_clamp_in_logical_coordinates() {
    let p = panel();
    let layout = Layout::new([1440, 810], 1.25, &p.state);
    let at = |point| details::Card::new(&layout, point, [1, 1]).panel;
    let r = at([612.9, 274.4]);
    assert_eq!([r.x, r.y], [306.25, 67.5]);
    let r = at([-1., 3000.]);
    assert_eq!([r.x, r.y], [0., 397.5]);
}
