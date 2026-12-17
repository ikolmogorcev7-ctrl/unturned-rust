use super::*;
use winit::{event::MouseButton::*, keyboard::KeyCode::*};

fn panel() -> Panel {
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
    let (state, catalog) = serde_json::from_str::<Profile>(source)
        .unwrap()
        .build()
        .unwrap();
    let mut p = Panel::new(state, catalog);
    p.layout = Layout::new([3440, 1440], 1., &p.state);
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(1), true);
    p
}

fn press(p: &mut Panel, x: f32, y: f32) {
    p.cursor = Some([x, y]);
    p.mouse(Left, true);
}

#[test]
fn first_press_lifts_even_when_mouse_released_over_a_valid_target() {
    let mut p = panel();
    let before = p.state.clone();
    press(&mut p, 465., 175.);
    p.cursor = Some([515., 175.]);
    p.mouse(Left, false);
    assert_eq!(p.drag.unwrap().id, 1);
    assert_eq!(p.state, before);
    let goal = Place {
        page: 2,
        cell: [1, 0],
        turn: 1,
    };
    assert_eq!(p.target(), Some((goal, true)));
    p.mouse(Left, true);
    assert_eq!(p.state.item(1).unwrap().place, Some(goal));
    assert!(p.drag.is_none());
    p.mouse(Left, false);
    assert_eq!(p.state.revision(), 1);
}

#[test]
fn rotate_across_pages_around_the_held_cell() {
    let mut p = panel();
    press(&mut p, 465., 175.);
    p.mouse(Left, false);
    p.key(KeyR, None, false);
    p.key(KeyR, None, true);
    assert_eq!(p.drag.unwrap().grab, [0.5, 0.5]);
    press(&mut p, 565., 485.);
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
    press(&mut p, 465., 175.);
    press(&mut p, 565., 175.);
    assert_eq!(p.notice, Some("Space occupied"));
    press(&mut p, 465., 175.);
    press(&mut p, 20., 488.);
    press(&mut p, 465., 175.);
    p.key(Escape, None, false);
    assert!(p.drag.is_none());
    assert_eq!(p.mode, Mode::Inventory);
    press(&mut p, 465., 175.);
    p.key(Tab, None, false);
    assert_eq!(p.mode, Mode::Closed);
    assert_eq!(p.state, before);
}

#[test]
fn storage_context_removes_and_can_re_equip() {
    let mut p = panel();
    let before = p.layout.sections.len();
    press(&mut p, 520., 358.);
    assert_eq!(p.context.unwrap().0, 3);
    press(&mut p, 540., 420.);
    assert_eq!(p.layout.sections.len(), before - 1);
    assert_eq!(p.context_action(3), Action::Wear(3));
    let r = p.layout.item(p.state.item(3).unwrap(), &p.catalog).unwrap();
    p.cursor = Some([r.x + 2., r.y + 2.]);
    p.mouse(Right, true);
    press(&mut p, r.x + 6., r.y + 68.);
    assert_eq!(p.layout.sections.len(), before);
    assert_eq!(p.state.item(3).unwrap().place, None);
}

#[test]
fn tab_and_enter_are_distinct_and_chat_does_not_invoke_game_keys() {
    assert_eq!(input::open_key(Tab), Some(Mode::Inventory));
    assert_eq!(input::open_key(Enter), Some(Mode::Chat));
    for key in [KeyG, KeyJ, KeyK, KeyL, KeyC] {
        assert_eq!(input::open_key(key), None);
    }
    let mut p = panel();
    p.key(Enter, None, false);
    for channel in [1, 2, 0] {
        press(&mut p, 50., 230.);
        assert_eq!(p.chat.channel, channel);
    }
    p.key(KeyR, Some("Привет!"), false);
    p.key(Backspace, None, false);
    p.key(Tab, Some("\t"), false);
    p.key(Enter, Some("\r"), true);
    assert_eq!(p.chat.text, "Привет");
    press(&mut p, 625., 230.);
    assert_eq!(p.chat.history.back().unwrap(), "[World] Привет");
    assert_eq!(p.mode, Mode::Closed);
    p.set_mode(Mode::Chat);
    p.chat.append(" @Give 22 ");
    p.key(Enter, None, false);
    assert_eq!(p.state.items().len(), 4);
    assert_eq!(p.state.item(4).unwrap().kind, 22);
    p.set_mode(Mode::Chat);
    p.key(ArrowUp, None, false);
    assert_eq!(p.chat.text, "@Give 22");
    p.key(Escape, None, false);
    assert_eq!(p.state.revision(), 1);
    for bad in [
        "@give",
        "@give -1",
        "@give 0",
        "@give 65536",
        "@give 22 2",
        "@give 99",
        "@foo 21",
    ] {
        p.set_mode(Mode::Chat);
        p.chat.append(bad);
        p.submit();
    }
    assert_eq!(p.state.revision(), 1);
    assert_eq!(p.chat.history.len(), 5);
}

#[test]
fn chat_auto_wear_updates_geometry_before_reopening() {
    let mut p = panel();
    p.apply(0, Action::Remove(3));
    p.set_mode(Mode::Chat);
    p.chat.append("@give 23");
    p.submit();
    assert_eq!(p.layout.sections[1].owner, Some(4));
}

#[test]
fn columns_and_clipped_routing_match_the_visible_slots() {
    let mut p = panel();
    assert_eq!(p.layout.sections[2].body.x, 1935.);
    assert_eq!(p.layout.sections[0].body.y, 150.);
    assert_eq!(p.layout.sections[1].body.y, 410.);
    p.layout = Layout::new([1024, 600], 1., &p.state);
    assert!(!p.layout.split);
    p.layout.wheel(501., -2.);
    press(&mut p, 465., 92.);
    assert!(p.drag.is_none());
    p.layout.wheel(501., -99.);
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
    press(&mut p, 465., 175.);
    assert!(p.drag.is_none());
    press(&mut p, 465., 895.);
    assert!(p.drag.is_some());
    p.motion.advance(start + step * 4, true);
    press(&mut p, 900., 31.);
    assert_eq!(p.motion.selected, 1);
    assert!(p.drag.is_none());
    p.motion.restart_clock(start);
    p.motion.advance(start + step, true);
    assert_eq!(p.motion.bar, 1.);
    assert_eq!(p.motion.pages, [0.5, 0.5, 0., 0.]);
    press(&mut p, 181., 31.);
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
