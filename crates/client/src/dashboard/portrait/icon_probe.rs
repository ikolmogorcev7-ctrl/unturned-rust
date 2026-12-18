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
