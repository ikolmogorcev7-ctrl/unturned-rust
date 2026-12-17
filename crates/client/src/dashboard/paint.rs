//! Inventory and local chat share the existing Vulkan overlay, atlas and scene blur.
use super::{layout::rect, *};
use crate::{
    gesture_menu::{
        paint::{packet, sprite},
        theme::{Region, Theme},
    },
    renderer::Renderer,
};

mod column;
mod hotbar;
mod icons;
mod selection;
type Ink = [f32; 4];
const GOLD: Ink = [1., 0.423, 0., 1.];
const WHITE: Ink = [1.; 4];
const RED: Ink = [0.78, 0.055, 0.015, 1.];
// ItemTool.getRarityColorUI supplies sRGB values, the overlay blends in linear space.
impl Rarity {
    pub(super) fn ink(self) -> Ink {
        portrait::ink(match self {
            Self::Common => [255, 255, 255],
            Self::Uncommon => [31, 135, 31],
            Self::Rare => [75, 100, 250],
            Self::Epic => [150, 75, 250],
            Self::Legendary => [200, 50, 250],
            Self::Mythical => [250, 50, 25],
        })
    }
}
fn foreground() -> Ink {
    portrait::ink([213, 75, 50])
}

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

#[derive(Clone, Copy)]
enum CardLayer {
    Grid { hovered: bool },
    Preview,
}

impl CardLayer {
    // SleekItem.disable changes only the button and icon. Labels stay readable.
    fn style(self, dragging: bool) -> (bool, f32) {
        match self {
            Self::Grid { .. } if dragging => (false, 0.5),
            Self::Grid { hovered } => (hovered, 1.),
            Self::Preview => (false, 1.),
        }
    }
}

struct Canvas<'a> {
    list: &'a mut Vec<[u32; 32]>,
    theme: &'a Theme,
    font: &'a Font,
    art: Option<&'a portrait::Portrait>,
    size: [f32; 2],
    s: f32,
}
fn area(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.width, r.height]
}
fn inset(r: Rect, n: f32) -> Rect {
    rect(r.x + n, r.y + n, r.width - 2. * n, r.height - 2. * n)
}
fn center(r: Rect, w: f32, h: f32) -> Rect {
    rect(r.x + (r.width - w) * 0.5, r.y + (r.height - h) * 0.5, w, h)
}

impl Canvas<'_> {
    fn fill(&mut self, r: Rect, ink: Ink, radius: f32) {
        self.list
            .push(packet(self.size, area(r), ink, radius * self.s, 0.));
    }
    fn image(&mut self, r: Rect, region: Region, ink: Ink) {
        self.list.push(sprite(self.size, area(r), region, ink, 0.));
    }
    fn panel(&mut self, r: Rect, hover: bool) {
        self.panel_tinted(r, hover, WHITE);
    }
    fn panel_tinted(&mut self, r: Rect, hover: bool, ink: Ink) {
        self.list.push(sprite(
            self.size,
            area(r),
            self.theme.style.buttons[usize::from(hover)],
            ink,
            9. * self.s,
        ));
    }
    fn text(&mut self, r: Rect, msg: &str, color: Ink, scale: f32, align: f32) {
        let zoom = scale * self.s;
        let x = r.x + (r.width - self.font.width(msg, zoom)).max(0.) * align;
        self.glyphs(r, msg, color, zoom, x, 0.);
    }
    fn glyphs(&mut self, r: Rect, msg: &str, color: Ink, zoom: f32, mut x: f32, tracking: f32) {
        // A single baseline and a fractional pen for the whole run. Rounding
        // the corner of each bounding box gives letters different baselines.
        let baseline = (r.y + r.height * 0.5 + self.font.baseline * zoom).round();
        for c in msg.chars() {
            let g = self.font.get(c);
            if x + g.advance * zoom > r.x + r.width + 0.5 {
                break;
            }
            if g.region[2] > 0 {
                let b = rect(
                    x + g.offset[0] * zoom,
                    baseline + g.offset[1] * zoom,
                    g.region[2] as f32 * zoom * g.texel_size,
                    g.region[3] as f32 * zoom * g.texel_size,
                );
                let mut draw = sprite(self.size, area(b), g.region, color, 0.);
                if g.distance_scale > 0. {
                    draw[11] = (-4f32).to_bits();
                    draw[10] = (g.distance_scale * zoom).to_bits();
                }
                self.list.push(draw);
            }
            x += g.advance * zoom + tracking;
        }
    }
    fn shaded(&mut self, r: Rect, msg: &str, ink: Ink, zoom: f32, align: f32) {
        let start = self.list.len();
        self.text(
            Rect {
                y: r.y + self.font.shadow_y * self.s * zoom,
                ..r
            },
            msg,
            [0., 0., 0., 0.75],
            zoom,
            align,
        );
        for packet in &mut self.list[start..] {
            packet[16] = self.font.shadow_expand.to_bits();
        }
        self.text(r, msg, ink, zoom, align);
    }
    fn title(&mut self, r: Rect, msg: &str, ink: Ink) {
        let zoom = if r.height >= 45. * self.s || (r.height - 22. * self.s).abs() < 0.1 {
            14. / 12.
        } else {
            1.
        };
        if zoom > 1. && r.height != 50. * self.s {
            self.shaded(r, msg, ink, zoom, 0.5);
        } else {
            self.text(r, msg, ink, zoom, 0.5);
        }
    }
    fn shadow(&mut self, b: Rect, text: &str, ink: Ink) {
        self.text(
            Rect {
                x: b.x + self.s,
                y: b.y + self.s,
                ..b
            },
            text,
            [0., 0., 0., 0.95],
            1.1,
            0.,
        );
        self.text(b, text, ink, 1.1, 0.);
    }
    // Glazier Tooltip uses the default 12px face, 15 hundredths of an em
    // between letters and 5px padding. Outline the glyphs, not the text box.
    fn item_tooltip(&mut self, point: [f32; 2], text: &str, ink: Ink) {
        let s = self.s;
        let tracking = 12. * 0.15 * s;
        let gaps = text.chars().count().saturating_sub(1);
        let width = self.font.width(text, s) + tracking * gaps as f32;
        let r = inset(hint_rect(point, self.size, width + 10. * s, s), 5. * s);
        let black = [0., 0., 0., 1.];
        // Font_Tooltip.mat: 0.2 face dilation and 0.2 outline width.
        // Match their inner edge to the original stroke. Paint a softer
        // underlay first so neighbouring outlines never cover the letters.
        if text.chars().all(|c| self.font.get(c).distance_scale > 0.) {
            for (dy, expand, sharpness) in [(0.5, 0.22_f32, 0.35), (0., 0.2 * 40. / 41., 1.)] {
                let start = self.list.len();
                let row = Rect {
                    y: r.y + dy * s,
                    ..r
                };
                self.glyphs(row, text, black, s, r.x, tracking);
                for packet in &mut self.list[start..] {
                    packet[10] = (f32::from_bits(packet[10]) * sharpness).to_bits();
                    packet[16] = expand.to_bits();
                }
            }
        } else {
            // The TTF fallback has coverage only, including Cyrillic.
            for (dx, dy) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
                let row = Rect {
                    y: r.y + dy * s,
                    ..r
                };
                self.glyphs(row, text, black, s, r.x + dx * s, tracking);
            }
        }
        self.glyphs(r, text, ink, s, r.x, tracking);
    }
    fn tooltip(&mut self, point: [f32; 2], text: &str) {
        let s = self.s;
        let w = (self.font.width(text, s) + 22. * s).min(self.size[0]);
        let b = rect(
            (point[0] + 22. * s).min(self.size[0] - w),
            (point[1] + 13. * s).min(self.size[1] - 32. * s),
            w,
            32. * s,
        );
        self.fill(b, [0., 0., 0., 0.85], 7.);
        self.title(b, text, GOLD);
    }
    fn chat(&mut self, p: &Panel) {
        let s = self.s;
        let [mode, field, send] = p.layout.chat();
        for (i, line) in p.chat.history.iter().rev().enumerate() {
            let b = rect(
                55. * s,
                field.y - (50. + 40. * i as f32) * s,
                585. * s,
                40. * s,
            );
            self.shadow(b, line, [1., 0.75, 0.06, 1.]);
        }
        if p.mode != Mode::Chat {
            return;
        }
        let hover = |b: Rect| p.cursor.is_some_and(|c| b.contains(c));
        self.panel(mode, hover(mode));
        self.title(mode, CHANNELS[p.chat.channel], GOLD);
        // GlazierStringField_uGUI uses the selected box for the focused input.
        self.panel(field, true);
        self.panel(send, hover(send));
        let tint = foreground();
        self.image(center(send, 20. * s, 20. * s), self.font.send, tint);
        // Two pixels of viewport padding plus five pixels of text margin.
        let b = inset(field, 7. * s);
        let mut start = p.chat.text.len();
        let mut width = 0.;
        for (idx, c) in p.chat.text.char_indices().rev() {
            let next = width + self.font.get(c).advance * s;
            if next > b.width - 2. * s {
                break;
            }
            width = next;
            start = idx;
        }
        self.text(b, &p.chat.text[start..], GOLD, 1., 0.);
        if p.chat.caret_visible {
            self.fill(
                rect(b.x + width, b.y + s, 2. * s, b.height - 2. * s),
                tint,
                0.,
            );
        }
        if let Some(c) = p.cursor {
            if hover(mode) {
                self.tooltip(c, TIPS[p.chat.channel]);
            } else if hover(send) {
                self.tooltip(c, "Send [Enter]");
            }
        }
    }
    fn card(&mut self, p: &Panel, item: Item, b: Rect, turn: u8, layer: CardLayer) {
        let entry = &p.catalog[&item.kind];
        let (hot, opacity) = layer.style(p.drag.is_some());
        // The highlight sprite has a white rim and a black centre.
        let mut tint = if hot { entry.rarity().ink() } else { WHITE };
        tint[3] = opacity;
        self.panel_tinted(b, hot, tint);
        self.icon(b, entry, turn, opacity);
        self.condition(p, entry.quality(item), b, false);
    }
    fn dashboard(&mut self, p: &Panel, face: usize) {
        let s = self.s;
        let [w, h] = self.size;
        for (i, name) in motion::TABS.iter().enumerate() {
            let r = p.motion.button(i, &p.layout);
            self.panel(r, p.cursor.is_some_and(|c| r.contains(c)));
            self.title(r, name, GOLD);
            self.tab_icon(inset(rect(r.x, r.y, r.height, r.height), 5. * s), i);
        }
        for (i, name) in motion::TABS.iter().enumerate() {
            if p.motion.pages[i] == 0. {
                continue;
            }
            let start = self.list.len();
            if i == 0 {
                self.inventory(p, face);
            } else {
                let b = rect(10. * s, 70. * s, w - 20. * s, h - 80. * s);
                self.fill(b, [0., 0., 0., 0.2], 9.);
                let card = center(b, 410. * s, 156. * s);
                self.panel(card, false);
                let mut icon = center(card, 40. * s, 40. * s);
                icon.y -= 37. * s;
                self.tab_icon(icon, i);
                self.title(card, name, GOLD);
                self.title(
                    Rect {
                        y: card.y + 34. * s,
                        ..card
                    },
                    "Unavailable in this prototype",
                    WHITE,
                );
            }
            let dy = p.motion.offset(i, h);
            if dy != 0. {
                crate::gesture_menu::paint::translate_y(&mut self.list[start..], dy);
            }
        }
    }
    fn inventory(&mut self, p: &Panel, face: usize) {
        let s = self.s;
        let [w, h] = self.size;
        self.fill(
            rect(10. * s, 70. * s, w - 20. * s, h - 80. * s),
            [0., 0., 0., 0.13],
            9.,
        );
        self.character_column(p, face);
        let hot = p.hover();
        let visible = |r: Rect| p.layout.visible(r);
        let cell = p.layout.cell;
        for sec in &p.layout.sections {
            let r = sec.header;
            if visible(r) {
                self.panel(
                    r,
                    sec.owner.is_some() && p.inventory_cursor().is_some_and(|c| r.contains(c)),
                );
                if let Some(id) = sec.owner {
                    let e = &p.catalog[&p.state.item(id).unwrap().kind];
                    self.title(r, &e.name, e.rarity().ink());
                    let [a, b] = e.definition.size.map(|v| v as f32 * 25. * s);
                    self.icon(
                        rect(r.x + 5. * s, r.y + (r.height - b) * 0.5, a, b),
                        e,
                        0,
                        1.,
                    );
                    self.condition(p, e.quality(p.state.item(id).unwrap()), r, true);
                } else {
                    self.title(
                        r,
                        if sec.grid.page == p.state.hands().page {
                            "Hands"
                        } else {
                            "Nearby"
                        },
                        GOLD,
                    );
                }
            }
            // The ground can extend far below the viewport after a large grant.
            let first = ((p.layout.top() - sec.body.y) / cell).floor() as u32;
            let end = ((p.layout.bottom() - sec.body.y) / cell).ceil() as u32;
            for y in first..end.min(sec.grid.size[1]) {
                for x in 0..sec.grid.size[0] {
                    let b = inset(
                        rect(
                            sec.body.x + x as f32 * cell,
                            sec.body.y + y as f32 * cell,
                            cell,
                            cell,
                        ),
                        s,
                    );
                    if visible(b) {
                        if let Some(model) = self.art {
                            self.image(inset(b, -s), model.region("grid_sprite"), foreground());
                        } else {
                            self.image(b, self.font.cell, foreground());
                        }
                    }
                }
            }
        }
        for col in 0..p.layout.limit.len() {
            if let Some(b) = p.layout.scrollbar(col) {
                self.fill(
                    center(b.track, 6. * s, b.track.height - b.track.width),
                    [0., 0., 0., 0.72],
                    2.,
                );
                let active = p.scrolling.is_some_and(|(index, _)| index == col)
                    || p.inventory_cursor().is_some_and(|c| b.thumb.contains(c));
                self.panel(b.thumb, active);
            }
        }
        for item in p.state.items() {
            if let Some(r) = p.layout.item(*item, &p.catalog)
                && visible(r)
            {
                // Keep the committed footprint and rotation until the move succeeds.
                self.card(
                    p,
                    *item,
                    r,
                    item.place.unwrap().turn,
                    CardLayer::Grid {
                        hovered: hot == Some(item.id),
                    },
                );
                if let Some(hotkey) = p.quick.key(item.id) {
                    self.shaded(
                        rect(r.x + r.width - 23. * s, r.y + 2. * s, 20. * s, 14. * s),
                        hotkey,
                        GOLD,
                        1.,
                        1.,
                    );
                }
            }
        }
        if let Some(d) = p.drag
            && let Some(c) = p.inventory_cursor()
        {
            let item = p.state.item(d.id).unwrap();
            let span = p.catalog[&item.kind].definition.footprint(d.turn);
            if let Some((dest, false)) = p.target()
                && let Some(b) = p.layout.area(dest, span)
                && visible(b)
            {
                let mut color = RED;
                color[3] = 0.58;
                self.fill(b, color, 6.);
            }
            let [a, b] = span.map(|n| n as f32 * cell);
            self.card(
                p,
                item,
                inset(
                    rect(c[0] - d.grab[0] * cell, c[1] - d.grab[1] * cell, a, b),
                    s,
                ),
                d.turn,
                CardLayer::Preview,
            );
        } else if let Some((id, pos)) = p.context {
            self.selection(p, id, pos);
        } else if let Some(c) = p.inventory_cursor() {
            if let Some(msg) = p.notice {
                self.tooltip(c, msg);
            } else if p.hint_visible
                && let Some(id) = hot
            {
                let item = p.state.item(id).unwrap();
                let entry = &p.catalog[&item.kind];
                self.item_tooltip(c, &entry.name, entry.rarity().ink());
            }
        }
    }
}
impl Dashboard {
    /// Keep the quick slots underneath the ring in the same overlay pass.
    pub fn draw_hotbar(&self, list: &mut Vec<[u32; 32]>, theme: &Theme) {
        if let Some((p, font)) = self.active.as_deref() {
            Canvas {
                list,
                art: p.portrait.as_ref(),
                theme,
                font,
                size: p.layout.size,
                s: p.layout.scale,
            }
            .hotbar(p);
        }
    }

    pub fn draw(
        &mut self,
        r: &mut Renderer,
        menu: &mut Menu,
        face: usize,
        hint: Option<crate::interaction::Hint>,
    ) -> bool {
        let Some((p, font)) = self.active.as_deref_mut() else {
            return false;
        };
        let open = p.mode != Mode::Closed;
        let now = Instant::now();
        if p.mode == Mode::Inventory {
            p.orbit(now);
        }
        p.dirty |= p.motion.advance(now, p.mode == Mode::Inventory);
        p.update_deadlines(now);
        p.update_hint(now);
        let dashboard = p.mode == Mode::Inventory || p.motion.visible();
        if menu.is_open() && p.dirty {
            menu.invalidate();
            p.dirty = false;
        }
        if menu.is_open()
            || (!dashboard
                && !open
                && p.chat.until.is_none()
                && p.space_until.is_none()
                && p.in_hand.is_none()
                && p.quick.bindings().next().is_none())
        {
            if self.owns_overlay {
                menu.invalidate();
                self.owns_overlay = false;
            }
            return false;
        }
        if !p.dirty && self.owns_overlay && self.last_hint == hint {
            return true;
        }
        let theme = menu
            .theme()
            .expect("inventory profile validated with theme");
        let size = r.dimensions();
        // The panel keeps sliding out after input has returned to the world.
        // Only an open inventory or chat should blur the scene.
        let list = r.overlay_items(open);
        list.clear();
        if let Some(hint) = hint
            && !open
            && !dashboard
        {
            crate::gesture_menu::paint::hint(list, size, hint, p.layout.scale, Some(theme));
        }
        let mut canvas = Canvas {
            list,
            art: p.portrait.as_ref(),
            theme,
            font,
            size: p.layout.size,
            s: p.layout.scale,
        };
        if dashboard {
            canvas.dashboard(p, face);
        } else {
            if open || p.chat.until.is_some() {
                canvas.chat(p);
            }
            if !open && hint.is_none() && p.space_until.is_none() {
                if let Some(item) = p.in_hand.and_then(|id| p.state.item(id))
                    && let Some(label) = &p.catalog[&item.kind].details.fill_label
                {
                    let b = p.layout.message();
                    canvas.panel(b, false);
                    canvas.title(b, &format!("{label}: {}%", item.fill_percent), GOLD);
                } else {
                    canvas.hotbar(p);
                }
            }
        }
        if p.space_until.is_some() {
            let b = p.layout.message();
            canvas.panel(b, false);
            canvas.title(b, "Missing Space", GOLD);
        }
        if open && let Some([x, y]) = p.cursor {
            let edge = 20. * canvas.s;
            canvas.image(
                rect(x, y, edge, edge),
                theme.style.cursor,
                [1., 0.245, 0.047, 1.],
            );
        }
        self.last_hint = hint;
        self.owns_overlay = true;
        p.dirty = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_dims_every_grid_card_but_not_the_pointer_preview() {
        for hovered in [false, true] {
            let grid = CardLayer::Grid { hovered };
            assert_eq!(grid.style(false), (hovered, 1.));
            assert_eq!(grid.style(true), (false, 0.5));
        }
        assert_eq!(CardLayer::Preview.style(true), (false, 1.));
    }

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
}
