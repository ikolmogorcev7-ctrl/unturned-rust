//! Hit testing and paint use the same local coordinates, including the filter strip.
use super::*;
use crate::dashboard::craft::{Button, CATEGORIES, Preference};
use native_engine::inventory::actor::{Offer, Operation};

const MID: f32 = 14. / 12.;
const DIM: Ink = [0.42, 0.42, 0.42, 1.];

impl Canvas<'_> {
    fn craft_image(&mut self, r: Rect, index: usize) {
        if let Some(icons) = self.theme.style.controls.as_ref().and_then(|c| c.craft) {
            self.image(r, icons[index], foreground());
        }
    }

    fn caption(&mut self, b: Rect, parts: &[(&str, Ink)], zoom: f32) {
        self.styled_caption(b, parts, zoom, false, 0.5);
    }

    // GlazierUtils_uGUI.GetCharacterSpacing: outlines add 0.1 em per gap.
    // Continue the pen across color boundaries, ignoring only the final gap.
    fn styled_caption(
        &mut self,
        b: Rect,
        parts: &[(&str, Ink)],
        zoom: f32,
        outlined: bool,
        align: f32,
    ) {
        use crate::renderer::card_text::Line;
        // Rich text changes color, not the glyph run. Apply the same pairs
        // and terminal spacing as the card, including across colored spans.
        let joined;
        let text = if let [(text, _)] = parts {
            *text
        } else {
            joined = parts.iter().map(|(s, _)| *s).collect::<String>();
            &joined
        };
        let mut metrics = self.font.metrics();
        if outlined {
            metrics.spacing += 10.;
        }
        let size = 12. * zoom;
        let mut line = [Line::EMPTY];
        if metrics.layout(text, size, f32::MAX, &mut line).is_err() {
            return;
        }
        let width = line[0].width * self.s;
        let fit = (b.width / width.max(1.)).min(1.);
        let scale = self.s * fit;
        let x = b.x + (b.width - width).max(0.) * align;
        let y = b.y + b.height * 0.5 + self.font.baseline * scale * zoom;
        for shadow in [true, false] {
            if shadow && outlined {
                continue;
            }
            let mut section = 0;
            let mut end = parts[0].0.len();
            let start = self.list.len();
            let dy = if shadow {
                self.font.shadow_y * scale * zoom
            } else {
                0.
            };
            let result = metrics.visit(text, &line[0], size, |byte, ch, pen| {
                while byte >= end {
                    section += 1;
                    end += parts[section].0.len();
                }
                let ink = if shadow {
                    [0., 0., 0., 0.75]
                } else {
                    parts[section].1
                };
                self.letter(
                    ch,
                    [x + pen * scale, y + dy],
                    ink,
                    zoom * scale,
                    TextStyle {
                        outlined,
                        ..Default::default()
                    },
                );
            });
            debug_assert!(result.is_ok());
            for packet in &mut self.list[start..] {
                if shadow {
                    packet[16] = self.font.shadow_expand.to_bits();
                }
                if outlined {
                    packet[16] = 1;
                } // Font_Outline rather than Font_Tooltip
            }
        }
    }

    fn recipe_filters(&mut self, p: &Panel, l: &craft::Layout) {
        let c = &p.craft;
        let s = l.s;
        let hover = |b: Rect| p.craft_cursor().is_some_and(|x| b.contains(x));
        self.panel(l.field, c.editing || hover(l.field));
        if c.search.is_empty() && !c.editing {
            self.text(
                l.field,
                "Blueprint Name Filter",
                [1., 0.423, 0., 0.23],
                1.,
                0.5,
            );
        } else {
            let mut query = c.search.as_str();
            while !query.is_empty() && self.font.width(query, s) > 215. * s {
                query = &query[1..];
            }
            self.text(l.field, query, GOLD, 1., 0.5);
            if c.editing {
                let x = l.field.x + (l.field.width + self.font.width(query, s)) * 0.5;
                self.fill(rect(x + s, l.field.y + 6. * s, s, 18. * s), GOLD, 0.);
            }
        }
        self.panel(l.search, hover(l.search));
        self.shaded(l.search, "Search", GOLD, 1., 0.5);
        for (area, text, active) in [
            (l.hide, "Hide Uncraftable", c.hide_unavailable),
            (l.show, "Show Ignored", c.show_ignored),
        ] {
            let circle = rect(area.x + 10. * s, area.y + 10. * s, 20. * s, 20. * s);
            self.fill(
                circle,
                [0., 0., 0., if hover(area) { 0.7 } else { 0.52 }],
                10.,
            );
            if active {
                self.fill(inset(circle, 4. * s), foreground(), 6.);
            }
            self.styled_caption(
                rect(area.x + 50. * s, area.y, area.width - 50. * s, area.height),
                &[(text, GOLD)],
                1.,
                true,
                0.,
            );
        }
        if c.has_favorites() {
            self.panel(l.favorites, hover(l.favorites) || c.favorites);
            self.craft_image(
                rect(
                    l.favorites.x + 15. * s,
                    l.favorites.y + 15. * s,
                    20. * s,
                    20. * s,
                ),
                16,
            );
            self.title(l.favorites, "Favorites", GOLD);
        }
        self.caption(l.categories, &[("Categories", GOLD)], MID);
        for (i, name) in CATEGORIES.iter().enumerate() {
            let b = l.category(i);
            self.panel(b, hover(b) || c.categories & (1 << i) != 0);
            if self
                .theme
                .style
                .controls
                .as_ref()
                .is_some_and(|c| c.craft.is_some())
            {
                self.craft_image(inset(b, 5. * s), 3 + i);
            } else {
                self.title(b, &name[..3], GOLD);
            }
        }
        if c.filtered() {
            let b = l.clear;
            self.panel(b, hover(b));
            self.craft_image(rect(b.x + 5. * s, b.y + 5. * s, 40. * s, 40. * s), 1);
            let names: Vec<_> = CATEGORIES
                .iter()
                .enumerate()
                .filter_map(|(i, &name)| (c.categories & (1 << i) != 0).then_some(name))
                .collect();
            let names = names.join(", ");
            let mut parts = vec![("Filtering blueprints ", DIM)];
            if c.favorites {
                parts.push(("you Favorited", GOLD));
            }
            if !names.is_empty() {
                if c.favorites {
                    parts.push((" and ", DIM));
                }
                parts.extend([
                    ("in ", DIM),
                    (&names as &str, GOLD),
                    (
                        if c.categories.count_ones() > 1 {
                            " categories"
                        } else {
                            " category"
                        },
                        DIM,
                    ),
                ]);
            }
            if !c.query.is_empty() {
                if !names.is_empty() || c.favorites {
                    parts.push((" and ", DIM));
                }
                parts.extend([
                    ("mentioning \"", DIM),
                    (c.query.as_str(), GOLD),
                    ("\"", DIM),
                ]);
            }
            parts.push((":", DIM));
            self.caption(
                rect(b.x + 45. * s, b.y, b.width - 45. * s, b.height),
                &parts,
                MID,
            );
        }
    }

    fn recipe_row(&mut self, p: &Panel, offer: Offer, b: Rect) {
        let s = self.s;
        let r = offer.recipe;
        let source = &p.catalog[&r.material];
        let result = &p.catalog[&r.product];
        let repair = r.operation == Operation::Purify;
        let q = offer.quality.unwrap_or(0);
        let mut tint = WHITE;
        if !offer.ready() {
            tint[3] = 0.5;
        }
        self.panel_tinted(
            b,
            p.craft_cursor().is_some_and(|x| b.contains(x)) || p.craft.selected == Some(r.product),
            tint,
        );
        let line = rect(b.x + 5. * s, b.y + 5. * s, b.width - 10. * s, 30. * s);
        let name = (result.name.as_str(), result.rarity().ink());
        let material = (source.name.as_str(), source.rarity().ink());
        if repair {
            self.styled_caption(
                line,
                &[
                    ("Repair ", GOLD),
                    name,
                    (&format!(" {q}%"), column::quality(q)),
                    (" with ", GOLD),
                    material,
                ],
                MID,
                true,
                0.5,
            );
        } else {
            self.styled_caption(
                line,
                &[material, (&format!(" x{} = ", r.count), GOLD), name],
                MID,
                true,
                0.5,
            );
        }
        let [w, h] = result.definition.size.map(|n| n as f32 * 50.);
        let fit = 1f32.min(100. / w.max(h));
        let (w, h) = (w * fit * s, h * fit * s);
        let x = b.x + (b.width - 80. * s - w) * 0.5;
        let y = b.y + 80. * s;
        self.icon(rect(x, y - 25. * s, 50. * s, 50. * s), source, 0, 1.);
        self.craft_image(rect(x + 55. * s, y - 10. * s, 20. * s, 20. * s), 2);
        self.icon(rect(x + 80. * s, y - 0.5 * h, w, h), result, 0, 1.);
        let available = if offer.available >= usize::from(r.count) {
            GOLD
        } else {
            column::quality(0)
        };
        self.styled_caption(
            rect(x - 100. * s, y + 6. * s, 145. * s, 20. * s),
            &[(&format!("{} of {}", offer.available, r.count), available)],
            1.,
            true,
            1.,
        );
        if repair {
            self.styled_caption(
                rect(x + 75. * s, y + h * 0.5 - 20. * s, w, 20. * s),
                &[(&format!("{q} +{}%", 100 - q), column::quality(q))],
                1.,
                true,
                1.,
            );
        }
    }

    fn recipe_details(&mut self, p: &Panel, l: &craft::Layout, o: Offer) {
        let r = o.recipe;
        let b = l.side;
        let s = l.s;
        let left = |y, h| rect(b.x, b.y + y * s, b.width, h * s);
        let result = &p.catalog[&r.product];
        let source = &p.catalog[&r.material];
        let repair = r.operation == Operation::Purify;
        let hover = |b: Rect| p.craft_cursor().is_some_and(|x| b.contains(x));
        self.panel(left(0., 280.), false);
        self.caption(
            left(5., 30.),
            &[
                (if repair { "Repair " } else { "Craft " }, GOLD),
                (&result.name, result.rarity().ink()),
            ],
            MID,
        );
        let preview = left(40., 200.);
        if let Some(card) = self.art.and_then(|m| m.packed_card(r.product)) {
            let [w, h] = card.size.map(|v| v as f32);
            let scale = preview.height / w.max(h);
            self.list
                .push(card.packet(self.size, area(center(preview, w * scale, h * scale))));
        } else {
            self.icon(center(preview, 200. * s, 200. * s), result, 0, 1.);
        }
        if repair {
            let q = o.quality.unwrap_or(0);
            self.caption(
                left(245., 30.),
                &[
                    ("Quality ", GOLD),
                    (&format!("+{}%", 100 - q), column::quality(100)),
                    (" (from ", GOLD),
                    (&format!("{q}%"), column::quality(q)),
                    (" to ", GOLD),
                    ("100%", column::quality(100)),
                    (")", GOLD),
                ],
                1.,
            );
        } else {
            self.title(left(245., 30.), "Category: Supplies", GOLD);
        }
        self.caption(left(280., 40.), &[("Ingredients", GOLD)], MID);
        let item = left(320., 50.);
        self.panel(item, false);
        self.icon(
            rect(b.x + 5. * s, item.y + 5. * s, 40. * s, 40. * s),
            source,
            0,
            1.,
        );
        let info = |y| rect(b.x + 55. * s, item.y + y * s, b.width - 60. * s, 20. * s);
        self.styled_caption(
            info(5.),
            &[(&source.name, source.rarity().ink())],
            1.,
            false,
            0.,
        );
        let need = usize::from(r.count).saturating_sub(o.available);
        let amount = format!("{} of {}", o.available, r.count);
        self.styled_caption(info(25.), &[(&amount, GOLD)], 1., false, 0.);
        if need > 0 {
            let width = self.font.width(&amount, s);
            let mut line = info(25.);
            line.x += width;
            line.width -= width;
            self.shaded(
                line,
                &format!(" (need {need} more)"),
                column::quality(0),
                1.,
                0.,
            );
        }
        let pref = p.craft.preference(r.product);
        let active = p.can_craft(r) && pref != Preference::Ignored;
        let mut ink = WHITE;
        if !active {
            ink[3] = 0.25;
        }
        self.panel_tinted(l.confirm, active && hover(l.confirm), ink);
        self.craft_image(
            rect(l.confirm.x + 5. * s, l.confirm.y + 5. * s, 40. * s, 40. * s),
            0,
        );
        self.title(
            rect(
                l.confirm.x + 45. * s,
                l.confirm.y,
                l.confirm.width - 45. * s,
                l.confirm.height,
            ),
            "Craft",
            GOLD,
        );
        let (icon, label) = match pref {
            Preference::Default => (14, "Default"),
            Preference::Ignored => (15, "Ignored"),
            Preference::Favorited => (16, "Favorited"),
        };
        let b = l.preference;
        self.panel(b, hover(b));
        self.craft_image(rect(b.x + 5. * s, b.y + 5. * s, 20. * s, 20. * s), icon);
        self.title(
            rect(b.x + 25. * s, b.y, b.width - 25. * s, b.height),
            label,
            GOLD,
        );
    }

    pub(super) fn recipes(&mut self, p: &Panel) {
        let c = &p.craft;
        let l = p.craft_layout();
        let s = l.s;
        let prev = self.s;
        self.s = s;
        self.fill(
            rect(
                10. * s,
                70. * s,
                self.size[0] - 20. * s,
                self.size[1] - 80. * s,
            ),
            [0., 0., 0., 0.2],
            9.,
        );
        self.recipe_filters(p, &l);
        let rows = c.rows();
        if rows.len() > l.count {
            for (b, label, active) in [
                (l.previous, "Previous", c.first > 0),
                (l.next, "Next", c.first + l.count < rows.len()),
            ] {
                self.panel(b, active && p.craft_cursor().is_some_and(|x| b.contains(x)));
                self.title(b, label, if active { GOLD } else { DIM });
            }
        }
        if rows.is_empty() {
            let info = rect(l.rows.x, l.rows.y, l.rows.width, 50. * s);
            self.panel(info, false);
            if c.filtered() {
                let b = l.reset();
                self.panel(b, p.craft_cursor().is_some_and(|x| b.contains(x)));
                self.title(b, "Reset Filters", GOLD);
            }
            self.title(
                info,
                if c.filtered() {
                    "No blueprints available matching these filters."
                } else {
                    "No blueprints use the items you have."
                },
                GOLD,
            );
        }
        for (i, &offer) in rows.iter().skip(c.first).take(l.count).enumerate() {
            self.recipe_row(p, offer, l.row(i));
        }
        if let Some(&o) = c.selected() {
            self.recipe_details(p, &l, o);
        }
        if let (Some(tip), Some([x, y])) = (c.tooltip, p.craft_cursor()) {
            let name = match tip {
                Button::Confirm(_) => "Craft All [Left Control]",
                Button::Category(i) => CATEGORIES[i],
                _ => "",
            };
            self.outlined_hint([x, y], name, GOLD);
        }
        self.s = prev;
    }
}
