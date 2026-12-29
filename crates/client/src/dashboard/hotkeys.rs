//! PlayerEquipment.hotkey resolves an address, while PlayerLifeUI
//! hides a different definition at that address. Keep this window state
//! out of the authoritative assignments, saves and receipts.
use super::{item_input::Digit, *};
use native_engine::inventory::actor::{Control, Interaction, QuickSlots};

#[derive(Clone, Copy)]
struct Address {
    kind: DefinitionId,
    page: u8,
    cell: Size,
}

impl Address {
    fn occupant(self, actor: &Actor) -> Option<Item> {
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
        (item.kind == self.kind && actor.quick().key(item.id).is_none()).then_some(item.id)
    }
}

#[derive(Default)]
pub(super) struct Addresses([Option<Address>; 8]);
impl Addresses {
    pub(super) fn new(actor: &Actor) -> Self {
        let mut keys = Self::default();
        keys.refresh(actor, None);
        keys
    }
    // PlayerDashboardInventoryUI.updateHotkeys runs at opening and on
    // an assignment. A successfully cleared binding stays cleared even
    // if the previously assigned item still occupies its cell.
    pub(super) fn refresh(&mut self, actor: &Actor, edited: Option<usize>) {
        for (i, id) in actor.quick().iter().skip(2).enumerate() {
            self.0[i] = if let Some(item) = id.and_then(|id| actor.state.item(id)) {
                item.place.map(|p| Address {
                    kind: item.kind,
                    page: p.page,
                    cell: p.cell,
                })
            } else if edited == Some(i) {
                None
            } else {
                self.0[i].filter(|a| a.matches(actor).is_some())
            };
        }
    }
}

impl Panel {
    // The usual case uses just the authoritative ID. Only a remembered
    // address whose old ID is no longer assigned needs a cell lookup.
    pub(super) fn visible_keys(&self) -> QuickSlots {
        let mut keys = self.quick().clone();
        for (i, id) in self.quick().iter().skip(2).enumerate() {
            if id.is_none()
                && let Some(item) = self.addresses.0[i].and_then(|a| a.matches(&self.actor))
            {
                keys.assign(i, item);
            }
        }
        keys
    }

    pub(super) fn press_digit(&mut self, slot: usize) {
        if !self.can_request_equip() {
            self.queue_item(PendingItem::Slot(Digit::Inactive(slot)));
            return;
        }
        if self.quick().iter().nth(slot).flatten().is_some() {
            self.queue_item(PendingItem::Slot(Digit::Assigned(slot)));
            return;
        }
        if let Some(address) = slot.checked_sub(2).and_then(|i| self.addresses.0[i]) {
            // No occupant means no request. On a refill the actual item
            // under the original top-left cell is the one evaluated at
            // key-down, even if its kind differs from the old HUD icon.
            if let Some(item) = address.occupant(&self.actor)
                && matches!(
                    self.interaction(item.id),
                    Some(Interaction::Equip | Interaction::Stow)
                )
            {
                self.queue_control(Control::Activate(item.id));
            }
        } else if let Some(id) = self.holster_target() {
            self.queue_control(Control::Holster(id));
        } else {
            // A bare digit still occupies the item input for this tick.
            // It cannot turn into a delayed holster when a draw finishes.
            self.queue_item(PendingItem::Slot(Digit::Inactive(slot)));
        }
    }
}
