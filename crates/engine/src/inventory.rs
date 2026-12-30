//! Inventory state is independent of input, rendering and the player camera.
//! Rectangle and rotation rules: U3 SDK c8f74c43, Inventory/Items.cs:396-521,
//! Player/PlayerInventory.cs:701-791,1468-1533. See LICENSE.txt and THIRDPARTYNOTICES.txt.
pub mod actor;
mod catalog;
#[cfg(test)]
pub(crate) mod restore_work;
pub use catalog::InventoryCatalog;
pub mod equipment;
pub mod refill;
mod swap;
pub mod use_action;
use crate::life::WaterKind;
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

pub type ItemId = u32;
pub type DefinitionId = u16;
pub type Page = u8;
pub type Size = [u32; 2];

// Bounds keep first-fit scans finite and cap the working copy for a bulk move.
pub const MAX_ITEMS: usize = 256;
pub const MAX_SIDE: u32 = 16;
/// Shared session budget for worn, carried and ground items. The input
/// profile retains its smaller validation limit (MAX_ITEMS).
pub const MAX_LOCAL_ITEMS: usize = 16 * 1024;
/// Even a single column of maximum-height drops must fit at the item cap.
/// Bound the row mask as well, including explicit placements on the ground.
const MAX_LOCAL_ROWS: u32 = MAX_LOCAL_ITEMS as u32 * MAX_SIDE;
pub const MAX_PAGES: usize = 16;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub page: Page,
    pub size: Size,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub id: DefinitionId,
    pub size: Size,
    pub storage: Option<Grid>,
    #[serde(default)]
    pub slot: Slot,
    pub flask: Option<refill::Flask>,
    #[serde(default)]
    pub initial_state: InitialState,
}

/// Initial, unplaced storage payload (ItemStorageAsset.getState).
/// These bytes are immutable until placement. Share them across every
/// pristine instance, including copies dropped and picked up again.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum InitialState {
    #[default]
    Empty,
    Storage,
    Display,
}

impl InitialState {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::Empty => &[],
            Self::Storage => &[0; 17],
            Self::Display => &[0; 21],
        }
    }
}

/// SDK Inventory/ESlotType. A slotted weapon can be stored in a bag but
/// cannot be drawn directly from it. Secondary prefers page 1 on pickup.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    #[default]
    None,
    Primary,
    Secondary,
    Any,
}
impl Slot {
    pub fn allows(self, page: Page) -> bool {
        match page {
            0 => self != Self::None,
            1 => matches!(self, Self::Secondary | Self::Any),
            _ => matches!(self, Self::None | Self::Any),
        }
    }
}

fn pristine() -> u8 {
    100
}

impl Definition {
    pub fn can_return(self) -> bool {
        self.storage.is_none() && self.slot == Slot::None && self.flask.is_none()
    }

    pub fn footprint(self, turn: u8) -> Size {
        let [w, h] = self.size;
        if turn % 2 == 1 { [h, w] } else { [w, h] }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, serde::Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub page: Page,
    pub cell: Size,
    #[serde(default)]
    pub turn: u8,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: ItemId,
    pub kind: DefinitionId,
    /// Per-instance condition. Independent of durability display and fill level.
    #[serde(default = "pristine")]
    pub quality: u8,
    /// ItemRefillAsset uses a single typed byte. It is not a percentage.
    #[serde(default)]
    pub water: WaterKind,
    /// Separate continuous fill level, for example fuel.
    #[serde(default = "pristine")]
    pub fill_percent: u8,
    /// None is reserved for worn clothing. Each slot has a single owner.
    pub place: Option<Place>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Reject {
    InvalidData,
    UnknownItem,
    UnknownDefinition,
    InactivePage,
    OutOfBounds,
    Occupied,
    Full,
    Stale,
    NotWearable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Move(ItemId, Place),
    /// Exchange two carried instances at their respective origins.
    Swap {
        moving: ItemId,
        other: ItemId,
        turn: u8,
    },
    /// From a carried grid, try the weapon's preferred slot and swap in place if occupied.
    SlotWeapon(ItemId),
    Transfer(ItemId, Page),
    /// Take a ground instance after the caller validates reach and line of sight.
    #[serde(skip)]
    Pickup(ItemId),
    Wear(ItemId),
    Remove(ItemId),
    #[serde(skip)]
    Give(DefinitionId),
}

/// One committed allocation of consecutive instance IDs. Carried includes
/// clothing that went directly into a free equipment slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Grant {
    pub first_id: ItemId,
    pub carried: u16,
    pub dropped: u16,
}

/// Only an item command backed by a physical world can release an
/// instance outside the list. Replaying a journal keeps the original
/// rules for its historical prefix. Never written into an inventory save.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TurnRules {
    Grid,
    World,
    JournalV4,
    ThroughV3,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Inventory {
    hands: Grid,
    nearby: Grid,
    // Strict scenarios can only spill inventory into a recoverable ground system.
    ground_overflow: bool,
    pub(crate) turn_rules: TurnRules,
    item_limit: usize,
    weapon_pages: bool,
    definitions: Arc<BTreeMap<DefinitionId, Definition>>,
    items: Vec<Item>,
    // Outside Nearby. These instances count against the same budget and
    // cannot be moved, bound or equipped through a stale inventory cell.
    distant: BTreeMap<ItemId, Item>,
    revision: u64,
    projection_changes: u64,
    next_id: ItemId,
}

fn valid_size(size: Size) -> bool {
    size.into_iter().all(|n| (1..=MAX_SIDE).contains(&n))
}

/// Schema 1 reserves 0/1 for weapons, 7 for external storage and 8 for Nearby.
pub const PERSONAL_PAGES: std::ops::RangeInclusive<u8> = 2..=6;
impl Inventory {
    pub fn personal(&self, page: u8) -> bool {
        PERSONAL_PAGES.contains(&page) && page != self.nearby.page
    }
    // PlayerInventory.cs 405–461 and Items.cs 323. A stored page may
    // already contain more entries. This is a check on new arrivals.
    fn accepts_entry(&self, page: Page) -> bool {
        const LIMIT: usize = 200;
        self.items.len() < LIMIT
            || self
                .items
                .iter()
                .filter(|item| item.place.is_some_and(|p| p.page == page))
                .nth(LIMIT - 1)
                .is_none()
    }

    pub fn personal_pages(&self) -> impl Iterator<Item = u8> + '_ {
        PERSONAL_PAGES.filter(|&p| self.personal(p))
    }

    pub fn new(
        hands: Grid,
        nearby: Grid,
        definitions: impl IntoIterator<Item = Definition>,
        items: Vec<Item>,
    ) -> Result<Self, Reject> {
        if items.len() > MAX_ITEMS {
            return Err(Reject::InvalidData);
        }
        InventoryCatalog::new(hands, nearby, definitions)?.instantiate(items)
    }

    /// Enable scrollable ground after validating the bounded source profile.
    /// The height is a coordinate limit. No empty cells are allocated.
    pub fn with_growing_nearby(mut self) -> Self {
        self.nearby.size[1] = MAX_LOCAL_ROWS;
        self.item_limit = MAX_LOCAL_ITEMS;
        self
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Compare profile data without conflating it with the runtime policy
    /// that permits overflow only when dropped items can be recovered.
    pub fn same_initial_layout(&self, other: &Self) -> bool {
        self.hands == other.hands
            && self.nearby == other.nearby
            && self.item_limit == other.item_limit
            && self.weapon_pages == other.weapon_pages
            && self.definitions == other.definitions
            && self.items == other.items
            && self.distant == other.distant
            && self.next_id == other.next_id
            && self.revision == other.revision
            && self.projection_changes == other.projection_changes
    }

    pub fn hands(&self) -> Grid {
        self.hands
    }
    /// Only changes to the authoritative inventory count for simulation seeds
    /// and remote commands. A UI drag still uses revision() to detect stale cells.
    pub fn gameplay_revision(&self) -> u64 {
        self.revision - self.projection_changes
    }

    pub fn nearby(&self) -> Grid {
        self.nearby
    }
    /// Carried, worn and visible Nearby instances. For the entire ground
    /// set, including items outside this view, use `ground_items`.
    pub fn items(&self) -> &[Item] {
        &self.items
    }
    pub fn definition(&self, kind: DefinitionId) -> Option<Definition> {
        self.definitions.get(&kind).copied()
    }
    pub fn item(&self, id: ItemId) -> Option<Item> {
        self.items
            .iter()
            .find(|i| {
                #[cfg(test)]
                restore_work::increment(restore_work::ITEM);
                i.id == id
            })
            .copied()
    }
    /// Includes unequipped storage so changing gear keeps the same UI scale.
    pub fn storage_grids(&self) -> impl Iterator<Item = Grid> + '_ {
        self.definitions.values().filter_map(|d| d.storage)
    }
    pub fn worn(&self) -> impl Iterator<Item = (Item, Grid)> + '_ {
        self.items.iter().filter(|i| i.place.is_none()).map(|i| {
            (
                *i,
                self.definitions[&i.kind]
                    .storage
                    .expect("validated garment"),
            )
        })
    }
    pub fn grid(&self, page: Page) -> Option<Grid> {
        [self.hands, self.nearby]
            .into_iter()
            .chain(self.worn().map(|(_, g)| g))
            .find(|g| g.page == page)
    }

    pub fn weapon(&self, page: Page) -> Option<Item> {
        if !self.weapon_pages || page > 1 {
            return None;
        }
        self.items
            .iter()
            .find(|i| i.place.is_some_and(|p| p.page == page))
            .copied()
    }

    pub fn can_move(&self, id: ItemId, to: Place) -> Result<(), Reject> {
        self.move_destination(id, to).map(|_| ())
    }

    fn move_destination(&self, id: ItemId, to: Place) -> Result<Place, Reject> {
        let item = self.item(id).ok_or(Reject::UnknownItem)?;
        if item.place.is_none() {
            return Err(Reject::InvalidData);
        }
        if self.is_ground(&item) && (self.personal(to.page) || self.weapon_pages && to.page < 2) {
            return self.pickup_cell(item, to);
        }
        self.check(Some(id), self.definitions[&item.kind], to)?;
        Ok(to)
    }

    fn checked_size(grid: Grid, def: Definition, p: Place) -> Result<Size, Reject> {
        let size = def.footprint(p.turn);
        if p.turn > 3
            || (0..2).any(|axis| {
                p.cell[axis]
                    .checked_add(size[axis])
                    .is_none_or(|end| end > grid.size[axis])
            })
        {
            return Err(Reject::OutOfBounds);
        }
        Ok(size)
    }

    fn check(&self, ignore: Option<ItemId>, def: Definition, p: Place) -> Result<(), Reject> {
        if self.weapon_pages && p.page < 2 {
            if !def.slot.allows(p.page) || p.cell != [0, 0] || p.turn != 0 {
                return Err(Reject::InvalidData);
            }
            if self.weapon(p.page).is_some_and(|i| Some(i.id) != ignore) {
                return Err(Reject::Occupied);
            }
            return Ok(());
        }
        let grid = self.grid(p.page).ok_or(Reject::InactivePage)?;
        let size = Self::checked_size(grid, def, p)?;
        for item in &self.items {
            #[cfg(test)]
            restore_work::increment(restore_work::PLACEMENT);
            let Some(other) = item.place else { continue };
            if Some(item.id) == ignore || other.page != p.page {
                continue;
            }
            let bounds = self.definitions[&item.kind].footprint(other.turn);
            if swap::overlaps(p, size, other, bounds) {
                return Err(Reject::Occupied);
            }
        }
        Ok(())
    }

    fn space(&self, kind: DefinitionId, page: Page) -> Result<Place, Reject> {
        if page == self.nearby.page {
            return GroundSlots::new(self, &self.items).take(self.definitions[&kind]);
        }
        if self.weapon_pages && page < 2 {
            let at = Place {
                page,
                cell: [0, 0],
                turn: 0,
            };
            self.check(None, self.definitions[&kind], at)?;
            return Ok(at);
        }
        let grid = self.grid(page).ok_or(Reject::InactivePage)?;
        let def = self.definitions[&kind];
        for turn in 0..=u8::from(def.size[0] != def.size[1]) {
            let [w, h] = def.footprint(turn);
            let [cols, rows] = grid.size;
            if w > cols || h > rows {
                continue;
            }
            for y in 0..=rows - h {
                for x in 0..=cols - w {
                    let p = Place {
                        page,
                        cell: [x, y],
                        turn,
                    };
                    if self.check(None, def, p).is_ok() {
                        return Ok(p);
                    }
                }
            }
        }
        Err(Reject::Full)
    }

    fn carried_space(
        &self,
        kind: DefinitionId,
        allow: impl Fn(Page) -> bool,
    ) -> Result<Place, Reject> {
        let mut pages = [None; MAX_PAGES];
        for (i, (_, grid)) in self.worn().enumerate() {
            pages[i] = Some(grid.page);
        }
        pages.sort_unstable();
        std::iter::once(self.hands.page)
            .chain(pages.into_iter().flatten())
            .filter(|&p| allow(p))
            .find_map(|p| self.space(kind, p).ok())
            .ok_or(Reject::Full)
    }

    // Change the grid owner before testing its contents. No partial change
    // escapes if an item cannot be stored or recovered on the ground.
    fn replace_garment(
        &mut self,
        old: ItemId,
        new: Option<ItemId>,
        page: Page,
    ) -> Result<(), Reject> {
        let mut draft = self.clone();
        let mut idx = draft.index(old)?;
        let mut garment = draft.items.remove(idx);
        if let Some(id) = new {
            let at = draft.index(id)?;
            draft.items[at].place = None;
        }
        let mut i = 0;
        while i < draft.items.len() {
            let item = draft.items[i];
            if let Some(p) = item.place
                && p.page == page
                && draft.can_move(item.id, p).is_err()
            {
                if self.ground_overflow {
                    if draft.release_item(i)? {
                        // This item left the local list. The next one now
                        // occupies its old index. Preserve all personal order.
                        idx -= usize::from(i < idx);
                        continue;
                    }
                } else {
                    draft.items[i].place = Some(draft.carried_space(item.kind, |_| true)?);
                }
            }
            i += 1;
        }
        let to = match draft.carried_space(garment.kind, |_| true) {
            Ok(place) => Some(place),
            Err(Reject::Full) if self.ground_overflow => {
                draft.release_cell(draft.space(garment.kind, self.nearby.page))?
            }
            Err(err) => return Err(err),
        };
        if let Some(place) = to {
            garment.place = Some(place);
            draft.items.insert(idx, garment);
        } else {
            draft.release_unlisted(garment);
        }
        self.items = draft.items;
        self.distant = draft.distant;
        Ok(())
    }

    fn auto_place(&self, kind: DefinitionId) -> Result<Option<Place>, Reject> {
        self.auto_place_in(kind, |_| true)
    }

    fn auto_place_in(
        &self,
        kind: DefinitionId,
        allow: impl Fn(Page) -> bool,
    ) -> Result<Option<Place>, Reject> {
        let def = self.definition(kind).ok_or(Reject::UnknownDefinition)?;
        if def.slot != Slot::None {
            for page in [1, 0] {
                if let Ok(p) = self.space(kind, page) {
                    return Ok(Some(p));
                }
            }
        }
        if def.storage.is_some_and(|g| self.grid(g.page).is_none()) {
            Ok(None)
        } else {
            self.carried_space(kind, allow).map(Some)
        }
    }

    fn index(&self, id: ItemId) -> Result<usize, Reject> {
        self.items
            .iter()
            .position(|i| i.id == id)
            .ok_or(Reject::UnknownItem)
    }

    fn next_revision(&self, expected: u64) -> Result<u64, Reject> {
        if self.revision != expected {
            return Err(Reject::Stale);
        }
        self.revision.checked_add(1).ok_or(Reject::Full)
    }

    /// Issue identical items as a single transaction. Only explicit grants
    /// spill to Nearby. A failed transfer from the ground stays on the ground.
    pub fn give_or_drop(
        &mut self,
        expected: u64,
        kind: DefinitionId,
        quantity: u16,
    ) -> Result<Grant, Reject> {
        let next = self.next_revision(expected)?;
        let grant = self.insert_items(kind, quantity, self.ground_overflow)?;
        self.revision = next;
        Ok(grant)
    }

    // Validate the entire ID range before changing state. Walking away
    // from a drop must not make its ID or its share of the budget reusable.
    fn checked_end(&self, kind: DefinitionId, quantity: u16) -> Result<ItemId, Reject> {
        if quantity == 0 {
            return Err(Reject::InvalidData);
        }
        if self.definition(kind).is_none() {
            return Err(Reject::UnknownDefinition);
        }
        if usize::from(quantity) > self.item_limit - self.items.len() - self.distant.len() {
            return Err(Reject::Full);
        }
        self.next_id
            .checked_add(u32::from(quantity))
            .ok_or(Reject::Full)
    }

    fn insert_items(
        &mut self,
        kind: DefinitionId,
        quantity: u16,
        drop_overflow: bool,
    ) -> Result<Grant, Reject> {
        let start = self.items.len();
        let first_id = self.next_id;
        let end = self.checked_end(kind, quantity)?;
        // Both normal and overflow admin grants start with clean water.
        let water = if self.definitions[&kind].flask.is_some() {
            WaterKind::Clean
        } else {
            WaterKind::Empty
        };
        let mut dropped = 0;
        let mut ground = None;
        let mut grid_full = false;
        let result = (first_id..end).try_for_each(|id| {
            // Once one copy fails to fit, subsequent identical copies can
            // skip the personal grids. They can only go to the overflow page.
            if dropped == 0 {
                match self.auto_place(kind) {
                    Ok(place) => {
                        self.items.push(Item {
                            id,
                            kind,
                            place,
                            quality: pristine(),
                            water,
                            fill_percent: pristine(),
                        });
                        return Ok(());
                    }
                    Err(Reject::Full) => {}
                    Err(other) => return Err(other),
                }
            }
            if !drop_overflow {
                return Err(Reject::Full);
            }
            let place = if grid_full {
                None
            } else {
                let cell = ground
                    .get_or_insert_with(|| GroundSlots::new(self, &self.items))
                    .take(self.definitions[&kind]);
                self.release_cell(cell)?
            };
            let item = Item {
                id,
                kind,
                place,
                quality: pristine(),
                water,
                fill_percent: pristine(),
            };
            if place.is_some() {
                self.items.push(item);
            } else {
                // All remaining copies have the same size, with IDs and
                // capacity already checked. No fallible work remains.
                grid_full = true;
                self.release_unlisted(item);
            }
            dropped += 1;
            Ok(())
        });
        if let Err(why) = result {
            // Only the new tail changed. Do not consume IDs or a revision.
            self.items.truncate(start);
            return Err(why);
        }
        self.next_id = end;
        Ok(Grant {
            first_id,
            carried: quantity - dropped,
            dropped,
        })
    }

    // PlayerDashboardInventoryUI.checkSlot and PlayerInventory.ReceiveSwapItem.
    // Validate the return footprint while ignoring only the incoming weapon.
    // No mutation until the entire exchange can commit.
    fn slot_weapon(&mut self, id: ItemId) -> Result<(), Reject> {
        let idx = self.index(id)?;
        let item = self.items[idx];
        let from = item.place.ok_or(Reject::InvalidData)?;
        if !self.weapon_pages || from.page < 2 || from.page == self.nearby.page {
            return Err(Reject::InvalidData);
        }
        let pages: &[Page] = match self.definitions[&item.kind].slot {
            Slot::Primary => &[0],
            Slot::Secondary => &[1, 0],
            _ => return Err(Reject::InvalidData),
        };
        for &page in pages {
            if let Some(previous) = self.weapon(page) {
                if self.swap_items(id, previous.id, 0).is_ok() {
                    return Ok(());
                }
                continue;
            }
            self.items[idx].place = Some(Place {
                page,
                cell: [0, 0],
                turn: 0,
            });
            return Ok(());
        }
        Err(Reject::Full)
    }

    /// Validate first. An identical placement is an acknowledged no-op.
    pub fn apply(&mut self, expected: u64, action: Action) -> Result<ItemId, Reject> {
        let next = self.next_revision(expected)?;
        let id = match action {
            Action::Move(id, to) => {
                let to = self.move_destination(id, to)?;
                let idx = self.index(id)?;
                if self.items[idx].place == Some(to) {
                    return Ok(id);
                }
                // ReceiveDragItem appends to the destination list. Order
                // matters when a rotated drag temporarily covers a neighbour.
                let mut moved = self.items.remove(idx);
                moved.place = Some(to);
                self.items.push(moved);
                id
            }
            Action::Swap {
                moving,
                other,
                turn,
            } => {
                self.swap_items(moving, other, turn)?;
                moving
            }
            Action::SlotWeapon(id) => {
                self.slot_weapon(id)?;
                id
            }
            Action::Pickup(id) => {
                self.pickup(id, self.index(id).ok())?;
                id
            }
            Action::Transfer(id, page) => {
                let idx = self.index(id)?;
                let item = self.items[idx];
                let from = item.place.ok_or(Reject::InvalidData)?;
                if from.page == page {
                    return Ok(id);
                }
                if page == self.hands.page && from.page == self.nearby.page {
                    self.pickup(id, Some(idx))?;
                } else if page == self.nearby.page {
                    self.release_item(idx)?;
                } else {
                    self.items[idx].place = Some(self.space(item.kind, page)?);
                }
                id
            }
            Action::Give(kind) => self.insert_items(kind, 1, false)?.first_id,
            Action::Wear(id) => {
                let idx = self.index(id)?;
                let item = self.items[idx];
                let slot = self.definitions[&item.kind]
                    .storage
                    .ok_or(Reject::NotWearable)?;
                if item.place.is_none() {
                    return Ok(id);
                }
                let previous = self
                    .worn()
                    .find(|(_, g)| g.page == slot.page)
                    .map(|(i, _)| i.id);
                if let Some(old) = previous {
                    self.replace_garment(old, Some(id), slot.page)?;
                } else {
                    self.items[idx].place = None;
                }
                id
            }
            Action::Remove(id) => {
                // Relocate displaced contents in the same commit.
                let idx = self.index(id)?;
                let item = self.items[idx];
                if item.place.is_some() {
                    return Err(Reject::NotWearable);
                }
                let slot = self.definitions[&item.kind]
                    .storage
                    .ok_or(Reject::NotWearable)?;
                self.replace_garment(id, None, slot.page)?;
                id
            }
        };
        self.revision = next;
        Ok(id)
    }
}

mod consume;
pub use consume::Consumption;
mod ground;
use ground::GroundSlots;
pub use ground::NearbyGrid;
#[cfg(test)]
mod tests;
