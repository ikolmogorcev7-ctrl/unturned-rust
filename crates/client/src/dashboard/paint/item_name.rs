//! Hover names share one layout and text treatment across item types.
//! Sources: Glazier_uGUI.CreateTooltip, GlazierUtils_uGUI.GetCharacterSpacing
//! and the Font_Tooltip material. No input, placement or item ID logic here.
use super::*;

fn hint_rect(point: [f32; 2], size: [f32; 2], width: f32, scale: f32) -> Rect {
    let w = width.min(size[0]);
    let h = (26. * scale).min(size[1]);
    let x = if point[0] > size[0] * 0.7 {
        point[0] - 10. * scale - w
    } else {
        point[0] + 30. * scale
    };
    rect(
        x.clamp(0., size[0] - w),
        point[1].clamp(0., size[1] - h),
        w,
        h,
    )
}

impl Canvas<'_> {
    pub(super) fn item_name(&mut self, point: [f32; 2], entry: &Entry) {
        self.outlined_hint(point, &entry.name, entry.rarity().ink());
    }

    pub(super) fn outlined_hint(&mut self, point: [f32; 2], text: &str, ink: Ink) {
        let s = self.s;
        let mut metrics = self.font.metrics();
        metrics.spacing += 15.;
        let mut line = [crate::renderer::card_text::Line::EMPTY];
        if metrics.layout(text, 12., f32::MAX, &mut line).is_err() {
            return;
        }
        let width = line[0].width * s;
        let r = inset(hint_rect(point, self.size, width + 10. * s, s), 5. * s);
        let style = TextStyle {
            tracking: 12. * 0.15 * s,
            outlined: text.chars().all(|c| self.font.get(c).distance_scale > 0.),
            ..Default::default()
        };
        if !style.outlined {
            // Coverage-only fallback (including Cyrillic).
            let black = [0., 0., 0., 1.];
            for (dx, dy) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
                let row = Rect {
                    y: r.y + dy * s,
                    ..r
                };
                self.glyphs(row, text, black, s, r.x + dx * s, style);
            }
        }
        if style.outlined {
            let baseline = r.y + r.height * 0.5 + self.font.baseline * s;
            let result = metrics.visit(text, &line[0], 12., |_, ch, x| {
                self.letter(ch, [r.x + x * s, baseline], ink, s, style);
            });
            debug_assert!(result.is_ok());
        } else {
            self.glyphs(r, text, ink, s, r.x, style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tip_flips_to_left_in_last_thirty_percent_and_stays_inside() {
        let size = [1600., 900.];
        assert_eq!(hint_rect([1120., 150.], size, 100., 1.).x, 1150.);
        let left = hint_rect([1121., 899.], size, 100., 1.);
        assert_eq!(left.x, 1011.);
        assert_eq!(left.y + left.height, 900.);
        assert_eq!(Rarity::Common.ink(), WHITE);
        assert_eq!(Rarity::Legendary.ink(), portrait::ink([200, 50, 250]));
    }

    #[test]
    fn long_names_stay_inside_the_viewport_at_every_corner() {
        for size in [[1280., 720.], [3440., 1440.]] {
            for s in [0.75, 1., 1.5, 2.] {
                for x in [0., size[0]] {
                    for y in [0., size[1]] {
                        let b = hint_rect([x, y], size, 1800. * s, s);
                        assert!(b.x >= 0. && b.y >= 0.);
                        assert!(b.x + b.width <= size[0] && b.y + b.height <= size[1]);
                    }
                }
            }
        }
    }
}
