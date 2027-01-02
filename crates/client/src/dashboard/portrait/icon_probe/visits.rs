//! Fixed poses around two real Tutorial drops. Keep the world and the
//! animation sample unchanged across visits, including a new swapchain.
use super::*;
use native_engine::{Player, ground::DropWorld, stance::PlayerStance::Stand};
use winit::{
    event::MouseButton::Left,
    keyboard::KeyCode::{Enter, Escape, KeyG, KeyY, Tab},
};

fn eye(at: glam::Vec3) -> Player {
    let mut player = Player::spawn(at.to_array());
    player.position[1] -= player.eye_height();
    player
}

fn panel(d: &mut Dashboard) -> &mut Panel {
    &mut d.active.as_deref_mut().unwrap().0
}

fn settle(p: &mut Panel, page: usize) {
    assert_eq!((p.mode, p.motion.selected), (Mode::Inventory, page));
    p.motion
        .advance(Instant::now() + std::time::Duration::from_secs(1), true);
    assert_eq!(p.motion.pages[page], 1.);
}

fn slots(p: &mut Panel, expected: [Option<ItemId>; 2]) {
    let section = p.layout.sections.last().unwrap();
    assert_eq!((section.body.x, section.body.y), (935., 150.));
    let actual = [960., 1010.].map(|x| {
        p.cursor = Some([x, 175.]);
        p.hover()
    });
    p.cursor = None;
    assert_eq!(actual, expected);
}

pub(crate) fn sweep(r: &mut Renderer, mut capture: impl FnMut(&mut Renderer, Option<&str>)) {
    let (mut d, mut preview, mut menu) =
        super::super::super::tests::local::load_with_menu("inventory/inventory.json", 42);
    menu.prepare(r, preview.gesture_ids(), true).unwrap();
    d.resize(r.dimensions(), 1.);
    let map = d.geometry.take().unwrap().build().unwrap();
    let player = Player::spawn_on_terrain(map.spawn, &map.terrain);
    d.initialize_ground(
        &player,
        DropWorld {
            boxes: &map.boxes,
            terrain: Some(&map.terrain),
            triangles: Some(&map.triangles),
        },
    )
    .unwrap();
    let [a, b] = [19, 20].map(|id| d.drop_body(id).unwrap().visual);
    assert_eq!([19, 20].map(|id| d.ground_item(id).unwrap().kind), [13, 14]);
    // Test the radius independently of the map's line-of-sight queries.
    let near = eye((a + b) * 0.5 + glam::Vec3::Y);
    let far = eye(b + (b - a).normalize() * 3.5 + glam::Vec3::Y * 0.9);
    let p = panel(&mut d);
    let revision = p.state.gameplay_revision();
    p.set_mode(Mode::Inventory);
    settle(p, 0);
    p.orbit(Some(Stand), 0.25);
    for t in 1..=60 {
        preview.sample_pose(t, 1.).unwrap();
        d.inspect(&preview, t, Some(Stand), 1. / 60.).unwrap();
    }
    let mut draw = |d: &mut Dashboard, tag: &str, recreate: bool| {
        if recreate {
            assert!(!panel(d).dirty);
            capture(r, None);
            menu.prepare(r, preview.gesture_ids(), true).unwrap();
            d.resize(r.dimensions(), 1.);
            assert!(panel(d).dirty);
        }
        assert_eq!(d.drops().count(), 5);
        assert_eq!(panel(d).state.gameplay_revision(), revision);
        assert!(d.draw(r, &mut menu, preview.face_index(), None).unwrap());
        capture(r, Some(tag));
    };
    d.project_nearby(&near, DropWorld::default()).unwrap();
    slots(panel(&mut d), [Some(19), Some(20)]);
    draw(&mut d, "both", false);
    d.project_nearby(&far, DropWorld::default()).unwrap();
    slots(panel(&mut d), [None, Some(20)]);
    draw(&mut d, "stayed", false);
    // Two actual key presses with no projection while closed.
    let p = panel(&mut d);
    p.key(Tab, None, false);
    assert!(p.open_key(Tab));
    settle(p, 0);
    slots(p, [None, None]);
    draw(&mut d, "waiting", false);
    d.project_nearby(&far, DropWorld::default()).unwrap();
    slots(panel(&mut d), [Some(20), None]);
    draw(&mut d, "fresh", false);
    let p = panel(&mut d);
    p.key(KeyY, None, false);
    settle(p, 1);
    draw(&mut d, "craft", false);
    draw(&mut d, "recreated-craft", true);
    let p = panel(&mut d);
    p.key(Tab, None, false);
    assert!(p.open_key(Enter));
    p.key(Escape, None, false);
    assert!(p.open_key(Tab));
    settle(p, 1);
    draw(&mut d, "after-chat", false);
    let p = panel(&mut d);
    p.key(KeyG, None, false);
    settle(p, 0);
    d.project_nearby(&far, DropWorld::default()).unwrap();
    let p = panel(&mut d);
    slots(p, [Some(20), None]);
    p.cursor = Some([960., 175.]);
    p.mouse(Left, true);
    p.mouse(Left, false);
    assert_eq!(p.drag.map(|d| d.id), Some(20));
    p.cursor = Some([1150., 320.]);
    draw(&mut d, "drag", false);
    draw(&mut d, "recreated-drag", true);
    let p = panel(&mut d);
    assert_eq!(p.drag.map(|d| d.id), Some(20));
    assert!(p.pending_item.is_none());
}

// A scale of 1.1 used to move the horizontal carton right by a cell.
// At 1.4, returning the flask to the same point moved it diagonally.
pub(crate) fn stationary(r: &mut Renderer, mut capture: impl FnMut(&mut Renderer, Option<&str>)) {
    let (mut d, mut preview, mut menu) =
        super::super::super::tests::local::load_with_menu("inventory/inventory.json", 42);
    menu.prepare(r, preview.gesture_ids(), true).unwrap();
    let map = d.geometry.take().unwrap().build().unwrap();
    let player = Player::spawn_on_terrain(map.spawn, &map.terrain);
    let world = DropWorld {
        boxes: &map.boxes,
        terrain: Some(&map.terrain),
        triangles: Some(&map.triangles),
    };
    d.initialize_ground(&player, world).unwrap();
    let p = panel(&mut d);
    p.set_mode(Mode::Inventory);
    settle(p, 0);
    p.orbit(Some(Stand), 0.25);
    for t in 1..=60 {
        preview.sample_pose(t, 1.).unwrap();
        d.inspect(&preview, t, Some(Stand), 1. / 60.).unwrap();
    }
    let mut draw = |d: &mut Dashboard, tag: &str| {
        assert!(d.draw(r, &mut menu, preview.face_index(), None).unwrap());
        capture(r, Some(tag));
    };
    for (scale, id, point, tags) in [
        (
            1.1,
            5,
            [539., 193.],
            ["carton", "carton-drag", "carton-back"],
        ),
        (1.4, 14, [826., 644.], ["flask", "flask-drag", "flask-back"]),
    ] {
        d.resize([1920, 1080], scale);
        d.project_nearby(&player, DropWorld::default()).unwrap();
        let p = panel(&mut d);
        p.cursor = Some(point);
        assert_eq!(p.hover(), Some(id));
        let before = p.state.item(id).unwrap().place;
        draw(&mut d, tags[0]);
        for tag in &tags[1..] {
            let p = panel(&mut d);
            assert_eq!(p.cursor, Some(point));
            p.mouse(Left, true);
            p.mouse(Left, false);
            p.test_tick();
            draw(&mut d, tag);
        }
        let p = panel(&mut d);
        assert!(p.drag.is_none());
        eprintln!(
            "id {id} cursor {point:?} {before:?} -> {:?}",
            p.state.item(id).unwrap().place
        );
    }
}
