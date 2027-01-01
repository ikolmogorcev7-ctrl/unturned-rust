//! Inventory and local chat share the existing Vulkan overlay, atlas and scene blur.
use super::{layout::rect, *};
use crate::{
    gesture_menu::{
        paint::{packet, sprite},
        theme::{Region, Theme},
    },
    renderer::{
        Renderer,
        inspect::PortraitRun,
        overlay_clip::{Clips, Error as ClipError},
    },
};

mod card_label;
mod column;
mod hotbar;
mod icons;
mod item_name;
pub(super) mod life;
mod recipes;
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

#[derive(Clone, Copy, Default)]
struct TextStyle {
    tracking: f32,
    outlined: bool,
    italic: bool,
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
        self.glyphs(r, msg, color, zoom, x, TextStyle::default());
    }
    fn glyphs(&mut self, r: Rect, msg: &str, color: Ink, zoom: f32, mut x: f32, style: TextStyle) {
        // A single baseline and a fractional pen for the whole run. Rounding
        // the corner of each bounding box gives letters different baselines.
        let baseline = r.y + r.height * 0.5 + self.font.baseline * zoom;
        let baseline = baseline.round();
        for c in msg.chars() {
            let g = self.font.get(c);
            if x + g.advance * zoom > r.x + r.width + 0.5 {
                break;
            }
            self.letter(c, [x, baseline], color, zoom, style);
            x += g.advance * zoom + style.tracking;
        }
    }
    fn letter(
        &mut self,
        c: char,
        [x, baseline]: [f32; 2],
        color: Ink,
        zoom: f32,
        style: TextStyle,
    ) {
        let g = self.font.get(c);
        if g.region[2] > 0 {
            let b = rect(
                x + g.offset[0] * zoom,
                baseline + g.offset[1] * zoom,
                g.region[2] as f32 * zoom * g.texel_size,
                g.region[3] as f32 * zoom * g.texel_size,
            );
            let mut draw = sprite(self.size, area(b), g.region, color, 0.);
            if g.distance_scale > 0. {
                if style.italic {
                    // TMP shears around the source quad, while our atlas
                    // stores only its inner SDF pixels (CONTENT-071).
                    let unit = g.texel_size * zoom;
                    let pivot = (g.region[3] as f32 * 0.5 - self.font.padding
                        + self.font.source_padding)
                        * unit;
                    let shear = self.font.italic_shear;
                    draw[0] = (b.x + shear * (-g.offset[1] * zoom - pivot)).to_bits();
                    draw[17] = (-shear * b.height).to_bits();
                }
                if style.outlined {
                    // One source texel of baseline adjustment for the
                    // outlined face, independent of resolution.
                    draw[1] = (b.y - g.texel_size * zoom).to_bits();
                    draw[11] = (-5f32).to_bits();
                } else {
                    draw[11] = (-4f32).to_bits();
                }
                draw[10] = (g.distance_scale * zoom).to_bits();
            }
            self.list.push(draw);
        }
    }
    fn shaded(&mut self, r: Rect, msg: &str, ink: Ink, zoom: f32, align: f32) {
        self.shaded_run(r, msg, ink, zoom, align, TextStyle::default());
    }
    fn shaded_run(
        &mut self,
        r: Rect,
        msg: &str,
        ink: Ink,
        zoom: f32,
        align: f32,
        style: TextStyle,
    ) {
        let scale = self.s * zoom;
        let gaps = msg.chars().count().saturating_sub(1);
        let width = self.font.width(msg, scale) + style.tracking * gaps as f32;
        let x = r.x + (r.width - width).max(0.) * align;
        let start = self.list.len();
        self.glyphs(
            Rect {
                y: r.y + self.font.shadow_y * scale,
                ..r
            },
            msg,
            [0., 0., 0., 0.75],
            scale,
            x,
            style,
        );
        for packet in &mut self.list[start..] {
            packet[16] = self.font.shadow_expand.to_bits();
        }
        self.glyphs(r, msg, ink, scale, x, style);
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
    // PlayerUI.hint(ITEM): the target is ten pixels above the top edge.
    fn pickup_hint(&mut self, p: &Panel, item: Item, key: &str, [x, y]: [f32; 2]) {
        let s = self.s;
        let b = rect(
            (x - 150. * s).round(),
            (y + 10. * s).round(),
            300. * s,
            70. * s,
        );
        let entry = &p.catalog[&item.kind];
        self.panel(b, false);
        let label = format!("Pickup {} [{key}]", entry.name);
        let zoom = (14_f32 / 12.).min(290. / self.font.width(&label, 1.).max(1.));
        self.shaded(
            rect(b.x + 5. * s, b.y + 5. * s, 290. * s, 40. * s),
            &label,
            entry.rarity().ink(),
            zoom,
            0.5,
        );
        if let (Some(model), Some(value)) = (self.art, entry.quality(item)) {
            let ink = column::quality(value);
            self.image(
                rect(b.x + 270. * s, b.y + 40. * s, 20. * s, 20. * s),
                model.region("quality_0"),
                ink,
            );
            self.shaded(
                rect(b.x + 10. * s, b.y + 45. * s, 100. * s, 15. * s),
                &format!("{value}%"),
                ink,
                1.,
                0.,
            );
        }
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
        // The image fills the footprint. SleekItem insets only the button.
        let footprint = inset(b, -self.s);
        self.icon(footprint, entry, turn, opacity);
        self.condition(
            p,
            entry.quality(item),
            footprint,
            Some(entry.definition.size),
        );
    }
    fn dashboard(
        &mut self,
        p: &Panel,
        face: usize,
        clips: &mut Clips,
    ) -> Result<Option<PortraitRun>, ClipError> {
        let mut portrait = None;
        let s = self.s;
        let [w, h] = self.size;
        for (i, &(_, name)) in motion::TABS.iter().enumerate() {
            let r = p.motion.button(i, &p.layout);
            self.panel(r, p.cursor.is_some_and(|c| r.contains(c)));
            self.title(
                rect(r.x + 45. * s, r.y, r.width - 45. * s, r.height),
                name,
                GOLD,
            );
            self.tab_icon(inset(rect(r.x, r.y, r.height, r.height), 5. * s), i);
        }
        for (i, &(_, name)) in motion::TABS.iter().enumerate() {
            if p.motion.pages[i] == 0. {
                continue;
            }
            let start = self.list.len();
            if i == 0 {
                portrait = self.inventory(p, face, clips)?;
            } else if i == 1 && p.actor.has_recipes() {
                self.recipes(p);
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
        Ok(portrait)
    }
    fn inventory(
        &mut self,
        p: &Panel,
        face: usize,
        clips: &mut Clips,
    ) -> Result<Option<PortraitRun>, ClipError> {
        let s = self.s;
        let [w, h] = self.size;
        self.fill(
            rect(10. * s, 70. * s, w - 20. * s, h - 80. * s),
            [0., 0., 0., 0.13],
            9.,
        );
        let portrait = self.character_column(p, face);
        let start = self.list.len();
        let hot = p.hover();
        let visible = |r: Rect| p.layout.visible(r);
        let cell = p.layout.cell;
        for sec in &p.layout.sections {
            let r = sec.header;
            if visible(r) {
                self.panel(
                    r,
                    sec.owner.is_some()
                        && p.inventory_cursor().is_some_and(|c| {
                            (p.layout.top()..p.layout.bottom()).contains(&c[1]) && r.contains(c)
                        }),
                );
                if let Some(id) = sec.owner {
                    let Some(item) = p.state.item(id) else {
                        continue;
                    };
                    let e = &p.catalog[&item.kind];
                    self.title(r, &e.name, e.rarity().ink());
                    let [a, b] = e.definition.size.map(|v| v as f32 * 25. * s);
                    self.icon(
                        rect(r.x + 5. * s, r.y + (r.height - b) * 0.5, a, b),
                        e,
                        0,
                        1.,
                    );
                    self.condition(p, e.quality(item), r, None);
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
                    if visible(inset(b, -s)) {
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
                self.fill(b.rail(s), [0., 0., 0., 0.72], 2.);
                let active = p.scrolling.is_some_and(|(index, _)| index == col)
                    || p.inventory_cursor().is_some_and(|c| b.thumb.contains(c));
                self.panel(b.thumb, active);
            }
        }
        let visible_keys = p.visible_keys();
        for item in p.state.items() {
            if let Some(place) = item.place
                && let Some(r) = p.layout.item(*item, &p.catalog)
                && visible(inset(r, -s))
            {
                // Keep the committed footprint and rotation until the move succeeds.
                self.card(
                    p,
                    *item,
                    r,
                    place.turn,
                    CardLayer::Grid {
                        hovered: hot == Some(item.id),
                    },
                );
                if let Some(hotkey) = visible_keys.key(item.id) {
                    self.shaded(
                        rect(r.x + 4. * s, r.y + 4. * s, r.width - 8. * s, 14. * s),
                        hotkey,
                        GOLD,
                        if p.catalog[&item.kind].definition.size.contains(&1) {
                            10. / 12.
                        } else {
                            1.
                        },
                        1.,
                    );
                }
            }
        }
        let preview = if let Some(d) = p.drag
            && let Some(c) = p.inventory_cursor()
            && let Some(item) = p.state.item(d.id)
        {
            let span = p.catalog[&item.kind].definition.footprint(d.turn);
            if let Some((dest, Err(_))) = p.target()
                && let Some(b) = p.layout.area(dest, span)
                && visible(b)
            {
                let mut color = RED;
                color[3] = 0.58;
                self.fill(b, color, 6.);
            }
            let [a, b] = span.map(|n| n as f32 * cell);
            let bounds = rect(c[0] - d.grab[0] * cell, c[1] - d.grab[1] * cell, a, b);
            Some((item, bounds, d.turn))
        } else {
            None
        };
        // Both columns have the same vertical extent. Apply the same page
        // offset as the draw calls, keeping the cursor and tooltip free.
        clips.push(
            start..self.list.len(),
            [0., p.layout.top(), w, p.layout.bottom() - p.layout.top()],
            p.motion.offset(0, h),
        )?;
        if let Some((item, bounds, turn)) = preview {
            self.card(p, item, inset(bounds, s), turn, CardLayer::Preview);
        } else if p.context.is_none()
            && let Some(c) = p.inventory_cursor()
        {
            if let Some(msg) = p.notice {
                self.tooltip(c, msg);
            } else if p.hint_visible
                && let Some(id) = hot
                && let Some(item) = p.state.item(id)
            {
                let entry = &p.catalog[&item.kind];
                self.item_name(c, entry);
            }
        }
        Ok(portrait)
    }
}
impl Panel {
    pub(super) fn prepare_overlay(&mut self, now: Instant) {
        self.dirty |= self.motion.advance(now, self.mode == Mode::Inventory);
        if self.motion.selected == 1 || self.context.is_some() {
            self.refresh_recipes();
        }
        self.card_frame();
        self.update_deadlines(now);
        self.update_hint(now);
    }
}

impl Dashboard {
    /// Keep the quick slots underneath the ring in the same overlay pass.
    pub fn draw_hotbar(&self, list: &mut Vec<[u32; 32]>, theme: &Theme) {
        if let Some((p, font)) = self.active.as_deref() {
            let mut canvas = Canvas {
                list,
                art: p.portrait.as_ref(),
                theme,
                font,
                size: p.layout.size,
                s: p.layout.scale,
            };
            if let Some(stats) = p.vitals {
                canvas.life(stats);
            }
            canvas.hotbar(p);
        }
    }

    pub fn draw(
        &mut self,
        r: &mut Renderer,
        menu: &mut Menu,
        face: usize,
        hint: Option<crate::interaction::Hint>,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        let Some((p, font)) = self.active.as_deref_mut() else {
            return Ok(false);
        };
        let open = p.mode != Mode::Closed;
        let now = Instant::now();
        p.prepare_overlay(now);
        let dashboard = p.mode == Mode::Inventory || p.motion.visible();
        if menu.is_open() && p.dirty {
            menu.invalidate();
            p.dirty = false;
        }
        if menu.is_open()
            || (!dashboard
                && !open
                && hint.is_none()
                && p.chat.until.is_none()
                && p.message.is_none()
                && p.vitals.is_none()
                && p.held().is_none()
                && p.visible_keys().bindings().next().is_none())
        {
            if self.owns_overlay {
                menu.invalidate();
                self.owns_overlay = false;
            }
            return Ok(false);
        }
        if !p.dirty && self.owns_overlay && self.last_hint == hint {
            return Ok(true);
        }
        let theme = menu.theme().ok_or("Inventory theme unavailable")?;
        let size = r.dimensions();
        // The panel keeps sliding out after input has returned to the world.
        // Only an open inventory or chat should blur the scene.
        let list = r.overlay_items(open);
        list.clear();
        let mut canvas = Canvas {
            list,
            art: p.portrait.as_ref(),
            theme,
            font,
            size: p.layout.size,
            s: p.layout.scale,
        };
        if !dashboard && let Some(stats) = p.vitals {
            canvas.life(stats);
        }
        if let Some(hint) = hint
            && !open
            && !dashboard
        {
            if let Some(item) = hint.item {
                canvas.pickup_hint(p, item, hint.label.text, hint.center_px);
            } else {
                crate::gesture_menu::paint::hint(
                    canvas.list,
                    size,
                    hint,
                    p.layout.scale,
                    Some(theme),
                );
            }
        }
        let mut clips = Clips::default();
        let portrait = if dashboard {
            canvas.dashboard(p, face, &mut clips)?
        } else {
            if open || p.chat.until.is_some() {
                canvas.chat(p);
            }
            None
        };
        // The modal and its own masks stay still while the page slides.
        if dashboard
            && let Some((id, pos)) = p.context
            && p.state.item(id).is_some()
        {
            let [w, h] = canvas.size;
            canvas.fill(rect(0., 0., w, h), [0., 0., 0., 0.5], 0.);
            p.card_scroll.views[0] = canvas.selection(p, id, pos, &mut clips)?;
        }
        let hud = !dashboard && !open && hint.is_none_or(|h| h.item.is_some());
        if let Some(text) = p.overlay_message(hud) {
            let b = p.layout.message();
            canvas.panel(b, false);
            canvas.title(b, text, GOLD);
        } else if hud {
            canvas.hotbar(p);
        }
        if open
            && menu.software_cursor()
            && let Some([x, y]) = p.cursor
        {
            let edge = 20. * canvas.s;
            canvas.image(
                rect(x, y, edge, edge),
                theme.style.cursor,
                crate::gesture_menu::cursor::TINT,
            );
        }
        r.finish_dashboard(portrait, p.motion.offset(0, p.layout.size[1]), clips)?;
        self.last_hint = hint;
        self.owns_overlay = true;
        p.dirty = false;
        Ok(true)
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
}
