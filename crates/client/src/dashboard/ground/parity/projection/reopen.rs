//! An open inventory keeps its holes. A fresh entry should refill Nearby and
//! validate the remembered hotkeys (PlayerDashboardInventoryUI.cs:159–160).
use super::*;
use native_engine::inventory::refill::Button;
use std::cell::Cell;
use winit::{
    event::MouseButton::{self, Right},
    keyboard::KeyCode::{self, Digit3, Digit4, Escape, KeyG, KeyY, Tab},
};

fn settle(p: &mut Panel, page: usize) {
    assert_eq!((p.mode, p.motion.selected), (Mode::Inventory, page));
    p.motion
        .advance(Instant::now() + Duration::from_secs(1), true);
}

fn hover_pair(p: &mut Panel) -> [Option<ItemId>; 2] {
    [1960., 2010.].map(|x| {
        p.cursor = Some([x, 175.]);
        p.hover()
    })
}

fn one_left() -> Panel {
    let mut p = base();
    show_nearby(&mut p);
    assert_eq!(revisions(&p), (3, 2));
    assert_eq!(hover_pair(&mut p), [Some(1), Some(2)]);
    assert_eq!(p.state.item(1).unwrap().fill_percent, 37);
    assert_eq!(p.state.item(2).unwrap().fill_percent, 81);
    // The guest takes #1. Force only this first change of visibility.
    refresh(&mut p, &remaining(1));
    assert_eq!(revisions(&p), (4, 2));
    assert_eq!(hover_pair(&mut p), [None, Some(2)]);
    assert_eq!(p.state.item(2).unwrap().place, Some(SECOND));
    p
}

// Both bodies still exist locally. The two distinct rays can only reach #2,
// unless it, too, has become hidden. Keep eyes and the cached view untouched.
fn project(p: &mut Panel, visible: bool) -> usize {
    let center = p.ground.as_ref().unwrap().bodies.get(2).unwrap().visual;
    let calls = Cell::new(0);
    let eyes = Vec3::Y * Player::spawn([0.; 3]).eye_height();
    p.project_nearby(eyes, |_, to| {
        calls.set(calls.get() + 1);
        visible && to == center
    })
    .unwrap();
    calls.get()
}

fn press(p: &mut Panel, key: KeyCode) {
    if p.mode == Mode::Closed {
        assert!(p.open_key(key));
    } else {
        p.key(key, None, false);
    }
}

fn click(p: &mut Panel, button: MouseButton, at: [f32; 2]) {
    p.cursor = Some(at);
    p.mouse(button, true);
    p.mouse(button, false);
}

fn tab_twice(p: &mut Panel, middle: bool) {
    press(p, Tab);
    assert_eq!(p.mode, Mode::Closed);
    if middle {
        assert_eq!(project(p, true), 0);
    }
    press(p, Tab);
    settle(p, 0);
}

fn take_remaining(p: &mut Panel, place: Place) {
    assert_eq!(p.state.gameplay_revision(), 2);
    assert!(!p.pickup_gesture);
    assert!(p.pending_item.is_none());
    cues(p, 0, 0);
    let cells = if place == FIRST {
        [Some(2), None]
    } else {
        [None, Some(2)]
    };
    assert_eq!(hover_pair(p), cells);
    let before = revisions(p);
    assert_eq!(project(p, true), 0);
    assert_eq!(hover_pair(p), cells);
    assert_eq!(revisions(p), before);
    grab(p, place);
    release(p, CHOSEN, true, |_| {});
    picked(p, CHOSEN, 2);
    assert_eq!(p.state.items().len(), 1);
    assert!(p.ground.as_ref().unwrap().bodies.get(1).is_some());
}

// Even a new visibility pass does not yet repack #2 into FIRST.
// With no intervening projection the first pass itself is skipped.
#[test]
fn counterexample_two_tabs_leave_a_hole_with_or_without_a_closed_projection() {
    for middle in [false, true] {
        let mut p = one_left();
        tab_twice(&mut p, middle);
        assert_eq!(project(&mut p, true), if middle { 2 } else { 0 });
        assert_eq!(revisions(&p), (4, 2));
        take_remaining(&mut p, SECOND);
    }
}

#[test]
fn counterexample_rapid_tabs_leave_a_newly_occluded_item_under_the_cursor() {
    let mut p = one_left();
    tab_twice(&mut p, false);
    for _ in 0..2 {
        assert_eq!(project(&mut p, false), 0);
        assert_eq!(hover_pair(&mut p), [None, Some(2)]);
        assert_eq!(revisions(&p), (4, 2));
    }
    cues(&p, 0, 0);
}

#[test]
fn a_closed_projection_allows_occlusion_to_remove_the_last_item_on_reentry() {
    for (close, open) in [(Escape, KeyG), (Tab, Tab)] {
        let mut p = one_left();
        press(&mut p, close);
        assert_eq!(p.mode, Mode::Closed);
        assert_eq!(project(&mut p, true), 0);
        press(&mut p, open);
        settle(&mut p, 0);
        assert_eq!(project(&mut p, false), 2);
        assert_eq!(project(&mut p, false), 0);
        assert_eq!(hover_pair(&mut p), [None, None]);
        assert_eq!(revisions(&p), (5, 2));
        assert!(p.state.items().is_empty());
        cues(&p, 0, 0);
    }
}

#[test]
fn counterexample_returning_from_craft_skips_the_inventory_refresh() {
    for remember in [false, true] {
        let mut p = one_left();
        press(&mut p, KeyY);
        settle(&mut p, 1);
        if remember {
            press(&mut p, Tab);
            assert_eq!(p.mode, Mode::Closed);
            assert_eq!(project(&mut p, true), 0);
            press(&mut p, Tab);
            settle(&mut p, 1);
            // These two rays should run when G subsequently opens Inventory.
            assert_eq!(project(&mut p, true), 2);
        }
        assert_eq!(hover_pair(&mut p), [None, None]);
        press(&mut p, KeyG);
        settle(&mut p, 0);
        assert_eq!(project(&mut p, true), 0);
        assert_eq!(revisions(&p), (4, 2));
        take_remaining(&mut p, SECOND);
    }
}

#[test]
fn escape_cancels_the_drag_or_card_before_closing_and_discards_late_releases() {
    for dragging in [false, true] {
        let mut p = one_left();
        if dragging {
            grab(&mut p, SECOND);
            click(&mut p, Right, [615., 225.]);
        } else {
            click(&mut p, Right, [2010., 175.]);
        }
        p.key(Tab, None, true);
        p.key(Escape, None, true);
        assert_eq!(p.drag.map(|d| d.id), dragging.then_some(2));
        assert_eq!(p.context.map(|c| c.0), (!dragging).then_some(2));
        p.cursor = Some([615., 225.]);
        p.mouse(Left, true);
        press(&mut p, Escape);
        p.mouse(Left, false);
        assert!(p.drag.is_none() && p.context.is_none() && p.pending_item.is_none());
        assert_eq!(p.mode, Mode::Inventory);
        assert_eq!(project(&mut p, true), 0);
        assert_eq!(hover_pair(&mut p), [None, Some(2)]);
        press(&mut p, Escape);
        assert_eq!(p.mode, Mode::Closed);
        commit(&mut p, 2, false);
        assert_eq!(revisions(&p), (4, 2));
        cues(&p, if dragging { 2 } else { 0 }, 0);
    }
}

#[test]
fn layout_only_and_repeated_shortcuts_are_not_new_entries() {
    let mut p = one_left();
    for key in [Tab, KeyG, KeyY] {
        p.key(key, None, true);
    }
    // Only the geometry part of Dashboard::resize. WindowEvent::Resized
    // also closes the panel, which is handled outside the panel input API.
    p.layout = Layout::new([1920, 720], 1., &p.state);
    assert_eq!((p.mode, p.motion.selected), (Mode::Inventory, 0));
    assert_eq!(project(&mut p, true), 0);
    let cells = [1200., 1250.].map(|x| {
        p.cursor = Some([x, 175.]);
        p.hover()
    });
    assert_eq!(cells, [None, Some(2)]);
    assert_eq!(revisions(&p), (4, 2));
    cues(&p, 0, 0);
}

#[test]
fn tab_in_the_craft_field_only_ends_editing() {
    let ground =
        json!({"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18});
    let (_, mut p, _) = from_ground_profile(json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":21,"size":[1,2]},"usable":false,
                    "ground":ground},
                   {"definition":{"id":22,"size":[1,1]},"usable":true,"equip_ticks":18,
                    "ground":ground}],
        "items":[],"spawns":[],"shortcuts":[null,null,null,null,null,null,null,null],
        "recipes":[{"product":22,"material":21,"count":1,"operation":"purify"}]
    }));
    press(&mut p, KeyY);
    settle(&mut p, 1);
    click(&mut p, Left, [110., 95.]);
    assert!(p.craft.editing);
    p.key(KeyG, Some("g"), false);
    p.key(KeyY, Some("y"), false);
    press(&mut p, Tab);
    assert!(!p.craft.editing);
    assert_eq!(p.craft.search, "gy");
    assert_eq!((p.mode, p.motion.selected), (Mode::Inventory, 1));
    press(&mut p, Tab);
    assert_eq!(p.mode, Mode::Closed);
    press(&mut p, Tab);
    settle(&mut p, 1);
    press(&mut p, KeyG);
    settle(&mut p, 0);
    assert!(p.pending_item.is_none());
    cues(&p, 0, 0);
}

// In personal grids a drag cancels the authoritative binding. The display
// can still resolve the old address until Inventory actually opens again.
fn assign_three(p: &mut Panel) {
    click(p, Right, [465., 175.]);
    assert_eq!(p.context.map(|c| c.0), Some(1));
    press(p, Digit3);
}

fn move_personal(p: &mut Panel, x: f32, dest: f32) {
    click(p, Left, [x, 175.]);
    assert_eq!(p.drag.unwrap().id, 1);
    click(p, Left, [dest, 175.]);
    assert!(p.drag.is_none() && p.pending_item.is_some());
}

// Feed panel input at the same boundary as the existing parity tests.
fn drive(p: &mut Panel, ticks: u64, mut input: impl FnMut(&mut Panel, &Life, u64)) {
    let mut world = empty_world();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let sim = Simulator::new(1).unwrap();
    let sight = DropWorld::default();
    p.initialize_ground(&player, sight).unwrap();
    for tick in 1..=ticks {
        input(p, &life, tick);
        p.commit_item_input(tick, true, &player, sight);
        move_local(
            p,
            &mut player,
            &mut life,
            &mut gestures,
            (&sim, &mut world, sight),
            tick,
            Command::default(),
        );
    }
}

fn moved_three(keys: &[KeyCode], remembered: bool) {
    let (_, mut p, _) = setup(7, Some(2), false);
    drive(&mut p, 42, |p, _, tick| {
        match tick {
            1 => {
                press(p, KeyG);
                settle(p, 0);
                assign_three(p);
            }
            2 => {
                assert!(p.context.is_none());
                assert_eq!(p.quick().key(1), Some("3"));
                move_personal(p, 465., 515.);
            }
            3 => {
                assert_eq!(p.state.item(1).unwrap().place.unwrap().cell, [1, 0]);
                assert_eq!(p.quick().key(1), None);
                assert_eq!(p.visible_keys().key(1), None);
                let before = revisions(p);
                assert!(p.addresses.get(0).is_some());
                for &key in keys {
                    press(p, key);
                    if p.mode == Mode::Inventory && p.motion.selected == 1 {
                        // Entering Craft with Y keeps the address. Tab back to Craft
                        // incorrectly clears it, although the grid is still hidden.
                        assert_eq!(p.addresses.get(0).is_some(), key != Tab, "{keys:?}");
                    }
                }
                settle(p, 0);
                assert_eq!(revisions(p), before);
                move_personal(p, 515., 465.);
            }
            4 => {
                assert_eq!(p.state.item(1).unwrap().place, Some(AUTO));
                assert_eq!(p.quick().key(1), None);
                assert_eq!(
                    p.visible_keys().key(1),
                    remembered.then_some("3"),
                    "{keys:?}"
                );
                press(p, Tab);
                assert_eq!(p.mode, Mode::Closed);
            }
            5 => assert!(p.select_key(Digit3)),
            40 => {
                let target = remembered.then_some(1);
                assert_eq!((p.selected(), p.actor.held()), (target, target));
                press(p, KeyG);
                settle(p, 0);
                assign_three(p);
            }
            _ => {}
        }
    });
    assert_eq!(p.quick().key(1), Some("3"));
    assert_eq!(p.visible_keys().key(1), Some("3"));
    assert!(p.context.is_none() && p.pending_item.is_none());
}

#[test]
fn returning_an_item_restores_three_only_until_the_inventory_has_reopened() {
    moved_three(&[], true);
    moved_three(&[Tab, Tab], false);
}

#[test]
fn counterexample_tab_back_to_craft_clears_three_one_screen_too_soon() {
    // The final result is correct only because the check ran on Craft before G.
    moved_three(&[KeyY, Tab, Tab, KeyG], false);
}

#[test]
fn counterexample_returning_from_craft_with_g_keeps_three_at_the_vacated_address() {
    // Inventory opened over an empty cell. Expect false after fixing the entry path.
    moved_three(&[KeyY, KeyG], true);
}

// Same two positions, use duration and draw as controls/addresses::pair(2).
// Use a single local actor with a two-cell personal inventory.
fn press_four(
    open: KeyCode,
    visit_inventory: bool,
    refill: Option<u16>,
) -> (Option<ItemId>, Option<&'static str>) {
    let kind = |id: u16| {
        json!({
            "definition":{"id":id,"size":[1,1]},"usable":true,"equip_ticks":6,
            "action":{"consume":{"ticks":12,"effect":{"food":3}}},
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.18,0.],"pivot":[0.,0.,0.],"height":0.18}
        })
    };
    let (_, mut p, _) = from_ground_profile(json!({
        "schema":1,"hands":{"page":2,"size":[2,1]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[kind(22),kind(23)],"spawns":[],
        "items":[{"kind":22,"id":1,"place":{"page":2,"cell":[0,0]}},
                 {"kind":22,"id":2,"place":{"page":2,"cell":[1,0]}}],
        "shortcuts":[1,2,null,null,null,null,null,null]
    }));
    let at = if refill.is_some() { 60 } else { 40 };
    let mut shown = None;
    drive(&mut p, at + 12, |p, life, tick| {
        match tick {
            1 => assert!(p.select_key(Digit3)),
            11 => {
                p.button(Button::Primary, true, life);
                p.button(Button::Primary, false, life);
            }
            30 => {
                // Tick 29 has just consumed #1 and moved #2 to its cell.
                assert!(p.state.item(1).is_none());
                assert_eq!(p.state.item(2).unwrap().place, Some(AUTO));
                assert_eq!(p.quick().key(2), Some("3"));
                let former = p.addresses.get(1).unwrap();
                assert_eq!((former.kind, former.page, former.cell), (22, 2, [1, 0]));
                press(p, open);
                assert_eq!(p.mode, Mode::Inventory);
                assert_eq!(p.motion.selected, usize::from(open == KeyY));
            }
            31 => {
                if visit_inventory {
                    press(p, KeyG);
                    assert_eq!(p.motion.selected, 0);
                }
                press(p, Tab);
                assert_eq!(p.mode, Mode::Closed);
            }
            32 => {
                if let Some(kind) = refill {
                    let revision = p.state.revision();
                    let grant = p.actor.inventory.grant(revision, kind, 1).unwrap();
                    assert_eq!((grant.first_id, grant.carried), (3, 1));
                    assert_eq!(p.state.item(3).unwrap().place.unwrap().cell, [1, 0]);
                }
            }
            t if t == at => {
                assert_eq!(p.actor.ready_target(life), Some(2));
                assert_eq!(p.visible_keys().key(2), Some("3"));
                assert_eq!(p.quick().key(3), None);
                shown = p.visible_keys().key(3);
                assert!(p.select_key(Digit4));
            }
            _ => {}
        }
    });
    assert_eq!(p.selected(), p.actor.held());
    (p.actor.held(), shown)
}

#[test]
fn reaching_inventory_clears_four_before_the_old_cell_refills() {
    for (open, visit) in [(KeyG, false), (Tab, false), (KeyY, true)] {
        for kind in [None, Some(22), Some(23)] {
            assert_eq!(
                press_four(open, visit, kind),
                (None, None),
                "{open:?} visit={visit} refill={kind:?}"
            );
        }
    }
}

#[test]
fn counterexample_opening_only_craft_invalidates_four_after_consumption() {
    // Y alone should leave #2 equipped at 40 or select #3 at 60. Only
    // kind 22 should show "4" (PlayerLifeUI.cs:459–474).
    assert_eq!(
        [None, Some(22), Some(23)].map(|kind| press_four(KeyY, false, kind)),
        [(None, None); 3]
    );
}
