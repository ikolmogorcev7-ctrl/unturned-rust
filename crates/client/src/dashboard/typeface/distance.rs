//! Offline-packed TextMeshPro distances for the item catalogue. Chat keeps the TTF
//! fallback installed by Font. No asset parsing or rasterization in the frame.
use super::{Font, Glyph, Region, SIDE, Theme};
use crate::character_cpu::{parse_generation, read_input};
use serde::Deserialize;
use std::path::Path;

const BASE_SIZE: f32 = 12.;
const ROWS: u32 = SIDE * 2;

// One initial theme, the dashboard (including equipment), then two glyph
// pages. Compute the offset from bounded full pages, before narrowing.
fn glyph_top(bytes: usize) -> Option<u32> {
    let page = (SIDE * SIDE * 4) as usize;
    let count = bytes / page;
    (bytes.is_multiple_of(page)
        && (1..=1 + (crate::dashboard::MAX_ART_ROWS / SIDE) as usize).contains(&count))
    .then(|| count as u32 * SIDE)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metrics {
    code: u32,
    advance: f32,
    bearing: [f32; 2],
    region: Region,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Typography {
    line_height: f32,
    source_padding: f32,
    italic_shear: f32,
    pairs: Vec<(char, char, f32)>,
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
    typography: Option<Typography>,
}

impl Face {
    fn valid(&self) -> bool {
        if self.schema != 1
            || !(95..=256).contains(&self.glyphs.len())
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
        let mut seen = std::collections::BTreeSet::new();
        self.glyphs.iter().all(|g| {
            let [x, y, w, h] = g.region;
            char::from_u32(g.code).is_some_and(super::item_letter)
                && seen.insert(g.code)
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
        }) && (32..=126).all(|code| seen.contains(&code))
            && self.typography.as_ref().is_none_or(|t| {
                // Fixed 32 KiB manifest cap is enforced before deserializing. One
                // unique record per ordered pair, referencing the loaded face only.
                let mut keys = std::collections::BTreeSet::new();
                let advances: std::collections::BTreeMap<_, _> =
                    self.glyphs.iter().map(|g| (g.code, g.advance)).collect();
                (0.5..=2.).contains(&(t.line_height / self.point_size))
                    && (self.padding as f32..=128.).contains(&t.source_padding)
                    && (0.0..=1.).contains(&t.italic_shear)
                    && t.pairs.iter().all(|&(left, right, amount)| {
                        keys.insert((left, right))
                            && seen.contains(&u32::from(right))
                            && advances.get(&u32::from(left)).is_some_and(|step| {
                                amount.abs() <= self.point_size && amount + step > 0.
                            })
                    })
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
        let top = glyph_top(theme.rgba.len()).ok_or("Invalid dashboard page count")?;
        if !face.valid() {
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
        self.line_box = (face.ascent - face.descent) * unit;
        // Legacy sheets store neither the line height nor ordered pairs.
        self.line_step = BASE_SIZE * (102.341_31 / 89.);
        self.point_size = face.point_size;
        self.spacing = face.spacing;
        self.padding = pad;
        self.pairs.clear();
        self.italic_shear = 0.;
        self.source_padding = pad;
        if let Some(t) = face.typography {
            self.line_step = t.line_height * unit;
            self.italic_shear = t.italic_shear;
            self.source_padding = t.source_padding;
            self.pairs
                .extend(t.pairs.into_iter().map(|(a, b, x)| ((a, b), x)));
        }
        // Keep the coverage fallback in the same point units for mixed runs.
        for glyph in self.glyphs.values_mut() {
            glyph.raw_advance = glyph.advance / unit;
        }
        self.shadow_y = face.shadow_offset * face.shadow_ratio * face.gradient * unit;
        self.shadow_expand = face.shadow_dilate * face.shadow_ratio * 0.25;
        for m in face.glyphs {
            let [x, y, w, h] = m.region;
            self.glyphs.insert(
                char::from_u32(m.code).ok_or("Invalid dashboard character")?,
                Glyph {
                    region: [x, y + top, w, h],
                    // TMP normalSpacingOffset is in hundredths of an em.
                    raw_advance: m.advance,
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
    fn theme_and_seven_art_pages_leave_space_for_both_glyph_pages() {
        let page = (SIDE * SIDE * 4) as usize;
        assert_eq!(glyph_top(page * 7), Some(SIDE * 7));
        assert_eq!(glyph_top(page * 8).unwrap() + ROWS, SIDE * 10);
        for size in [0, page - 1, page * 8 + 1, page * 9, usize::MAX] {
            assert_eq!(glyph_top(size), None);
        }
    }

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
            typography: None,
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
        let mut t = Typography {
            line_height: 102.,
            source_padding: 41.,
            italic_shear: 0.35,
            pairs: vec![('A', 'V', -3.)],
        };
        face.typography = Some(t);
        assert!(face.valid());
        t = face.typography.take().unwrap();
        for bad in [
            ('A', 'V', -1.),
            ('A', 'B', -30.),
            ('è', 'A', 1.),
            ('X', 'è', 1.),
            ('Z', 'X', f32::NAN),
        ] {
            t.pairs.push(bad);
            face.typography = Some(t);
            assert!(!face.valid());
            t = face.typography.take().unwrap();
            t.pairs.pop();
        }
        t.source_padding = 9.;
        face.typography = Some(t);
        assert!(!face.valid());
        face.typography = None;
        face.glyphs[1].region[0] = u32::MAX;
        assert!(!face.valid());
        face.glyphs[1].region[0] = 0;
        face.glyphs[1].code = 32;
        assert!(!face.valid());
        face.glyphs[1].code = 33;
        let last = face.glyphs.last_mut().unwrap();
        last.code = u32::from('è');
        assert!(!face.valid()); // Missing ASCII tilde, even with 95 glyphs.
        face.glyphs.push(Metrics {
            code: 126,
            advance: 10.,
            bearing: [1., 12.],
            region: [0, 0, 34, 34],
        });
        assert!(face.valid());
        face.glyphs.swap(94, 95);
        for invalid in [126, 0, 127, 0xd800, 0x202e, u32::MAX] {
            face.glyphs[95].code = invalid;
            assert!(!face.valid());
        }
    }
}
