//! One receiving player's Nearby cells. Ground positions can change on
//! every tick. Only arrivals, departures and a new release of an existing
//! instance invalidate the previous projection.
use super::{Inventory, Item, ItemId, Reject};
use std::collections::BTreeMap;

/// Start a fresh grid on entering a different session or seat. This is
/// local presentation history, never part of a save or a wire command.
#[derive(Default)]
pub struct NearbyGrid {
    changes: u64,
    cells: Vec<(Item, u64)>,
}

impl NearbyGrid {
    pub(crate) fn arrange(
        &mut self,
        state: &mut Inventory,
        mut visible: BTreeMap<ItemId, (Item, u64)>,
    ) -> Result<(), Reject> {
        debug_assert_eq!(state.projection_changes, 0);
        debug_assert!(state.distant.is_empty());
        visible.retain(|_, (item, _)| state.fits_nearby(item));
        if state.items.len().saturating_add(visible.len()) > state.item_limit {
            return Err(Reject::Full);
        }
        let mut cells = Vec::with_capacity(visible.len());
        // A caller can skip any number of pictures. Keep exact cells only
        // while the same release is present. The host can return an ID to
        // the ground without changing the observer's private revision.
        for &(kept, stamp) in &self.cells {
            if kept.place.is_some_and(|p| p.page == state.nearby.page)
                && let Some(&(item, appeared)) = visible.get(&kept.id)
                && stamp == appeared
                && (Item {
                    place: kept.place,
                    ..item
                }) == kept
            {
                cells.push((kept, stamp));
                visible.remove(&kept.id);
            }
        }
        let changed = cells.len() != self.cells.len() || !visible.is_empty();
        if !visible.is_empty() {
            let mut arriving: Vec<_> = visible.values().map(|(item, _)| *item).collect();
            let kept = cells.iter().map(|(item, _)| item);
            if state.place_arrivals(kept, &mut arriving)? {
                visible.extend(cells.drain(..).map(|pair| (pair.0.id, pair)));
            }
            // Both the arrival batch and the exceptional complete page
            // are ordered by ID. Carry each release time with its owner.
            debug_assert_eq!(arriving.len(), visible.len());
            cells.extend(
                arriving
                    .into_iter()
                    .zip(visible)
                    .map(|(item, (id, (_, stamp)))| {
                        debug_assert_eq!(item.id, id);
                        (item, stamp)
                    }),
            );
        }
        let changes = self
            .changes
            .checked_add(u64::from(changed))
            .ok_or(Reject::Full)?;
        state.revision = state.revision.checked_add(changes).ok_or(Reject::Full)?;
        state.projection_changes = changes;
        for &(item, _) in &cells {
            state.items.push(item);
            state.next_id = state.next_id.max(item.id + 1);
        }
        self.changes = changes;
        self.cells = cells;
        Ok(())
    }
}
