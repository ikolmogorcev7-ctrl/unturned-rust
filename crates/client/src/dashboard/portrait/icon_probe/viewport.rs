//! One imported Tutorial kit. Keep the camera and scene frozen so the
//! control images differ only by a real inventory edit or cursor motion.
use super::*;
use native_engine::{
    inventory::{Action, Place},
    stance::PlayerStance::Stand,
};
use winit::{
    dpi::PhysicalPosition,
    event::{
        MouseButton::{Left, Right},
        MouseScrollDelta::PixelDelta,
    },
};

fn scroll(p: &mut Panel, pixels: f32) {
    let delta = (p.layout.scroll[0] - pixels) as f64;
    p.cursor = Some([465., 320.]);
    p.wheel(PixelDelta(PhysicalPosition::new(0., delta)));
    p.cursor = None;
    assert!((p.layout.scroll[0] - pixels).abs() < 0.001);
    p.dirty = true;
}

fn place(p: &mut Panel, id: ItemId, page: u8, cell: [u32; 2], turn: u8) {
    let to = Place { page, cell, turn };
    p.apply(p.state.revision(), Action::Move(id, to));
    p.test_tick();
    assert_eq!(p.state.item(id).unwrap().place, Some(to));
}

// Run the actual opening transition on a fixed clock. draw() also samples
// the clock, so keep its next step at zero until this capture is complete.
fn opening(d: &mut Dashboard, sliding: bool) {
    let p = &mut d.active.as_deref_mut().unwrap().0;
    let start = Instant::now() + std::time::Duration::from_secs(2);
    p.motion.restart_clock(start);
    let at = start + std::time::Duration::from_secs(1);
    p.motion.advance(at, false);
    p.motion.restart_clock(at);
    p.motion.advance(
        at + std::time::Duration::from_micros(if sliding { 48700 } else { 50000 }),
        true,
    );
    assert_eq!(
        p.motion.offset(0, p.layout.size[1]),
        if sliding { 15. } else { 0. }
    );
    p.dirty = true;
}

pub(crate) fn sweep(r: &mut Renderer, mut capture: impl FnMut(&mut Renderer, String)) {
    let (mut d, mut preview, mut menu) =
        super::super::super::tests::local::load_with_menu("inventory/inventory.json", 42);
    menu.prepare(r, preview.gesture_ids(), true).unwrap();
    d.resize(r.dimensions(), 1.);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + std::time::Duration::from_secs(1), true);
    p.orbit(Some(Stand), 0.25);
    for t in 1..=60 {
        preview.sample_pose(t, 1.).unwrap();
        d.inspect(&preview, t, Some(Stand), 1. / 60.).unwrap();
    }
    let mut draw = |d: &mut Dashboard, tag: String| {
        assert!(d.draw(r, &mut menu, preview.face_index(), None).unwrap());
        // portrait_camera is the optional particle source for a steaming item.
        let p = &d.active.as_deref().unwrap().0;
        let body = &p.portrait.as_ref().unwrap().body;
        assert!(!body.positions.is_empty() && !body.indices.is_empty());
        assert_eq!(r.portrait_camera().is_some(), body.steam.is_some());
        capture(r, tag);
    };
    for offset in [0, 80, 100, 40] {
        let p = &mut d.active.as_deref_mut().unwrap().0;
        scroll(p, offset as f32);
        draw(&mut d, format!("loaded-{offset}"));
    }
    let p = &mut d.active.as_deref_mut().unwrap().0;
    let before = p.state.revision();
    let press = |p: &mut Panel, c, button| {
        p.cursor = Some(c);
        p.mouse(button, true);
        p.mouse(button, false);
        p.test_tick();
    };
    // Partially open inventory, 15 pixels lower. Click the actual item
    // there. The modal stays at the same clamped position in both shots.
    opening(&mut d, true);
    draw(&mut d, "loaded-slide".into());
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(p.motion.offset(0, p.layout.size[1]), 15.);
    press(p, [715., 460.], Right);
    assert_eq!(p.context.unwrap().0, 8);
    p.cursor = None;
    p.motion
        .restart_clock(Instant::now() + std::time::Duration::from_secs(2));
    draw(&mut d, "details-slide".into());
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(p.motion.offset(0, p.layout.size[1]), 15.);
    opening(&mut d, false);
    draw(&mut d, "details".into());
    let p = &mut d.active.as_deref_mut().unwrap().0;
    press(p, [5., 5.], Left);
    assert!(p.context.is_none());
    press(p, [715., 445.], Left);
    assert_eq!(p.drag.unwrap().id, 8);
    p.cursor = Some([880., 565.]);
    draw(&mut d, "cursor".into());
    let p = &mut d.active.as_deref_mut().unwrap().0;
    press(p, [465., 495.], Left);
    assert_eq!(p.state.revision(), before + 1);
    for (id, cell) in [(8, [0, 2]), (15, [5, 1])] {
        let pos = p.state.item(id).unwrap().place.unwrap();
        assert_eq!((pos.page, pos.cell), (3, cell));
    }
    p.cursor = None;
    draw(&mut d, "swapped".into());
    let p = &mut d.active.as_deref_mut().unwrap().0;
    place(p, 8, 5, [0, 0], 0);
    place(p, 5, 5, [1, 0], 0);
    for offset in [0, 40, 80, 100] {
        scroll(&mut d.active.as_deref_mut().unwrap().0, offset as f32);
        draw(&mut d, format!("empty-{offset}"));
        if offset == 40 {
            opening(&mut d, true);
            draw(&mut d, "empty-slide".into());
            opening(&mut d, false);
        }
    }
    for turn in [0, 1, 3] {
        let p = &mut d.active.as_deref_mut().unwrap().0;
        if turn != 0 {
            place(p, 5, 3, [5, 3], turn);
        }
        for offset in [4, 5, 6, 14, 54] {
            scroll(&mut d.active.as_deref_mut().unwrap().0, offset as f32);
            draw(&mut d, format!("milk-{turn}-{offset}"));
        }
    }
}
