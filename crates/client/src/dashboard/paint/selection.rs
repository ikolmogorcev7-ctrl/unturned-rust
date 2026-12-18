//! Layout and actions share the same rectangles in details::Card.
use super::*;

impl Canvas<'_> {
    pub(super) fn selection(&mut self, p: &Panel, id: ItemId, pos: [f32; 2]) {
        let item = p.state.item(id).unwrap();
        let entry = &p.catalog[&item.kind];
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
            b.y + b.height - 70. * s,
            b.width - 10. * s,
            70. * s,
        );
        let zoom = (20. / 12_f32).min(name.width / self.font.width(&entry.name, s));
        self.shaded(name, &entry.name, entry.rarity().ink(), zoom, 0.5);
        if let Some(hotkey) = p.hotkey_hint(id) {
            self.shaded(
                rect(b.x + 5. * s, b.y + 5. * s, b.width - 15. * s, 20. * s),
                &format!("Hotkey: {hotkey}"),
                GOLD,
                1.,
                1.,
            );
        }
        self.description(card.info, entry, item);
        for (b, action) in card.buttons.into_iter().zip(p.actions(id)) {
            if let Some(text) = action {
                self.panel(b, p.cursor.is_some_and(|c| b.contains(c)));
                self.title(b, text.label(), GOLD);
            }
        }
    }

    fn description(&mut self, info: Rect, entry: &Entry, item: Item) {
        let d = &entry.details;
        let s = self.s;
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
        // uGUI rich text defaults to gray. FormatStatColor wraps only the
        // value (including units), or the entire line for status messages.
        let neutral = portrait::ink([180; 3]);
        let positive = portrait::ink([255, 175, 0]);
        let negative = portrait::ink([191, 31, 31]);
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
            self.shaded(line, &description[..end], neutral, 1., 0.);
            description = description[end..].trim_start();
            line.y += 15. * s;
        }
        line.y += 12. * s;
        if let Some(value) = entry.quality(item) {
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
            let percent = item.fill_percent;
            self.shaded(line, &format!("{label}: {percent}%"), GOLD, 1., 0.);
            line.y += 27. * s;
        }
        let drink = entry.definition.flask.and_then(|flask| {
            self.shaded(
                line,
                &format!("Water: {}", refill::label(item.water)),
                neutral,
                1.,
                0.,
            );
            line.y += 27. * s;
            let mut water = item.water;
            water.take_drink(flask.clean_water)
        });
        let seconds = d.warmth_seconds();
        if seconds > 0 && line.y + line.height <= info.y + info.height {
            self.stat(
                line,
                "Provides Warmth: ",
                &format!("{seconds} s"),
                neutral,
                positive,
            );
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
            let tint = if harmful { negative } else { positive };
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
                self.stat(line, label, &value.to_string(), neutral, tint);
                line.y += 15. * s;
            }
        }
    }
    fn stat(&mut self, line: Rect, label: &str, value: &str, neutral: Ink, tint: Ink) {
        self.shaded(line, label, neutral, 1., 0.);
        let advance = self.font.width(label, self.s);
        self.shaded(
            Rect {
                x: line.x + advance,
                width: line.width - advance,
                ..line
            },
            value,
            tint,
            1.,
            0.,
        );
    }
}

#[test]
#[ignore = "local extended item catalog and distance font"]
fn local_card_rich_text_uses_the_captured_palette_for_each_run() {
    use crate::dashboard::tests::local::load_with_menu;
    use native_engine::life::WaterKind;

    let (d, _, menu) = load_with_menu("inventory/inventory.json", 42);
    let dir = std::path::PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let bytes = read_input(
        &dir.join("extended-inventory/inventory.json"),
        "catalog",
        MAX_INVENTORY_BYTES,
        None,
    )
    .unwrap();
    let profile: Profile = serde_json::from_slice(&bytes).unwrap();
    let (_, catalog) = profile.build().unwrap();
    let (p, font) = d.active.as_deref().unwrap();
    let mut list = Vec::new();
    let mut canvas = Canvas {
        list: &mut list,
        art: None,
        theme: menu.theme().unwrap(),
        font,
        size: [1440., 810.],
        s: 1.,
    };
    // Check the actual selection packets, including a change of rarity at
    // the same address. An icon tint or category label cannot satisfy this.
    let mut sample = crate::dashboard::tests::panel();
    let pos = [490., 188.];
    let b = sample.selection_card(2, pos).preview;
    let first = sprite(canvas.size, [0.; 4], font.get('B').region, WHITE, 0.);
    for (rarity, rgb) in [
        (Rarity::Epic, [150, 75, 250]),
        (Rarity::Rare, [75, 100, 250]),
        (Rarity::Common, [255; 3]),
        (Rarity::Uncommon, [31, 135, 31]),
        (Rarity::Legendary, [200, 50, 250]),
        (Rarity::Mythical, [250, 50, 25]),
    ] {
        sample.catalog.get_mut(&22).unwrap().rarity = Some(rarity);
        canvas.list.clear();
        canvas.selection(&sample, 2, pos);
        let letter = canvas
            .list
            .iter()
            .find(|packet| {
                let x = f32::from_bits(packet[0]);
                let y = f32::from_bits(packet[1]);
                packet[7] == 1_f32.to_bits()
                    && packet[12..16] == first[12..16]
                    && (b.x..b.x + b.width).contains(&x)
                    && (b.y + b.height - 70. ..b.y + b.height).contains(&y)
            })
            .unwrap();
        assert_eq!(letter[4..8], portrait::ink(rgb).map(f32::to_bits));
    }
    let mut check = |kind, water, runs: &[(&str, [u8; 3])]| {
        let mut item = p.state.items()[0];
        item.kind = kind;
        item.quality = 100;
        item.water = water;
        canvas.list.clear();
        canvas.description(rect(0., 0., 250., 150.), &catalog[&kind], item);
        // Compare glyph UVs and linear tints, skipping the shadow pass.
        let visible: Vec<_> = canvas
            .list
            .iter()
            .filter(|packet| packet[7] == 1_f32.to_bits())
            .map(|packet| (packet[12..16].to_vec(), packet[4..8].to_vec()))
            .collect();
        let mut expected = Vec::new();
        for &(text, rgb) in runs {
            for c in text.chars() {
                let region = font.get(c).region;
                if region[2] > 0 {
                    let glyph = sprite(canvas.size, [0.; 4], region, portrait::ink(rgb), 0.);
                    expected.push((glyph[12..16].to_vec(), glyph[4..8].to_vec()));
                }
            }
        }
        assert!(visible.ends_with(&expected), "card {kind}");
    };
    let neutral = [180; 3];
    let positive = [255, 175, 0];
    let negative = [191, 31, 31];
    check(
        14,
        WaterKind::Empty,
        &[
            ("Overpriced tap water.", neutral),
            ("Quality: 100%", [31, 135, 31]),
            ("Restores Water: ", neutral),
            ("55", positive),
        ],
    );
    check(
        15,
        WaterKind::Empty,
        &[
            ("Fixes bones.Stops bleeding.", positive),
            ("Restores Health: ", neutral),
            ("75", positive),
        ],
    );
    check(
        1129,
        WaterKind::Empty,
        &[("Provides Warmth: ", neutral), ("20 s", positive)],
    );
    check(
        75,
        WaterKind::Empty,
        &[("Infection Damage: ", neutral), ("100", negative)],
    );
    check(
        337,
        WaterKind::Salty,
        &[
            ("Water: SaltyRestores Water: ", neutral),
            ("9", positive),
            ("Infection Damage: ", neutral),
            ("26", negative),
        ],
    );
}
