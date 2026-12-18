//! Rasterize once at startup into unoccupied rows of the existing overlay atlas.
//! Only the bounded Latin and Cyrillic repertoire is resident.
mod distance;
use crate::gesture_menu::theme::{Region, SIDE, Theme};
use ab_glyph::{Font as _, FontRef, ScaleFont, point};
use std::collections::BTreeMap;

pub(super) struct Glyph {
    pub region: Region,
    pub offset: [f32; 2],
    pub advance: f32,
    raw_advance: f32,
    pub texel_size: f32,
    pub distance_scale: f32,
}
pub(super) struct Font {
    glyphs: BTreeMap<char, Glyph>,
    pub cell: Region,
    pub send: Region,
    pub baseline: f32,
    pub line_box: f32,
    pub line_step: f32,
    pub shadow_y: f32,
    pub shadow_expand: f32,
    point_size: f32,
    spacing: f32,
    pairs: BTreeMap<(char, char), f32>,
    // Packed and original SDF padding differ. Keep both in font units.
    pub padding: f32,
    pub source_padding: f32,
    pub italic_shear: f32,
}

pub(super) fn item_letter(c: char) -> bool {
    c == ' ' || c.is_ascii_graphic() || c.is_alphanumeric()
}

impl Font {
    pub(super) fn covers(&self, name: &str) -> bool {
        name.chars().all(|c| self.glyphs.contains_key(&c))
    }

    pub fn get(&self, c: char) -> &Glyph {
        self.glyphs.get(&c).unwrap_or(&self.glyphs[&'?'])
    }
    pub fn metrics(
        &self,
    ) -> crate::renderer::card_text::Metrics<
        impl Fn(char) -> Option<f32> + '_,
        impl Fn(char, char) -> f32 + '_,
    > {
        crate::renderer::card_text::Metrics {
            point_size: self.point_size,
            spacing: self.spacing,
            advance: |c| Some(self.get(c).raw_advance),
            pair: |l, r| self.pairs.get(&(l, r)).copied().unwrap_or_default(),
        }
    }

    pub fn width(&self, text: &str, scale: f32) -> f32 {
        text.chars().map(|c| self.get(c).advance * scale).sum()
    }
    pub fn install(bytes: &[u8], theme: &mut Theme) -> Result<Self, String> {
        let ttf = FontRef::try_from_slice(bytes).map_err(|_| "Invalid inventory font")?;
        let font = ttf.as_scaled(ttf.pt_to_px_scale(18.).ok_or("Missing font metrics")?);
        let mut x = 1;
        let mut y = theme.style.first_free_row();
        let mut row = 0;
        let mut reserve = |w: u32, h: u32| -> Result<Region, String> {
            if w > SIDE - 2 || h > SIDE - 2 {
                return Err("Oversized UI glyph".into());
            }
            if x + w >= SIDE {
                x = 1;
                y += row + 2;
                row = 0;
            }
            if y + h >= SIDE {
                return Err("Not enough unused rows in UI theme".into());
            }
            let region = [x, y, w, h];
            row = row.max(h);
            x += w + 2;
            Ok(region)
        };
        let mut pixel = |x: u32, y: u32, alpha: f32| {
            let at = ((y * SIDE + x) * 4) as usize;
            theme.rgba[at..at + 4].copy_from_slice(&[
                255,
                255,
                255,
                (alpha.clamp(0., 1.) * 255.).round() as u8,
            ]);
        };
        let mut glyphs = BTreeMap::new();
        // Font metrics in logical pixels relative to the centre of the text row.
        let baseline = (font.ascent() + font.descent()) * 0.5;
        for c in (' '..='~').chain('А'..='я').chain(['Ё', 'ё']) {
            let id = font.glyph_id(c);
            if id.0 == 0 {
                return Err("Missing required UI glyph".into());
            }
            let mut glyph = Glyph {
                region: [0; 4],
                offset: [0.; 2],
                advance: font.h_advance(id) * 0.5,
                raw_advance: font.h_advance(id) * 0.5,
                texel_size: 0.5,
                distance_scale: 0.,
            };
            if let Some(shape) =
                font.outline_glyph(id.with_scale_and_position(font.scale(), point(0., 0.)))
            {
                let bounds = shape.px_bounds();
                let [x, y, w, h] = reserve(bounds.width() as u32, bounds.height() as u32)?;
                glyph.region = [x, y, w, h];
                glyph.offset = [bounds.min.x * 0.5, bounds.min.y * 0.5];
                shape.draw(|i, j, v| pixel(x + i, y + j, v));
            }
            glyphs.insert(c, glyph);
        }
        // Reusable rounded cell outline and paper arrow, both tintable.
        let cell = reserve(48, 48)?;
        for j in 0..48 {
            for i in 0..48 {
                let dx = (i as f32 - 23.5).abs() - 16.;
                let dy = (j as f32 - 23.5).abs() - 16.;
                let dist = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - 7.;
                pixel(cell[0] + i, cell[1] + j, 1.3 - dist.abs());
            }
        }
        let send = reserve(20, 20)?;
        for j in 0..20 {
            for i in 0..20 {
                let dy = (j as f32 - 9.5).abs();
                // Inset the arrow one texel. The swept tail and the centre
                // notch meet at the back of each wing.
                let x = i as f32 + 0.5;
                let tip = 19.5 - 2. * dy;
                let tail = 1. + (9. - dy) * 0.3;
                let notch = 10.5 - 3. * dy;
                let coverage = (tip - x).min(x - tail.max(notch)) + 0.5;
                pixel(send[0] + i, send[1] + j, coverage);
            }
        }
        Ok(Self {
            glyphs,
            cell,
            send,
            baseline: baseline * 0.5,
            line_box: 18.,
            line_step: 18.,
            shadow_y: 1.,
            shadow_expand: 0.,
            point_size: 12.,
            spacing: 0.,
            pairs: BTreeMap::new(),
            padding: 0.,
            source_padding: 0.,
            italic_shear: 0.,
        })
    }
}
