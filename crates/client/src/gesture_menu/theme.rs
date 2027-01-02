//! Client-side theme. Local pixels stay outside the executable and Git.
//! SDK c8f74c43 PlayerLifeUI:1897–2048, GlazierButton_uGUI:302–324,376–383.
use super::layout::Rect;
use crate::Preview;
use crate::character_cpu::{parse_generation, read_input};
use serde::Deserialize;
use std::path::Path;

pub(crate) const SIDE: u32 = 512;
pub(crate) type Region = [u32; 4];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    schema: u8,
    style_sha256: String,
    face_origin: [u32; 2],
    skin: [u8; 4],
    swatch: [u8; 3],
    selectable: u8,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Style {
    schema: u8,
    sha256: String,
    pub buttons: [Region; 3],
    pub controls: Option<Controls>,
    pub cursor: Region,
    pub lock: Region,
    pub faces: [Region; 32],
    pub labels: Vec<Label>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Controls {
    pub track: Region,
    pub craft: Option<[Region; 17]>,
    pub background: [u8; 3],
    pub foreground: [u8; 3],
    pub font: [u8; 3],
    pub bad: [u8; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Label {
    pub id: String,
    pub variants: [Region; 3],
}

pub(crate) struct Theme {
    pub width: u32,
    pub style: Style,
    pub rgba: Vec<u8>,
    pub selectable: usize,
    pub swatch: [f32; 4],
    pub face_origin: [u32; 2],
}

fn fits([x, y, w, h]: Region) -> bool {
    w > 0
        && h > 0
        && x.checked_add(w).is_some_and(|r| r <= SIDE)
        && y.checked_add(h).is_some_and(|b| b <= SIDE)
}

impl Style {
    fn regions(&self) -> impl Iterator<Item = &Region> {
        self.buttons
            .iter()
            .chain([&self.cursor, &self.lock])
            .chain(&self.faces)
            .chain(self.labels.iter().flat_map(|l| &l.variants))
            .chain(self.controls.iter().map(|c| &c.track))
            .chain(
                self.controls
                    .iter()
                    .filter_map(|c| c.craft.as_ref())
                    .flatten(),
            )
    }
    pub(crate) fn first_free_row(&self) -> u32 {
        self.regions().map(|r| r[1] + r[3]).max().unwrap_or(0) + 2
    }
    fn validate(&self) -> Result<(), String> {
        if self.schema != 1
            || self.labels.len() > crate::animation_set::MAX_OVERLAYS
            || self
                .buttons
                .into_iter()
                .chain([self.cursor, self.lock])
                .any(|r| !fits(r) || r[2..] != [20, 20])
            || self.controls.as_ref().is_some_and(|c| {
                c.track[2..] != [8, 8]
                    || c.craft.is_some_and(|icons| {
                        icons
                            .iter()
                            .zip([40; 14].into_iter().chain([20; 3]))
                            .any(|(r, n)| r[2..] != [n, n])
                    })
            })
            || self.faces.iter().any(|&r| !fits(r) || r[2..] != [16, 16])
        {
            return Err("Invalid gesture atlas sprites".into());
        }
        let mut used = Vec::new();
        for r in self.regions() {
            let &[x, y, w, h] = r;
            if !fits(*r)
                || used
                    .iter()
                    .any(|&[a, b, c, d]: &Region| x < a + c && a < x + w && y < b + d && b < y + h)
            {
                return Err("Overlapping or invalid menu atlas region".into());
            }
            used.push(*r);
        }
        let mut ids = std::collections::BTreeSet::new();
        if self.labels.iter().any(|l| {
            !ids.insert(&l.id)
                || !(1..=48).contains(&l.id.len())
                || !l
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                || l.variants
                    .iter()
                    .any(|&r| !fits(r) || r[2] > 300 || r[3] > 60)
        }) {
            return Err("Invalid gesture label".into());
        }
        Ok(())
    }
}

impl Theme {
    pub fn load(
        path: &Path,
        key: &str,
        preview: &mut Preview,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let dir = path.parent().ok_or("Missing theme directory")?;
        let p: Profile = serde_json::from_slice(&read_input(
            path,
            "menu profile",
            2048,
            Some(parse_generation(key)?),
        )?)?;
        let style: Style = serde_json::from_slice(&read_input(
            &dir.join("style.json"),
            "menu style",
            16384,
            Some(parse_generation(&p.style_sha256)?),
        )?)?;
        style.validate()?;
        let selectable = usize::from(p.selectable);
        if p.schema != 1 || !(1..=style.faces.len()).contains(&selectable) {
            return Err("Invalid local face count".into());
        }
        let length = (SIDE * SIDE * 4) as usize;
        let rgba = read_input(
            &dir.join("atlas.rgba"),
            "menu atlas",
            length,
            Some(parse_generation(&style.sha256)?),
        )?;
        if rgba.len() != length {
            return Err("Truncated gesture atlas".into());
        }
        let mut layers = Vec::with_capacity(selectable);
        for &[x, y, w, h] in &style.faces[..selectable] {
            let mut face = Vec::with_capacity((w * h * 4) as usize);
            for row in y..y + h {
                let start = ((row * SIDE + x) * 4) as usize;
                face.extend_from_slice(&rgba[start..start + (w * 4) as usize]);
            }
            layers.push(face);
        }
        preview.prepare_faces(&layers, p.face_origin, p.skin)?;
        let [r, g, b] = p.swatch.map(|value| {
            let v = f32::from(value) / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        Ok(Self {
            width: SIDE,
            style,
            rgba,
            selectable,
            swatch: [r, g, b, 1.],
            face_origin: p.face_origin,
        })
    }
}
pub(crate) fn centered(b: Rect, width: f32, height: f32) -> [f32; 4] {
    [
        b.x + (b.width - width) * 0.5,
        b.y + (b.height - height) * 0.5,
        width,
        height,
    ]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_track_uses_the_same_bounds_and_font_reservation_as_the_theme() {
        let faces: Vec<_> = (0..32).map(|i| [16 * i, 20, 16, 16]).collect();
        let mut input = serde_json::json!({
            "schema": 1, "sha256": "unused", "labels": [], "faces": faces,
            "buttons": [[0,0,20,20], [20,0,20,20], [40,0,20,20]],
            "cursor": [60,0,20,20], "lock": [80,0,20,20],
        });
        let old: Style = serde_json::from_value(input.clone()).unwrap();
        old.validate().unwrap();
        assert_eq!(old.first_free_row(), 38);
        input["controls"] = serde_json::json!({
            "track":[100,40,8,8], "font":[1,2,3], "bad":[4,5,6],
            "background":[7,8,9], "foreground":[10,11,12],
        });
        let current: Style = serde_json::from_value(input.clone()).unwrap();
        current.validate().unwrap();
        assert_eq!(current.first_free_row(), 50);
        for r in [
            [99, 0, 8, 8],
            [0, 35, 8, 8],
            [505, 40, 8, 8],
            [100, 40, 8, 7],
            [u32::MAX, 0, 8, 8],
        ] {
            input["controls"]["track"] = serde_json::json!(r);
            let invalid: Style = serde_json::from_value(input.clone()).unwrap();
            assert!(invalid.validate().is_err());
        }
    }

    #[test]
    fn atlas_regions_require_complete_nonempty_rows() {
        assert!(fits([496, 496, 16, 16]));
        for rect in [
            [497, 496, 16, 16],
            [0, u32::MAX, 1, 1],
            [0, 0, 20, 0],
            [0, 0, 0, 20],
            [0, 0, SIDE + 1, 1],
        ] {
            assert!(!fits(rect));
        }
    }
}
