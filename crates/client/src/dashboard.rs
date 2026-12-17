//! Local dashboard. No file reads during input or painting. The window owns
//! pointer capture, the engine owns committed placements.
mod details;
mod input;
mod layout;
mod motion;
mod paint;
mod portrait;
mod typeface;

use crate::{
    Args,
    character_cpu::{parse_generation, read_input},
    gesture_menu::{Menu, layout::Rect},
};
use layout::Layout;
use native_engine::inventory::{
    Action, Definition, DefinitionId, Grid, Inventory, Item, ItemId, Place, Reject, Size,
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use typeface::Font;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Icon {
    Pack,
    Vest,
    Shirt,
    Pants,
    Water,
    Medkit,
    Bandage,
    Tape,
    Milk,
    Juice,
    Cloth,
    Metal,
    // Catalog IDs select actual art. Only legacy schema 1 needs a fallback glyph.
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Condition {
    item: ItemId,
    percent: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    #[serde(default)]
    details: details::Details,
    #[serde(default)]
    rarity: Option<Rarity>,
    definition: Definition,
    name: String,
    icon: Icon,
    #[serde(default)]
    legendary: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    schema: u8,
    font_sha256: String,
    #[serde(default)]
    distance_font_sha256: Option<String>,
    #[serde(default)]
    art_sha256: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    pro_badge: bool,
    #[serde(default)]
    skillset: u8,
    #[serde(default)]
    condition: Vec<Condition>,
    hands: Grid,
    nearby: Grid,
    catalog: Vec<Entry>,
    items: Vec<Item>,
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
    Mythical,
}

impl Entry {
    fn rarity(&self) -> Rarity {
        // Original local profiles only recorded the legendary flag.
        self.rarity.unwrap_or(if self.legendary {
            Rarity::Legendary
        } else {
            Rarity::Common
        })
    }
}
type Catalog = BTreeMap<DefinitionId, Entry>;

impl Profile {
    fn build(self) -> Result<(Inventory, Catalog), String> {
        if !matches!(self.schema, 1 | 2)
            || self.catalog.is_empty()
            || self.catalog.len() > 256
            || self.catalog.iter().any(|e| {
                (self.schema == 1 && e.icon == Icon::Other)
                    || !e.details.valid()
                    || e.name.trim().is_empty()
                    || e.name.len() > 48
                    || !e.name.bytes().all(|c| c.is_ascii_graphic() || c == b' ')
            })
        {
            return Err("Invalid inventory catalog".into());
        }
        let state = Inventory::new(
            self.hands,
            self.nearby,
            self.catalog.iter().map(|e| e.definition),
            self.items,
        )
        .map_err(|why| format!("Invalid inventory data: {why:?}"))?;
        Ok((
            state.with_growing_nearby(),
            self.catalog
                .into_iter()
                .map(|e| (e.definition.id, e))
                .collect(),
        ))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
enum Mode {
    #[default]
    Closed,
    Inventory,
    Chat,
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    id: ItemId,
    revision: u64,
    turn: u8,
    // Grab point in cell units, independent of resolution.
    grab: [f32; 2],
}
#[derive(Default)]
struct Chat {
    channel: usize,
    text: String,
    history: std::collections::VecDeque<String>,
    last_command: String,
    caret_origin: Option<Instant>,
    caret_visible: bool,
    until: Option<Instant>,
}
const CHANNELS: [&str; 3] = ["[World]", "[Area]", "[Group]"];
const TIPS: [&str; 3] = [
    "Send to all players",
    "Send to nearby players",
    "Send to group members",
];
impl Chat {
    fn append(&mut self, text: &str) {
        let left = 512usize.saturating_sub(self.text.chars().count());
        self.text
            .extend(text.chars().filter(|c| !c.is_control()).take(left));
    }
    fn message(&mut self, line: String) {
        if self.history.len() == 5 {
            self.history.pop_front();
        }
        self.history.push_back(line);
        self.until = Some(Instant::now() + Duration::from_secs(6));
    }
}

const ITEM_USAGE: &str = "Usage: /i <ID> [quantity]";

fn item_command(text: &str) -> Option<(DefinitionId, u16)> {
    fn positive(token: &str) -> Option<u16> {
        if !token.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        token.parse().ok().filter(|n| *n > 0)
    }
    let mut parts = text.split_ascii_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("/i") {
        return None;
    }
    let id = positive(parts.next()?)?;
    let quantity = positive(parts.next().unwrap_or("1"))?;
    parts.next().is_none().then_some((id, quantity))
}

fn reason(err: Reject) -> &'static str {
    match err {
        Reject::Occupied => "Space occupied",
        Reject::UnknownDefinition => "Unknown item ID",
        Reject::OutOfBounds => "Outside the grid",
        Reject::Full => "Not enough space",
        _ => "Item unavailable",
    }
}

struct Panel {
    state: Inventory,
    catalog: Catalog,
    mode: Mode,
    motion: motion::Motion,
    portrait: Option<portrait::Portrait>,
    display_name: String,
    pro_badge: bool,
    skillset: Option<String>,
    condition: BTreeMap<ItemId, u8>,
    show_outfit: bool,
    turntable: f32,
    yaw: f32,
    last_yaw: Option<Instant>,
    rotating: bool,
    scrolling: Option<(usize, f32)>,
    layout: Layout,
    cursor: Option<[f32; 2]>,
    item_hint: Option<(ItemId, Instant)>,
    hint_visible: bool,
    drag: Option<Drag>,
    context: Option<(ItemId, [f32; 2])>,
    control: bool,
    quick: details::QuickSlots,
    chat: Chat,
    notice: Option<&'static str>,
    space_until: Option<Instant>,
    dirty: bool,
}
impl Panel {
    fn new(state: Inventory, catalog: Catalog) -> Self {
        Self {
            state,
            catalog,
            mode: Mode::Closed,
            motion: motion::Motion::default(),
            portrait: None,
            display_name: "Survivor".into(),
            pro_badge: false,
            skillset: None,
            condition: BTreeMap::new(),
            show_outfit: true,
            turntable: 0.,
            yaw: 0.,
            last_yaw: None,
            rotating: false,
            scrolling: None,
            layout: Layout::default(),
            cursor: None,
            item_hint: None,
            hint_visible: false,
            drag: None,
            context: None,
            control: false,
            quick: details::QuickSlots::default(),
            chat: Chat::default(),
            notice: None,
            space_until: None,
            dirty: true,
        }
    }
    fn equipped(&self) -> crate::character_capture::outfit::Equipped {
        let mut active = crate::character_capture::outfit::Equipped::default();
        for (item, _) in self.state.worn() {
            match self.catalog[&item.kind].icon {
                Icon::Shirt => active.shirt = true,
                Icon::Pants => active.pants = true,
                Icon::Vest => active.vest = true,
                Icon::Pack => active.pack = true,
                _ => {}
            }
        }
        active
    }
    fn orbit(&mut self, now: Instant) {
        if self.turntable == self.yaw {
            self.last_yaw = None;
            return;
        }
        let dt = now
            .saturating_duration_since(self.last_yaw.replace(now).unwrap_or(now))
            .as_secs_f32();
        self.yaw += (self.turntable - self.yaw) * (dt * 4.).min(1.);
        if (self.turntable - self.yaw).abs() < 0.0001 {
            self.yaw = self.turntable;
        }
        self.dirty = true;
    }
    fn set_mode(&mut self, mode: Mode) {
        if mode == Mode::Chat {
            self.chat.caret_origin = None;
            self.motion = motion::Motion::default();
        } else if mode == Mode::Inventory || self.mode == Mode::Inventory {
            self.motion.restart_clock(Instant::now());
        }
        self.rotating = false;
        self.scrolling = None;
        self.mode = mode;
        self.item_hint = None;
        self.hint_visible = false;
        self.drag = None;
        self.context = None;
        self.notice = None;
        self.chat.text.clear();
        self.dirty = true;
    }
    fn submit(&mut self) {
        let raw = self.chat.text.trim();
        if raw.starts_with(['/', '@']) {
            self.chat.last_command = raw.to_owned();
            let response = if let Some((id, quantity)) = item_command(raw) {
                match self.state.give_or_drop(self.state.revision(), id, quantity) {
                    Ok(grant) => {
                        self.layout.rebuild(&self.state);
                        self.space_until = None;
                        let name = &self.catalog[&id].name;
                        if grant.dropped == 0 {
                            format!("Received {name} [{id}] x{quantity}")
                        } else {
                            format!(
                                "{name} [{id}]  Inventory: {}  Nearby: {}",
                                grant.carried, grant.dropped
                            )
                        }
                    }
                    Err(Reject::Full) => {
                        self.missing_space(Instant::now());
                        "No items issued. Try a smaller quantity.".into()
                    }
                    Err(e) => format!("{} [{}]", reason(e), id),
                }
            } else {
                ITEM_USAGE.into()
            };
            self.chat.message(response);
        } else if !raw.is_empty() {
            self.chat
                .message(format!("{} {}", CHANNELS[self.chat.channel], raw));
        }
        self.set_mode(Mode::Closed);
    }
    fn apply(&mut self, revision: u64, action: Action) {
        self.notice = match self.state.apply(revision, action) {
            Ok(_) => None,
            Err(Reject::Full) => {
                self.missing_space(Instant::now());
                None
            }
            Err(other) => Some(reason(other)),
        };
        self.quick.reconcile(&self.state);
        self.layout.rebuild(&self.state);
        self.dirty = true;
    }
    // PlayerUI.message uses real time and survives pointer motion or closing Tab.
    fn missing_space(&mut self, now: Instant) {
        self.space_until = Some(now + Duration::from_secs(2));
        self.dirty = true;
    }
    fn update_deadlines(&mut self, now: Instant) {
        if self.mode == Mode::Chat {
            // Derive the phase from elapsed time so a slow frame cannot shift the blink.
            let origin = *self.chat.caret_origin.get_or_insert(now);
            let visible = now.saturating_duration_since(origin).subsec_millis() < 500;
            self.dirty |= self.chat.caret_visible != visible;
            self.chat.caret_visible = visible;
        }
        for until in [&mut self.space_until, &mut self.chat.until] {
            if until.is_some_and(|t| t <= now) {
                *until = None;
                self.dirty = true;
            }
        }
    }
    fn target(&self) -> Option<(Place, bool)> {
        let d = self.drag?;
        let cursor = self.inventory_cursor()?;
        let size = self.catalog[&self.state.item(d.id)?.kind]
            .definition
            .footprint(d.turn);
        let placement = self.layout.placement(cursor, size, d.grab, d.turn)?;
        Some((placement, self.state.can_move(d.id, placement).is_ok()))
    }
    // Glazier_uGUI.UpdateTooltip measures real time on the same target.
    // Recheck hit testing only on input or layout changes. The single deadline
    // must invalidate a cached overlay even if the pointer never moves.
    fn update_hint(&mut self, now: Instant) {
        if self.dirty {
            let target = if self.mode == Mode::Inventory
                && self.drag.is_none()
                && self.context.is_none()
                && self.notice.is_none()
                && !self.rotating
                && self.scrolling.is_none()
            {
                self.hover()
            } else {
                None
            };
            if self.item_hint.map(|(id, _)| id) != target {
                self.item_hint = target.map(|id| (id, now));
            }
        }
        let visible = self.item_hint.is_some_and(|(_, since)| {
            now.saturating_duration_since(since) > Duration::from_millis(500)
        });
        self.dirty |= visible != self.hint_visible;
        self.hint_visible = visible;
    }
    fn hover(&self) -> Option<ItemId> {
        let cursor = self.inventory_cursor()?;
        if cursor[1] < self.layout.top() || cursor[1] >= self.layout.bottom() {
            return None;
        }
        self.state
            .items()
            .iter()
            .find(|i| {
                self.layout
                    .item(**i, &self.catalog)
                    .is_some_and(|r| self.layout.visible(r) && r.contains(cursor))
            })
            .map(|i| i.id)
    }
}

#[derive(Default)]
pub(crate) struct Dashboard {
    active: Option<Box<(Panel, Font)>>,
    restore: bool,
    owns_overlay: bool,
    last_hint: Option<crate::interaction::Hint>,
    equipped_revision: Option<u64>,
}
impl Dashboard {
    pub fn load(
        args: &Args,
        menu: &mut Menu,
        preview: Option<&mut crate::Preview>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let Some(path) = &args.inventory_profile else {
            return Ok(Self::default());
        };
        let digest = parse_generation(
            args.inventory_profile_sha256
                .as_deref()
                .ok_or("Inventory requires SHA-256")?,
        )?;
        let mut profile: Profile =
            serde_json::from_slice(&read_input(path, "inventory", 65536, Some(digest))?)?;
        let key = parse_generation(&profile.font_sha256)?;
        let schema = profile.schema;
        let art = profile.art_sha256.take();
        let distance_font = profile.distance_font_sha256.take();
        if (schema == 2) != art.is_some() {
            return Err("Expected art for inventory schema 2".into());
        }
        let condition = std::mem::take(&mut profile.condition);
        let name = profile.display_name.take();
        if profile.skillset > 10 {
            return Err("Unknown skillset badge".into());
        }
        let skillset = (profile.skillset != 0).then(|| format!("skillset_{}", profile.skillset));
        let pro_badge = profile.pro_badge;
        let (state, catalog) = profile.build()?;
        let mut panel = Panel::new(state, catalog);
        panel.pro_badge = pro_badge;
        panel.skillset = skillset;
        if let Some(name) = name {
            if name.trim().is_empty()
                || name.chars().count() > 32
                || name.chars().any(char::is_control)
            {
                return Err("Invalid local display name".into());
            }
            panel.display_name = name;
        }
        for c in condition {
            if c.percent > 100
                || panel.state.item(c.item).is_none()
                || panel.condition.insert(c.item, c.percent).is_some()
            {
                return Err("Invalid item condition".into());
            }
        }
        let bytes = read_input(
            &path.with_file_name("inventory.ttf"),
            "inventory font",
            1024 * 1024,
            Some(key),
        )?;
        let mut font = Font::install(&bytes, menu.theme_mut().ok_or("Inventory needs a theme")?)?;
        if let Some(key) = art {
            let preview = preview.ok_or("Inventory needs the player preview")?;
            let mesh = preview.inspect_mesh()?;
            panel.portrait = Some(portrait::Portrait::load(
                path,
                &key,
                menu.theme_mut().unwrap(),
                mesh,
                preview,
                &panel.catalog,
            )?);
        }
        if let Some(key) = distance_font {
            font.install_distance(path, &key, menu.theme_mut().unwrap())?;
        }
        Ok(Self {
            active: Some(Box::new((panel, font))),
            ..Self::default()
        })
    }
    pub fn sync_equipment(&mut self, preview: &mut crate::Preview) {
        if let Some((panel, _)) = self.active.as_deref()
            && panel.portrait.is_some()
            && self.equipped_revision != Some(panel.state.revision())
        {
            preview.equip(panel.equipped());
            self.equipped_revision = Some(panel.state.revision());
        }
    }
    pub fn open(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.0.mode != Mode::Closed)
    }
    pub fn resize(&mut self, size: [u32; 2], scale: f32) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.rotating = false;
            panel.scrolling = None;
            panel.layout = Layout::new(size, scale, &panel.state);
            panel.drag = None;
            panel.context = None;
            panel.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests;
