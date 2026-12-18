//! Test fixture for the overlay supervisor. The catalog is deliberately
//! loaded independently of equipment while held models are being integrated.
use super::*;
use crate::gesture_menu::paint::sprite;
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
        portrait.draw(&mut packets, theme, layout::rect(0., 0., w, h), p, 0);
        packets.retain(|p| p[27] >> 31 == 1);
        assert_eq!(packets.is_empty(), id == 0);
        if id != 0 {
            let at = |q: &[u32; 32], j: usize| {
                glam::Vec2::new(f32::from_bits(q[j]), f32::from_bits(q[j + 1]))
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
                for j in [12, 16, 20] {
                    let xy = (at(q, j) - (lo + hi) * 0.5) * zoom + size * 0.5;
                    q[j..j + 2].copy_from_slice(&xy.to_array().map(f32::to_bits));
                }
            }
        }
        frames.push(packets);
    }
    (std::mem::take(&mut theme.rgba), frames)
}
