mod art_scale;
mod busy;
mod climb;
mod craft;
pub(crate) mod local;
pub(super) mod peer;
mod pointer;
mod swap;
use super::*;
use winit::{event::MouseButton::*, keyboard::KeyCode::*};

pub(super) fn panel() -> Panel {
    panel_with(|_| {})
}

// Edit the fixture before the immutable simulation catalog is constructed.
// Changing a UI label or flag later cannot change the gameplay rules.
fn panel_with(configure: impl FnOnce(&mut [Entry])) -> Panel {
    let source = r#"{
        "schema":1, "font_sha256":"test",
        "hands":{"page":2,"size":[5,3]}, "nearby":{"page":8,"size":[8,3]},
        "catalog":[
            {"name":"Box","icon":"milk","definition":{"id":21,"size":[1,2]}},
            {"name":"Bottle","icon":"water","definition":{"id":22,"size":[1,1]}},
            {"name":"Bag","icon":"pack","definition":{"id":23,"size":[2,2],"storage":{"page":3,"size":[7,4]}}}
        ],
        "items":[
           {"id":1,"kind":21,"place":{"page":2,"cell":[0,0],"turn":1}},
           {"id":2,"kind":22,"place":{"page":2,"cell":[3,0]}},
           {"id":3,"kind":23}
        ]
    }"#;
    let mut profile = serde_json::from_str::<Profile>(source).unwrap();
    configure(&mut profile.catalog);
    let (state, catalog) = profile.build().unwrap();
    let mut p = Panel::new(state, catalog);
    p.layout = Layout::new([3440, 1440], 1., &p.state);
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(1), true);
    p
}

impl Panel {
    pub(crate) fn test_tick(&mut self) {
        self.commit_item_input(
            1,
            true,
            &native_engine::Player::spawn([0.; 3]),
            Default::default(),
        );
    }
}

fn down(p: &mut Panel, x: f32, y: f32) {
    p.cursor = Some([x, y]);
    p.mouse(Left, true);
}
fn click(p: &mut Panel, x: f32, y: f32) {
    click_before_tick(p, x, y);
    p.test_tick();
}
fn click_before_tick(p: &mut Panel, x: f32, y: f32) {
    down(p, x, y);
    p.mouse(Left, false);
}
fn right_click(p: &mut Panel) {
    p.mouse(Right, true);
    p.mouse(Right, false);
    p.test_tick();
}

#[test]
fn vanished_item_cannot_receive_a_late_rotation_drop_or_card_click() {
    let mut p = panel();
    let before = p.state.clone();
    let gone = ItemId::MAX;
    let pos = [465., 175.];
    p.drag = Some(Drag {
        id: gone,
        origin: Place {
            page: 2,
            cell: [0, 0],
            turn: 0,
        },
        revision: p.state.revision(),
        turn: 0,
        initial_grab: [0.; 2],
        grab: [0.; 2],
    });
    p.key(KeyR, None, false);
    assert!(p.drag.is_none());
    assert!(p.sounds.events.is_empty());
    p.context = Some((gone, pos));
    assert_eq!(p.actions(gone), [None; 3]);
    assert!(!p.selection_card(gone, pos).panel.contains(pos));
    p.card_click(gone, pos, pos);
    assert!(p.context.is_none());
    p.apply(p.state.revision(), p.quick_transfer(gone));
    p.test_tick();
    assert_eq!(before, p.state);
    assert!(p.sounds.events.is_empty());
}

#[test]
fn two_completed_clicks_move_an_item_once() {
    let mut p = panel();
    let before = p.state.clone();
    click(&mut p, 465., 175.);
    p.cursor = Some([515., 175.]);
    assert_eq!(p.drag.unwrap().id, 1);
    assert_eq!(p.state, before);
    let goal = Place {
        page: 2,
        cell: [1, 0],
        turn: 1,
    };
    assert_eq!(p.target(), Some((goal, Ok(Action::Move(1, goal)))));
    p.mouse(Left, true);
    assert_eq!(p.state, before);
    p.mouse(Left, false);
    p.test_tick();
    assert_eq!(p.state.item(1).unwrap().place, Some(goal));
    assert!(p.drag.is_none());
    assert_eq!(p.state.revision(), 1);
}

#[test]
fn rotate_across_pages_around_the_held_cell() {
    let mut p = panel();
    click(&mut p, 465., 175.);
    p.key(KeyR, None, false);
    p.key(KeyR, None, true);
    assert_eq!(p.drag.unwrap().grab, [0.5, 0.5]);
    click(&mut p, 565., 485.);
    assert_eq!(
        p.state.item(1).unwrap().place,
        Some(Place {
            page: 3,
            cell: [2, 1],
            turn: 2
        })
    );
    assert_eq!(p.state.items().len(), 3);
}

#[test]
fn invalid_cancel_and_close_never_move_or_duplicate() {
    let mut p = panel();
    let before = p.state.clone();
    click(&mut p, 465., 175.);
    click(&mut p, 565., 175.);
    assert_eq!(p.notice, Some("Space occupied"));
    assert_eq!(p.drag.unwrap().id, 1);
    assert_eq!(p.sounds.events.len(), 1);
    click(&mut p, 465., 175.);
    assert!(p.drag.is_none());
    assert_eq!(p.sounds.events.len(), 2);
    click(&mut p, 20., 488.);
    click(&mut p, 465., 175.);
    p.key(Escape, None, false);
    assert!(p.drag.is_none());
    assert_eq!(p.mode, Mode::Inventory);
    click(&mut p, 465., 175.);
    p.key(Tab, None, false);
    assert_eq!(p.mode, Mode::Closed);
    assert_eq!(p.state, before);
}

#[test]
fn header_takes_off_in_one_left_click_and_garment_can_be_worn_again() {
    let mut p = panel();
    let before = p.layout.sections.len();
    down(&mut p, 520., 358.);
    assert!(p.context.is_none());
    assert_eq!(p.layout.sections.len(), before);
    p.mouse(Left, false);
    p.test_tick();
    assert_eq!(p.layout.sections.len(), before - 1);
    assert_eq!(p.actions(3)[0], Some(details::CardAction::Wear));
    let r = p.layout.item(p.state.item(3).unwrap(), &p.catalog).unwrap();
    p.cursor = Some([r.x + 2., r.y + 2.]);
    right_click(&mut p);
    let wear = details::Card::new(&p.layout, p.context.unwrap().1, [2, 2]).buttons[0];
    click(&mut p, wear.x + 5., wear.y + 5.);
    assert_eq!(p.layout.sections.len(), before);
    assert_eq!(p.state.item(3).unwrap().place, None);
}

#[test]
fn tab_and_enter_are_distinct_and_chat_does_not_invoke_game_keys() {
    let mut p = panel();
    p.set_mode(Mode::Closed);
    for key in [KeyJ, KeyK, KeyL, KeyC] {
        assert!(!p.open_key(key));
        assert_eq!(p.mode, Mode::Closed);
    }
    assert!(p.open_key(Enter));
    assert_eq!(p.mode, Mode::Chat);
    p.set_mode(Mode::Closed);
    assert!(p.open_key(Tab));
    assert_eq!(p.mode, Mode::Inventory);
    p.key(Enter, None, false);
    p.test_tick();
    for channel in [1, 2, 0] {
        click(&mut p, 50., 230.);
        assert_eq!(p.chat.channel, channel);
    }
    p.key(KeyR, Some("Привет!"), false);
    p.key(Backspace, None, false);
    p.key(Tab, Some("\t"), false);
    p.key(Enter, Some("\r"), true);
    p.test_tick();
    assert_eq!(p.chat.text, "Привет");
    click(&mut p, 625., 230.);
    assert_eq!(p.chat.history.back().unwrap(), "[World] Привет");
    assert_eq!(p.mode, Mode::Closed);
    p.set_mode(Mode::Chat);
    p.chat.append(" /I 22 ");
    p.key(Enter, None, false);
    p.test_tick();
    assert_eq!(p.state.items().len(), 4);
    assert_eq!(p.state.item(4).unwrap().kind, 22);
    p.set_mode(Mode::Chat);
    p.key(ArrowUp, None, false);
    assert_eq!(p.chat.text, "/I 22");
    p.key(Escape, None, false);
    assert_eq!(p.state.revision(), 1);
    for bad in [
        "/i", "/i -1", "/i 0", "/i 65536", "/i 22 0", "/i 99", "@give 22", "@foo 21",
    ] {
        p.set_mode(Mode::Chat);
        p.chat.append(bad);
        p.submit();
        p.test_tick();
    }
    assert_eq!(p.state.revision(), 1);
    assert_eq!(p.chat.history.len(), 5);
}

#[test]
fn chat_caret_blinks_only_while_open_and_resets_on_input() {
    let mut p = panel();
    p.set_mode(Mode::Chat);
    let start = Instant::now();
    for (ms, visible, redraw) in [
        (0, true, true),
        (499, true, false),
        (500, false, true),
        (999, false, false),
        (1000, true, true),
        (2500, false, true),
    ] {
        p.dirty = false;
        p.update_deadlines(start + Duration::from_millis(ms));
        assert_eq!((p.chat.caret_visible, p.dirty), (visible, redraw));
    }
    p.key(KeyA, Some("а"), false);
    p.update_deadlines(start + Duration::from_millis(2550));
    assert!(p.chat.caret_visible);
    p.key(Escape, None, false);
    p.dirty = false;
    p.update_deadlines(start + Duration::from_millis(3100));
    assert!(!p.dirty);
    p.set_mode(Mode::Chat);
    p.update_deadlines(start + Duration::from_millis(3150));
    assert!(p.chat.caret_visible);
}

#[test]
fn chat_auto_wear_updates_geometry_before_reopening() {
    let mut p = panel_with(|entries| entries[2].details.usable = true);
    p.apply(0, Action::Remove(3));
    p.test_tick();
    p.set_mode(Mode::Chat);
    p.chat.append("/i 23 2");
    p.submit();
    p.test_tick();
    assert_eq!(p.layout.sections[1].owner, Some(4));
    assert!(p.state.item(5).unwrap().place.is_some());
    assert_eq!(p.selected(), Some(5));
    assert_eq!(p.chat.history.back().unwrap(), "Received Bag [23] x2");
}

#[test]
fn columns_and_clipped_routing_match_the_visible_slots() {
    let mut p = panel();
    assert_eq!(p.layout.sections[2].body.x, 1935.);
    assert_eq!(p.layout.sections[0].body.y, 150.);
    assert_eq!(p.layout.sections[1].body.y, 410.);
    p.layout = Layout::new([1024, 600], 1., &p.state);
    assert!(!p.layout.split);
    assert!(p.layout.wheel([501., 175.], -100.));
    click(&mut p, 465., 79.);
    assert!(p.drag.is_none());
    click(&mut p, 465., 92.);
    assert_eq!(p.drag.unwrap().id, 1);
    p.stop_drag();
    assert!(p.layout.wheel([501., 175.], -4950.));
    let nearby = p.layout.sections[2].body;
    assert!(p.layout.visible(nearby));
}

#[test]
fn sliding_bar_and_page_reverse_in_place_and_hit_the_translated_cell() {
    let mut p = panel();
    p.motion = motion::Motion::default();
    let start = Instant::now();
    p.motion.restart_clock(start);
    let step = Duration::from_millis(25);
    p.motion.advance(start + step, true);
    assert_eq!(p.motion.bar, 0.5);
    assert_eq!(p.motion.pages[0], 0.5);
    assert_eq!(p.motion.button(0, &p.layout).y, -710.);
    click(&mut p, 465., 175.);
    assert!(p.drag.is_none());
    click(&mut p, 465., 895.);
    assert!(p.drag.is_some());
    p.motion.advance(start + step * 4, true);
    click(&mut p, 900., 31.);
    assert_eq!(p.motion.selected, 1);
    assert!(p.drag.is_none());
    p.motion.restart_clock(start);
    p.motion.advance(start + step, true);
    assert_eq!(p.motion.bar, 1.);
    assert_eq!(p.motion.pages, [0.5, 0.5, 0., 0.]);
    click(&mut p, 181., 31.);
    p.motion.restart_clock(start);
    p.motion.advance(start + step, true);
    assert_eq!(p.motion.pages, [0.75, 0.25, 0., 0.]);
    p.key(Tab, None, false);
    p.motion.restart_clock(start);
    p.motion.advance(start + step * 5, false);
    assert!(!p.motion.visible());
}

#[test]
fn animation_finishes_and_becomes_idle_at_multiple_frame_rates() {
    for fps in [15, 30, 60, 144, 240] {
        let start = Instant::now();
        let mut m = motion::Motion::default();
        m.restart_clock(start);
        for n in 1..=fps {
            m.advance(start + Duration::from_secs_f32(n as f32 / fps as f32), true);
        }
        assert_eq!(m.bar, 1.);
        assert_eq!(m.pages[0], 1.);
        assert!(!m.advance(start + Duration::from_secs(2), true));
    }
}

#[test]
fn clothing_drag_uses_the_source_on_second_click() {
    for nearby in [false, true] {
        let mut p = panel();
        p.cursor = Some([520., 358.]);
        right_click(&mut p);
        assert!(p.context.is_none());
        assert_eq!(p.state.revision(), 0);
        p.mouse(Left, true);
        p.mouse(Left, false);
        p.test_tick();
        if nearby {
            p.apply(p.state.revision(), Action::Transfer(3, 8));
            p.test_tick();
        }
        let rev = p.state.revision();
        let r = p.layout.item(p.state.item(3).unwrap(), &p.catalog).unwrap();
        click(&mut p, r.x + 6., r.y + 6.);
        p.cursor = Some([210., 404.]);
        assert_eq!(p.state.revision(), rev);
        p.mouse(Left, true);
        assert_eq!(p.state.revision(), rev);
        p.mouse(Left, false);
        p.test_tick();
        assert_eq!(p.state.revision(), rev + 1);
        assert!(p.state.item(3).unwrap().place.is_none());
        assert!(p.drag.is_none());
    }
}

#[test]
fn unusable_inventory_item_on_portrait_is_not_dropped() {
    let mut p = panel();
    let before = p.state.clone();
    click(&mut p, 465., 175.);
    click(&mut p, 201., 402.);
    assert_eq!(p.state, before);
    assert!(p.drag.is_none());
}

#[test]
fn slider_release_stops_rotation_and_never_mutates_items() {
    let mut p = panel();
    let b = p.layout.slider();
    down(&mut p, b.x + 0.5 * b.width, b.y + 10.);
    assert!(p.rotating);
    assert!((p.turntable - 0.5).abs() < 0.001);
    p.mouse(Left, false);
    p.test_tick();
    assert!(!p.rotating);
    assert_eq!(p.state.revision(), 0);
    assert_eq!(
        p.layout.slots(),
        [
            layout::rect(20., 1270., 250., 150.),
            layout::rect(280., 1270., 150., 150.)
        ]
    );
}

#[test]
fn tooltip_tracks_item_identity_and_wakes_the_idle_ui_once() {
    let mut p = panel();
    let t = Instant::now();
    p.cursor = Some([458., 172.]);
    p.update_hint(t);
    assert_eq!(p.item_hint.unwrap().0, 1);
    p.cursor = Some([520., 171.]); // the other cell of the same item
    p.dirty = true;
    p.update_hint(t + Duration::from_millis(500));
    assert!(!p.hint_visible);
    p.dirty = false;
    p.update_hint(t + Duration::from_millis(501));
    assert!(p.hint_visible && p.dirty);
    p.dirty = false;
    p.update_hint(t + Duration::from_secs(1));
    assert!(!p.dirty);
    p.cursor = Some([600., 171.]);
    p.dirty = true;
    p.update_hint(t + Duration::from_secs(1));
    assert_eq!(p.item_hint.unwrap().0, 2);
    assert!(!p.hint_visible);
    p.mouse(Left, true);
    p.mouse(Left, false);
    p.test_tick();
    p.update_hint(t + Duration::from_secs(2));
    assert!(p.item_hint.is_none() && !p.hint_visible);
}
#[test]
fn no_hint_on_worn_header_but_a_loose_garment_is_an_item() {
    let mut p = panel();
    let t = Instant::now();
    p.cursor = Some([500., 360.]);
    p.update_hint(t);
    p.update_hint(t + Duration::from_secs(1));
    assert!(p.item_hint.is_none());
    click(&mut p, 500., 360.);
    let r = p.layout.item(p.state.item(3).unwrap(), &p.catalog).unwrap();
    p.cursor = Some([r.x + 10., r.y + 10.]);
    p.update_hint(t);
    p.update_hint(t + Duration::from_secs(1));
    assert!(p.hint_visible);
    right_click(&mut p);
    p.update_hint(t + Duration::from_secs(2));
    assert!(!p.hint_visible);
    p.set_mode(Mode::Closed);
    assert!(p.item_hint.is_none());
}

#[test]
fn nearby_grows_for_a_full_garment_and_shrinks_on_reopen() {
    let mut p = panel();
    let mut items = p.state.items().to_vec();
    for x in 0..8 {
        for y in 0..3 {
            items.push(Item {
                quality: 100,
                water: Default::default(),
                fill_percent: 100,
                id: 10 + x * 3 + y,
                kind: 22,
                place: Some(Place {
                    page: 8,
                    cell: [x, y],
                    turn: 0,
                }),
            });
        }
    }
    items.push(Item {
        quality: 100,
        water: Default::default(),
        fill_percent: 100,
        id: 40,
        kind: 21,
        place: Some(Place {
            page: 3,
            cell: [0, 0],
            turn: 0,
        }),
    });
    p.actor.inventory.fixture_mut().state = Inventory::new(
        p.state.hands(),
        Grid {
            page: 8,
            size: [8, 16],
        },
        p.catalog.values().map(|e| e.definition),
        items,
    )
    .unwrap();
    p.layout.rebuild(&p.actor.state);
    let rows = |p: &Panel| p.layout.sections.last().unwrap().grid.size[1];
    assert_eq!(rows(&p), 6);
    click(&mut p, 500., 360.);
    assert!(p.notice.is_none());
    assert_eq!(rows(&p), 8);
    assert_eq!(p.state.item(40).unwrap().place.unwrap().cell, [0, 3]);
    p.apply(p.state.revision(), Action::Transfer(40, 2));
    p.test_tick();
    assert!(p.notice.is_none());
    assert_eq!(rows(&p), 8);
    p.set_mode(Mode::Closed);
    p.set_mode(Mode::Inventory);
    assert_eq!(rows(&p), 6);
}

#[test]
fn empty_ground_has_three_rows_and_rotated_drop_uses_its_actual_height() {
    let mut p = panel();
    p.actor.inventory.fixture_mut().state = Inventory::new(
        p.state.hands(),
        Grid {
            page: 8,
            size: [8, 16],
        },
        p.catalog.values().map(|e| e.definition),
        p.state.items().to_vec(),
    )
    .unwrap();
    p.layout.rebuild(&p.actor.state);
    let rows = |p: &Panel| p.layout.sections.last().unwrap().grid.size[1];
    assert_eq!(rows(&p), 3);
    p.apply(
        0,
        Action::Move(
            1,
            Place {
                page: 8,
                cell: [0, 0],
                turn: 1,
            },
        ),
    );
    p.test_tick();
    assert_eq!(rows(&p), 4);
    p.apply(1, Action::Transfer(1, 2));
    p.test_tick();
    assert_eq!(rows(&p), 4);
    p.set_mode(Mode::Closed);
    p.set_mode(Mode::Inventory);
    assert_eq!(rows(&p), 3);
}

#[test]
fn ctrl_click_drops_and_takes_the_same_instance_without_dragging() {
    let mut p = panel();
    p.control = true;
    for page in [8, 2] {
        let r = p.layout.item(p.state.item(2).unwrap(), &p.catalog).unwrap();
        click(&mut p, r.x + 10., r.y + 10.);
        assert!(p.drag.is_none());
        assert_eq!(p.state.item(2).unwrap().place.unwrap().page, page);
        assert!(!p.hands_busy());
        assert_eq!(p.state.items().len(), 3);
    }
    click(&mut p, 500., 360.);
    for _ in 0..2 {
        let r = p.layout.item(p.state.item(3).unwrap(), &p.catalog).unwrap();
        click(&mut p, r.x + 10., r.y + 10.);
    }
    assert!(p.state.item(3).unwrap().place.is_none());
    assert_eq!(p.state.worn().count(), 1);
}

#[test]
fn card_binds_by_identity_clears_on_drop_and_ignores_chat() {
    let mut p = panel_with(|entries| entries[1].details.usable = true);
    p.cursor = Some([612., 175.]);
    right_click(&mut p);
    assert_eq!(p.context.unwrap().0, 2);
    p.key(Digit3, None, false);
    p.test_tick();
    assert_eq!(p.quick().key(2), Some("3"));
    assert!(p.context.is_none());
    assert_eq!(p.mode, Mode::Inventory);
    p.key(Digit3, None, true);
    p.test_tick();
    assert_eq!(p.quick().key(2), Some("3"));
    right_click(&mut p);
    p.key(Digit0, None, false);
    p.test_tick();
    assert_eq!(p.quick().key(2), Some("0"));
    assert!(p.context.is_none());
    p.key(Digit0, None, false);
    p.test_tick();
    assert_eq!(p.quick().key(2), None);
    right_click(&mut p);
    p.key(Digit4, None, false);
    p.test_tick();
    assert!(p.context.is_none());
    right_click(&mut p);
    let primary = details::Card::new(&p.layout, p.cursor.unwrap(), [1, 1]).buttons[0];
    click(&mut p, primary.x + 5., primary.y + 5.);
    assert_eq!(p.actions(2)[0], Some(details::CardAction::Dequip));
    p.apply(
        p.state.revision(),
        Action::Move(
            2,
            Place {
                page: 3,
                cell: [1, 1],
                turn: 1,
            },
        ),
    );
    p.test_tick();
    assert_eq!(p.quick().key(2), Some("4"));
    p.set_mode(Mode::Chat);
    p.key(Digit4, Some("4"), false);
    p.test_tick();
    assert_eq!(p.chat.text, "4");
    assert_eq!(p.quick().key(2), Some("4"));
    p.apply(p.state.revision(), Action::Remove(3));
    p.test_tick();
    assert_eq!(p.quick().key(2), None);
    assert!(!p.bindable(2));
    assert_eq!(p.actions(2), [Some(details::CardAction::Take), None, None]);
}

#[test]
fn card_is_clamped_and_action_buttons_do_not_overlap_the_text() {
    let mut p = panel();
    for size in [[1280, 720], [3440, 1440], [930, 620]] {
        p.layout = Layout::new(size, 1., &p.state);
        for at in [[0., 0.], p.layout.size] {
            for shape in [[1, 1], [2, 1], [1, 2]] {
                let b = details::Card::new(&p.layout, at, shape);
                for r in [b.panel, b.preview, b.info, b.buttons[0], b.buttons[1]] {
                    assert!(
                        r.x >= 0.
                            && r.y >= 0.
                            && r.x + r.width <= p.layout.size[0] + 0.01
                            && r.y + r.height <= p.layout.size[1] + 0.01
                    );
                }
                assert!(
                    b.buttons[0].x >= b.info.x + b.info.width
                        || b.buttons[0].y >= b.info.y + b.info.height
                );
            }
        }
    }
}

#[test]
fn fill_message_expires_without_stowing_or_restarting_on_inventory_changes() {
    let mut p = panel_with(|items| {
        items[1].details.usable = true;
    });
    p.catalog.get_mut(&22).unwrap().details.fill_label = Some("Fuel".into());
    p.set_mode(Mode::Closed);
    let now = Instant::now();
    p.actor.inventory.fixture_select(Some(2));
    p.commit_selection(now);
    assert_eq!(p.message.as_ref().unwrap().text, "Fuel: 100%");
    p.apply(p.state.revision(), Action::Give(21));
    p.test_tick();
    p.commit_selection(now + Duration::from_secs(1));
    p.dirty = false;
    p.update_deadlines(now + Duration::from_millis(1999));
    assert!(
        p.message
            .as_ref()
            .is_some_and(|m| m.scope == MessageScope::Equipment)
            && !p.dirty
    );
    p.update_deadlines(now + Duration::from_secs(2));
    assert!(p.message.is_none() && p.dirty);
    assert_eq!(p.held(), Some(2));
    p.commit_selection(now + Duration::from_secs(3));
    assert!(p.message.is_none());
}

#[test]
fn each_fill_item_gets_its_own_message_and_switching_cancels_the_old_one() {
    let mut p = panel_with(|items| {
        items[1].details.usable = true;
        items[0].details.usable = true;
    });
    p.catalog.get_mut(&21).unwrap().details.fill_label = Some("Water".into());
    let now = Instant::now();
    for id in [Some(1), Some(2), Some(1), None] {
        p.actor.inventory.fixture_select(id);
        p.commit_selection(now);
        assert_eq!(
            p.message
                .as_ref()
                .is_some_and(|m| m.scope == MessageScope::Equipment),
            id == Some(1)
        );
    }
}

#[test]
fn replacing_a_fill_message_with_a_warning_leaves_no_stale_timer() {
    let mut p = panel();
    p.catalog.get_mut(&22).unwrap().details.fill_label = Some("Fuel".into());
    let now = Instant::now();
    p.actor.inventory.fixture_select(Some(2));
    p.commit_selection(now);
    p.missing_space(now + Duration::from_secs(1));
    p.actor.inventory.fixture_select(None);
    p.commit_selection(now + Duration::from_secs(2));
    p.update_deadlines(now + Duration::from_secs(2));
    assert_eq!(p.message.as_ref().unwrap().text, "Missing Space");
    p.update_deadlines(now + Duration::from_secs(3));
    assert!(p.message.is_none());
}

#[test]
fn full_event_is_bottom_center_for_two_seconds_and_survives_close() {
    let mut p = panel();
    for _ in 0..50 {
        p.apply(p.state.revision(), Action::Give(22));
        p.test_tick();
    }
    let end = p.message.as_ref().unwrap().until;
    assert!(p.notice.is_none());
    p.set_mode(Mode::Closed);
    let b = p.layout.message();
    assert_eq!([b.x, b.y, b.width, b.height], [1520., 1310., 400., 50.]);
    let now = Instant::now();
    p.missing_space(now);
    assert!(p.message.as_ref().unwrap().until >= end);
    p.dirty = false;
    p.update_deadlines(now + Duration::from_millis(1999));
    assert!(
        p.message
            .as_ref()
            .is_some_and(|m| m.scope == MessageScope::Inventory)
            && !p.dirty
    );
    p.update_deadlines(now + Duration::from_secs(2));
    assert!(p.message.is_none() && p.dirty);
}

#[test]
fn card_and_backdrop_both_intercept_tabs_until_dismissed() {
    let mut p = panel();
    p.layout = Layout::new([1280, 720], 1., &p.state);
    p.cursor = Some([612., 175.]);
    right_click(&mut p);
    let (id, origin) = p.context.unwrap();
    let covered = [550., 35.];
    assert!(p.motion.button(1, &p.layout).contains(covered));
    assert!(p.selection_card(id, origin).panel.contains(covered));
    click(&mut p, covered[0], covered[1]);
    assert_eq!(p.context, Some((id, origin)));
    assert_eq!(p.motion.selected, 0);
    assert_eq!(p.mode, Mode::Inventory);
    // The full-screen outsideSelectionInvisibleButton dismisses the card.
    click(&mut p, 1140., 35.);
    assert_eq!(p.motion.selected, 0);
    assert!(p.context.is_none());
    click(&mut p, 1140., 35.);
    assert_eq!(p.motion.selected, 3);
}

#[test]
fn chat_quantity_with_recall_drops_overflow_without_losing_items() {
    let mut p = panel();
    p.set_mode(Mode::Chat);
    p.chat.append(" /i   22  42 ");
    click(&mut p, 625., 230.);
    assert_eq!(p.mode, Mode::Closed);
    assert_eq!(p.state.revision(), 1);
    assert_eq!(p.state.items().len(), 45);
    assert_eq!(
        p.chat.history.back().unwrap(),
        "Bottle [22]  Inventory: 40  Nearby: 2"
    );
    assert_eq!(p.layout.sections.last().unwrap().grid.size[1], 4);
    assert!(p.message.is_none());
    p.set_mode(Mode::Chat);
    p.key(ArrowUp, None, false);
    assert_eq!(p.chat.text, "/i   22  42");
    p.key(Enter, None, false);
    p.test_tick();
    assert_eq!(p.state.items().len(), 87);
    assert_eq!(p.layout.sections.last().unwrap().grid.size[1], 9);
    p.set_mode(Mode::Chat);
    p.chat.append("/i 22 65535");
    let before = p.state.clone();
    p.key(Enter, None, false);
    p.test_tick();
    assert_eq!(p.state, before);
    assert!(
        p.message
            .as_ref()
            .is_some_and(|m| m.scope == MessageScope::Inventory)
    );
    p.set_mode(Mode::Chat);
    p.chat.append("/i 22");
    p.key(NumpadEnter, None, false);
    assert_eq!(p.state.items().len(), 87);
    p.test_tick();
    assert_eq!(
        p.chat.history.back().unwrap(),
        "Bottle [22]  Inventory: 0  Nearby: 1"
    );
    assert_eq!(p.state.items().len(), 88);
    assert!(p.message.is_none());
}

#[test]
fn item_command_accepts_only_positive_decimal_id_and_optional_quantity() {
    assert_eq!(item_command("/i 14"), Some((14, 1)));
    assert_eq!(item_command(" /I 14 003 "), Some((14, 3)));
    for bad in [
        "@give 14",
        "@give 14 3",
        "/item 14",
        "/i",
        "/i 0",
        "/i -1",
        "/i +14",
        "/i 65536",
        "/i 14 0",
        "/i 14 -3",
        "/i 14 +2",
        "/i 14 1.5",
        "/i 14 65536",
        "/i 14 2 3",
        "/i 14/2",
    ] {
        assert_eq!(item_command(bad), None, "{bad}");
    }
}

#[test]
fn nearby_scroll_reaches_last_grant_and_pickup_preserves_identity() {
    for size in [[1280, 720], [3440, 1440]] {
        let mut p = panel();
        p.layout = Layout::new(size, 1., &p.state);
        p.set_mode(Mode::Chat);
        p.chat.append("/i 22 500");
        p.submit();
        p.test_tick();
        assert_eq!(
            p.chat.history.back().unwrap(),
            "Bottle [22]  Inventory: 40  Nearby: 460"
        );
        assert_eq!(p.layout.sections.last().unwrap().grid.size[1], 61);
        p.set_mode(Mode::Inventory);
        p.motion
            .advance(Instant::now() + Duration::from_secs(1), true);
        let x = p.layout.sections.last().unwrap().body.x + 1.;
        assert!(p.layout.wheel([x, 175.], -1000. * p.layout.cell));
        let last = p.state.item(503).unwrap();
        let r = p.layout.item(last, &p.catalog).unwrap();
        assert!(p.layout.visible(r));
        p.control = true;
        click(&mut p, r.x + 10., r.y + 10.);
        assert!(
            p.message
                .as_ref()
                .is_some_and(|m| m.scope == MessageScope::Inventory)
        );
        assert_eq!(p.state.item(503), Some(last));
        p.apply(p.state.revision(), Action::Transfer(2, 8));
        p.test_tick();
        p.apply(p.state.revision(), Action::Transfer(503, 2));
        p.test_tick();
        assert_eq!(p.state.item(503).unwrap().place.unwrap().page, 2);
        assert_eq!(p.state.items().len(), 503);
    }
}
#[test]
fn unavailable_quickslot_does_not_close_the_card() {
    let mut p = panel();
    p.cursor = Some([612., 175.]);
    right_click(&mut p);
    p.key(Digit3, None, false);
    p.test_tick();
    assert_eq!(p.context.unwrap().0, 2);
    assert_eq!(p.quick().key(2), None);
}

#[test]
fn scroll_thumb_only_appears_for_overflow_and_tracks_drag_wheel_and_release() {
    for size in [[3440, 1440], [1280, 720], [930, 620]] {
        let mut p = panel();
        p.layout = Layout::new(size, 1., &p.state);
        let col = usize::from(p.layout.split);
        if p.layout.split {
            assert!(p.layout.scrollbar(col).is_none());
        }
        p.actor
            .inventory
            .fixture_mut()
            .state
            .give_or_drop(0, 22, 500)
            .unwrap();
        p.layout.rebuild(&p.actor.state);
        let bar = p.layout.scrollbar(col).unwrap();
        assert_eq!(bar.thumb.y, bar.track.y);
        assert!(bar.thumb.height < bar.track.height);
        assert!(
            p.layout.sections.last().unwrap().body.x + p.layout.sections.last().unwrap().body.width
                <= bar.track.x
        );
        let x = bar.thumb.x + 5.;
        down(&mut p, x, bar.thumb.y + 3.);
        assert!(p.scrolling.is_some());
        assert_eq!(p.layout.scroll[col], 0.);
        p.cursor = Some([x - 50., bar.track.y + bar.track.height]);
        p.move_slider();
        assert_eq!(p.layout.scroll[col], p.layout.limit[col]);
        if p.layout.split {
            assert_eq!(p.layout.scroll[0], 0.);
        }
        p.mouse(Left, false);
        p.test_tick();
        assert!(p.scrolling.is_none());
        p.cursor = Some([x, bar.track.y]);
        p.move_slider();
        assert_eq!(p.layout.scroll[col], p.layout.limit[col]);
        assert!(p.layout.wheel(
            [
                bar.track.x + 0.5 * bar.track.width,
                bar.track.y + 0.5 * bar.track.height
            ],
            p.layout.cell
        ));
        assert!((p.layout.scroll[col] - (p.layout.limit[col] - p.layout.cell)).abs() < 0.01);
        // At the bottom the handle no longer covers the upper corner.
        down(&mut p, x, bar.track.y + 1.);
        assert!(p.scrolling.is_none());
        assert_eq!(p.layout.scroll[col], p.layout.limit[col] - p.layout.cell);
        p.mouse(Left, false);
        down(
            &mut p,
            bar.track.x + bar.track.width * 0.5,
            bar.track.y + 11.,
        );
        assert_eq!(p.layout.scroll[col], 0.);
        p.select(1);
        assert!(p.scrolling.is_none());
        assert!(!p.rotating);
        assert_eq!(p.state.revision(), 1);
    }
}

#[test]
fn chat_counts_existing_items_towards_the_session_cap() {
    let mut p = panel();
    for (command, count, revision) in [
        ("/i 22 16382", 3, 0),
        ("/i 22 16381", 16_384, 1),
        ("/i 22", 16_384, 1),
    ] {
        p.set_mode(Mode::Chat);
        p.chat.append(command);
        p.key(Enter, None, false);
        p.test_tick();
        assert_eq!(p.state.items().len(), count);
        assert_eq!(p.state.revision(), revision);
        assert_eq!(
            p.message
                .as_ref()
                .is_some_and(|m| m.scope == MessageScope::Inventory),
            command != "/i 22 16381"
        );
    }
    assert_eq!(p.state.worn().count(), 1);
    assert_eq!(p.state.item(16_384).unwrap().place.unwrap().page, 8);
}

#[test]
fn scrolling_and_placement_reach_ground_rows_past_u16() {
    let mut p = panel();
    let entry = p.catalog.get_mut(&21).unwrap();
    entry.definition.size = [1, 8];
    let mut inv = Inventory::new(
        Grid {
            page: 2,
            size: [1, 1],
        },
        Grid {
            page: 8,
            size: [1, 3],
        },
        [entry.definition],
        Vec::new(),
    )
    .unwrap()
    .with_growing_nearby();
    inv.give_or_drop(0, 21, 16_384).unwrap();
    p.actor.inventory.fixture_mut().state = inv;
    for size in [[1280, 720], [3440, 1440]] {
        p.layout = Layout::new(size, 1., &p.state);
        let col = usize::from(p.layout.split);
        let bar = p.layout.scrollbar(col).unwrap();
        p.layout
            .drag_scroll(col, bar.track.y + bar.track.height, 0.);
        let last = p.state.item(16_384).unwrap();
        let r = p.layout.item(last, &p.catalog).unwrap();
        assert!(p.layout.visible(r));
        let cursor = [r.x + 24., r.y + 24.];
        assert_eq!(
            p.layout.placement(cursor, [1, 8], [0.5, 0.5], 0),
            last.place
        );
        p.cursor = Some(cursor);
        assert_eq!(p.hover(), Some(last.id));
    }
}

#[test]
fn shortcuts_resolve_instances_and_quality_survives_moves() {
    let mut p = panel_with(|items| {
        items[1].details.usable = true;
    });
    let e = p.catalog.get_mut(&22).unwrap();
    e.details.show_quality = Some(true);
    assert!(p.actor.inventory.bind_slot(0, Some(2)));
    p.set_mode(Mode::Closed);
    assert!(p.select_key(Digit3));
    p.test_tick();
    assert_eq!(p.selected(), Some(2));
    assert!(p.actor.inventory.bind_slot(7, Some(2)));
    assert_eq!(p.quick().key(2), Some("0"));
    assert_eq!(p.quick().bindings().collect::<Vec<_>>(), [("0", 2)]);
    p.select_key(Digit0);
    p.test_tick();
    assert!(p.selected().is_none());
    p.select_key(Digit0);
    p.test_tick();
    let at = Place {
        page: 3,
        cell: [0, 0],
        turn: 0,
    };
    p.apply(0, Action::Move(2, at));
    p.test_tick();
    assert_eq!(p.selected(), Some(2));
    let item = p.state.item(2).unwrap();
    assert_eq!(p.catalog[&22].quality(item), Some(100));
    p.catalog.get_mut(&22).unwrap().details.show_quality = Some(false);
    assert_eq!(p.catalog[&22].quality(item), None);
    p.apply(1, p.quick_transfer(2));
    p.test_tick();
    assert!(p.selected().is_none());
    assert!(p.quick().bindings().next().is_none());
}

fn weapon_panel() -> Panel {
    use native_engine::inventory::Slot;
    panel_with(|catalog| {
        for (i, slot) in [Slot::Primary, Slot::Secondary].into_iter().enumerate() {
            catalog[i].definition.slot = slot;
            catalog[i].details.usable = true;
        }
    })
}

fn ctrl_click(p: &mut Panel, id: ItemId) {
    p.control = true;
    let item = p.state.item(id).unwrap();
    let r = p.layout.item(item, &p.catalog).unwrap();
    click(p, r.x + r.width * 0.5, r.y + r.height * 0.5);
    assert!(p.drag.is_none());
    assert_eq!(p.mode, Mode::Inventory);
}

#[test]
fn ctrl_pickup_draws_the_exact_weapon_in_either_slot_and_drop_releases_it() {
    for (id, slot) in [(1, 0), (2, 1)] {
        let mut p = weapon_panel();
        ctrl_click(&mut p, id);
        let dropped = p.state.item(id).unwrap();
        assert_eq!(dropped.place.unwrap().page, 8);
        p.apply(0, p.quick_transfer(id)); // stale pickup
        p.test_tick();
        assert!(!p.hands_busy());
        ctrl_click(&mut p, id);
        assert_eq!(p.state.weapon(slot).unwrap().id, id);
        assert_eq!(p.selected(), Some(id));
        assert!(p.hands_busy());
        p.actor.inventory.fixture_hand(Some(id));
        ctrl_click(&mut p, id);
        assert_eq!(p.selected(), None);
        assert!(p.hands_busy()); // still animating the release
        p.actor.inventory.fixture_hand(None);
        assert!(!p.hands_busy());
        assert_eq!(p.state.item(id).unwrap().place.unwrap().page, 8);
        assert_eq!(p.state.items().len(), 3);
    }
}

#[test]
fn pickup_preserves_busy_hands_and_never_draws_a_weapon_from_storage() {
    let mut p = weapon_panel();
    for id in [1, 2, 1, 2] {
        ctrl_click(&mut p, id);
    }
    assert_eq!(p.state.weapon(0).unwrap().id, 1);
    assert_eq!(p.state.weapon(1).unwrap().id, 2);
    assert_eq!(p.selected(), Some(1));
    p.select_key(Digit1);
    p.test_tick();
    p.apply(p.state.revision(), Action::Give(21));
    p.test_tick();
    let extra = p.state.items().last().unwrap().id;
    ctrl_click(&mut p, extra);
    ctrl_click(&mut p, extra);
    assert_eq!(p.state.item(extra).unwrap().place.unwrap().page, 2);
    assert!(!p.hands_busy());
}

#[test]
fn weapon_slot_uses_move_validation_and_two_click_controls() {
    let mut p = weapon_panel();
    let click = |p: &mut Panel, b: Rect| {
        p.cursor = Some([b.x + b.width * 0.5, b.y + b.height * 0.5]);
        p.mouse(Left, true);
        p.mouse(Left, false);
        p.test_tick();
    };
    let [a, b] = p.layout.slots();
    let origin = p.layout.item(p.state.item(1).unwrap(), &p.catalog).unwrap();
    click(&mut p, origin);
    click(&mut p, b);
    assert_eq!(p.state.revision(), 0);
    // An incompatible slot leaves the weapon on the cursor. The next
    // click can place it directly into the compatible slot.
    assert_eq!(p.drag.unwrap().id, 1);
    assert_eq!(p.sounds.events.len(), 1);
    click(&mut p, a);
    assert!(p.drag.is_none());
    assert_eq!(p.sounds.events.len(), 2);
    assert_eq!(p.quick().key(1), Some("1"));
    assert_eq!(p.hotkey_hint(1), Some("1"));
    assert!(!p.bindable(1));
    assert_eq!(p.selected(), Some(1));
    assert_eq!(p.mode, Mode::Closed);
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(2), true);
    click(&mut p, a);
    click(&mut p, origin);
    assert_eq!(p.quick().key(1), None);
    assert_eq!(p.selected(), None);
}

#[test]
fn world_and_ctrl_pickup_preserve_condition_and_only_draw_usable_items() {
    for nearby in [false, true] {
        for usable in [false, true] {
            let mut p = panel_with(|entries| entries[1].details.usable = usable);
            let id = p
                .actor
                .inventory
                .fixture_mut()
                .state
                .spawn_ground(0, 22, 37, 24)
                .unwrap();
            if nearby {
                p.actor
                    .inventory
                    .fixture_mut()
                    .state
                    .refresh_nearby(|_| true)
                    .unwrap();
                p.layout.rebuild(&p.actor.state);
                ctrl_click(&mut p, id);
            } else {
                p.set_mode(Mode::Closed);
                p.commit_action(p.state.revision(), Action::Pickup(id), true);
                p.test_tick();
            }
            let item = p.state.item(id).unwrap();
            assert_eq!(item.place.unwrap().page, 2);
            assert_eq!((item.quality, item.fill_percent), (37, 24));
            assert_eq!(p.state.ground_items().count(), 0);
            assert_eq!(p.selected(), usable.then_some(id));
            assert_eq!(p.quick().key(id), None);
        }
    }
}

#[test]
fn world_pickup_respects_drawing_holding_and_stowing_another_instance() {
    for (selected, held) in [(Some(2), None), (Some(2), Some(2)), (None, Some(2))] {
        let mut p = panel_with(|entries| entries[1].details.usable = true);
        p.actor.inventory.fixture_select(selected);
        p.actor.inventory.fixture_hand(held);
        let id = p
            .actor
            .inventory
            .fixture_mut()
            .state
            .spawn_ground(0, 22, 61, 100)
            .unwrap();
        p.commit_action(p.state.revision(), Action::Pickup(id), true);
        p.test_tick();
        assert_eq!(p.state.item(id).unwrap().place.unwrap().page, 2);
        assert_eq!((p.selected(), p.held()), (selected, held));
    }
}

#[test]
fn ladder_stows_weapon_without_moving_it_and_requires_a_fresh_draw() {
    for (id, slot, key) in [(1, 0, Digit1), (2, 1, Digit2)] {
        let mut p = weapon_panel();
        ctrl_click(&mut p, id);
        ctrl_click(&mut p, id);
        p.commit_selection(Instant::now());
        assert_eq!(p.held(), Some(id));
        let revision = p.state.revision();
        let binding = p.quick().key(id).unwrap();
        p.set_climbing(true);
        assert_eq!(p.selected(), None);
        p.commit_selection(Instant::now());
        assert!(!p.hands_busy());
        assert!(p.select_key(key));
        p.test_tick();
        assert!(!p.select_key(KeyW));
        p.check_action(id);
        p.test_tick();
        assert!(!p.hands_busy());
        p.set_climbing(true);
        p.set_climbing(false);
        assert!(!p.hands_busy());
        assert_eq!(p.state.revision(), revision);
        assert_eq!(p.state.weapon(slot).unwrap().id, id);
        assert_eq!(p.quick().key(id), Some(binding));
        assert!(p.select_key(key));
        p.test_tick();
        assert_eq!(p.selected(), Some(id));
    }
}

#[test]
fn ladder_blocks_card_and_quickslot_during_a_pending_draw() {
    let mut p = panel_with(|entries| entries[1].details.usable = true);
    assert!(p.actor.inventory.bind_slot(0, Some(2)));
    assert!(p.select_key(Digit3));
    p.test_tick();
    assert_eq!(p.selected(), Some(2));
    p.set_climbing(true);
    p.set_mode(Mode::Inventory);
    p.check_action(2);
    p.test_tick();
    assert_eq!(p.mode, Mode::Closed);
    assert!(p.select_key(Digit3));
    p.test_tick();
    assert!(!p.hands_busy());
    assert_eq!(p.quick().key(2), Some("3"));
    p.set_climbing(false);
    assert!(p.select_key(Digit3));
    p.test_tick();
    assert_eq!(p.selected(), Some(2));
}

#[test]
fn ladders_allow_weapon_pickup_and_slot_binding_but_block_draw() {
    for (kind, page, key) in [(21, 0, "1"), (22, 1, "2")] {
        for climbing in [false, true] {
            for nearby in [false, true] {
                let mut p = weapon_panel();
                p.actor.inventory.fixture_mut().climbing = climbing;
                let id = p
                    .actor
                    .inventory
                    .fixture_mut()
                    .state
                    .spawn_ground(0, kind, 53, 100)
                    .unwrap();
                if nearby {
                    p.actor
                        .inventory
                        .fixture_mut()
                        .state
                        .refresh_nearby(|_| true)
                        .unwrap();
                    p.apply(p.state.revision(), p.quick_transfer(id));
                    p.test_tick();
                } else {
                    p.commit_action(p.state.revision(), Action::Pickup(id), !climbing);
                    p.test_tick();
                }
                assert_eq!(p.state.weapon(page).unwrap().id, id);
                assert_eq!(p.quick().key(id), Some(key));
                assert_eq!(p.selected(), (!climbing).then_some(id));
            }
        }
    }
}

#[test]
fn placing_a_ground_weapon_in_a_specific_slot_does_not_draw_it() {
    let mut p = weapon_panel();
    let id = p
        .actor
        .inventory
        .fixture_mut()
        .state
        .spawn_ground(0, 21, 76, 100)
        .unwrap();
    p.actor
        .inventory
        .fixture_mut()
        .state
        .refresh_nearby(|_| true)
        .unwrap();
    let target = Place {
        page: 0,
        cell: [0, 0],
        turn: 0,
    };
    p.apply(p.state.revision(), Action::Move(id, target));
    p.test_tick();
    assert_eq!(p.state.item(id).unwrap().place, Some(target));
    assert_eq!(p.quick().key(id), Some("1"));
    assert!(!p.hands_busy());
}

#[test]
fn world_pickup_wears_the_first_bag_and_keeps_the_spare_in_inventory() {
    let mut p = panel_with(|entries| entries[2].details.usable = true);
    p.apply(0, Action::Remove(3));
    p.test_tick();
    let rev = p.state.revision();
    let first = p
        .actor
        .inventory
        .fixture_mut()
        .state
        .spawn_ground(rev, 23, 38, 100)
        .unwrap();
    p.commit_action(p.state.revision(), Action::Pickup(first), true);
    p.test_tick();
    assert_eq!(p.state.item(first).unwrap().place, None);
    assert!(!p.hands_busy());
    let rev = p.state.revision();
    let spare = p
        .actor
        .inventory
        .fixture_mut()
        .state
        .spawn_ground(rev, 23, 62, 100)
        .unwrap();
    p.commit_action(p.state.revision(), Action::Pickup(spare), true);
    p.test_tick();
    assert_eq!(p.layout.sections[1].owner, Some(first));
    assert_eq!(p.state.worn().count(), 1);
    assert_eq!(p.state.item(spare).unwrap().place.unwrap().page, 2);
    assert_eq!(p.selected(), Some(spare));
}

#[test]
fn missing_space_and_stale_world_pickup_leave_the_same_instance_for_retry() {
    let mut p = panel_with(|entries| entries[1].details.usable = true);
    assert_eq!(
        p.actor
            .inventory
            .fixture_mut()
            .state
            .give_or_drop(0, 22, 40)
            .unwrap()
            .dropped,
        0
    );
    let rev = p.state.revision();
    let id = p
        .actor
        .inventory
        .fixture_mut()
        .state
        .spawn_ground(rev, 22, 37, 25)
        .unwrap();
    let full = p.state.clone();
    p.commit_action(full.revision(), Action::Pickup(id), true);
    p.test_tick();
    assert_eq!(p.state, full);
    assert!(p.notice.is_none());
    assert!(
        p.message
            .as_ref()
            .is_some_and(|m| { m.scope == MessageScope::Inventory && m.text == "Missing Space" })
    );
    assert!(!p.hands_busy());

    p.apply(p.state.revision(), Action::Transfer(2, 8));
    p.test_tick();
    let available = p.state.clone();
    p.commit_action(full.revision(), Action::Pickup(id), true);
    p.test_tick();
    assert_eq!(p.state, available);
    assert!(!p.hands_busy());
    p.commit_action(p.state.revision(), Action::Pickup(id), true);
    p.test_tick();
    let item = p.state.item(id).unwrap();
    assert_eq!((item.quality, item.fill_percent), (37, 25));
    assert_eq!(p.selected(), Some(id));
    assert_eq!(
        p.state.ground_items().map(|i| i.id).collect::<Vec<_>>(),
        [2]
    );
}

#[test]
fn chat_draws_only_the_first_usable_carried_grant_and_never_its_overflow() {
    let mut p = panel_with(|entries| entries[1].details.usable = true);
    p.set_mode(Mode::Chat);
    p.chat.append("/i 22 42");
    p.submit();
    p.test_tick();
    assert_eq!(p.selected(), Some(4));
    assert_eq!(p.state.item(4).unwrap().quality, 100);
    assert_eq!(p.state.ground_items().count(), 2);
    p.actor.inventory.fixture_select(None);
    p.set_mode(Mode::Chat);
    p.chat.append("/i 22");
    p.submit();
    p.test_tick();
    assert_eq!(p.state.ground_items().count(), 3);
    assert!(!p.hands_busy());
}

#[test]
fn chat_binds_both_weapon_slots_without_interrupting_a_hold_or_climb() {
    for climbing in [false, true] {
        let mut p = weapon_panel();
        p.actor.inventory.fixture_mut().climbing = climbing;
        for command in ["/i 22", "/i 21"] {
            p.set_mode(Mode::Chat);
            p.chat.append(command);
            p.submit();
            p.test_tick();
            assert_eq!(p.selected(), (!climbing).then_some(4));
        }
        assert_eq!(p.quick().key(4), Some("2"));
        assert_eq!(p.quick().key(5), Some("1"));
    }
}

#[test]
fn picking_up_the_last_item_keeps_nearby_height_until_reopened() {
    let mut p = weapon_panel();
    p.actor.inventory.fixture_mut().state = p.state.clone().with_growing_nearby();
    p.set_mode(Mode::Closed);
    let id = p
        .actor
        .inventory
        .fixture_mut()
        .state
        .spawn_ground(0, 22, 53, 100)
        .unwrap();
    p.actor
        .inventory
        .fixture_mut()
        .state
        .refresh_nearby(|_| true)
        .unwrap();
    p.set_mode(Mode::Inventory);
    let rows = |p: &Panel| p.layout.sections.last().unwrap().grid.size[1];
    let full = rows(&p);
    assert!(full > 3);
    p.apply(p.state.revision(), p.quick_transfer(id));
    p.test_tick();
    assert_eq!(p.state.ground_items().count(), 0);
    assert_eq!(rows(&p), full);
    p.set_mode(Mode::Closed);
    p.set_mode(Mode::Inventory);
    assert_eq!(rows(&p), 3);
}

#[test]
fn sounds_track_drag_edges_even_on_cancel_but_ignore_repeat_and_release() {
    let mut p = panel();
    click(&mut p, 465., 175.);
    p.key(KeyR, None, false);
    p.key(KeyR, None, true);
    p.key(Escape, None, false);
    p.key(Escape, None, false);
    assert_eq!(
        p.sounds.events,
        [ItemEvent {
            kind: 21,
            cue: Cue::Inventory
        }; 3]
    );
    assert_eq!(p.state.revision(), 0);
}

#[test]
fn clothing_sound_follows_actual_change_and_equip_is_not_replayed() {
    let mut p = panel_with(|items| {
        items[1].details.usable = true;
    });
    p.apply(0, Action::Remove(3));
    p.test_tick();
    assert!(p.sounds.events.is_empty());
    p.apply(p.state.revision(), Action::Wear(3));
    p.test_tick();
    p.apply(p.state.revision(), Action::Wear(3));
    p.test_tick();
    p.actor.inventory.fixture_select(Some(2));
    p.commit_selection(Instant::now());
    p.commit_selection(Instant::now());
    assert_eq!(
        p.sounds.events,
        [
            ItemEvent {
                kind: 23,
                cue: Cue::Wear
            },
            ItemEvent {
                kind: 22,
                cue: Cue::Equip
            }
        ]
    );
}

#[test]
fn explicit_and_saved_rolls_survive_failed_pickup_then_drop_and_reacquire() {
    for fixed in [Some(0), Some(100), None] {
        let mut p = panel();
        let quality = p.catalog[&22]
            .world_quality
            .spawn(fixed, &mut quality::stream(Some(14)));
        let id = p
            .actor
            .inventory
            .fixture_mut()
            .state
            .spawn_ground(0, 22, quality, 0)
            .unwrap();
        p.commit_action(0, Action::Pickup(id), true);
        p.test_tick();
        assert!(p.sounds.events.is_empty());
        for _ in 0..2 {
            p.commit_action(p.state.revision(), Action::Pickup(id), true);
            p.test_tick();
            let item = p.state.item(id).unwrap();
            assert_eq!((item.quality, item.fill_percent), (quality, 0));
            p.apply(p.state.revision(), Action::Transfer(id, 8));
            p.test_tick();
            p.actor
                .inventory
                .fixture_mut()
                .state
                .refresh_nearby(|_| false)
                .unwrap();
            p.actor
                .inventory
                .fixture_mut()
                .state
                .refresh_nearby(|_| true)
                .unwrap();
            assert_eq!(p.state.ground_item(id).unwrap().quality, quality);
        }
    }
}

#[test]
fn inspect_image_uses_full_square_and_respects_scroll_content_and_card() {
    let mut p = panel();
    for (width, h, s) in [
        (3440, 1440, 1.),
        (1920, 1080, 1.),
        (1440, 810, 1.),
        (2880, 1620, 2.),
    ] {
        p.layout = Layout::new([width, h], s, &p.state);
        let side = (h as f32 - 360. * s).min(820. * s);
        let x = 225. * s;
        let y = 0.5 * (h as f32 - side) - 40. * s;
        assert!(p.on_image([x, y]));
        assert!(!p.on_image([x, y - 0.1]));
        assert!(!p.on_image([x, y + side]));
        assert!(p.on_image([439.9 * s, y]));
        assert!(!p.on_image([440. * s, y]));
    }
    p.layout = Layout::new([3440, 1440], 1., &p.state);
    // Hand page only, no worn bag. Content ends at 80+70+150+30.
    p.apply(0, Action::Remove(3));
    p.test_tick();
    assert!(!p.on_image([451., 329.]));
    assert!(p.on_image([451., 330.]));
    assert!(!p.on_image([635., 330.]));
    p.context = Some((1, [450., 175.]));
    click(&mut p, 200., 400.);
    assert!(p.context.is_none());
    assert_eq!(p.state.revision(), 1);
}

#[test]
fn drag_to_empty_image_takes_equips_and_dequips_only_after_equip() {
    let mut p = panel_with(|entries| entries[1].details.usable = true);
    let drag = |p: &mut Panel| {
        let r = p.layout.item(p.state.item(2).unwrap(), &p.catalog).unwrap();
        click(p, r.x + 6., r.y + 6.);
        assert_eq!(p.drag.unwrap().id, 2);
        click(p, 200., 400.);
        assert!(p.drag.is_none());
    };
    drag(&mut p);
    assert_eq!(p.selected(), Some(2));
    assert!(p.mode == Mode::Closed);
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(1), true);
    p.actor.inventory.fixture_hand(Some(2));
    drag(&mut p);
    assert_eq!(p.selected(), Some(2));
    p.actor.inventory.fixture_mut().equip_complete = true;
    drag(&mut p);
    assert_eq!(p.selected(), None);
    assert!(p.mode == Mode::Inventory);
    p.actor.inventory.fixture_hand(None);
    p.apply(p.state.revision(), Action::Transfer(2, 8));
    p.test_tick();
    drag(&mut p);
    assert_ne!(p.state.item(2).unwrap().place.unwrap().page, 8);
    assert_eq!(p.selected(), Some(2));
    assert!(p.mode == Mode::Inventory);
}

#[test]
fn dashboard_remembers_a_page_but_inventory_has_its_own_shortcut() {
    let mut p = panel();
    assert_eq!(motion::TABS[0], (KeyG, "Inventory [G]"));
    for (i, key) in [KeyG, KeyY, KeyU, KeyM].into_iter().enumerate() {
        p.set_mode(Mode::Closed);
        assert!(p.open_key(key));
        assert_eq!(p.motion.selected, i);
        p.key(key, None, true);
        assert_eq!(p.mode, Mode::Inventory);
        p.key(key, None, false);
        assert_eq!(p.mode, Mode::Closed);
        assert!(p.open_key(Tab));
        assert_eq!(p.motion.selected, i);
        p.key(KeyG, None, false);
        assert_eq!(
            p.mode,
            if i == 0 {
                Mode::Closed
            } else {
                Mode::Inventory
            }
        );
        assert_eq!(p.motion.selected, 0);
        if p.mode == Mode::Closed {
            assert!(p.open_key(KeyM));
        } else {
            p.key(KeyM, None, false);
        }
        assert_eq!(p.motion.selected, 3);
        p.set_mode(Mode::Closed);
        assert!(p.open_key(KeyG));
        assert_eq!(p.motion.selected, 0);
    }
    p.set_mode(Mode::Chat);
    p.key(KeyG, Some("g"), false);
    assert_eq!(p.chat.text, "g");
    assert_eq!(p.mode, Mode::Chat);
}

#[test]
fn hotkey_permissions_are_unchanged_by_a_presentation_flag() {
    let mut p = panel();
    p.catalog.get_mut(&22).unwrap().details.usable = true;
    p.context = Some((2, [615., 175.]));
    p.key(Digit0, None, false);
    p.test_tick();
    assert_eq!(p.quick().key(2), None);
    assert_eq!(p.hotkey_hint(2), None);
}
#[test]
fn english_unset_hint_preserves_the_working_zero_shortcut() {
    let mut p = panel_with(|entries| entries[1].details.usable = true);
    assert_eq!(p.hotkey_hint(3), None);
    assert_eq!(p.hotkey_hint(2), Some("[3-9]"));
    p.context = Some((2, [615., 175.]));
    p.key(Digit0, None, false);
    p.test_tick();
    assert_eq!(p.hotkey_hint(2), Some("0"));
    assert!(p.select_key(Digit0));
    p.test_tick();
    assert_eq!(p.selected(), Some(2));
    p.key(Digit0, None, false);
    p.test_tick();
    assert_eq!(p.hotkey_hint(2), Some("[3-9]"));
}

#[test]
fn presentation_flags_cannot_change_item_controls_or_shortcuts() {
    let mut p = panel_with(|entries| entries[1].details.usable = true);
    p.catalog.get_mut(&22).unwrap().details.usable = false;
    p.catalog.get_mut(&21).unwrap().details.usable = true;
    assert_eq!(p.actions(1), [Some(details::CardAction::Drop), None, None]);
    assert_eq!(p.actions(2)[0], Some(details::CardAction::Equip));
    p.check_action(1);
    p.test_tick();
    assert_eq!(p.mode, Mode::Inventory);
    assert_eq!(p.selected(), None);
    p.check_action(2);
    p.test_tick();
    assert_eq!(p.mode, Mode::Closed);
    assert_eq!(p.selected(), Some(2));
}

#[test]
fn legacy_profile_cannot_assign_external_pages_to_hands_or_storage() {
    for (hands, nearby, storage) in [(7, 8, 3), (2, 7, 3), (2, 8, 7)] {
        let v = serde_json::json!({"schema":1,"font_sha256":"test",
            "hands":{"page":hands,"size":[5,3]},"nearby":{"page":nearby,"size":[8,3]},
            "catalog":[{"name":"Bag","icon":"pack","definition":{"id":23,"size":[2,2],"storage":{"page":storage,"size":[7,4]}}}],
            "items":[]});
        let msg = serde_json::from_value::<Profile>(v)
            .unwrap()
            .build()
            .err()
            .unwrap();
        assert!(
            msg.contains(if storage == 7 {
                "catalog[0] id=23"
            } else {
                "hands/nearby"
            }),
            "{msg}"
        );
    }
}

#[test]
fn queued_grant_does_not_leave_an_outdated_drag_or_duplicate_items() {
    for accepted in [true, false] {
        let mut p = panel();
        let before = p.state.clone();
        p.set_mode(Mode::Chat);
        p.chat.append(if accepted { "/i 22" } else { "/i 99" });
        p.submit();
        assert_eq!(p.state, before);
        p.set_mode(Mode::Inventory);
        p.motion
            .advance(Instant::now() + Duration::from_secs(1), true);
        click_before_tick(&mut p, 465., 175.);
        assert_eq!(p.drag.unwrap().id, 1);
        p.test_tick();
        assert_eq!(p.drag.is_none(), accepted);
        let after = p.state.clone();
        assert_eq!(p.state.items().len(), 3 + usize::from(accepted));
        p.test_tick();
        assert_eq!(p.state, after);
    }
}

#[test]
fn grant_and_shortcut_conflict_survives_success_and_equipment_feedback() {
    for first in [true, false] {
        let mut p = panel();
        p.set_mode(Mode::Closed);
        if !first {
            p.select_key(Digit3);
        }
        p.open_key(Enter);
        p.chat.append("/i 22");
        p.submit();
        if first {
            p.select_key(Digit3);
        }
        p.test_tick();
        let now = Instant::now();
        p.show_message(MessageScope::Equipment, "Fuel", now);
        p.prepare_overlay(now);
        assert_eq!(
            p.overlay_message(false),
            Some("Another item action is pending")
        );
        p.test_tick();
        assert_eq!(p.state.items().len(), 3 + usize::from(first));
        p.prepare_overlay(now + Duration::from_secs(3));
        p.show_message(
            MessageScope::Equipment,
            "Fuel",
            now + Duration::from_secs(3),
        );
        assert_eq!(p.message.as_ref().unwrap().text, "Fuel");
    }
}
