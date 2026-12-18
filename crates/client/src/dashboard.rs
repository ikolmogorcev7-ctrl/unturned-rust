//! Local dashboard. No file reads during input or painting. The window owns
//! pointer capture, the engine owns committed placements.
mod card_scroll;
mod details;
mod ground;
mod input;
mod layout;
mod medical;
mod motion;
mod paint;
mod pointer;
mod portrait;
#[cfg(test)]
pub(crate) use portrait::icon_probe;
mod quality;
mod refill;
pub(crate) use refill::Aim;
mod sounds;
mod typeface;
use crate::audio::{Cue, ItemEvent};

// Dashboard pages, excluding the theme and the distance field appended to it.
const MAX_ART_ROWS: u32 = 7 * crate::gesture_menu::theme::SIDE;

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

// The two 181-definition profiles with baseline actions measure 82,531 bytes.
const MAX_INVENTORY_BYTES: usize = 96 * 1024;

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
    world_quality: quality::WorldQuality,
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
    #[serde(default)]
    shortcuts: [Option<ItemId>; 8],
    #[serde(default)]
    equipment_sha256: Option<String>,
    #[serde(default)]
    ground_sha256: Option<String>,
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
    fn quality(&self, item: Item) -> Option<u8> {
        self.details
            .show_quality
            .unwrap_or(self.definition.storage.is_some() || self.details.water != 0)
            .then_some(item.quality)
    }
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
    fn build(mut self) -> Result<(Inventory, Catalog), String> {
        if !matches!(self.schema, 1 | 2)
            || self.catalog.is_empty()
            || self.catalog.len() > 256
            || self.catalog.iter().any(|e| {
                (self.schema == 1 && e.icon == Icon::Other)
                    || !e.world_quality.valid()
                    || !e.details.valid()
                    || e.definition.flask.is_some() != e.details.refill.is_some()
                    || e.name.trim().is_empty()
                    || e.name.len() > 48
                    || !e.name.chars().all(typeface::item_letter)
            })
        {
            return Err("Invalid inventory catalog".into());
        }
        // Import condition overrides from early local profiles once.
        let mut seen = std::collections::BTreeSet::new();
        for c in self.condition {
            if !seen.insert(c.item) {
                return Err("Duplicate item condition".into());
            }
            let i = self
                .items
                .iter_mut()
                .find(|i| i.id == c.item)
                .ok_or("Unknown condition item")?;
            i.quality = c.percent;
        }
        let state = Inventory::new(
            self.hands,
            self.nearby,
            self.catalog.iter().map(|e| e.definition),
            self.items,
        )
        .map_err(|why| format!("Invalid inventory data: {why:?}"))?;
        let catalog = self
            .catalog
            .into_iter()
            .map(|e| (e.definition.id, e))
            .collect();
        medical::check_links(&catalog)?;
        Ok((state.with_growing_nearby(), catalog))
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

// One bottom-centre message at a time, independently of the chat log.
// Inventory errors persist across a mode change. Equipment information
// belongs to the current selection and leaves with it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MessageScope {
    Inventory,
    Equipment,
}

struct HudMessage {
    scope: MessageScope,
    text: std::borrow::Cow<'static, str>,
    until: Instant,
}

struct Panel {
    ground: Option<ground::Ground>,
    sounds: sounds::Pending,
    pickup_gesture: bool,
    climbing: bool,
    flags: native_engine::quests::QuestFlags,
    state: Inventory,
    catalog: Catalog,
    mode: Mode,
    motion: motion::Motion,
    portrait: Option<portrait::Portrait>,
    display_name: String,
    pro_badge: bool,
    skillset: Option<String>,

    pointer: pointer::Pointer,
    equip_complete: bool,
    turntable: f32,
    yaw: f32,
    inspect_height: f32,
    next_height: f32,
    rotating: bool,
    scrolling: Option<(usize, f32)>,
    layout: Layout,
    cursor: Option<[f32; 2]>,
    item_hint: Option<(ItemId, Instant)>,
    hint_visible: bool,
    drag: Option<Drag>,
    context: Option<(ItemId, [f32; 2])>,
    card_scroll: card_scroll::Scroll,
    control: bool,
    quick: details::QuickSlots,
    in_hand: Option<ItemId>,
    changing: bool,
    using: Option<medical::Use>,
    chat: Chat,
    notice: Option<&'static str>,
    message: Option<HudMessage>,
    vitals: Option<native_engine::life::Vitals>,
    dirty: bool,
}
impl Panel {
    fn new(state: Inventory, catalog: Catalog) -> Self {
        let mut quick = details::QuickSlots::default();
        quick.reconcile(&state);
        Self {
            state,
            flags: Default::default(),
            catalog,
            mode: Mode::Closed,
            motion: motion::Motion::default(),
            portrait: None,
            ground: None,
            sounds: Default::default(),
            pickup_gesture: false,
            climbing: false,
            display_name: "Survivor".into(),
            pro_badge: false,
            skillset: None,

            pointer: pointer::Pointer::default(),
            equip_complete: false,
            turntable: 0.,
            yaw: 0.,
            inspect_height: 0.,
            next_height: 0.,
            rotating: false,
            scrolling: None,
            layout: Layout::default(),
            cursor: None,
            item_hint: None,
            hint_visible: false,
            drag: None,
            context: None,
            card_scroll: Default::default(),
            control: false,
            quick,
            in_hand: None,
            changing: false,
            using: None,
            chat: Chat::default(),
            notice: None,
            message: None,
            vitals: None,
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
    // PlayerLook updates yaw before placing the camera, then advances the
    // anchor for the next frame. Both continue while the inventory is closed.
    fn orbit(&mut self, stance: Option<native_engine::stance::PlayerStance>, dt: f32) {
        use native_engine::stance::PlayerStance;
        let t = (4. * dt).clamp(0., 1.);
        let yaw = self.yaw + (self.turntable - self.yaw) * t;
        if self.mode == Mode::Inventory {
            self.dirty |= self.yaw != yaw || self.inspect_height != self.next_height;
        }
        self.yaw = yaw;
        self.inspect_height = self.next_height;
        let target = match stance {
            Some(PlayerStance::Stand) => 1.05,
            Some(PlayerStance::Crouch) => 0.95,
            Some(PlayerStance::Prone) => 0.3,
            None => return,
        };
        self.next_height += (target - self.next_height) * t;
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
        self.pointer.clear();
        if mode == Mode::Inventory && self.mode != Mode::Inventory {
            self.layout.rebuild(&self.state);
        }
        self.mode = mode;
        self.item_hint = None;
        self.hint_visible = false;
        self.stop_drag();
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
                        if self
                            .state
                            .item(grant.first_id)
                            .is_some_and(|i| i.place.is_none())
                        {
                            self.sounds.queue(id, Cue::Wear);
                        }
                        self.quick.reconcile(&self.state);
                        if !self.climbing && !self.hands_busy() {
                            for n in 0..grant.carried {
                                self.draw_acquired(grant.first_id + u32::from(n));
                                if self.hands_busy() {
                                    break;
                                }
                            }
                        }
                        self.layout.rebuild(&self.state);
                        self.dismiss_message(MessageScope::Inventory);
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
    fn hands_busy(&self) -> bool {
        self.quick.selected.is_some() || self.in_hand.is_some()
    }

    // Only usable items in a compatible page can go straight into a free
    // hand. In particular a spare weapon in a backpack stays packed.
    fn draw_acquired(&mut self, id: ItemId) {
        if let Some(item) = self.state.item(id)
            && self.catalog[&item.kind].details.usable
            && item
                .place
                .is_some_and(|place| self.catalog[&item.kind].definition.slot.allows(place.page))
        {
            self.quick.selected = Some(id);
        }
    }

    fn apply(&mut self, revision: u64, action: Action) {
        self.commit_action(revision, action, !self.climbing);
    }
    fn commit_action(&mut self, revision: u64, action: Action, can_draw: bool) {
        if self.blocked_by_use(action) {
            return;
        }
        let from_ground = match action {
            Action::Pickup(_) => true,
            Action::Move(id, _) | Action::Wear(id) | Action::Transfer(id, _) => self
                .state
                .item(id)
                .and_then(|i| i.place)
                .is_some_and(|p| p.page == self.state.nearby().page),
            _ => false,
        };
        let auto = from_ground
            && (matches!(action, Action::Pickup(_))
                || matches!(action,Action::Transfer(_,page) if page==self.state.hands().page));
        let draw = auto && can_draw && !self.hands_busy();
        let result = self.state.apply(revision, action);
        if result.is_ok()
            && let Action::Swap { moving, other, .. } = action
        {
            self.quick.swapped(&self.state, moving, other);
        }
        self.quick.reconcile(&self.state);
        self.notice = match result {
            Ok(id) => {
                if revision != self.state.revision()
                    && let Some(item) = self.state.item(id)
                {
                    if item.place.is_none() {
                        self.sounds.queue(item.kind, Cue::Wear);
                    } else if !from_ground
                        && matches!(action, Action::Move(..) | Action::Transfer(..))
                        && item
                            .place
                            .is_some_and(|place| place.page == self.state.nearby().page)
                        && let Some(g) = self.ground.as_mut()
                    {
                        g.manual.insert(id);
                    }
                }
                if from_ground
                    && self.state.item(id).is_some_and(|item| {
                        item.place
                            .is_none_or(|place| place.page != self.state.nearby().page)
                    })
                {
                    if let Some(g) = self.ground.as_mut() {
                        if let Some(body) = g.bodies.remove(&id) {
                            self.sounds
                                .queue(self.state.item(id).unwrap().kind, Cue::World(body.anchor));
                        }
                        self.pickup_gesture = can_draw;
                    }
                    if draw {
                        self.draw_acquired(id);
                    }
                }
                None
            }
            Err(Reject::Full) => {
                self.missing_space(Instant::now());
                None
            }
            Err(other) => Some(reason(other)),
        };
        if self.mode == Mode::Inventory {
            self.layout.refresh_open(&self.state);
        } else {
            self.layout.rebuild(&self.state);
        }
        self.dirty = true;
    }
    // PlayerUI.message uses real time and survives pointer motion or closing Tab.
    fn show_message(
        &mut self,
        scope: MessageScope,
        text: impl Into<std::borrow::Cow<'static, str>>,
        now: Instant,
    ) {
        self.message = Some(HudMessage {
            scope,
            text: text.into(),
            until: now + Duration::from_secs(2),
        });
        self.dirty = true;
    }
    fn dismiss_message(&mut self, scope: MessageScope) {
        if self.message.as_ref().is_some_and(|m| m.scope == scope) {
            self.message = None;
            self.dirty = true;
        }
    }
    fn missing_space(&mut self, now: Instant) {
        self.show_message(MessageScope::Inventory, "Missing Space", now);
    }
    fn held_fill(&self) -> Option<(&str, u8)> {
        let item = self.state.item(self.in_hand?)?;
        let label = self.catalog[&item.kind].details.fill_label.as_deref()?;
        Some((label, item.fill_percent))
    }

    // Start the message only when the model actually changes hands.
    // Inventory revisions can refresh the loadout without another equip.
    fn commit_selection(&mut self, now: Instant) {
        if self.in_hand != self.quick.selected {
            self.in_hand = self.quick.selected;
            if let Some(item) = self.in_hand.and_then(|id| self.state.item(id)) {
                self.sounds.queue(item.kind, Cue::Equip);
            }
            self.dismiss_message(MessageScope::Equipment);
            if let Some(item) = self.in_hand.and_then(|id| self.state.item(id))
                && self.flask_equipped()
            {
                self.show_message(MessageScope::Equipment, refill::label(item.water), now);
            } else if let Some((label, percent)) = self.held_fill() {
                let text = format!("{label}: {percent}%");
                self.show_message(MessageScope::Equipment, text, now);
            }
        }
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
        if self.message.as_ref().is_some_and(|m| m.until <= now) {
            self.message = None;
            self.dirty = true;
        }
        if self.chat.until.is_some_and(|t| t <= now) {
            self.chat.until = None;
            self.dirty = true;
        }
    }
    fn target(&self) -> Option<(Place, Result<Action, Reject>)> {
        let d = self.drag?;
        let cursor = self.inventory_cursor()?;
        let size = self.catalog[&self.state.item(d.id)?.kind]
            .definition
            .footprint(d.turn);
        let placement =
            if let Some(page) = self.layout.slots().iter().position(|s| s.contains(cursor)) {
                Place {
                    page: page as u8,
                    cell: [0, 0],
                    turn: 0,
                }
            } else {
                self.layout.placement(cursor, size, d.grab, d.turn)?
            };
        let action = if placement.page == self.state.nearby().page {
            // The ground section requests a drop, never an exchange.
            Ok(Action::Transfer(d.id, placement.page))
        } else {
            self.state.drag_action(d.id, placement)
        };
        Some((placement, action))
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
    equipped_revision: Option<(u64, Option<ItemId>)>,
    primary: medical::Primary,
    inspect_tick: Option<(u64, u64, Option<ItemId>)>,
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
        let mut profile: Profile = serde_json::from_slice(&read_input(
            path,
            "inventory",
            MAX_INVENTORY_BYTES,
            Some(digest),
        )?)?;
        let key = parse_generation(&profile.font_sha256)?;
        let schema = profile.schema;
        let art = profile.art_sha256.take();
        let distance_font = profile.distance_font_sha256.take();
        if (schema == 2) != art.is_some() {
            return Err("Expected art for inventory schema 2".into());
        }
        let shortcuts = profile.shortcuts;
        let equipment = profile.equipment_sha256.take();
        let ground = profile.ground_sha256.take();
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
        for (i, key) in shortcuts.into_iter().enumerate() {
            if let Some(id) = key {
                if !panel.bindable(id) || panel.quick.key(id).is_some() {
                    return Err("Invalid initial shortcut".into());
                }
                panel.quick.assign(i, id);
            }
        }
        if equipment.is_some() && art.is_none() {
            return Err("Equipment requires dashboard art".into());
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
            for entry in panel.catalog.values() {
                if let Some(t) = &entry.details.treatment {
                    preview.validate_use(&t.action, t.ticks)?;
                }
                if let Some(clips) = &entry.details.refill {
                    preview.validate_use(&clips.drink.action, clips.drink.ticks)?;
                    preview.validate_use(&clips.refill.action, clips.refill.ticks)?;
                }
            }
            let mesh = preview.inspect_mesh()?;
            let bank = if let Some(key) = equipment {
                let db: crate::character_capture::equipment::Bank =
                    serde_json::from_slice(&read_input(
                        &path.with_file_name("equipment.json"),
                        "equipment",
                        1024 * 1024,
                        Some(parse_generation(&key)?),
                    )?)?;
                if !db.supports_clothing(|k| {
                    panel
                        .catalog
                        .get(&k)
                        .is_some_and(|e| e.definition.storage.is_some())
                }) || db
                    .models
                    .iter()
                    .any(|m| !panel.catalog.get(&m.kind).is_some_and(|e| e.details.usable))
                    || panel.catalog.values().any(|e| {
                        e.details.usable && !db.models.iter().any(|m| m.kind == e.definition.id)
                    })
                {
                    return Err("Equipment does not match usable catalog".into());
                }
                for model in &db.models {
                    if let Some(parts) = &model.parts {
                        use crate::held_parts::Action;
                        let details = &panel.catalog[&model.kind].details;
                        if details
                            .treatment
                            .as_ref()
                            .is_some_and(|t| !parts.matches(Action::Use, &t.action))
                            || details.refill.as_ref().is_some_and(|clips| {
                                !parts.matches(Action::Use, &clips.drink.action)
                                    || !parts.matches(Action::Refill, &clips.refill.action)
                            })
                        {
                            return Err("Item use and held parts disagree".into());
                        }
                    }
                }
                Some(db)
            } else {
                None
            };
            panel.portrait = Some(portrait::Portrait::load(
                path,
                &key,
                menu.theme_mut().unwrap(),
                mesh,
                preview,
                &panel.catalog,
                bank.map(|db| (db, ground.is_some())),
            )?);
        }
        if panel
            .portrait
            .as_ref()
            .is_some_and(portrait::Portrait::has_life)
        {
            panel.vitals = Some(Default::default());
        }
        if let Some(key) = ground {
            let seed = args.loot_seed.or_else(|| args.player_smoke.then_some(0));
            panel.ground = Some(ground::Ground::load(path, &key, &mut panel, seed)?);
        }
        if let Some(key) = distance_font {
            font.install_distance(path, &key, menu.theme_mut().unwrap())?;
        }
        // The face, clothing and font loaders use the original 512-pixel stride.
        if let Some(art) = &mut panel.portrait {
            art.install_icons(path, menu.theme_mut().unwrap())?;
        }
        if panel.catalog.values().any(|e| !font.covers(&e.name)) {
            return Err("Missing inventory item name glyph".into());
        }
        Ok(Self {
            active: Some(Box::new((panel, font))),
            ..Self::default()
        })
    }
    pub fn update_vitals(&mut self, snapshot: native_engine::life::Vitals) {
        if let Some((p, _)) = self.active.as_deref_mut() {
            if snapshot.health == 0 && p.mode != Mode::Closed {
                p.set_mode(Mode::Closed);
                p.motion = motion::Motion::default();
            }
            if let Some(current) = &mut p.vitals
                && *current != snapshot
            {
                *current = snapshot;
                p.dirty = true;
            }
        }
    }
    pub fn inspect(
        &mut self,
        preview: &crate::Preview,
        tick: u64,
        stance: Option<native_engine::stance::PlayerStance>,
        dt: f32,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some((p, _)) = self.active.as_deref_mut() else {
            return Ok(());
        };
        p.orbit(stance, dt);
        if p.mode == Mode::Inventory
            && p.motion.selected == 0
            && let Some(view) = &mut p.portrait
        {
            let sample = (tick, p.state.revision(), p.quick.selected);
            if self.inspect_tick != Some(sample) {
                view.update_pose(preview)?;
                p.dirty = true;
                self.inspect_tick = Some(sample);
            }
        } else {
            self.inspect_tick = None;
        }
        Ok(())
    }

    pub fn hands_busy(&self) -> bool {
        // Selection changes on input. The old model stays until release completes.
        self.active.as_deref().is_some_and(|(p, _)| p.hands_busy())
    }

    pub fn sync_equipment(
        &mut self,
        preview: &mut crate::Preview,
        ticks: u64,
        life: &native_engine::life::Life,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let Some((panel, _)) = self.active.as_deref_mut()
            && panel.portrait.is_some()
            && (panel.changing
                || self.equipped_revision != Some((panel.state.revision(), panel.quick.selected)))
        {
            preview.equip(panel.equipped());
            let entry = |item: Item| (item.id, item.kind);
            let can_release = self
                .equipped_revision
                .is_some_and(|(r, _)| r == panel.state.revision())
                && panel.in_hand.is_some();
            if !preview.set_loadout(
                crate::character_capture::equipment::Loadout {
                    held: panel
                        .quick
                        .selected
                        .and_then(|id| panel.state.item(id))
                        .map(entry),
                    weapons: std::array::from_fn(|i| panel.state.weapon(i as u8).map(entry)),
                },
                ticks,
                can_release,
            )? {
                panel.changing = true;
                return Ok(());
            }
            panel.changing = false;
            if panel.in_hand != panel.quick.selected {
                self.primary.equip(life, ticks, preview.equip_duration());
            }
            panel.commit_selection(Instant::now());
            if std::mem::take(&mut panel.pickup_gesture) && !panel.hands_busy() {
                preview.pickup_gesture(ticks)?;
            }
            self.equipped_revision = Some((panel.state.revision(), panel.quick.selected));
        }
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.equip_complete = self.primary.ready(life);
        }
        Ok(())
    }
    pub fn inventory_open(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.0.mode == Mode::Inventory)
    }
    pub fn open(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.0.mode != Mode::Closed)
    }
    pub fn resize(&mut self, size: [u32; 2], scale: f32) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.pointer.clear();
            panel.rotating = false;
            panel.scrolling = None;
            panel.layout = Layout::new(size, scale, &panel.state);
            panel.stop_drag();
            panel.context = None;
            panel.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::local::{held_test_preview, load_with_menu};
