//! Layout and actions share the same rectangles in details::Card.
use super::*;

impl Canvas<'_> {
    pub(super) fn selection(&mut self, p: &Panel, id: ItemId, pos: [f32; 2]) {
        let entry = &p.catalog[&p.state.item(id).unwrap().kind];
        let size = entry.definition.size;
        let card = p.selection_card(id, pos);
        let s = self.s;
        self.panel(card.panel, false);
        self.panel(card.preview, false);
        let b = card.preview;
        if let Some(preview) = self.art.and_then(|m| m.packed_card(entry.definition.id)) {
            let [w, h] = preview.size.map(|v| v as f32);
            let fit = s.min(b.width / w).min(b.height / h);
            self.list
                .push(preview.packet(self.size, area(center(b, w * fit, h * fit))));
        } else if let Some(region) = self.art.and_then(|m| m.preview_region(entry.definition.id)) {
            let fit = s
                .min(b.width / region[2] as f32)
                .min(b.height / region[3] as f32);
            self.image(
                center(b, region[2] as f32 * fit, region[3] as f32 * fit),
                region,
                WHITE,
            );
        } else {
            let edge =
                ((b.width - 10. * s) / size[0] as f32).min((b.height - 10. * s) / size[1] as f32);
            self.icon(
                center(b, edge * size[0] as f32, edge * size[1] as f32),
                entry,
                0,
                1.,
            );
        }
        let name = rect(
            b.x + 5. * s,
            b.y + b.height - 49. * s,
            b.width - 10. * s,
            30. * s,
        );
        let zoom = (20. / 12_f32).min(name.width / self.font.width(&entry.name, s));
        self.shaded(name, &entry.name, WHITE, zoom, 0.5);
        if p.bindable(id) {
            let hotkey = p.quick.key(id).unwrap_or("[3-9, 0]");
            self.shaded(
                rect(b.x + 5. * s, b.y + 5. * s, b.width - 15. * s, 20. * s),
                &format!("Hotkey: {hotkey}"),
                GOLD,
                1.,
                1.,
            );
        }
        let d = &entry.details;
        let info = card.info;
        let mut line = rect(info.x + 5. * s, info.y, info.width - 10. * s, 18. * s);
        if !d.category.is_empty() {
            self.shaded(
                line,
                &format!("{:?} {}", entry.rarity(), d.category),
                entry.rarity().ink(),
                1.,
                0.,
            );
            line.y += 27. * s;
        }
        let mut description = d.description.as_str();
        let gray = portrait::ink([166, 166, 166]);
        // Keep the remaining lines for condition and stat changes.
        for _ in 0..3 {
            if description.is_empty() {
                break;
            }
            let mut end = 0;
            let mut width = 0.;
            for (offset, c) in description.char_indices() {
                width += self.font.get(c).advance * s;
                if width > line.width {
                    break;
                }
                end = offset + c.len_utf8();
            }
            if end < description.len() {
                end = description[..end].rfind(' ').unwrap_or(end);
            }
            self.shaded(line, &description[..end], gray, 1., 0.);
            description = description[end..].trim_start();
            line.y += 15. * s;
        }
        line.y += 12. * s;
        if let Some(value) = entry.quality(p.state.item(id).unwrap()) {
            self.shaded(
                line,
                &format!("Quality: {value}%"),
                column::quality(value),
                1.,
                0.,
            );
            line.y += 27. * s;
        }
        if let Some(label) = &d.fill_label {
            let percent = p.state.item(id).unwrap().fill_percent;
            self.shaded(line, &format!("{label}: {percent}%"), GOLD, 1., 0.);
            line.y += 27. * s;
        }
        let font = portrait::ink([230, 230, 230]);
        let bad = portrait::ink([191, 31, 31]);
        let item = p.state.item(id).unwrap();
        let drink = entry.definition.flask.and_then(|flask| {
            self.shaded(
                line,
                &format!("Water: {}", refill::label(item.water)),
                font,
                1.,
                0.,
            );
            line.y += 27. * s;
            let mut water = item.water;
            water.take_drink(flask.clean_water)
        });
        let seconds = d.warmth_seconds();
        if seconds > 0 && line.y + line.height <= info.y + info.height {
            self.shaded(line, &format!("Provides Warmth: {seconds} s"), font, 1., 0.);
            line.y += 15. * s;
        }
        let effects = drink
            .into_iter()
            .flat_map(|e| {
                [
                    ("Restores Water: ", e.water as u8, false),
                    ("Infection Damage: ", (-e.immunity) as u8, true),
                ]
            })
            .filter(|(_, value, _)| *value > 0);
        for (label, value, harmful) in d.stats(item.quality).chain(effects) {
            let tint = if harmful { bad } else { font };
            if line.y + line.height > info.y + info.height {
                break;
            }
            if value == 0 {
                // Non-numeric status lines, including a long localized warning.
                let mut rest = label;
                while !rest.is_empty() && line.y + line.height <= info.y + info.height {
                    let mut end = rest.len();
                    while end > 0 && self.font.width(&rest[..end], s) > line.width {
                        end = rest[..end].rfind(' ').unwrap_or(0);
                    }
                    if end == 0 {
                        break;
                    }
                    self.shaded(line, &rest[..end], tint, 1., 0.);
                    rest = rest[end..].trim_start();
                    line.y += 15. * s;
                }
            } else {
                self.shaded(line, label, font, 1., 0.);
                let advance = self.font.width(label, s);
                self.shaded(
                    Rect {
                        x: line.x + advance,
                        width: line.width - advance,
                        ..line
                    },
                    &value.to_string(),
                    tint,
                    1.,
                    0.,
                );
                line.y += 15. * s;
            }
        }
        for (b, action) in card.buttons.into_iter().zip(p.actions(id)) {
            if let Some(text) = action {
                self.panel(b, p.inventory_cursor().is_some_and(|c| b.contains(c)));
                self.title(b, text.label(), GOLD);
            }
        }
    }
}
