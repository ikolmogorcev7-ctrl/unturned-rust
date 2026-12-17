//! Small, original geometric symbols. Coordinates are fractions of the icon.
//! Temporary front-view outfit preview reads the selected face and worn pages.
use super::*;

const CHARCOAL: Ink = [0.036, 0.038, 0.044, 1.];
const BLACK: Ink = [0.012, 0.013, 0.016, 1.];
const GREY: Ink = [0.16, 0.16, 0.17, 1.];
const ORANGE: Ink = [0.95, 0.22, 0.018, 1.];

impl Canvas<'_> {
    pub(super) fn tab_icon(&mut self, r: Rect, index: usize) {
        if let Some(art) = self.art {
            let name = ["inventory", "crafting", "skills", "information"][index];
            self.image(r, art.region(name), foreground());
            return;
        }
        let mut block = |x: f32, y: f32, w: f32, h: f32| {
            self.fill(
                rect(
                    r.x + x * r.width,
                    r.y + y * r.height,
                    w * r.width,
                    h * r.height,
                ),
                RED,
                1.,
            )
        };
        match index {
            0 => {
                block(0.1, 0.22, 0.8, 0.72);
                block(0.32, 0.05, 0.36, 0.18);
                block(0., 0.38, 1., 0.28);
            }
            1 => {
                block(0.42, 0.1, 0.16, 0.88);
                block(0.08, 0.04, 0.84, 0.28);
            }
            2 => {
                block(0.4, 0.12, 0.2, 0.86);
                for i in 0..5 {
                    let dx = i as f32 * 0.08;
                    block(0.4 - dx, 0.04 + dx, 0.2 + dx * 2., 0.1);
                }
            }
            _ => {
                block(0.14, 0.05, 0.72, 0.94);
                block(0.04, 0.24, 0.92, 0.12);
                block(0.04, 0.64, 0.92, 0.12);
            }
        }
    }
    pub(super) fn icon(&mut self, b: Rect, entry: &Entry, turn: u8, opacity: f32) {
        let icon = entry.icon;
        if let Some(art) = self.art {
            let mut item = sprite(
                self.size,
                area(b),
                art.item_region(entry.definition.id),
                [1., 1., 1., opacity],
                0.,
            );
            item[24] = u32::from(turn);
            self.list.push(item);
            return;
        }
        let mut draw = |mut x: f32, mut y: f32, mut w: f32, mut h: f32, mut color: Ink| {
            color[3] *= opacity;
            for _ in 0..turn {
                (x, y, w, h) = (1. - y - h, x, h, w);
            }
            self.fill(
                rect(
                    b.x + b.width * x,
                    b.y + b.height * y,
                    b.width * w,
                    b.height * h,
                ),
                color,
                1.,
            );
        };
        match icon {
            Icon::Other => unreachable!("schema 1 requires a fallback icon"),
            Icon::Pack => {
                draw(0.38, 0.05, 0.24, 0.17, CHARCOAL);
                draw(0.24, 0.14, 0.52, 0.79, ORANGE);
                draw(0.24, 0.28, 0.52, 0.1, [0.58, 0.11, 0., 1.]);
                draw(0.32, 0.56, 0.36, 0.25, [1., 0.34, 0.025, 1.]);
                draw(0.32, 0.56, 0.36, 0.045, CHARCOAL);
            }
            Icon::Shirt | Icon::Vest => {
                let vest = icon == Icon::Vest;
                draw(0.22, 0.12, 0.56, 0.79, if vest { GREY } else { CHARCOAL });
                if vest {
                    draw(0.25, 0.17, 0.5, 0.71, CHARCOAL);
                    for i in 0..3 {
                        draw(0.26 + 0.17 * i as f32, 0.52, 0.14, 0.27, GREY);
                    }
                } else {
                    draw(0.05, 0.12, 0.9, 0.31, CHARCOAL);
                }
                draw(0.4, 0.11, 0.2, 0.13, BLACK);
            }
            Icon::Pants => {
                for x in [0.18, 0.52] {
                    draw(x, 0.11, 0.3, 0.83, CHARCOAL);
                    draw(x, 0.82, 0.3, 0.12, GREY);
                }
                draw(0.18, 0.07, 0.64, 0.33, BLACK);
                draw(0.43, 0.095, 0.14, 0.07, GREY);
            }
            Icon::Milk | Icon::Juice => {
                let ink = if icon == Icon::Milk {
                    [0.04, 0.32, 0.65, 1.]
                } else {
                    ORANGE
                };
                draw(0.19, 0.12, 0.62, 0.82, WHITE);
                draw(0.19, 0.28, 0.62, 0.52, ink);
                draw(0.32, 0.05, 0.36, 0.08, WHITE);
                draw(0.4, 0.44, 0.2, 0.14, WHITE);
            }
            Icon::Water => {
                draw(0.29, 0.25, 0.42, 0.68, [0.48, 0.82, 0.93, 1.]);
                draw(0.39, 0.1, 0.22, 0.19, WHITE);
                draw(0.34, 0.05, 0.32, 0.12, [0., 0.21, 0.58, 1.]);
                draw(0.29, 0.45, 0.42, 0.28, [0.04, 0.32, 0.65, 1.]);
            }
            Icon::Medkit => {
                draw(0.32, 0.1, 0.36, 0.25, BLACK);
                draw(0.05, 0.22, 0.9, 0.61, [0.72, 0.015, 0.012, 1.]);
                draw(0.05, 0.25, 0.9, 0.06, [1., 0.095, 0.08, 1.]);
                draw(0.18, 0.47, 0.64, 0.12, WHITE);
                draw(0.46, 0.44, 0.08, 0.18, GREY);
            }
            Icon::Bandage | Icon::Tape => {
                draw(
                    0.15,
                    0.21,
                    0.7,
                    0.62,
                    if icon == Icon::Tape { GREY } else { WHITE },
                );
                draw(0.23, 0.21, 0.09, 0.62, [0.55, 0.52, 0.5, 1.]);
                draw(0.58, 0.32, 0.19, 0.36, CHARCOAL);
            }
            Icon::Cloth | Icon::Metal => {
                draw(
                    0.1,
                    0.15,
                    0.8,
                    0.7,
                    if icon == Icon::Metal {
                        GREY
                    } else {
                        [0.78, 0.66, 0.57, 1.]
                    },
                );
                draw(0.1, 0.15, 0.8, 0.08, WHITE);
                draw(0.1, 0.77, 0.8, 0.08, CHARCOAL);
            }
        }
    }

    pub(super) fn portrait(&mut self, p: &Panel, r: Rect, face: usize) {
        let worn = |icon| p.state.worn().any(|(i, _)| p.catalog[&i.kind].icon == icon);
        let skin = self.theme.swatch;
        let s = (r.width / 8.4).min(r.height / 13.);
        let cx = r.x + r.width * 0.5;
        let top = r.y + (r.height - 10.9 * s) * 0.5;
        let block = |x: f32, y: f32, w: f32, h: f32| rect(cx + x * s, top + y * s, w * s, h * s);
        let shirt = if worn(Icon::Shirt) { CHARCOAL } else { skin };
        let pants = if worn(Icon::Pants) { BLACK } else { skin };
        if worn(Icon::Pack) {
            self.fill(block(-2.27, 2.77, 4.54, 4.), ORANGE, 4.);
        }
        for x in [-1.46, 0.035] {
            self.fill(block(x, 6.52, 1.425, 4.3), pants, 0.);
            if worn(Icon::Pants) {
                self.fill(block(x, 10.36, 1.425, 0.46), CHARCOAL, 0.);
            }
        }
        self.fill(block(-1.5, 2.8, 3., 4.), shirt, 0.);
        for x in [-2.7, 1.53] {
            self.fill(block(x, 2.91, 1.17, 3.8), skin, 0.);
            self.fill(block(x, 2.91, 1.17, 1.42), shirt, 0.);
        }
        if worn(Icon::Vest) {
            self.fill(block(-1.6, 3., 3.2, 3.4), [0.063, 0.065, 0.072, 1.], 0.);
            for n in 0..3 {
                self.fill(block(-1.48 + n as f32, 4.87, 0.9, 1.24), CHARCOAL, 1.);
                self.fill(block(-1.48 + n as f32, 4.87, 0.9, 0.18), GREY, 1.);
            }
            self.fill(block(-1.15, 3.54, 2.3, 0.6), CHARCOAL, 1.);
        }
        if worn(Icon::Pack) {
            for x in [-1.53, 1.23] {
                self.fill(block(x, 2.8, 0.3, 2.05), ORANGE, 0.);
            }
        }
        self.fill(block(-1.27, 0.3, 2.54, 2.54), skin, 0.);
        if let Some(region) = self.theme.style.faces.get(face) {
            self.image(block(-1.26, 0.31, 2.52, 2.52), *region, WHITE);
        }
    }
}
