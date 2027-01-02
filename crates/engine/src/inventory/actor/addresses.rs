//! A digit refers to an address until the next inventory opening or
//! successful assignment. This is separate from the authoritative IDs.
//! Never serialize an open menu or its remembered cells into a saved kit.
use super::{Actor, DefinitionId, ItemId, QuickSlots};
use crate::inventory::{Item, Page, Size};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShortcutCell {
    pub kind: DefinitionId,
    pub page: Page,
    pub cell: Size,
}

impl ShortcutCell {
    pub fn from_item(item: Item) -> Option<Self> {
        let place = item.place?;
        Some(Self {
            kind: item.kind,
            page: place.page,
            cell: place.cell,
        })
    }

    pub fn occupant(self, actor: &Actor) -> Option<Item> {
        actor
            .state
            .items()
            .iter()
            .find(|it| {
                it.place
                    .is_some_and(|p| p.page == self.page && p.cell == self.cell)
            })
            .copied()
    }

    fn matches(self, actor: &Actor) -> Option<ItemId> {
        let item = self.occupant(actor)?;
        (item.kind == self.kind && !actor.quick().iter().any(|key| key == Some(item.id)))
            .then_some(item.id)
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutAddresses([Option<ShortcutCell>; 8]);
impl ShortcutAddresses {
    pub fn new(actor: &Actor) -> Self {
        let mut keys = Self::default();
        keys.refresh(actor, None);
        keys
    }
    pub fn get(&self, index: usize) -> Option<ShortcutCell> {
        self.0.get(index).copied().flatten()
    }
    /// PlayerDashboardInventoryUI.updateHotkeys runs at opening and on
    /// assignment. The digit explicitly cleared stays empty even if an
    /// item of the right kind still occupies its cell.
    pub fn refresh(&mut self, actor: &Actor, edited: Option<usize>) {
        for (i, id) in actor.quick().iter().skip(2).enumerate() {
            self.0[i] = if let Some(item) = id.and_then(|id| actor.state.item(id)) {
                ShortcutCell::from_item(item)
            } else if edited == Some(i) {
                None
            } else {
                self.0[i].filter(|a| a.matches(actor).is_some())
            };
        }
    }

    /// The HUD hides a different definition at the same address. The
    /// digit itself can still act on the current occupant before opening.
    pub fn visible(&self, actor: &Actor) -> QuickSlots {
        let mut keys = actor.quick().clone();
        for (i, id) in actor.quick().iter().skip(2).enumerate() {
            if id.is_none()
                && let Some(item) = self.0[i].and_then(|a| a.matches(actor))
            {
                keys.assign(i, item);
            }
        }
        keys
    }

    /// Reconcile one key after a confirmed update from a remote player.
    pub fn replace(&mut self, index: usize, address: Option<ShortcutCell>) {
        if let Some(slot) = self.0.get_mut(index) {
            *slot = address;
        }
    }
}
