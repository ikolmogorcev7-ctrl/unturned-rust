//! Local dashboard. No file reads during input or painting. The window owns
//! pointer capture, the engine owns committed placements.
mod input;
mod layout;
mod motion;
mod paint;
mod typeface;

use crate::{
    Args,
    character_cpu::{parse_generation, read_input},
    gesture_menu::{Menu, layout::Rect},
};
use layout::Layout;
use native_engine::inventory::{
    Action, Definition, DefinitionId, Grid, Inventory, Item, ItemId, Place, Reject,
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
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
    hands: Grid,
    nearby: Grid,
    catalog: Vec<Entry>,
    items: Vec<Item>,
}
type Catalog = BTreeMap<DefinitionId, Entry>;

impl Profile {
    fn build(self) -> Result<(Inventory, Catalog), String> {
        if self.schema != 1
            || self.catalog.is_empty()
            || self.catalog.len() > 256
            || self.catalog.iter().any(|e| {
                e.name.trim().is_empty()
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
            state,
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

fn give_id(text: &str) -> Option<DefinitionId> {
    let mut parts = text.split_ascii_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("@give") {
        return None;
    }
    let id = parts.next()?;
    (parts.next().is_none() && id.bytes().all(|b| b.is_ascii_digit()))
        .then(|| id.parse().ok())
        .flatten()
        .filter(|n| *n > 0)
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
    layout: Layout,
    cursor: Option<[f32; 2]>,
    drag: Option<Drag>,
    context: Option<(ItemId, [f32; 2])>,
    chat: Chat,
    notice: Option<&'static str>,
    dirty: bool,
}
impl Panel {
    fn new(state: Inventory, catalog: Catalog) -> Self {
        Self {
            state,
            catalog,
            mode: Mode::Closed,
            motion: motion::Motion::default(),
            layout: Layout::default(),
            cursor: None,
            drag: None,
            context: None,
            chat: Chat::default(),
            notice: None,
            dirty: true,
        }
    }
    fn set_mode(&mut self, mode: Mode) {
        if mode == Mode::Chat {
            self.motion = motion::Motion::default();
        } else if mode == Mode::Inventory || self.mode == Mode::Inventory {
            self.motion.restart_clock(Instant::now());
        }
        self.mode = mode;
        self.drag = None;
        self.context = None;
        self.notice = None;
        self.chat.text.clear();
        self.dirty = true;
    }
    fn submit(&mut self) {
        let raw = self.chat.text.trim();
        if raw.starts_with('@') {
            self.chat.last_command = raw.to_owned();
            let response = if let Some(id) = give_id(raw) {
                match self.state.apply(self.state.revision(), Action::Give(id)) {
                    Ok(_) => {
                        self.layout.rebuild(&self.state);
                        format!("Received {} [{}]", self.catalog[&id].name, id)
                    }
                    Err(e) => format!("{} [{}]", reason(e), id),
                }
            } else {
                "Usage: @give <ID>".into()
            };
            self.chat.message(response);
        } else if !raw.is_empty() {
            self.chat
                .message(format!("{} {}", CHANNELS[self.chat.channel], raw));
        }
        self.set_mode(Mode::Closed);
    }
    fn apply(&mut self, revision: u64, action: Action) {
        self.notice = self.state.apply(revision, action).err().map(reason);
        self.layout.rebuild(&self.state);
        self.dirty = true;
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
}
impl Dashboard {
    pub fn load(args: &Args, menu: &mut Menu) -> Result<Self, Box<dyn std::error::Error>> {
        let Some(path) = &args.inventory_profile else {
            return Ok(Self::default());
        };
        let digest = parse_generation(
            args.inventory_profile_sha256
                .as_deref()
                .ok_or("Inventory requires SHA-256")?,
        )?;
        let profile: Profile =
            serde_json::from_slice(&read_input(path, "inventory", 65536, Some(digest))?)?;
        let key = parse_generation(&profile.font_sha256)?;
        let (state, catalog) = profile.build()?;
        let bytes = read_input(
            &path.with_file_name("inventory.ttf"),
            "inventory font",
            1024 * 1024,
            Some(key),
        )?;
        let font = Font::install(&bytes, menu.theme_mut().ok_or("Inventory needs a theme")?)?;
        Ok(Self {
            active: Some(Box::new((Panel::new(state, catalog), font))),
            ..Self::default()
        })
    }
    pub fn open(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.0.mode != Mode::Closed)
    }
    pub fn resize(&mut self, size: [u32; 2], scale: f32) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.layout = Layout::new(size, scale, &panel.state);
            panel.drag = None;
            panel.context = None;
            panel.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests;
