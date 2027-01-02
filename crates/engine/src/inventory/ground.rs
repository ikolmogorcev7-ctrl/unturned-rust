//! Visibility is a projection of actual drops. The scene owns coordinates
//! and tests reach. This module owns instance state and the Nearby grid.
//! U3 SDK c8f74c43, Managers/ItemManager.cs:362-389,
//! UI/Player/PlayerDashboardInventoryUI.cs:1771-1785,2440-2533.
use super::*;
use std::collections::BTreeSet;

mod observed;
pub use observed::NearbyGrid;

/// World edits can give a drop a provisional slot before its first display.
/// A visible batch uses the same ID order as a receiving NearbyGrid.
#[derive(Clone, Copy)]
pub(super) enum Arrivals<'a> {
    Continue,
    Reopen,
    Released {
        world: &'a crate::ground::Dynamics,
        since: u64,
    },
}

impl Arrivals<'_> {
    fn fresh(self, id: ItemId) -> bool {
        match self {
            Self::Continue => false,
            Self::Reopen => true,
            Self::Released { world, since } => {
                world.get(id).is_some_and(|body| body.appeared >= since)
            }
        }
    }
}

impl Inventory {
    pub(super) fn release_cell(
        &self,
        cell: Result<Place, Reject>,
    ) -> Result<Option<Place>, Reject> {
        match cell {
            Ok(place) => Ok(Some(place)),
            Err(Reject::Full)
                if self.turn_rules == TurnRules::World && self.nearby.size[1] == MAX_LOCAL_ROWS =>
            {
                Ok(None)
            }
            Err(reason) => Err(reason),
        }
    }

    pub(super) fn release_unlisted(&mut self, mut item: Item) {
        item.place = Some(Place {
            page: self.nearby.page,
            cell: [0, 0],
            turn: 0,
        });
        let previous = self.distant.insert(item.id, item);
        debug_assert!(previous.is_none());
    }

    /// True if the instance moved out of the list. A future projection
    /// can repack fragmented rows or keep an oversized item off screen.
    pub(super) fn release_item(&mut self, idx: usize) -> Result<bool, Reject> {
        let cell = self.space(self.items[idx].kind, self.nearby.page);
        if let Some(place) = self.release_cell(cell)? {
            self.items[idx].place = Some(place);
            Ok(false)
        } else {
            let item = self.items.remove(idx);
            self.release_unlisted(item);
            Ok(true)
        }
    }

    fn fits_nearby(&self, item: &Item) -> bool {
        let [w, h] = self.definitions[&item.kind].size;
        w.min(h) <= self.nearby.size[0]
    }

    pub(crate) fn pending_id(&self) -> ItemId {
        self.next_id
    }
    pub(crate) fn instance_count(&self) -> usize {
        self.items.len() + self.distant.len()
    }
    // A server has no UI grid. The sender retains only carried instances.
    pub(crate) fn unproject_ground(&mut self) {
        let page = self.nearby.page;
        self.items.retain(|i| {
            if i.place.is_some_and(|p| p.page == page) {
                let previous = self.distant.insert(i.id, *i);
                debug_assert!(previous.is_none());
                false
            } else {
                true
            }
        })
    }
    pub(crate) fn lend_ground(&mut self, next: &mut Inventory) {
        self.unproject_ground();
        debug_assert!(next.distant.is_empty());
        next.distant = std::mem::take(&mut self.distant);
        next.next_id = self.next_id;
    }

    /// Create a genuine world instance. Visibility is decided later by
    /// `refresh_nearby`. Administrative grants use the pristine path instead.
    pub fn spawn_ground(
        &mut self,
        expected: u64,
        kind: DefinitionId,
        quality: u8,
        fill_percent: u8,
    ) -> Result<ItemId, Reject> {
        let next = self.next_revision(expected)?;
        if quality > 100 || fill_percent > 100 {
            return Err(Reject::InvalidData);
        }
        let end = self.checked_end(kind, 1)?;
        let id = self.next_id;
        self.distant.insert(
            id,
            Item {
                id,
                kind,
                quality,
                water: WaterKind::Empty,
                fill_percent,
                place: Some(Place {
                    page: self.nearby.page,
                    cell: [0, 0],
                    turn: 0,
                }),
            },
        );
        self.next_id = end;
        self.revision = next;
        Ok(id)
    }

    pub(super) fn is_ground(&self, item: &Item) -> bool {
        item.place.is_some_and(|p| p.page == self.nearby.page)
    }

    /// Resolve a picked target without scanning distant items every frame.
    pub fn ground_item(&self, id: ItemId) -> Option<Item> {
        self.distant
            .get(&id)
            .copied()
            .or_else(|| self.item(id).filter(|item| self.is_ground(item)))
    }

    /// One lookup per physical body while resuming. Distant records already
    /// have their own index. Keep only the visible IDs and definition numbers
    /// temporarily, in a different order than the player's saved cells.
    pub(crate) fn saved_ground_kinds(&self) -> impl Fn(ItemId) -> Option<DefinitionId> + '_ {
        let mut nearby: Vec<_> = self
            .items
            .iter()
            .filter(|i| self.is_ground(i))
            .map(|i| (i.id, i.kind))
            .collect();
        nearby.sort_unstable_by_key(|i| i.0);
        move |id| {
            self.distant.get(&id).map(|i| i.kind).or_else(|| {
                nearby
                    .binary_search_by_key(&id, |pair| {
                        #[cfg(test)]
                        super::restore_work::increment(super::restore_work::SEARCH);
                        pair.0
                    })
                    .ok()
                    .map(|pos| nearby[pos].1)
            })
        }
    }

    /// Enumerate each drop once. Only visible entries returned by `items`
    /// have assigned cells. Never derive world coordinates from the UI.
    pub fn ground_items(&self) -> impl Iterator<Item = Item> + '_ {
        self.items
            .iter()
            .filter(|item| self.is_ground(item))
            .chain(self.distant.values())
            .copied()
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn refresh_nearby(
        &mut self,
        mut visible: impl FnMut(ItemId) -> bool,
    ) -> Result<bool, Reject> {
        let ids = self
            .ground_items()
            .map(|item| item.id)
            .filter(|id| visible(*id))
            .collect();
        self.project_ids(&ids, |_| {})
    }

    /// Check the previous projection and only the IDs supplied by the spatial
    /// index. Keep occupied cells stable and place arrivals in ascending ID order.
    pub(super) fn project_ids(
        &mut self,
        ids: &BTreeSet<ItemId>,
        visit: impl FnMut(ItemId),
    ) -> Result<bool, Reject> {
        self.project_cells(ids, Arrivals::Continue, visit)
    }

    pub(super) fn project_cells(
        &mut self,
        ids: &BTreeSet<ItemId>,
        batch: Arrivals<'_>,
        mut visit: impl FnMut(ItemId),
    ) -> Result<bool, Reject> {
        let leaving: BTreeSet<_> = self
            .items
            .iter()
            .filter(|item| self.is_ground(item))
            .map(|item| item.id)
            .inspect(|id| visit(*id))
            .filter(|id| !ids.contains(id))
            .collect();
        let mut arriving: Vec<_> = ids
            .iter()
            .inspect(|id| visit(**id))
            .filter_map(|id| self.distant.get(id).copied())
            // Width is fixed even for a scrolling grid. Keep oversize bodies
            // in the world for direct pickup without blocking their neighbors.
            .filter(|item| self.fits_nearby(item))
            .collect();
        let kept = self
            .items
            .iter()
            .filter(|item| self.is_ground(item) && !leaving.contains(&item.id));
        // Try the fresh placement without disturbing held items or old
        // visible cells. If this fixed grid cannot fit a different packing,
        // fall back to the existing valid cells and only place missing ones.
        let mut rebuilt = false;
        let mut renewed = false;
        if !matches!(batch, Arrivals::Continue) {
            let recent = kept.clone().filter(|i| batch.fresh(i.id));
            if recent.clone().next().is_some() {
                let mut fresh: Vec<_> = recent
                    .clone()
                    .copied()
                    .chain(arriving.iter().copied())
                    .collect();
                fresh.sort_unstable_by_key(|i| i.id);
                let fixed = kept.clone().filter(|i| !batch.fresh(i.id));
                match self.place_arrivals(fixed, &mut fresh) {
                    Ok(all) => {
                        if !all && leaving.is_empty() && arriving.is_empty() && recent.eq(&fresh) {
                            return Ok(false);
                        }
                        arriving = fresh;
                        rebuilt = all;
                        renewed = true;
                    }
                    Err(Reject::Full) => (),
                    Err(why) => return Err(why),
                }
            }
        }
        if leaving.is_empty() && arriving.is_empty() {
            return Ok(false);
        }
        let next = self.next_revision(self.revision)?;
        if !renewed && !arriving.is_empty() {
            rebuilt = self.place_arrivals(kept, &mut arriving)?;
        }
        let nearby = self.nearby.page;
        self.items.retain(|item| {
            if leaving.contains(&item.id) {
                self.distant.insert(item.id, *item);
                false
            } else {
                item.place.is_none_or(|p| p.page != nearby)
                    || !(rebuilt || (renewed && batch.fresh(item.id)))
            }
        });
        for item in arriving {
            self.distant.remove(&item.id);
            self.items.push(item);
        }
        self.revision = next;
        // Count only completed projections. next_revision guarded both counters
        // since projection_changes never exceeds revision.
        self.projection_changes += 1;
        Ok(true)
    }

    /// On success the batch contains arrivals only, unless a fragmented
    /// scrolling page required a full replacement. Never move a carried
    /// item, change the world or bump any counter while computing cells.
    fn place_arrivals<'a>(
        &self,
        kept: impl Iterator<Item = &'a Item> + Clone,
        arriving: &mut Vec<Item>,
    ) -> Result<bool, Reject> {
        let mut slots = GroundSlots::new(self, []);
        for item in kept.clone() {
            slots.restore_cell(
                self.definitions[&item.kind],
                item.place.ok_or(Reject::InvalidData)?,
            )?;
        }
        let fill = |mut slots: GroundSlots, batch: &mut [Item]| -> Result<(), Reject> {
            for item in batch {
                item.place = Some(slots.take(self.definitions[&item.kind])?);
            }
            Ok(())
        };
        match fill(slots, arriving) {
            Ok(()) => Ok(false),
            Err(Reject::Full) if self.nearby.size[1] == MAX_LOCAL_ROWS => {
                // Even if all remaining gaps are shorter than the next
                // item, starting empty allows MAX_SIDE rows per instance.
                arriving.extend(kept.copied());
                arriving.sort_unstable_by_key(|item| item.id);
                fill(GroundSlots::new(self, []), arriving)?;
                Ok(true)
            }
            Err(error) => Err(error),
        }
    }

    // Shared by local drag feedback, the exact move and server placement.
    pub(super) fn pickup_cell(&self, item: Item, mut to: Place) -> Result<Place, Reject> {
        if to.turn > 3 {
            return Err(Reject::OutOfBounds);
        }
        if self.weapon_pages && to.page < 2 {
            to.turn = 0;
        } else if !self.personal(to.page) {
            return Err(Reject::InactivePage);
        }
        if !self.accepts_entry(to.page) {
            return Err(Reject::Full);
        }
        self.check(Some(item.id), self.definitions[&item.kind], to)?;
        Ok(to)
    }

    /// The new command distinguishes an exact cell from automatic placement.
    /// Both can select an instance outside a projected Nearby grid.
    pub(super) fn take_ground(&mut self, id: ItemId, to: Option<Place>) -> Result<(), Reject> {
        let next = self.next_revision(self.revision())?;
        let index = if self.distant.contains_key(&id) {
            None
        } else {
            Some(self.index(id)?)
        };
        self.receive_ground(id, index, |inv, item| match to {
            Some(place) => inv.pickup_cell(item, place).map(Some),
            None => inv.auto_place_in(item.kind, |page| inv.accepts_entry(page)),
        })?;
        self.revision = next;
        Ok(())
    }

    // Unaddressed requests in recorded commands retain the original
    // automatic search, including old profiles with very large grids.
    pub(super) fn pickup(&mut self, id: ItemId, index: Option<usize>) -> Result<(), Reject> {
        self.receive_ground(id, index, |inv, item| inv.auto_place(item.kind))
    }

    fn receive_ground(
        &mut self,
        id: ItemId,
        index: Option<usize>,
        choose: impl FnOnce(&Self, Item) -> Result<Option<Place>, Reject>,
    ) -> Result<(), Reject> {
        let mut item = match index {
            Some(i) => self.items[i],
            None => *self.distant.get(&id).ok_or(Reject::UnknownItem)?,
        };
        if !self.is_ground(&item) {
            return Err(Reject::InvalidData);
        }
        item.place = choose(self, item)?;
        if let Some(i) = index {
            // Entry into a personal page is ordered by pickup, even if a
            // proximity query projected this item into the list earlier.
            // Replacement after consumption depends on this stable order.
            self.items.remove(i);
        } else {
            self.distant.remove(&id);
        }
        self.items.push(item);
        Ok(())
    }
}

const _: () = assert!(MAX_SIDE <= u16::BITS);

pub(super) struct GroundSlots {
    grid: Grid,
    // One bit per column, allocated only through the last occupied row.
    rows: Vec<u16>,
    // At most MAX_SIDE² shapes. Multiple definitions with the same shape
    // start where the previous scan stopped, even in a mixed batch.
    cursors: BTreeMap<Size, Cursor>,
}

#[derive(Default)]
struct Cursor {
    turn: u8,
    row: u32,
}

fn mask(x: u32, width: u32) -> u16 {
    (u16::MAX >> (u16::BITS - width)) << x
}

impl GroundSlots {
    pub(super) fn new<'a>(inv: &Inventory, items: impl IntoIterator<Item = &'a Item>) -> Self {
        let mut slots = Self {
            grid: inv.nearby,
            rows: Vec::new(),
            cursors: BTreeMap::new(),
        };
        for item in items {
            if let Some(p) = item.place
                && p.page == slots.grid.page
            {
                let [w, h] = inv.definitions[&item.kind].footprint(p.turn);
                slots.occupy(p.cell[1], h, mask(p.cell[0], w));
            }
        }
        slots
    }

    /// A saved cell is authoritative. Check bounds before shifting a
    /// column mask or reserving any rows. Never move an overlapping entry
    /// into a free cell during load.
    pub(super) fn restore_cell(&mut self, def: Definition, p: Place) -> Result<(), Reject> {
        debug_assert_eq!(p.page, self.grid.page);
        let [w, h] = Inventory::checked_size(self.grid, def, p)?;
        let [x, y] = p.cell;
        let bits = mask(x, w);
        if self
            .rows
            .iter()
            .skip(y as usize)
            .take(h as usize)
            .any(|row| row & bits != 0)
        {
            return Err(Reject::Occupied);
        }
        self.occupy(y, h, bits);
        Ok(())
    }

    fn occupy(&mut self, y: u32, h: u32, bits: u16) {
        let end = (y + h) as usize;
        if self.rows.len() < end {
            self.rows.resize(end, 0);
        }
        for row in &mut self.rows[y as usize..end] {
            #[cfg(test)]
            super::restore_work::increment(super::restore_work::ROW);
            *row |= bits;
        }
    }

    pub(super) fn take(&mut self, def: Definition) -> Result<Place, Reject> {
        let [cols, height] = self.grid.size;
        let cursor = self.cursors.entry(def.size).or_default();
        while cursor.turn <= u8::from(def.size[0] != def.size[1]) {
            let [w, h] = def.footprint(cursor.turn);
            if w <= cols && h <= height {
                while cursor.row <= height - h {
                    let y = cursor.row;
                    let occupied = self
                        .rows
                        .iter()
                        .skip(y as usize)
                        .take(h as usize)
                        .fold(0u16, |bits, row| bits | row);
                    for x in 0..=cols - w {
                        let bits = mask(x, w);
                        if occupied & bits == 0 {
                            let turn = cursor.turn;
                            self.occupy(y, h, bits);
                            return Ok(Place {
                                page: self.grid.page,
                                cell: [x, y],
                                turn,
                            });
                        }
                    }
                    // No removals during a batch, so rejected rows stay full.
                    cursor.row += 1;
                }
            }
            cursor.row = 0;
            cursor.turn += 1;
        }
        Err(Reject::Full)
    }
}
