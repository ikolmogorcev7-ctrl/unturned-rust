//! Test fixture for the overlay supervisor. The catalog is deliberately
//! loaded independently of equipment while held models are being integrated.
pub(crate) mod viewport;
pub(crate) mod visits;
use super::*;
use crate::{gesture_menu::paint::sprite, renderer::Renderer};
use std::{fs, path::PathBuf};

pub(crate) const SAMPLES: [(u16, [u32; 2]); 3] =
    [(13, [200, 200]), (462, [200, 300]), (1930, [500, 200])];

pub(crate) fn frames(extent: [u32; 2]) -> (Vec<u8>, Vec<[u32; 32]>) {
    let dir = |name| PathBuf::from(std::env::var_os(name).unwrap());
    let path = dir("NATIVE_ICON_PACK").join("icons.json");
    let profile = dir("NATIVE_INTERACTION_PROFILE");
    let data: Profile = serde_json::from_slice(
        &fs::read(profile.join("extended-inventory/inventory.json")).unwrap(),
    )
    .unwrap();
    let (_, catalog) = data.build().unwrap();
    let sheet = icons::Sheet::load(
        &path,
        "e8a9527e9ac178c00b41dd862fc6a51de46da1604d3edacc5225f1c586923e36",
        &catalog,
    )
    .unwrap();
    let mut image = fs::read(profile.join("inventory/dashboard.rgba")).unwrap();
    sheet.extend(&path, &mut image).unwrap();
    assert_eq!(image.len(), 22_409_216);
    let mut frames = Vec::new();
    let screen = extent.map(|v| v as f32);
    for (id, [width, height]) in SAMPLES {
        let tiles = sheet.items[&id];
        assert_eq!(tiles.card.size, [width, height]);
        for y in (0..height).step_by(extent[1] as usize) {
            for x in (0..width).step_by(extent[0] as usize) {
                let rect = [-(x as f32), -(y as f32), width as f32, height as f32];
                frames.push(tiles.card.packet(screen, rect));
            }
        }
        for region in [tiles.grid, tiles.hud] {
            frames.push(sprite(
                screen,
                [0., 0., region[2] as f32, region[3] as f32],
                region,
                [1.; 4],
                0.,
            ));
        }
    }
    (image, frames)
}

/// Use the actual pose, material packets and atlas. Enlarge the projected
/// item, keeping vertex depths, UVs and lighting, so even small parts are
/// visible on the 240x160 validation surface.
pub(crate) fn held_frames(extent: [u32; 2]) -> (Vec<u8>, Vec<Vec<[u32; 32]>>) {
    use crate::character_capture::equipment::Loadout;
    let (mut d, mut preview, mut menu) =
        super::super::tests::local::load_with_menu("inventory/inventory.json", 42);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    p.inspect_height = 1.05;
    p.layout.size = extent.map(|v| v as f32);
    let [w, h] = p.layout.size;
    let theme = menu.theme_mut().unwrap();
    assert_eq!(theme.width, 1024);
    let mut frames = Vec::new();
    for (i, id) in [0, 13, 462, 463, 1708, 1928, 0, 13, 13, 1928]
        .into_iter()
        .enumerate()
    {
        let tick = 100 * i as u64;
        let loadout = Loadout {
            held: (id != 0).then_some((i as u32 + 1, id)),
            ..Default::default()
        };
        assert!(preview.set_loadout(loadout, tick, false).unwrap());
        preview.sample_pose(tick + 60, 1.).unwrap();
        p.portrait.as_mut().unwrap().update_pose(&preview).unwrap();
        let mut packets = Vec::new();
        let portrait = p.portrait.as_ref().unwrap();
        let _ = portrait.draw(&mut packets, theme, layout::rect(0., 0., w, h), p, 0);
        packets.retain(|p| p[27] >> 31 == 1);
        assert_eq!(packets.is_empty(), id == 0);
        if id != 0 {
            let at = |q: &[u32; 32], j: usize| {
                let clip = glam::Vec2::new(f32::from_bits(q[j]), f32::from_bits(q[j + 1]));
                clip * glam::Vec2::new(1., -1.) / f32::from_bits(q[j + 2])
            };
            let mut lo = glam::Vec2::splat(f32::MAX);
            let mut hi = glam::Vec2::splat(-f32::MAX);
            for q in &packets {
                for j in [12, 16, 20] {
                    let xy = at(q, j);
                    lo = lo.min(xy);
                    hi = hi.max(xy);
                }
            }
            let size = glam::Vec2::new(w, h);
            // The final two draws deliberately select smaller authored levels.
            let fraction = if i >= 8 { 0.14 } else { 0.8 };
            let zoom = (size / (hi - lo)).min_element() * fraction;
            assert!(zoom.is_finite() && zoom > 0.);
            for q in &mut packets {
                q[0..2].fill(0);
                q[8..10].copy_from_slice(&[w, h].map(f32::to_bits));
                for j in [12, 16, 20] {
                    let xy = (at(q, j) - (lo + hi) * 0.5) * zoom;
                    let clip = xy * glam::Vec2::new(2., -2.) / size * f32::from_bits(q[j + 2]);
                    q[j..j + 2].copy_from_slice(&clip.to_array().map(f32::to_bits));
                }
            }
        }
        frames.push(packets);
    }
    (std::mem::take(&mut theme.rgba), frames)
}

/// Present the real dashboard at the start, during and after a complete Use.
/// Keep the pose fixed across the yaw sweep so only the camera can change.
pub(crate) fn inspect_can(r: &mut Renderer, mut capture: impl FnMut(&mut Renderer)) {
    use native_engine::{
        life::{Effect, Life},
        stance::PlayerStance::Stand,
    };
    let (mut d, mut preview, mut menu) =
        super::super::tests::local::load_with_menu("inventory/inventory.json", 42);
    menu.prepare(r, preview.gesture_ids(), true).unwrap();
    d.resize(r.dimensions(), 1.);
    let mut life = Life::default();
    life.apply(Effect {
        food: -80,
        health: -60,
        ..Default::default()
    });
    let p = &mut d.active.as_deref_mut().unwrap().0;
    let id = p
        .state
        .items()
        .iter()
        .find(|e| e.kind == 13 && e.place.is_some_and(|s| s.page < 8))
        .unwrap()
        .id;
    // Settle vertical motion before sampling a fixed-height revolution.
    p.orbit(Some(Stand), 0.25);
    p.actor.inventory.fixture_select(Some(id));
    d.sync_equipment(&mut preview, 0, &life).unwrap();
    let mut started = None;
    let mut frames = 0;
    for tick in 1..=410u64 {
        if tick == 61 {
            d.active.as_deref_mut().unwrap().0.set_mode(Mode::Closed);
            d.primary_button(true, &life);
        }
        life.begin_tick(Default::default(), Default::default());
        life.finish_tick(false, false, None);
        d.advance_use(&mut life, tick, false, None, Some(&mut preview))
            .unwrap();
        if started.is_none() && d.using_item() {
            started = Some(tick);
            d.primary_button(false, &life);
        }
        d.sync_equipment(&mut preview, tick, &life).unwrap();
        let elapsed = started.map(|s| tick - s);
        let sample = tick == 60 || matches!(elapsed, Some(60 | 240 | 340));
        if sample {
            let p = &mut d.active.as_deref_mut().unwrap().0;
            p.set_mode(Mode::Inventory);
            p.motion
                .advance(Instant::now() + std::time::Duration::from_secs(1), true);
        }
        preview.sample_pose(tick, 1.).unwrap();
        d.inspect(&preview, tick, Some(Stand), 1. / 60.).unwrap();
        if !sample {
            continue;
        }
        let done = elapsed == Some(340);
        assert_eq!(life.vitals().food, if done { 75 } else { 20 });
        assert_eq!(life.vitals().health, if done { 50 } else { 40 });
        let p = &d.active.as_deref().unwrap().0;
        assert_eq!(p.state.item(id).is_none(), done);
        let angles: &[f32] = if tick == 60 {
            &[0., 0.25, 0.5, 0.75, 1., 0.]
        } else {
            &[0.]
        };
        for &turn in angles {
            d.active.as_deref_mut().unwrap().0.turntable = turn;
            d.inspect(&preview, tick, Some(Stand), 0.25).unwrap();
            assert!(d.draw(r, &mut menu, preview.face_index(), None).unwrap());
            let packets = r.overlay_items(true);
            let held = packets
                .iter()
                .filter(|v| v[11] == (-3f32).to_bits() && v[27] >> 31 == 1)
                .count();
            assert_eq!(held == 0, done);
            assert!(packets.len() > held + 100);
            capture(r);
            frames += 1;
        }
        if done {
            // Hold the final pose while opening a real item card and
            // dismissing it over the portrait. The same press must never
            // reach the clothing underneath the full-screen backdrop.
            use winit::event::MouseButton::{Left, Right};
            let p = &mut d.active.as_deref_mut().unwrap().0;
            let rev = p.state.revision();
            let item = p
                .state
                .items()
                .iter()
                .find(|i| i.kind == 14 && i.place.is_some_and(|s| s.page == 2))
                .unwrap();
            let id = item.id;
            let b = p.layout.item(*item, &p.catalog).unwrap();
            p.cursor = Some([b.x + 6., b.y + 6.]);
            p.mouse(Right, true);
            p.mouse(Right, false);
            assert_eq!(p.context.unwrap().0, id);
            p.cursor = None;
            assert!(d.draw(r, &mut menu, preview.face_index(), None).unwrap());
            capture(r);
            let p = &mut d.active.as_deref_mut().unwrap().0;
            p.cursor = Some([225., 365.]);
            p.mouse(Left, true);
            p.mouse(Left, false);
            assert!(p.context.is_none());
            assert_eq!(p.state.revision(), rev);
            p.cursor = None;
            assert!(d.draw(r, &mut menu, preview.face_index(), None).unwrap());
            capture(r);
            frames += 2;
        }
    }
    assert_eq!(frames, 11);
}

/// Hold one pose while changing only the Inspect camera, page and marker.
pub(crate) fn stew_frame(
    d: &mut Dashboard,
    r: &mut Renderer,
    menu: &mut crate::gesture_menu::Menu,
    preview: &crate::Preview,
    scene: usize,
    active: bool,
) {
    use native_engine::stance::PlayerStance::Stand;
    let open = !matches!(scene, 0 | 6);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    p.set_mode(if open { Mode::Inventory } else { Mode::Closed });
    p.motion = Default::default();
    p.motion.bar = if open { 1. } else { 0. };
    p.motion.pages[0] = if scene == 2 { 0.8 } else { p.motion.bar };
    p.turntable = if scene == 3 { 0.25 } else { 0. };
    p.context = None;
    p.cursor = None;
    p.dirty = true;
    if matches!(scene, 4 | 7) {
        p.card_scroll.open(2);
        let id = p.state.items().iter().find(|i| i.kind == 1931).unwrap().id;
        p.context = Some((id, [490., 188.]));
    }
    p.orbit(Some(Stand), 0.25);
    d.inspect_tick = None;
    d.inspect(preview, 180, Some(Stand), 0.25).unwrap();
    if open && !active {
        // Simulate the cached triangles outliving the emitter that drew them.
        let p = &mut d.active.as_deref_mut().unwrap().0;
        let body = &mut p.portrait.as_mut().unwrap().body;
        body.steam.as_mut().unwrap().key.0 += 1;
    }
    assert!(d.draw(r, menu, preview.face_index(), None).unwrap());
    assert_eq!(r.portrait_camera().is_some(), open);
    if scene == 7 {
        let panel = &mut d.active.as_deref_mut().unwrap().0;
        panel.cursor = Some([490., 188.]);
        panel.wheel(winit::event::MouseScrollDelta::LineDelta(0., -1.));
        panel.cursor = Some([500., 55.]);
        panel.card_frame();
        panel.cursor = None;
        assert!(
            (panel.card_scroll.views[0].offset - 7.394_531_3).abs() < 0.001,
            "height change {:?}",
            panel.card_scroll.views[0]
        );
        assert!(d.draw(r, menu, preview.face_index(), None).unwrap());
    }
    // Also take the cache hit without changing the model or the list.
    assert!(d.draw(r, menu, preview.face_index(), None).unwrap());
    assert_eq!(r.portrait_camera().is_some(), open);
}

// Use the release rules and art, with a deterministic test-only inventory.
pub(crate) fn inspect_recipes(r: &mut Renderer, mut capture: impl FnMut(&mut Renderer)) {
    use serde_json::json;
    use winit::event::MouseButton::{Left, Right};
    let (mut d, mut preview, mut menu) =
        super::super::tests::local::load_with_menu("inventory/inventory.json", 42);
    menu.prepare(r, preview.gesture_ids(), true).unwrap();
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let mut raw: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("inventory/rules.json")).unwrap()).unwrap();
    raw["items"] = json!([
        {"id":1,"kind":337,"quality":0,"water":3,"place":{"page":2,"cell":[0,0]}},
        {"id":2,"kind":392,"place":{"page":2,"cell":[2,0]}},
        {"id":3,"kind":66,"place":{"page":2,"cell":[3,0]}},
        {"id":4,"kind":66,"place":{"page":2,"cell":[4,0]}},
        {"id":5,"kind":1931,"place":{"page":2,"cell":[2,1]}}
    ]);
    raw["shortcuts"] = json!([null, null, null, null, null, null, null, null]);
    let actor = Scenario::load(&serde_json::to_vec(&raw).unwrap())
        .unwrap()
        .spawn()
        .unwrap();
    d.active.as_deref_mut().unwrap().0.actor = actor.into();
    d.resize(r.dimensions(), 1.);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    p.set_mode(Mode::Inventory);
    let advance = |p: &mut Panel| {
        p.motion
            .advance(Instant::now() + Duration::from_secs(1), true);
    };
    advance(p);
    preview.sample_pose(0, 1.).unwrap();
    d.inspect(
        &preview,
        0,
        Some(native_engine::stance::PlayerStance::Stand),
        0.25,
    )
    .unwrap();
    let mut show = |d: &mut Dashboard| {
        assert!(d.draw(r, &mut menu, preview.face_index(), None).unwrap());
        capture(r);
    };

    let click = |d: &mut Dashboard, button, x, y| {
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.cursor = Some([x, y]);
        p.mouse(button, true);
        p.mouse(button, false);
    };
    click(&mut d, Right, 465., 171.);
    show(&mut d);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(p.context.unwrap().0, 1);
    p.cursor = Some([555., 271.]);
    p.dirty = true;
    show(&mut d);
    d.active.as_deref_mut().unwrap().0.mouse(Left, true);
    show(&mut d);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    p.mouse(Left, false);
    advance(p);
    assert_eq!(p.motion.selected, 1);
    show(&mut d);
    click(&mut d, Left, 840., 160.);
    show(&mut d);
    click(&mut d, Left, 1305., 735.);
    assert_eq!(d.active.as_deref().unwrap().0.state.revision(), 0);
    d.commit_item_input(
        1,
        true,
        &native_engine::Player::spawn([0.; 3]),
        Default::default(),
    );
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(
        p.state.item(1).unwrap().water,
        native_engine::life::WaterKind::Clean
    );
    assert!(p.state.item(2).is_none());
    p.select(0);
    advance(p);
    click(&mut d, Right, 615., 171.);
    show(&mut d);
    click(&mut d, Left, 680., 231.);
    d.commit_item_input(
        1,
        true,
        &native_engine::Player::spawn([0.; 3]),
        Default::default(),
    );
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(p.state.revision(), 2);
    assert_eq!(p.state.item(6).unwrap().kind, 393);
    assert_eq!(p.sounds.events.len(), 2);
    assert_eq!(p.sounds.events[1].cue, Cue::Rip);
    click(&mut d, Right, 565., 171.);
    show(&mut d);
    click(&mut d, Left, 250., 125.);
    click(&mut d, Right, 565., 225.);
    show(&mut d);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(p.context.unwrap().0, 5);
    p.cursor = Some([790., 92.]);
    p.wheel(winit::event::MouseScrollDelta::LineDelta(0., -1.));
    show(&mut d);
    assert!(d.active.as_deref().unwrap().0.card_scroll.views[0].offset > 0.);
}

pub(crate) fn inspect_wide_recipes(
    r: &mut Renderer,
    mut capture: impl FnMut(&mut Renderer, &mut crate::Preview),
) {
    use crate::character_capture::equipment::Loadout;
    use winit::{event::MouseButton::Left, keyboard::KeyCode};
    let (mut d, mut preview, mut menu) =
        super::super::tests::local::load_with_menu("inventory/inventory.json", 42);
    menu.prepare(r, preview.gesture_ids(), true).unwrap();
    preview.install(r).unwrap();
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let mut raw: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("inventory/rules.json")).unwrap()).unwrap();
    raw["items"] = serde_json::json!([
        {"id":1,"kind":337,"quality":0,"water":3,"place":{"page":2,"cell":[0,0]}},
        {"id":2,"kind":392,"place":{"page":2,"cell":[2,0]}},
        {"id":3,"kind":392,"place":{"page":2,"cell":[3,0]}}
    ]);
    raw["shortcuts"] = serde_json::json!([null, null, null, null, null, null, null, null]);
    let actor = Scenario::load(&serde_json::to_vec(&raw).unwrap())
        .unwrap()
        .spawn()
        .unwrap();
    d.active.as_deref_mut().unwrap().0.actor = actor.into();
    d.resize(r.dimensions(), 1.);
    assert!(
        preview
            .set_loadout(
                Loadout {
                    held: Some((1, 337)),
                    ..Default::default()
                },
                0,
                false
            )
            .unwrap()
    );
    preview.wait_for_held_probe();
    for tick in 0..=120 {
        preview.sample_pose(tick, 1.).unwrap();
    }
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert!(p.open_key(KeyCode::KeyY));
    p.motion
        .advance(Instant::now() + Duration::from_secs(2), true);
    let click = |d: &mut Dashboard, x, y| {
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.cursor = Some([x, y]);
        p.mouse(Left, true);
        p.mouse(Left, false);
    };
    let mut show = |d: &mut Dashboard| {
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.cursor = Some([3200., 710.]);
        p.dirty = true;
        assert!(d.draw(r, &mut menu, preview.face_index(), None).unwrap());
        capture(r, &mut preview);
    };
    show(&mut d);
    click(&mut d, 110., 335.);
    show(&mut d);
    click(&mut d, 1840., 210.);
    show(&mut d);
    click(&mut d, 3300., 1405.);
    show(&mut d);
    click(&mut d, 3300., 1405.);
    show(&mut d);

    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(p.craft.selected, Some(337));
    assert_eq!(p.craft.selected().unwrap().available, 2);
    p.cursor = Some([3290., 1370.]);
    p.dirty = true;
    p.recipe_hint(Instant::now() - Duration::from_secs(1));
    d.draw(r, &mut menu, preview.face_index(), None).unwrap();
    capture(r, &mut preview);
    click(&mut d, 3290., 1370.);
    d.commit_item_input(
        1,
        true,
        &native_engine::Player::spawn([0.; 3]),
        Default::default(),
    );
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(p.state.item(1).unwrap().quality, 100);
    assert_eq!(p.state.items().len(), 2);
    assert_eq!(p.sounds.events.len(), 1);
}
