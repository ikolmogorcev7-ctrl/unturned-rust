//! PlayerEquipment.hotkey resolves an address, while PlayerLifeUI
//! hides a different definition at that address. Keep this window state
//! out of the authoritative assignments, saves and receipts.
use super::{item_input::Digit, *};
use native_engine::inventory::actor::{Control, Interaction, QuickSlots};

pub(super) use native_engine::inventory::actor::ShortcutAddresses as Addresses;

impl Panel {
    pub(super) fn visible_keys(&self) -> QuickSlots {
        self.addresses.visible(&self.actor)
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
        if let Some(address) = slot.checked_sub(2).and_then(|i| self.addresses.get(i)) {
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
