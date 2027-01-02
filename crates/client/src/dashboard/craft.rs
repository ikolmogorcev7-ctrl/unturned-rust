//! Presentation and queued requests only. Stock and final choices belong to Actor.
use super::{Cue, DefinitionId, ItemCommand, Mode, Panel, PendingItem, Rect, layout};
use native_engine::inventory::actor::{Control, Offer, Operation, Recipe};

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use winit::keyboard::KeyCode;

pub(super) const CATEGORIES: [&str; 11] = [
    "Ammunition",
    "Apparel",
    "Barricades",
    "Furniture",
    "Gear",
    "Repair",
    "Salvage",
    "Structures",
    "Supplies",
    "Tools",
    "Utilities",
];

fn category(recipe: Recipe) -> usize {
    match recipe.operation {
        Operation::Combine => 8,
        Operation::Purify => 5,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Preference {
    #[default]
    Default,
    Ignored,
    Favorited,
}

#[derive(Default)]
pub(super) struct Craft {
    revision: Option<u64>,
    offers: Vec<Offer>,
    visible: Vec<Offer>,
    card: Option<DefinitionId>,
    preferences: BTreeMap<DefinitionId, Preference>,
    pub search: String,
    pub editing: bool,
    pub query: String,
    pub categories: u16,
    pub hide_unavailable: bool,
    pub show_ignored: bool,
    pub favorites: bool,
    hover: Option<(Button, Instant)>,
    pub tooltip: Option<Button>,
    pub selected: Option<DefinitionId>,
    pub first: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Button {
    Row(DefinitionId),
    Confirm(DefinitionId),
    Clear,
    Reset,
    Field,
    Search,
    Hide,
    Show,
    Favorites,
    Category(usize),
    Preference(DefinitionId),
    Previous,
    Next,
}

impl Craft {
    fn clear_filters(&mut self) {
        self.card = None;
        self.query.clear();
        self.search.clear();
        self.categories = 0;
        self.favorites = false;
        self.revision = None;
    }
    pub fn filtered(&self) -> bool {
        !self.query.is_empty() || self.categories != 0 || self.favorites
    }
    pub fn has_favorites(&self) -> bool {
        self.preferences
            .values()
            .any(|&v| v == Preference::Favorited)
    }
    pub fn preference(&self, id: DefinitionId) -> Preference {
        self.preferences.get(&id).copied().unwrap_or_default()
    }
    pub fn rows(&self) -> &[Offer] {
        &self.visible
    }
    fn find(&self, product: DefinitionId) -> Option<&Offer> {
        self.offers.iter().find(|o| o.recipe.product == product)
    }
    pub fn selected(&self) -> Option<&Offer> {
        self.selected
            .and_then(|id| self.rows().iter().find(|o| o.recipe.product == id))
    }
    pub fn available(&self, recipe: Recipe) -> bool {
        self.find(recipe.product).is_some_and(|o| o.ready())
    }
    pub fn scroll(&mut self, delta: isize, per_page: usize) {
        self.first = self
            .first
            .saturating_add_signed(delta)
            .min(self.rows().len().saturating_sub(per_page));
    }
}

impl Panel {
    // PlayerDashboardCraftingUI.close only removes the temporary
    // blueprint override. Keep the text being edited distinct from the
    // applied query and refresh visible rows on every new visit.
    pub(super) fn enter_craft(&mut self, recipe: Option<DefinitionId>) {
        self.craft.editing = false;
        self.craft.card = recipe;
        // A card shortcut sets the override before refreshing. A temporary
        // empty search would otherwise forget a still-visible selection.
        self.update_offers();
        self.filter_recipes();
    }
    pub(super) fn refresh_recipes(&mut self) {
        if self.update_offers() && self.mode == Mode::Inventory && self.motion.selected == 1 {
            self.filter_recipes();
        }
    }
    fn update_offers(&mut self) -> bool {
        let rev = self.state.gameplay_revision();
        if self.craft.revision == Some(rev) {
            return false;
        }
        self.craft.revision = Some(rev);
        if !self.actor.has_recipes() {
            self.craft.offers.clear();
            return true;
        }
        self.craft.offers = self.actor.offers();
        let catalog = &self.catalog;
        self.craft.offers.sort_unstable_by_key(|o| {
            (
                !o.ready(),
                &catalog[&o.recipe.product].name,
                o.recipe.product,
            )
        });
        true
    }
    fn filter_recipes(&mut self) {
        let c = &mut self.craft;
        c.visible.clear();
        let needle = c.query.to_ascii_lowercase();
        for &offer in &c.offers {
            let r = offer.recipe;
            let pref = c.preference(r.product);
            if (!c.show_ignored && pref == Preference::Ignored)
                || (c.hide_unavailable && !offer.ready())
                || (needle.is_empty() && !c.favorites && !offer.relevant())
            {
                continue;
            }
            let matches = match c.card {
                Some(id) => id == r.product,
                None => {
                    (!c.favorites || pref == Preference::Favorited)
                        && (c.categories == 0 || c.categories & (1 << category(r)) != 0)
                        && (needle.is_empty()
                            || [r.product, r.material].iter().any(|id| {
                                self.catalog[id].name.to_ascii_lowercase().contains(&needle)
                            }))
                }
            };
            if !matches {
                continue;
            }
            c.visible.push(offer);
        }
        if self.craft.selected().is_none() {
            self.craft.selected = None;
        }
        let n = self.craft_layout().count;
        self.craft.scroll(0, n);
        self.dirty = true;
    }
    pub(super) fn can_craft(&self, recipe: Recipe) -> bool {
        self.actor.using.is_none() && self.craft.available(recipe)
    }
    pub(super) fn recipe_click(&mut self, r: Recipe) {
        self.refresh_recipes();
        if self.can_craft(r) && (r.operation == Operation::Combine || self.shift) {
            self.queue_recipe(r);
            self.context = None;
        } else {
            self.select_recipe(r.product);
        }
    }
    fn queue_recipe(&mut self, r: Recipe) {
        if self.can_craft(r) {
            self.queue_item(PendingItem::Recipe(
                self.state.gameplay_revision(),
                r,
                self.control,
            ));
        }
    }
    pub(super) fn cycle_preference(&mut self, id: DefinitionId, reverse: bool) {
        use Preference::*;
        let c = &mut self.craft;
        if c.selected != Some(id) {
            return;
        }
        let pref = match (c.preference(id), reverse) {
            (Default, false) | (Favorited, true) => Ignored,
            (Ignored, false) | (Default, true) => Favorited,
            (Favorited, false) | (Ignored, true) => Default,
        };
        if pref == Default {
            c.preferences.remove(&id);
        } else {
            c.preferences.insert(id, pref);
        }
        // Keep the row available to cycle again until the next list refresh.
        c.favorites &= c.has_favorites();
        self.dirty = true;
    }
    pub(super) fn craft_click(&mut self, b: Button) {
        match b {
            Button::Row(id) => {
                if let Some(&o) = self.craft.find(id) {
                    if (self.control || self.shift) && o.ready() {
                        self.queue_recipe(o.recipe);
                    } else {
                        self.craft.selected = (self.craft.selected != Some(id)).then_some(id);
                    }
                }
            }
            Button::Confirm(id) => {
                if let Some(&o) = self.craft.selected().filter(|o| {
                    o.recipe.product == id && self.craft.preference(id) != Preference::Ignored
                }) {
                    self.queue_recipe(o.recipe);
                }
            }
            Button::Preference(id) => self.cycle_preference(id, false),
            Button::Field => self.craft.editing = true,
            Button::Clear
            | Button::Reset
            | Button::Search
            | Button::Hide
            | Button::Show
            | Button::Category(_)
            | Button::Favorites => {
                let c = &mut self.craft;
                c.editing = false;
                match b {
                    Button::Search => {
                        c.card = None;
                        if !self.shift {
                            c.categories = 0;
                            c.favorites = false;
                        }
                        c.query = c.search.trim().to_owned();
                    }
                    Button::Hide => c.hide_unavailable = !c.hide_unavailable,
                    Button::Show => c.show_ignored = !c.show_ignored,
                    Button::Category(i) => {
                        c.card = None;
                        let bit = 1 << i;
                        if !self.shift && c.categories & bit == 0 {
                            c.clear_filters();
                        }
                        c.categories ^= bit;
                    }
                    Button::Favorites => {
                        c.card = None;
                        if !self.shift && !c.favorites {
                            c.clear_filters();
                        }
                        c.favorites = !c.favorites;
                    }
                    _ => c.clear_filters(),
                }
                c.first = 0;
                self.filter_recipes();
            }
            Button::Previous | Button::Next => {
                let n = self.craft_layout().count;
                self.craft
                    .scroll(if b == Button::Previous { -1 } else { 1 }, n);
            }
        }
        self.dirty = true;
    }

    pub(super) fn search_key(&mut self, key: KeyCode, text: Option<&str>) -> bool {
        if self.mode != Mode::Inventory || self.motion.selected != 1 || !self.craft.editing {
            return false;
        }
        match key {
            KeyCode::Enter | KeyCode::NumpadEnter => self.craft_click(Button::Search),
            KeyCode::Escape | KeyCode::Tab => self.craft.editing = false,
            KeyCode::Backspace => {
                self.craft.search.pop();
            }
            _ if !self.control => {
                if let Some(text) = text {
                    let s = &mut self.craft.search;
                    s.extend(
                        text.chars()
                            .filter(|c| c.is_ascii_graphic() || *c == ' ')
                            .take(48 - s.len()),
                    );
                }
            }
            _ => {}
        }
        true
    }
    pub(super) fn recipe_hint(&mut self, now: Instant) {
        if self.dirty {
            let hit = self
                .craft_hit()
                .filter(|b| matches!(b, Button::Category(_) | Button::Confirm(_)));
            if self.craft.hover.map(|h| h.0) != hit {
                self.craft.hover = hit.map(|b| (b, now));
            }
        }
        let c = &mut self.craft;
        let hint = c.hover.and_then(|(b, t)| {
            (now.saturating_duration_since(t) > Duration::from_millis(500)).then_some(b)
        });
        self.dirty |= hint != c.tooltip;
        c.tooltip = hint;
    }

    pub(super) fn commit_recipe(&mut self, tick: u64, revision: u64, r: Recipe, all: bool) {
        let before = self.state.revision();
        let event = self.item_command(ItemCommand::Control {
            tick,
            alive: true,
            revision,
            action: Control::Craft {
                product: r.product,
                all,
            },
        });
        if matches!(event.response.edit, Some(Ok(_))) {
            self.sounds.queue(
                r.product,
                match r.operation {
                    Operation::Combine => Cue::Rip,
                    Operation::Purify => Cue::Wrench,
                },
            );
            if self
                .context
                .is_some_and(|(id, _)| self.state.item(id).is_none())
            {
                self.context = None;
            }
        }
        self.present_edit(before, event);
        self.refresh_recipes();
    }
}

pub(super) struct Layout {
    pub rows: Rect,
    pub count: usize,
    pub stride: f32,
    pub side: Rect,
    pub confirm: Rect,
    pub previous: Rect,
    pub next: Rect,
    pub clear: Rect,
    pub preference: Rect,
    pub field: Rect,
    pub search: Rect,
    pub hide: Rect,
    pub show: Rect,
    pub favorites: Rect,
    pub categories: Rect,
    pub s: f32,
}
impl Layout {
    pub fn reset(&self) -> Rect {
        layout::rect(
            self.rows.x + (self.rows.width - 300. * self.s) * 0.5,
            self.rows.y + 60. * self.s,
            300. * self.s,
            30. * self.s,
        )
    }
    pub fn category(&self, i: usize) -> Rect {
        let side = 50. * self.s;
        layout::rect(
            self.categories.x + 15. * self.s + side * (i % 4) as f32,
            self.categories.y + 40. * self.s + side * (i / 4) as f32,
            side,
            side,
        )
    }
    pub fn row(&self, i: usize) -> Rect {
        layout::rect(
            self.rows.x,
            self.rows.y + self.stride * i as f32,
            self.rows.width,
            self.stride,
        )
    }
}
impl Panel {
    pub(super) fn craft_layout(&self) -> Layout {
        use layout::rect;
        let [w, h] = self.layout.size;
        let s = self.layout.scale.min(w / 900.).min(h / 560.);
        let y = 80. * s;
        let free = h - y - 20. * s;
        let detail = self.craft.selected().is_some();
        let stride = 160. * s;
        let top = if self.craft.filtered() { 50. * s } else { 0. };
        let left = |y, h| rect(20. * s, y * s, 230. * s, h * s);
        let width = w - if detail { 520. * s } else { 280. * s };
        let x = w - 250. * s;
        Layout {
            rows: rect(260. * s, y + top, width, free - top),
            count: ((free - top) / stride).floor().max(1.) as usize,
            stride,
            s,
            side: rect(x, y, 230. * s, free),
            confirm: rect(x, h - 100. * s, 230. * s, 50. * s),
            clear: rect(260. * s, y, width, 50. * s),
            preference: rect(x, h - 50. * s, 230. * s, 30. * s),
            field: left(80., 30.),
            search: left(110., 30.),
            hide: left(140., 40.),
            show: left(180., 40.),
            favorites: left(220., 50.),
            categories: left(
                if self.craft.has_favorites() {
                    280.
                } else {
                    220.
                },
                40.,
            ),
            previous: rect(20. * s, h - 70. * s, 105. * s, 50. * s),
            next: rect(135. * s, h - 70. * s, 105. * s, 50. * s),
        }
    }
    pub(super) fn craft_cursor(&self) -> Option<[f32; 2]> {
        let [x, y] = self.cursor?;
        (self.mode == Mode::Inventory && self.motion.selected == 1)
            .then_some([x, y - self.motion.offset(1, self.layout.size[1])])
    }
    pub(super) fn craft_hit(&self) -> Option<Button> {
        let c = self.craft_cursor()?;
        if !self.actor.has_recipes() {
            return None;
        }
        let l = self.craft_layout();
        for (area, action) in [
            (l.field, Button::Field),
            (l.search, Button::Search),
            (l.hide, Button::Hide),
            (l.show, Button::Show),
        ] {
            if area.contains(c) {
                return Some(action);
            }
        }
        if self.craft.has_favorites() && l.favorites.contains(c) {
            return Some(Button::Favorites);
        }
        if let Some(i) = (0..CATEGORIES.len()).find(|&i| l.category(i).contains(c)) {
            return Some(Button::Category(i));
        }
        if self.craft.filtered() && l.clear.contains(c) {
            return Some(Button::Clear);
        }
        if let Some(o) = self.craft.selected()
            && l.preference.contains(c)
        {
            return Some(Button::Preference(o.recipe.product));
        }
        if let Some(o) = self.craft.selected()
            && self.craft.preference(o.recipe.product) != Preference::Ignored
            && self.can_craft(o.recipe)
            && l.confirm.contains(c)
        {
            return Some(Button::Confirm(o.recipe.product));
        }
        let rows = self.craft.rows();
        if rows.is_empty() && self.craft.filtered() && l.reset().contains(c) {
            return Some(Button::Reset);
        }
        if self.craft.first > 0 && l.previous.contains(c) {
            return Some(Button::Previous);
        }
        if self.craft.first + l.count < rows.len() && l.next.contains(c) {
            return Some(Button::Next);
        }
        rows.iter()
            .skip(self.craft.first)
            .take(l.count)
            .enumerate()
            .find_map(|(i, o)| {
                l.row(i)
                    .contains(c)
                    .then_some(Button::Row(o.recipe.product))
            })
    }
}
