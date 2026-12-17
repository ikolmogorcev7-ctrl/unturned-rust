//! Offline-packed TextMeshPro distances for Latin. Cyrillic keeps the TTF
//! fallback installed by Font. No asset parsing or rasterization in the frame.
use super::{Font, Glyph, Region, SIDE, Theme};
use crate::character_cpu::{parse_generation, read_input};
use serde::Deserialize;
use std::path::Path;

const BASE_SIZE: f32 = 12.;
const ROWS: u32 = SIDE * 2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metrics {
    code: u8,
    advance: f32,
    bearing: [f32; 2],
    region: Region,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Face {
    schema: u8,
    sha256: String,
    point_size: f32,
    ascent: f32,
    descent: f32,
    spacing: f32,
    padding: u32,
    gradient: f32,
    shadow_offset: f32,
    shadow_dilate: f32,
    shadow_ratio: f32,
    glyphs: Vec<Metrics>,
}

impl Face {
    fn valid(&self) -> bool {
        if self.schema != 1
            || self.glyphs.len() != 95
            || !(32.0..=192.).contains(&self.point_size)
            || !(0.0..=256.).contains(&self.ascent)
            || !(-128.0..=0.).contains(&self.descent)
            || !(0.0..=10.).contains(&self.spacing)
            || !(6..=32).contains(&self.padding)
            || !(1.0..=128.).contains(&self.gradient)
            || [self.shadow_offset, self.shadow_dilate, self.shadow_ratio]
                .iter()
                .any(|v| !(0.0..=1.).contains(v))
        {
            return false;
        }
        let mut seen = [false; 95];
        self.glyphs.iter().all(|g| {
            let [x, y, w, h] = g.region;
            (32..=126).contains(&g.code)
                && !std::mem::replace(&mut seen[(g.code - 32) as usize], true)
                && (1.0..=256.).contains(&g.advance)
                && g.bearing.iter().all(|v| v.abs() <= 256.)
                && if g.code == 32 {
                    g.region == [0; 4]
                } else {
                    w > 2 * self.padding
                        && h > 2 * self.padding
                        && x.checked_add(w).is_some_and(|v| v <= SIDE)
                        && y.checked_add(h).is_some_and(|v| v <= ROWS)
                }
        })
    }
}

impl Font {
    pub(in crate::dashboard) fn install_distance(
        &mut self,
        path: &Path,
        key: &str,
        theme: &mut Theme,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let face: Face = serde_json::from_slice(&read_input(
            &path.with_file_name("glyphs.json"),
            "dashboard font metrics",
            32768,
            Some(parse_generation(key)?),
        )?)?;
        let top = (theme.rgba.len() / (4 * SIDE as usize)) as u32;
        // One more 512² page is shared by all textured equipment.
        if !face.valid() || top + ROWS > 9 * SIDE {
            return Err("Invalid dashboard font metrics".into());
        }
        let len = (SIDE * ROWS) as usize;
        let data = read_input(
            &path.with_file_name("glyphs.r8"),
            "dashboard font atlas",
            len,
            Some(parse_generation(&face.sha256)?),
        )?;
        if data.len() != len {
            return Err("Invalid dashboard font length".into());
        }
        theme.rgba.reserve(4 * len);
        for v in data {
            theme.rgba.extend_from_slice(&[255, 255, 255, v]);
        }
        let unit = BASE_SIZE / face.point_size;
        let baseline = (face.ascent + face.descent) * 0.5;
        let pad = face.padding as f32;
        self.baseline = baseline * unit;
        self.shadow_y = face.shadow_offset * face.shadow_ratio * face.gradient * unit;
        self.shadow_expand = face.shadow_dilate * face.shadow_ratio * 0.25;
        for m in face.glyphs {
            let [x, y, w, h] = m.region;
            self.glyphs.insert(
                char::from(m.code),
                Glyph {
                    region: [x, y + top, w, h],
                    // TMP normalSpacingOffset is in hundredths of an em.
                    advance: m.advance * unit + face.spacing * BASE_SIZE * 0.01,
                    offset: [(m.bearing[0] - pad) * unit, (-m.bearing[1] - pad) * unit],
                    texel_size: unit,
                    distance_scale: std::f32::consts::SQRT_2 * face.gradient * unit,
                },
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_missing_duplicate_or_out_of_bounds_glyphs_before_upload() {
        let mut face = Face {
            schema: 1,
            sha256: String::new(),
            point_size: 89.,
            ascent: 80.,
            descent: -19.,
            spacing: 1.,
            padding: 10,
            gradient: 41.,
            shadow_offset: 0.15,
            shadow_dilate: 0.15,
            shadow_ratio: 0.92,
            glyphs: (32..=126)
                .map(|code| Metrics {
                    code,
                    advance: 30.,
                    bearing: [1., 32.],
                    region: if code == 32 { [0; 4] } else { [0, 0, 45, 57] },
                })
                .collect(),
        };
        assert!(face.valid());
        face.glyphs[1].region[0] = u32::MAX;
        assert!(!face.valid());
        face.glyphs[1].region[0] = 0;
        face.glyphs[1].code = 32;
        assert!(!face.valid());
        face.glyphs[1].code = 33;
        face.glyphs.pop();
        assert!(!face.valid());
    }
}
