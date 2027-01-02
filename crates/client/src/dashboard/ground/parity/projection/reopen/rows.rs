//! Removing a jar doesn't resize the list. A new opening does, even
//! before the next visibility pass (PlayerDashboardInventoryUI:1460,1771).
use super::*;
use winit::{dpi::PhysicalPosition, event::MouseScrollDelta};

fn scrolled() -> Panel {
    let point = json!({"kind":22,"fill_percent":37,"yaw":0.0,"position":[0.,1.,-2.]});
    let (_, mut p, _) = from_ground_profile(json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":22,"size":[1,1]},"usable":false,
          "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":7,"items":[],"spawns":vec![point;88],"shortcuts":[null,null,null,null,null,null,null,null]
    }));
    p.initialize_ground(&Player::spawn([0.; 3]), DropWorld::default())
        .unwrap();
    p.layout = Layout::new([1920, 720], 1., &p.state);
    press(&mut p, Tab);
    settle(&mut p, 0);
    show_nearby(&mut p);
    assert_eq!(p.state.items().len(), 88);
    p.cursor = Some([1200., 175.]);
    p.wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0., -210.,
    )));
    assert_eq!(display(&p), (14, 180., 180.));
    p
}

fn display(p: &Panel) -> (u32, f32, f32) {
    let nearby = p.layout.sections.last().unwrap();
    assert_eq!(nearby.grid.page, 8);
    (nearby.grid.size[1], p.layout.limit[1], p.layout.scroll[1])
}

#[test]
fn the_previous_rows_and_scroll_are_absent_until_new_ground_is_shown() {
    let mut p = scrolled();
    let before = revisions(&p);
    for middle in [false, true] {
        tab_twice(&mut p, middle);
        assert_eq!(display(&p), (3, 0., 0.));
        assert_eq!(p.hover(), None);
        assert_eq!(revisions(&p), before);
        show_nearby(&mut p);
        assert_eq!(display(&p), (14, 180., 0.));
        assert_eq!(p.state.items().len(), 88);
        assert_eq!(revisions(&p), before);
        p.wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            0., -210.,
        )));
        assert_eq!(display(&p), (14, 180., 180.));
    }
}

#[test]
fn losing_sight_of_every_item_keeps_the_spare_rows_until_the_player_leaves() {
    let mut p = scrolled();
    let before = revisions(&p);
    p.project_nearby(Vec3::new(0.1, 1.75, 0.), |_, _| false)
        .unwrap();
    assert!(p.state.items().is_empty());
    assert_eq!(display(&p), (14, 180., 180.));
    let after = (before.0 + 1, before.1);
    assert_eq!(revisions(&p), after);
    tab_twice(&mut p, false);
    assert_eq!(display(&p), (3, 0., 0.));
    p.project_nearby(Vec3::new(0.1, 1.75, 0.), |_, _| false)
        .unwrap();
    assert_eq!(display(&p), (3, 0., 0.));
    assert_eq!(revisions(&p), after);
    assert_eq!(p.state.ground_items().count(), 88);
}

#[test]
fn recreating_a_surface_is_not_a_new_visit_to_the_grid() {
    let mut p = scrolled();
    p.project_nearby(Vec3::new(0.1, 1.75, 0.), |_, _| false)
        .unwrap();
    let before = revisions(&p);
    p.resize([1920, 720], 1.);
    assert_eq!(display(&p), (14, 180., 180.));
    p.resize([1920, 800], 1.);
    assert_eq!(display(&p), (14, 100., 100.));
    // Keep offsets in logical units across a scale change.
    p.resize([2400, 1000], 1.25);
    assert_eq!(display(&p), (14, 125., 125.));
    // One track and two tracks can't share a single offset.
    p.resize([1280, 720], 1.);
    assert!(!p.layout.split);
    assert_eq!(p.layout.scroll, [0., 0.]);
    assert_eq!(p.layout.sections.last().unwrap().grid.size[1], 14);
    p.resize([1920, 720], 1.);
    assert_eq!(display(&p), (14, 180., 0.));
    tab_twice(&mut p, false);
    p.resize([1920, 800], 1.);
    assert_eq!(display(&p), (3, 0., 0.));
    assert_eq!(revisions(&p), before);
}

#[test]
fn rebuilding_graphics_with_unchanged_dimensions_does_not_cancel_a_click() {
    let mut p = one_left();
    grab(&mut p, SECOND);
    p.dirty = false;
    p.resize([3440, 1440], 1.);
    assert!(p.dirty);
    assert_eq!(p.drag.map(|d| d.id), Some(2));
    release(&mut p, CHOSEN, true, |_| {});
    picked(&mut p, CHOSEN, 2);
}

#[test]
fn the_same_surface_size_still_invalidates_a_static_page() {
    let mut p = one_left();
    press(&mut p, KeyY);
    settle(&mut p, 1);
    p.dirty = false;
    p.resize([3440, 1440], 1.);
    assert!(p.dirty);
    assert_eq!((p.mode, p.motion.selected), (Mode::Inventory, 1));
    assert_eq!(project(&mut p, true), 0);
    assert_eq!(revisions(&p), (4, 2));
    cues(&p, 0, 0);
}

#[test]
fn a_new_surface_keeps_a_press_only_when_the_geometry_stays_the_same() {
    for height in [1440, 1441] {
        let mut p = one_left();
        p.cursor = Some([2010., 175.]);
        assert_eq!(p.hover(), Some(2));
        p.mouse(Left, true);
        p.resize([3440, height], 1.);
        p.mouse(Left, false);
        assert!(p.pending_item.is_none());
        assert_eq!(revisions(&p), (4, 2));
        if height == 1440 {
            assert_eq!(p.drag.map(|d| d.id), Some(2));
            release(&mut p, CHOSEN, true, |_| {});
            picked(&mut p, CHOSEN, 2);
        } else {
            assert!(p.drag.is_none());
            cues(&p, 0, 0);
        }
    }
}
