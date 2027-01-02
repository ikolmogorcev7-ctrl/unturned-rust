//! PlayerDashboardInventoryUI.cs:2594-2687 and SleekSlot.cs:107-121.
use super::*;

pub(super) fn quality(value: u8) -> Ink {
    let [red, yellow, green] = [[191u8, 31, 31], [220, 180, 19], [31, 135, 31]];
    let (a, b, f) = if value < 50 {
        (red, yellow, f32::from(value) * 0.02)
    } else {
        (yellow, green, f32::from(value - 50) * 0.02)
    };
    portrait::ink(std::array::from_fn(|i| {
        (f32::from(a[i]) * (1. - f) + f32::from(b[i]) * f).round() as u8
    }))
}
impl Canvas<'_> {
    pub(super) fn character_column(&mut self, p: &Panel, face: usize) -> Option<PortraitRun> {
        let s = self.s;
        let name = rect(20. * s, 80. * s, 410. * s, 50. * s);
        self.panel(name, false);
        let label = rect(name.x + 83. * s, name.y + 4. * s, 297. * s, 22. * s);
        self.title(
            label,
            &p.display_name,
            if p.pro_badge {
                portrait::ink([210, 191, 34])
            } else {
                WHITE
            },
        );
        let rep = Rect {
            y: label.y + 20. * s,
            ..label
        };
        self.shaded(rep, "Neutral [0]", WHITE, 1., 0.5);
        let image = p.layout.portrait();
        self.panel(image, false);
        let portrait = if let Some(model) = &p.portrait {
            let profile = rect(name.x + 9. * s, name.y + 9. * s, 32. * s, 32. * s);
            self.fill(profile, self.theme.swatch, 3.);
            if let Some(&region) = self.theme.style.faces.get(face) {
                self.image(profile, region, WHITE);
            }
            self.image(
                Rect {
                    x: profile.x + 37. * s,
                    ..profile
                },
                model.region("neutral"),
                WHITE,
            );
            let plus = rect(name.x + 385. * s, name.y + 5. * s, 20. * s, 20. * s);
            if p.pro_badge {
                self.image(plus, model.region("pro"), WHITE);
            }
            if let Some(key) = p.skillset.as_deref() {
                self.image(
                    Rect {
                        y: plus.y + 20. * s,
                        ..plus
                    },
                    model.region(key),
                    foreground(),
                );
            }
            model.draw(self.list, self.theme, image, p, face)
        } else {
            self.portrait(p, image, face);
            None
        };
        let cursor = p.inventory_cursor();
        for (i, key) in ["swap_cosmetics", "swap_skins", "swap_mythics"]
            .iter()
            .enumerate()
        {
            let r = p.layout.accessory(i);
            self.panel(r, i == 0 && cursor.is_some_and(|c| r.contains(c)));
            if let Some(model) = &p.portrait {
                self.image(center(r, 20. * s, 20. * s), model.region(key), foreground());
            }
        }
        let slider = p.layout.slider();
        self.fill(
            center(slider, slider.width - 20. * s, 4. * s),
            [0., 0., 0., 0.72],
            2.,
        );
        let width = slider.width * 0.25;
        self.panel(
            Rect {
                x: slider.x + (slider.width - width) * p.turntable,
                width,
                ..slider
            },
            p.rotating,
        );
        for slot in p.layout.slots() {
            let region = p
                .portrait
                .as_ref()
                .map_or(self.font.cell, |m| m.region("slot_sprite"));
            let mut item = sprite(self.size, area(slot), region, foreground(), 20. * s);
            item[20..24].fill((20. / crate::gesture_menu::theme::SIDE as f32).to_bits());
            self.list.push(item);
        }
        portrait
    }

    pub(super) fn condition(
        &mut self,
        p: &Panel,
        value: Option<u8>,
        b: Rect,
        item_size: Option<Size>,
    ) {
        let (Some(model), Some(value)) = (&p.portrait, value) else {
            return;
        };
        let color = quality(value);
        let s = self.s;
        // SleekItem chooses the label size before any fitting into a weapon slot.
        let header = item_size.is_none();
        let small = item_size.is_some_and(|size| size.contains(&1));
        let edge = if small { 10. } else { 20. } * s;
        let margin = if header || small { 5. } else { 10. } * s;
        self.image(
            rect(
                b.x + b.width - edge - margin,
                b.y + b.height - edge - margin,
                edge,
                edge,
            ),
            model.region(if small { "quality_1" } else { "quality_0" }),
            color,
        );
        let bounds = if header {
            rect(b.x + b.width - 106. * s, b.y + 5. * s, 96. * s, 16. * s)
        } else {
            // The amount label is lower-left aligned. SleekItem gives
            // larger items an additional five units on each side.
            let padding = if small { 0. } else { 5. * s };
            rect(
                b.x + padding,
                b.y + b.height - padding - 15. * s,
                b.width - 2. * padding,
                15. * s,
            )
        };
        let zoom = if small { 10. / 12. } else { 1. };
        let align = f32::from(header);
        let text = format!("{value}%");
        self.shaded(bounds, &text, color, zoom, align);
    }
}
