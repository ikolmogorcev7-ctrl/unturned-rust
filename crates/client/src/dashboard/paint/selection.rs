//! Layout and actions share the same rectangles in details::Card.
use super::*;

impl Canvas<'_> {
    pub(super) fn selection(&mut self, p: &Panel, id: ItemId, pos: [f32; 2]) {
        let entry = &p.catalog[&p.state.item(id).unwrap().kind];
        let size = entry.definition.size;
        let card = details::Card::new(&p.layout, pos, size);
        let s = self.s;
        self.panel(card.panel, false);
        self.panel(card.preview, false);
        let b = card.preview;
        if let Some(region) = self.art.and_then(|m| m.preview_region(entry.definition.id)) {
            let fit = s
                .min(b.width / region[2] as f32)
                .min(b.height / region[3] as f32);
            self.image(
                center(b, region[2] as f32 * fit, region[3] as f32 * fit),
                region,
                WHITE,
            );
        } else {
            let edge = ((b.width - 10. * s) / f32::from(size[0]))
                .min((b.height - 10. * s) / f32::from(size[1]));
            self.icon(
                center(b, edge * f32::from(size[0]), edge * f32::from(size[1])),
                entry,
                0,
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
            let hotkey = p.quick.key(id).unwrap_or("[3-9]");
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
        if p.has_quality(id) {
            let value = p.condition.get(&id).copied().unwrap_or(100);
            self.shaded(
                line,
                &format!("Quality: {value}%"),
                column::quality(value),
                1.,
                0.,
            );
            line.y += 27. * s;
        }
        for (label, value) in [
            ("Restores Water: ", d.water),
            ("Restores Health: ", d.health),
            ("Restores Food: ", d.food),
        ] {
            if value != 0 {
                self.shaded(line, label, gray, 1., 0.);
                let advance = self.font.width(label, s);
                self.shaded(
                    Rect {
                        x: line.x + advance,
                        width: line.width - advance,
                        ..line
                    },
                    &value.to_string(),
                    GOLD,
                    1.,
                    0.,
                );
                line.y += 16. * s;
            }
        }
        for (enabled, label) in [
            (d.bleeding, "Stops Bleeding"),
            (d.bones, "Heals Broken Bones"),
        ] {
            if enabled && line.y + line.height <= info.y + info.height {
                self.shaded(line, label, gray, 1., 0.);
                line.y += 16. * s;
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
