//! Drag resolution and atomic exchanges. SDK PlayerDashboardInventoryUI
//! 1203–1321, Items.findIndex/checkSpaceSwap and PlayerInventory 803–963.
use super::*;

// Both rectangles have already passed page and overflow checks.
pub(super) fn overlaps(a: Place, size: Size, b: Place, bounds: Size) -> bool {
    a.page == b.page
        && (0..2).all(|i| a.cell[i] < b.cell[i] + bounds[i] && b.cell[i] < a.cell[i] + size[i])
}

impl Inventory {
    /// Resolve a drag without mutating state. Only the item covering the
    /// requested upper left cell can be exchanged. A Move to the original
    /// place cancels the gesture without consuming a revision.
    pub fn drag_action(&self, id: ItemId, to: Place) -> Result<Action, Reject> {
        match self.can_move(id, to) {
            Ok(()) => return Ok(Action::Move(id, to)),
            Err(Reject::Occupied) => (),
            Err(e) => return Err(e),
        }
        let from = self.items[self.index(id)?]
            .place
            .ok_or(Reject::InvalidData)?;
        if from.page == self.nearby.page || to.page == self.nearby.page {
            return Err(Reject::Occupied);
        }
        let other = self
            .items
            .iter()
            .find(|item| {
                item.place.is_some_and(|p| {
                    // findIndex sees the drag's temporary rotation. Keep
                    // committed occupancy unchanged during both fit checks.
                    let turn = if item.id == id { to.turn } else { p.turn };
                    p.page == to.page
                        && overlaps(to, [1, 1], p, self.definitions[&item.kind].footprint(turn))
                })
            })
            .ok_or(Reject::Occupied)?;
        if other.id == id {
            return Ok(Action::Move(id, from));
        }
        self.swap_places(id, other.id, to.turn)?;
        Ok(Action::Swap {
            moving: id,
            other: other.id,
            turn: to.turn,
        })
    }

    // Test against the original occupancy, releasing only the previous
    // occupant of each destination. Never search for an unrelated free cell.
    fn swap_places(
        &self,
        moving: ItemId,
        other: ItemId,
        turn: u8,
    ) -> Result<[(usize, Place); 2], Reject> {
        if moving == other || turn > 3 {
            return Err(Reject::InvalidData);
        }
        let a = self.index(moving)?;
        let b = self.index(other)?;
        let source = self.items[a].place.ok_or(Reject::InvalidData)?;
        let target = self.items[b].place.ok_or(Reject::InvalidData)?;
        if source.page == self.nearby.page || target.page == self.nearby.page {
            return Err(Reject::InvalidData);
        }
        let first = self.definitions[&self.items[a].kind];
        let second = self.definitions[&self.items[b].kind];
        let dest = Place { turn, ..target };
        self.check(Some(other), first, dest)?;
        let mut back = Place {
            turn: target.turn,
            ..source
        };
        if self.weapon_pages && source.page < 2 {
            back.turn = 0;
            self.check(Some(moving), second, back)?;
        } else if self.check(Some(moving), second, back).is_err() {
            back.turn = (back.turn + 1) % 4;
            self.check(Some(moving), second, back)?;
        }
        // Diagonally adjacent items can pass both individual checks but
        // grow into the same formerly empty cell. Keep the grid disjoint.
        if overlaps(
            dest,
            first.footprint(dest.turn),
            back,
            second.footprint(back.turn),
        ) {
            return Err(Reject::Occupied);
        }
        Ok([(a, dest), (b, back)])
    }

    pub(super) fn swap_items(
        &mut self,
        moving: ItemId,
        other: ItemId,
        turn: u8,
    ) -> Result<(), Reject> {
        let [(a, dest), (b, back)] = self.swap_places(moving, other, turn)?;
        let first = Item {
            place: Some(dest),
            ..self.items[a]
        };
        let second = Item {
            place: Some(back),
            ..self.items[b]
        };
        // Preserve the order of unaffected items and append both as on
        // the server. Reuse the two vacated entries without allocating.
        self.items.remove(a.max(b));
        self.items.remove(a.min(b));
        self.items.push(first);
        self.items.push(second);
        Ok(())
    }
}
