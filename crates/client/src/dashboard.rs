//! Local dashboard. No file reads during input or painting. The window owns
//! pointer capture, the engine owns committed placements.
mod card_scroll;
mod craft;
mod details;
mod equipment;
mod ground;
mod hotkeys;
mod input;
mod item_input;
use item_input::{PendingItem, QueuedItem};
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
#[cfg(test)]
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
use details::Shortcuts;
use layout::Layout;
use native_engine::inventory::actor::{
    Actor, Edit, ItemAction, MAX_RULES_BYTES, Rule, Rules, Scenario,
};
use native_engine::inventory::{
    Action, Definition, DefinitionId, Grid, Inventory, Item, ItemId, Place, Reject, Size,
};
use native_engine::simulation::{GridCommand, ItemCommand, ItemEvents, ItemView};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use typeface::Font;

// The two 181-definition profiles with baseline actions measure 82,531 bytes.
const MAX_INVENTORY_BYTES: usize = 16 * 1024 * 1024;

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
    /// One-hop artwork binding. All commands keep definition.id.
    #[serde(default)]
    art_source: Option<DefinitionId>,
    #[serde(skip)]
    paged: bool,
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
    #[serde(default)]
    rules_sha256: Option<String>,
    #[serde(default)]
    pages_sha256: Option<String>,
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
    fn ground_id(&self) -> DefinitionId {
        if self.paged {
            self.definition.id
        } else {
            self.art_id()
        }
    }
    fn art_id(&self) -> DefinitionId {
        self.art_source.unwrap_or(self.definition.id)
    }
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

fn legacy_rules(catalog: &Catalog, ticks: &BTreeMap<DefinitionId, u32>) -> Result<Rules, String> {
    Rules::new(catalog.values().map(|e| Rule {
        definition: e.definition,
        usable: e.details.usable,
        equip_ticks: ticks.get(&e.definition.id).copied(),
        action: e.action(),
        ground: None,
    }))
    .map_err(|why| format!("Invalid legacy item rules {why:?}"))
}

impl Profile {
    fn build(mut self) -> Result<(Inventory, Catalog), String> {
        use native_engine::inventory::InventoryCatalog;
        if !InventoryCatalog::player_pages(self.hands, self.nearby) {
            return Err("Invalid inventory hands/nearby layout".into());
        }
        if let Some((i, entry)) = self
            .catalog
            .iter()
            .enumerate()
            .find(|(_, e)| !InventoryCatalog::player_storage(e.definition))
        {
            return Err(format!(
                "Invalid inventory catalog[{i}] id={} storage page",
                entry.definition.id
            ));
        }
        if !matches!(self.schema, 1 | 2)
            || self.catalog.is_empty()
            || self.catalog.len() > native_assets::cache::MAX_DEFINITIONS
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
        for entry in catalog.values().filter(|e| e.art_source.is_some()) {
            let base = catalog.get(&entry.art_id()).ok_or("Unknown art source")?;
            let mut definition = entry.definition;
            definition.id = base.definition.id;
            if entry.paged {
                definition.size = base.definition.size;
            }
            if self.schema != 2
                || base.art_source.is_some()
                || definition != base.definition
                || entry.details.usable != base.details.usable
                || entry.icon != base.icon
            {
                return Err("Incompatible item art reference".into());
            }
        }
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
    // The cursor can rotate independently of the cell where this started.
    origin: Place,
    revision: u64,
    turn: u8,
    // Keep the initial point in cell units. A rotation may round a point
    // just below an internal cell boundary onto that boundary.
    initial_grab: [f32; 2],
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
    Binding,
    Conflict,
    Equipment,
}

struct HudMessage {
    scope: MessageScope,
    text: std::borrow::Cow<'static, str>,
    until: Instant,
}

struct Panel {
    actor: native_engine::simulation::InventoryPlayer,
    animated: std::collections::BTreeSet<DefinitionId>,
    ground: Option<ground::Ground>,
    reopen_nearby: bool,
    sounds: sounds::Pending,
    pickup_gesture: bool,
    pending_item: Option<QueuedItem>,
    addresses: hotkeys::Addresses,
    catalog: Catalog,
    mode: Mode,
    motion: motion::Motion,
    portrait: Option<portrait::Portrait>,
    display_name: String,
    pro_badge: bool,
    skillset: Option<String>,

    pointer: pointer::Pointer,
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
    shift: bool,
    craft: craft::Craft,
    chat: Chat,
    notice: Option<&'static str>,
    message: Option<HudMessage>,
    vitals: Option<native_engine::life::Vitals>,
    dirty: bool,
}
impl std::ops::Deref for Panel {
    type Target = Actor;
    fn deref(&self) -> &Actor {
        &self.actor
    }
}
impl Panel {
    #[cfg(test)]
    fn new(state: Inventory, catalog: Catalog) -> Self {
        let rules = legacy_rules(&catalog, &BTreeMap::new()).unwrap();
        Self::with_actor(Actor::new(state, rules).unwrap(), catalog)
    }
    fn with_actor(actor: Actor, catalog: Catalog) -> Self {
        Self {
            addresses: hotkeys::Addresses::new(&actor),
            actor: actor.into(),
            animated: Default::default(),
            catalog,
            mode: Mode::Closed,
            motion: motion::Motion::default(),
            portrait: None,
            ground: None,
            reopen_nearby: false,
            sounds: Default::default(),
            pickup_gesture: false,
            pending_item: None,
            display_name: "Survivor".into(),
            pro_badge: false,
            skillset: None,

            pointer: pointer::Pointer::default(),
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
            shift: false,
            craft: craft::Craft::default(),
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
    fn resize(&mut self, size: [u32; 2], scale: f32) {
        // Swapchain recreation also discards the uploaded overlay.
        self.dirty = true;
        let open = self.mode == Mode::Inventory && self.motion.selected == 0;
        if !self
            .layout
            .resize(size, scale, &self.actor.state, open, self.reopen_nearby)
        {
            return;
        }
        self.pointer.clear();
        self.rotating = false;
        self.scrolling = None;
        self.stop_drag();
        self.context = None;
    }
    // PlayerDashboardInventoryUI checks addresses and resets Nearby on
    // entering the inventory tab, including from another dashboard tab.
    fn enter_page(&mut self, recipe: Option<DefinitionId>) {
        match self.motion.selected {
            0 => {
                self.addresses.refresh(&self.actor, None);
                self.reopen_nearby = self.ground.is_some();
                if self.reopen_nearby {
                    self.layout.start_nearby(&self.actor.state);
                } else {
                    self.layout.rebuild(&self.actor.state);
                }
            }
            1 => self.enter_craft(recipe),
            _ => {}
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        self.keep_new_screen();
        self.craft.editing = false;
        if mode == Mode::Chat {
            self.chat.caret_origin = None;
            self.motion.hide();
        } else if mode == Mode::Inventory || self.mode == Mode::Inventory {
            self.motion.restart_clock(Instant::now());
        }
        self.rotating = false;
        self.scrolling = None;
        self.pointer.clear();
        if mode == Mode::Inventory && self.mode != Mode::Inventory {
            self.enter_page(None);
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
            if let Some((id, quantity)) = item_command(raw) {
                self.queue_item(PendingItem::Grant(
                    self.state.gameplay_revision(),
                    id,
                    quantity,
                ));
            } else {
                self.chat.message(ITEM_USAGE.into());
            }
        } else if !raw.is_empty() {
            self.chat
                .message(format!("{} {}", CHANNELS[self.chat.channel], raw));
        }
        self.set_mode(Mode::Closed);
    }
    fn present_grant(
        &mut self,
        id: DefinitionId,
        quantity: u16,
        result: Result<native_engine::inventory::Grant, Reject>,
    ) {
        let response = match result {
            Ok(grant) => {
                self.cancel_obsolete_drag();
                if self
                    .state
                    .item(grant.first_id)
                    .is_some_and(|i| i.place.is_none())
                {
                    self.sounds.queue(id, Cue::Wear);
                }
                self.refresh_item_layout();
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
        };
        self.chat.message(response);
        self.dirty = true;
    }
    #[cfg(test)]
    fn set_climbing(&mut self, climbing: bool) {
        self.dirty |= self.actor.inventory.set_climbing(climbing);
    }

    fn apply(&mut self, revision: u64, action: Action) {
        self.commit_action(revision, action, !self.climbing);
    }
    fn commit_action(&mut self, revision: u64, action: Action, can_draw: bool) {
        self.submit_grid(GridCommand::Apply(Edit { revision, action }, can_draw));
    }

    fn submit_grid(&mut self, cmd: GridCommand) {
        self.queue_item(PendingItem::Grid(cmd, None));
    }

    fn commit_grid(
        &mut self,
        cmd: GridCommand,
        view: Option<ItemView<'_>>,
        slot: Option<usize>,
        may_close: bool,
    ) {
        let revision = cmd.revision();
        let event = self.item_command(ItemCommand::Grid(cmd, view, slot));
        self.dirty |= event.slot_changed;
        let close = event.response.draw_requested
            || matches!(event.response.edit,Some(Ok(ref moved)) if moved.draw_requested);
        let edited = revision != self.state.revision()
            && matches!(event.response.edit, Some(Ok(moved)) if self.context.is_some_and(|(id, _)| id == moved.id));
        let stowed = matches!(cmd,GridCommand::Activate{id,..} if self.context.is_some_and(|(target, _)| target == id))
            && event.response.stow == Some(Ok(()));
        if may_close && (edited || stowed) {
            self.context = None;
            self.dirty = true;
        }
        self.present_edit(revision, event);
        if close && may_close && self.mode == Mode::Inventory {
            self.set_mode(Mode::Closed);
        }
    }

    fn item_command(&mut self, cmd: ItemCommand<'_>) -> ItemEvents {
        let event = self
            .actor
            .item_command(self.ground.as_mut().map(|g| &mut g.bodies), cmd);
        if let Some(native_engine::simulation::BindingAck(_, index, _, None)) = event.binding {
            self.addresses
                .refresh(&self.actor, Some(usize::from(index)));
        }
        event
    }
    fn cancel_obsolete_drag(&mut self) {
        self.reconcile_pointer();
        // Another pointer gesture can start after queuing the command.
        // Never allow a later release to act on an obsolete projection.
        if self.drag.is_some_and(|d| {
            d.revision != self.state.revision()
                || self.state.item(d.id).and_then(|i| i.place) != Some(d.origin)
        }) {
            self.pointer.clear();
            self.stop_drag();
        }
    }
    fn refresh_item_layout(&mut self) {
        if self.mode != Mode::Inventory || self.motion.selected != 0 {
            self.layout.rebuild(&self.actor.state);
        } else if self.reopen_nearby {
            self.layout.start_nearby(&self.actor.state);
        } else {
            self.layout.refresh_open(&self.actor.state);
        }
    }
    fn present_edit(&mut self, revision: u64, event: ItemEvents) {
        let Some(result) = event.response.edit else {
            return;
        };
        self.cancel_obsolete_drag();
        self.notice = match result {
            Ok(moved) => {
                if revision != self.state.revision()
                    && let Some(item) = self.state.item(moved.id)
                    && item.place.is_none()
                {
                    self.sounds.queue(item.kind, Cue::Wear);
                }
                if let Some(pickup) = event.pickup {
                    self.sounds.queue(pickup.kind, Cue::World(pickup.anchor));
                    self.pickup_gesture = pickup.gesture;
                }
                None
            }
            Err(Reject::Full) => {
                self.missing_space(Instant::now());
                None
            }
            Err(other) => Some(reason(other)),
        };
        self.refresh_item_layout();
        self.dirty = true;
    }
    // PlayerUI.message uses real time and survives pointer motion or closing Tab.
    fn show_message(
        &mut self,
        scope: MessageScope,
        text: impl Into<std::borrow::Cow<'static, str>>,
        now: Instant,
    ) {
        // Selection hints must not replace an error before it can be read.
        // Another command can still report a new error immediately.
        if scope == MessageScope::Equipment
            && self
                .message
                .as_ref()
                .is_some_and(|m| m.until > now && m.scope != MessageScope::Equipment)
        {
            return;
        }
        self.message = Some(HudMessage {
            scope,
            text: text.into(),
            until: now + Duration::from_secs(2),
        });
        self.dirty = true;
    }
    fn overlay_message(&self, hud: bool) -> Option<&str> {
        self.message
            .as_ref()
            .filter(|m| hud || m.scope != MessageScope::Equipment)
            .map(|m| m.text.as_ref())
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
        let item = self.state.item(self.held()?)?;
        let label = self.catalog[&item.kind].details.fill_label.as_deref()?;
        Some((label, item.fill_percent))
    }

    // Start the message only when the model actually changes hands.
    // Inventory revisions can refresh the loadout without another equip.
    #[cfg(test)]
    fn commit_selection(&mut self, now: Instant) {
        let changed = self.actor.inventory.fixture_commit();
        self.show_selection(now, changed);
    }

    fn show_selection(&mut self, now: Instant, changed: bool) {
        if changed {
            if let Some(item) = self.held().and_then(|id| self.state.item(id)) {
                self.sounds.queue(item.kind, Cue::Equip);
            }
            self.dismiss_message(MessageScope::Equipment);
            if let Some(item) = self.held().and_then(|id| self.state.item(id))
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
        // An area click has no destination cell to preview.
        if placement.page == self.state.nearby().page {
            return None;
        }
        Some((placement, self.state.drag_action(d.id, placement)))
    }
    // Glazier_uGUI.UpdateTooltip measures real time on the same target.
    // Recheck hit testing only on input or layout changes. The single deadline
    // must invalidate a cached overlay even if the pointer never moves.
    fn update_hint(&mut self, now: Instant) {
        self.recipe_hint(now);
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
    // Two dashboard transitions may run between simulation ticks. The
    // old ground cells cannot be painted or clicked on the new visit.
    fn grid_items(&self) -> impl Iterator<Item = &Item> {
        let pending = self.reopen_nearby;
        let nearby = self.state.nearby().page;
        self.state
            .items()
            .iter()
            .filter(move |item| !pending || item.place.is_none_or(|place| place.page != nearby))
    }
    fn hover(&self) -> Option<ItemId> {
        let cursor = self.inventory_cursor()?;
        if cursor[1] < self.layout.top() || cursor[1] >= self.layout.bottom() {
            return None;
        }
        self.grid_items()
            .find(|i| {
                self.layout
                    .item(**i, &self.catalog)
                    .is_some_and(|r| self.layout.visible(r) && r.contains(cursor))
            })
            .map(|i| i.id)
    }
}

#[derive(PartialEq, Eq)]
struct InspectSample {
    tick: u64,
    revision: u64,
    selected: Option<ItemId>,
    availability: (bool, [Option<u16>; 3]),
}

#[derive(Default)]
pub(crate) struct Dashboard {
    pub(crate) loot_seed: Option<u64>,
    pub(crate) geometry: Option<native_engine::simulation::geometry::MapData>,
    // Retain already verified bytes for the slot only until startup binds
    // them to the map. Legacy profiles have no independent gameplay rules.
    slot_rules: Option<([u8; 32], Vec<u8>)>,
    active: Option<Box<(Panel, Font)>>,
    restore: bool,
    owns_overlay: bool,
    last_hint: Option<crate::interaction::Hint>,
    inspect_tick: Option<InspectSample>,
}
impl Dashboard {
    pub fn load(
        args: &Args,
        menu: &mut Menu,
        preview: Option<&mut crate::Preview>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let Some(path) = &args.inventory_profile else {
            return Ok(Self {
                loot_seed: quality::resolve_seed(false, None, args.loot_seed, args.player_smoke)?,
                ..Self::default()
            });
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
        let rules_key = profile.rules_sha256.take();
        let pages = profile
            .pages_sha256
            .take()
            .map(|pin| {
                crate::renderer::catalog::Index::open(
                    &read_input(
                        &path.with_file_name("items.pages.json"),
                        "item pages",
                        8 << 20,
                        Some(parse_generation(&pin)?),
                    )?,
                    crate::character_cpu::open_regular(
                        &path.with_file_name("items.pages"),
                        "item pages",
                    )?,
                )
            })
            .transpose()?;
        if let Some(index) = &pages {
            if ground.is_none() || schema != 2 {
                return Err("Paged models require a world and inventory art".into());
            }
            let mut found = 0;
            for item in &mut profile.catalog {
                if index.entries.contains_key(&item.definition.id) {
                    if item.art_source.is_none() {
                        return Err("Paged item needs a socket and animation template".into());
                    }
                    item.paged = true;
                    found += 1;
                }
            }
            if found != index.entries.len() {
                return Err("Unknown paged item".into());
            }
        }
        let (state, catalog) = profile.build()?;
        let standalone = rules_key.is_some();
        if catalog.values().any(|e| e.art_source.is_some()) && !standalone {
            return Err("Shared presentation requires independent rules".into());
        }
        let mut geometry = None;
        let mut slot_rules = None;
        let actor = if let Some(pin) = rules_key {
            let bytes = read_input(
                &path.with_file_name("rules.json"),
                "gameplay rules",
                MAX_RULES_BYTES,
                Some(parse_generation(&pin)?),
            )?;
            let scenario = Scenario::load_detailed(&bytes).map_err(|err| {
                format!(
                    "Invalid gameplay rules {} ({pin}): {err}",
                    path.with_file_name("rules.json").display()
                )
            })?;
            let actor = scenario
                .spawn()
                .map_err(|e| format!("Invalid start {e:?}"))?;
            if !actor.state.same_initial_layout(&state)
                || scenario.rules().entries().len() != catalog.len()
                || scenario.rules().entries().any(|r| {
                    !catalog.get(&r.definition.id).is_some_and(|entry| {
                        r.definition == entry.definition
                            && r.usable == entry.details.usable
                            && r.action == entry.action()
                            && r.ground.is_some() == ground.is_some()
                    })
                })
                || !actor.quick().iter().skip(2).eq(shortcuts)
            {
                return Err("Gameplay and presentation profiles disagree".into());
            }
            geometry = scenario.into_geometry();
            if args.load.is_some() || args.save.is_some() {
                slot_rules = Some((digest, bytes));
            }
            actor
        } else {
            Actor::new(state, legacy_rules(&catalog, &BTreeMap::new())?)
                .map_err(|_| "incompatible inventory rules")?
        };
        let loot_seed = quality::resolve_seed(
            ground.is_some(),
            actor.rules().loot_seed(),
            args.loot_seed,
            args.player_smoke,
        )?;
        let mut panel = Panel::with_actor(actor, catalog);
        let mut equip_ticks = BTreeMap::new();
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
                let models: BTreeMap<_, _> = db.models.iter().map(|m| (m.kind, m)).collect();
                if models.len() != db.models.len()
                    || !db.supports_clothing(|k| {
                        panel
                            .catalog
                            .get(&k)
                            .is_some_and(|e| e.definition.storage.is_some())
                    })
                    || models.keys().any(|k| {
                        !panel
                            .catalog
                            .get(k)
                            .is_some_and(|e| e.details.usable && e.art_source.is_none())
                    })
                {
                    return Err("Equipment does not match usable catalog".into());
                }
                for (&kind, details_entry) in panel.catalog.iter().filter(|(_, e)| e.details.usable)
                {
                    let model = models
                        .get(&details_entry.art_id())
                        .ok_or("Missing equipment presentation")?;
                    let duration = preview.action_duration(&model.action)?;
                    if standalone {
                        if panel.actor.rules().get(kind).and_then(|r| r.equip_ticks)
                            != Some(duration)
                        {
                            return Err("Equip animation differs from gameplay duration".into());
                        }
                    } else {
                        equip_ticks.insert(kind, duration);
                    }
                    if let Some(parts) = &model.parts {
                        use crate::held_parts::Action;
                        let details = &details_entry.details;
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
                panel.animated.extend(
                    db.models
                        .iter()
                        .filter(|m| m.parts.is_some())
                        .map(|m| m.kind),
                );
                let preferred = equipment::initial_hints(&panel, shortcuts);
                preview.prefetch_held(preferred);
                Some(db)
            } else {
                None
            };
            panel.portrait = Some(portrait::Portrait::load(
                path,
                &key,
                menu.theme_mut().ok_or("Inventory theme unavailable")?,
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
        if !standalone {
            panel.actor = Actor::new(
                panel.actor.inventory.into_state(),
                legacy_rules(&panel.catalog, &equip_ticks)?,
            )
            .map_err(|_| "incompatible inventory timings")?
            .into();
        }
        for (i, key) in shortcuts.into_iter().enumerate() {
            if let Some(id) = key {
                if !panel.bindable(id) || (!standalone && panel.quick().key(id).is_some()) {
                    return Err("Invalid initial shortcut".into());
                }
                if !standalone {
                    panel.actor.inventory.bind_slot(i, Some(id));
                }
            }
        }
        panel.addresses = hotkeys::Addresses::new(&panel.actor);
        if let Some(key) = ground {
            let mode = if args.load.is_some() {
                ground::GroundLoad::Resume
            } else if args.save.is_some() {
                ground::GroundLoad::Save
            } else {
                ground::GroundLoad::Local
            };
            let mut world = ground::Ground::bind(path, &key, &mut panel, loot_seed, mode)?;
            if let Some(index) = pages {
                for (&id, meta) in index.entries.iter() {
                    let hull = world.shapes.get(&id).ok_or("Missing page shape")?;
                    if (hull.height - meta.half[1]).abs() > 0.000002
                        || !hull.pivot.abs_diff_eq(meta.pivot.into(), 0.000002)
                    {
                        return Err("Model page and rules disagree".into());
                    }
                }
                world.models.as_mut().ok_or("Missing ground models")?.pages = Some(index);
            }
            panel.ground = Some(world);
        }
        if let Some(key) = distance_font {
            font.install_distance(
                path,
                &key,
                menu.theme_mut().ok_or("Inventory theme unavailable")?,
            )?;
        }
        // The face, clothing and font loaders use the original 512-pixel stride.
        if let Some(art) = &mut panel.portrait {
            art.install_icons(path, menu.theme_mut().ok_or("Inventory theme unavailable")?)?;
        }
        if panel.catalog.values().any(|e| !font.covers(&e.name)) {
            return Err("Missing inventory item name glyph".into());
        }
        Ok(Self {
            geometry,
            slot_rules,
            loot_seed,
            active: Some(Box::new((panel, font))),
            ..Self::default()
        })
    }
    pub fn update_vitals(&mut self, snapshot: native_engine::life::Vitals) {
        if let Some((p, _)) = self.active.as_deref_mut() {
            if snapshot.health == 0 && (p.mode != Mode::Closed || p.motion.visible()) {
                if p.mode != Mode::Closed {
                    p.set_mode(Mode::Closed);
                }
                p.motion.hide();
                p.dirty = true;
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
            let sample = InspectSample {
                tick,
                revision: p.actor.state.revision(),
                selected: p.actor.selected(),
                availability: preview.inspect_availability(),
            };
            if self.inspect_tick.as_ref() != Some(&sample) {
                view.update_pose(preview)?;
                p.dirty = true;
                self.inspect_tick = Some(sample);
            }
        } else {
            self.inspect_tick = None;
            // Keep the final pose throughout the closing slide or tab change.
            if p.motion.pages[0] == 0.
                && let Some(view) = &mut p.portrait
            {
                view.release_equipment();
            }
        }
        Ok(())
    }

    pub fn catalog_probe(&mut self, tick: u64) -> Result<(), Box<dyn std::error::Error>> {
        let p = &mut self.active.as_deref_mut().ok_or("Missing smoke catalog")?.0;
        if tick == 0 && !p.item_command(ItemCommand::Slot(2)).slot_changed {
            return Err("Missing smoke shortcut".into());
        }
        match tick % 480 {
            240 => p.set_mode(Mode::Inventory),
            360 => p.set_mode(Mode::Closed),
            _ => {}
        }
        Ok(())
    }
    pub fn gesture_rules(&self) -> Option<&[native_engine::gestures::Definition]> {
        self.active.as_deref()?.0.actor.rules().gestures()
    }

    pub fn hands_busy(&self) -> bool {
        // Selection changes at the tick boundary. The old model stays until release completes.
        self.active.as_deref().is_some_and(|(p, _)| p.hands_busy())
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
            panel.resize(size, scale);
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::local::{held_test_preview, load_with_menu, profile_args};

#[cfg(test)]
mod art_reference {
    use super::*;
    use serde_json::json;

    fn profile(n: u16) -> Profile {
        let catalog: Vec<_> = (1..=n)
            .map(|id| {
                json!({
                    "definition":{"id":id,"size":[1,1]}, "icon":"milk",
                    "art_source": (id>1).then_some(1), "name":format!("Milk {id}")
                })
            })
            .collect();
        serde_json::from_value(json!({
            "schema":2, "font_sha256":"test", "hands":{"page":2,"size":[5,3]},
            "nearby":{"page":8,"size":[8,3]}, "catalog":catalog,
            "items":[{"id":7,"kind":n,"place":{"page":2,"cell":[0,0]}}]
        }))
        .unwrap()
    }

    #[test]
    fn independent_inventory_without_ground_validates_before_the_theme() {
        use clap::Parser;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("inventory.json");
        let digest = native_assets::source::sha256;
        let mut ui = json!({"schema":1,"font_sha256":digest(b"font"),"hands":{"page":2,"size":[5,3]},
            "nearby":{"page":8,"size":[8,3]},"catalog":[{"definition":{"id":1,"size":[1,1]},"icon":"milk","name":"Milk"}],
            "items":[{"kind":1,"id":7,"place":{"page":2,"cell":[0,0]}}]});
        let mut rules = ui.clone();
        rules.as_object_mut().unwrap().remove("font_sha256");
        rules["catalog"][0] = json!({"definition":{"id":1,"size":[1,1]},"usable":false});
        rules["shortcuts"] = json!([null, null, null, null, null, null, null, null]);
        std::fs::write(temp.path().join("inventory.ttf"), b"font").unwrap();
        let check = |profile: &serde_json::Value| {
            let bytes = serde_json::to_vec(profile).unwrap();
            std::fs::write(&path, &bytes).unwrap();
            let mut args = Args::try_parse_from(["check"]).unwrap();
            args.inventory_profile = Some(path.clone());
            args.inventory_profile_sha256 = Some(digest(&bytes));
            Dashboard::load(&args, &mut Menu::default(), None)
                .err()
                .unwrap()
                .to_string()
        };
        assert_eq!(check(&ui), "Inventory needs a theme");
        let bytes = serde_json::to_vec(&rules).unwrap();
        std::fs::write(temp.path().join("rules.json"), &bytes).unwrap();
        ui["rules_sha256"] = json!(digest(&bytes));
        assert_eq!(check(&ui), "Inventory needs a theme");
        for (field, val) in [
            ("/items/0/place/cell", json!([1, 0])),
            ("/items/0/quality", json!(43)),
            ("/catalog/0/definition/size", json!([1, 2])),
        ] {
            let mut other = ui.clone();
            if field.ends_with("quality") {
                other["items"][0]["quality"] = val;
            } else {
                *other.pointer_mut(field).unwrap() = val;
            }
            assert_eq!(
                check(&other),
                "Gameplay and presentation profiles disagree",
                "{field}"
            );
        }
    }

    #[test]
    fn thousands_of_distinct_items_share_one_source_without_changing_actions() {
        let n = native_assets::cache::MAX_DEFINITIONS as u16;
        let (state, catalog) = profile(n).build().unwrap();
        assert_eq!(catalog.len(), usize::from(n));
        assert!(catalog.values().all(|e| e.art_id() == 1));
        assert_eq!(state.item(7).unwrap().kind, n);
        assert!(
            profile(native_assets::cache::MAX_DEFINITIONS as u16 + 1)
                .build()
                .is_err()
        );
    }
    #[test]
    fn missing_cyclic_chained_and_incompatible_references_fail() {
        for source in [2, 3, 4] {
            let mut p = profile(3);
            p.catalog[2].art_source = Some(source);
            assert!(p.build().is_err());
        }
        let mut p = profile(3);
        p.catalog[2].definition.size = [1, 2];
        assert!(p.build().is_err());
        let mut p = profile(2);
        p.schema = 1;
        assert!(p.build().is_err());
    }
}
