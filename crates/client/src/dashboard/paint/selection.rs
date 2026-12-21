//! Layout and actions share the same rectangles in details::Card.
use super::*;
use card_label::{Label, Role};
use pointer::Control;

#[derive(Clone, Copy)]
struct Colors {
    background: Ink,
    foreground: Ink,
    font: Ink,
    bad: Ink,
}

impl Canvas<'_> {
    fn colors(&self) -> Colors {
        if let Some(c) = &self.theme.style.controls {
            Colors {
                background: portrait::ink(c.background),
                foreground: portrait::ink(c.foreground),
                font: portrait::ink(c.font),
                bad: portrait::ink(c.bad),
            }
        } else {
            Colors {
                background: WHITE,
                foreground: foreground(),
                font: portrait::ink([255, 175, 0]),
                bad: portrait::ink([191, 31, 31]),
            }
        }
    }

    pub(super) fn selection(
        &mut self,
        p: &Panel,
        id: ItemId,
        pos: [f32; 2],
        clips: &mut Clips,
    ) -> Result<card_scroll::View, ClipError> {
        let item = p.state.item(id).unwrap();
        let entry = &p.catalog[&item.kind];
        let size = entry.definition.size;
        let card = p.selection_card(id, pos);
        let s = self.s;
        let colors = self.colors();
        self.panel_tinted(card.panel, false, colors.background);
        self.panel_tinted(card.preview, false, colors.background);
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
        self.heading(b, entry, p.hotkey_hint(id));
        let [mut info, actions] = p.card_scroll.views;
        let start = self.list.len();
        let initial = info.area(card.info);
        let height = self.description(initial.mask, entry, item);
        info.resize(height);
        let mut view = info.area(card.info);
        if view.mask.width != initial.mask.width {
            // Auto-expand removes the scrollbar and its gap for short text.
            // Reflow only when its visibility changes.
            self.list.truncate(start);
            info.resize(self.description(view.mask, entry, item));
            view = info.area(card.info);
        }
        if info.offset > 0. {
            crate::gesture_menu::paint::translate_y(&mut self.list[start..], -info.offset * s);
        }
        clips.push(start..self.list.len(), area(view.mask), 0.)?;
        self.card_bar(view, p, 0, colors);
        let start = self.list.len();
        let view = actions.area(card.actions);
        for (i, (b, action)) in card.buttons.into_iter().zip(p.actions(id)).enumerate() {
            if let Some(text) = action {
                let hover = p
                    .cursor
                    .is_some_and(|c| view.mask.contains(c) && b.contains(c));
                let mut background = colors.background;
                if let details::CardAction::Recipe(r) = text
                    && !p.craft.available(r)
                {
                    background[3] *= 0.5;
                }
                let state = p.control_sprite(Control::Action(id, i), hover);
                self.list.push(sprite(
                    self.size,
                    area(b),
                    self.theme.style.buttons[state],
                    background,
                    9. * s,
                ));
                let caption = Label::plain(format_args!("{}", text.label(p)), colors.font);
                let label = rect(
                    b.x + 5. * s,
                    b.y + 3. * s,
                    b.width - 10. * s,
                    b.height - 6. * s,
                );
                self.card_label(label, &caption, Role::Action);
            }
        }
        clips.push(start..self.list.len(), area(view.mask), 0.)?;
        self.card_bar(view, p, 1, colors);
        Ok(info)
    }

    fn heading(&mut self, b: Rect, entry: &Entry, hotkey: Option<&str>) {
        let s = self.s;
        let name = rect(
            b.x + 5. * s,
            b.y + b.height - 70. * s,
            b.width - 10. * s,
            70. * s,
        );
        let title = Label::plain(format_args!("{}", entry.name), entry.rarity().ink());
        self.card_label(name, &title, Role::Name);
        if let Some(hotkey) = hotkey {
            let hint = Label::plain(format_args!("Hotkey: {hotkey}"), self.colors().font);
            self.card_label(
                rect(b.x + 10. * s, b.y + 8. * s, b.width - 20. * s, 24. * s),
                &hint,
                Role::Hint,
            );
        }
    }

    fn card_bar(&mut self, view: card_scroll::Area, p: &Panel, i: usize, colors: Colors) {
        if let Some((track, thumb)) = view.bar {
            if let Some(controls) = &self.theme.style.controls {
                self.list.push(crate::gesture_menu::paint::sliced_sprite(
                    self.size,
                    area(track),
                    controls.track,
                    colors.background,
                    3. * self.s,
                    3.,
                ));
            } else {
                self.fill(track, [0., 0., 0., 0.72], 2.);
            }
            // The track and thumb share one selectable. Only the thumb swaps.
            let hover = p
                .cursor
                .is_some_and(|c| track.contains(c) || thumb.contains(c));
            let index = p.control_sprite(Control::Bar(i), hover);
            self.list.push(sprite(
                self.size,
                area(thumb),
                self.theme.style.buttons[index],
                colors.foreground,
                9. * self.s,
            ));
        }
    }

    // One label per logical paragraph. A single run spans the number and
    // its qualifier, so changing the colour never restarts spacing.
    fn description(&mut self, info: Rect, entry: &Entry, item: Item) -> f32 {
        let d = &entry.details;
        let s = self.s;
        let colors = self.colors();
        let step = self.font.line_step;
        let height = self.font.line_box;
        let mut rows = 0usize;
        let mut skip = false;
        let mut next = |separate: bool, label: Label| {
            rows += usize::from(skip);
            let area = rect(
                info.x + 5. * s,
                info.y + (3. + rows as f32 * step) * s,
                info.width - 10. * s,
                height * s,
            );
            rows += self.card_label(area, &label, Role::Body);
            skip = separate;
        };
        if !d.category.is_empty() {
            next(
                true,
                Label::plain(
                    format_args!("{:?} {}", entry.rarity(), d.category),
                    entry.rarity().ink(),
                ),
            );
        }
        let neutral = portrait::ink([180; 3]);
        let positive = colors.font;
        let negative = colors.bad;
        if !d.description.is_empty() {
            next(true, Label::rich(&d.description, neutral));
        }
        if let Some(value) = entry.quality(item) {
            next(
                true,
                Label::plain(format_args!("Quality: {value}%"), column::quality(value)),
            );
        }
        if let Some(label) = &d.fill_label {
            let percent = item.fill_percent;
            next(
                true,
                Label::plain(format_args!("{label}: {percent}%"), colors.font),
            );
        }
        let drink = entry.definition.flask.and_then(|flask| {
            next(
                true,
                Label::plain(
                    format_args!("Water: {}", refill::label(item.water)),
                    neutral,
                ),
            );
            let mut water = item.water;
            water.take_drink(flask.clean_water)
        });
        let seconds = d.warmth_seconds();
        if seconds > 0 {
            next(
                false,
                Label::stat(
                    "Provides Warmth: ",
                    format_args!("{seconds} s"),
                    neutral,
                    positive,
                ),
            );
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
            if value == 0 {
                next(false, Label::plain(format_args!("{label}"), tint));
            } else {
                next(
                    false,
                    Label::stat(label, format_args!("{value}"), neutral, tint),
                );
            }
        }
        for note in &d.notes {
            let ink = if note.warning { negative } else { neutral };
            next(
                note.gap_after,
                Label::plain(format_args!("{}", note.text), ink),
            );
        }
        6. + height + rows.saturating_sub(1) as f32 * step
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
        canvas
            .selection(&sample, 2, pos, &mut Clips::default())
            .unwrap();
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
    let controls = menu.theme().unwrap().style.controls.as_ref();
    let positive = controls.map_or([255, 175, 0], |c| c.font);
    let negative = controls.map_or([191, 31, 31], |c| c.bad);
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

#[cfg(test)]
mod geometry;
