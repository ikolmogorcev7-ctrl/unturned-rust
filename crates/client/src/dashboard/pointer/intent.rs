//! Capture the action that a hand-dependent widget offered on mouse down.
//! The item list can stay identical while the hand or its readiness changes.
use super::{Panel, Press, Widget};
use crate::dashboard::{details::CardAction, portrait::Pick};
use native_engine::inventory::{
    ItemId,
    actor::{Control, Interaction},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Intent {
    Plain,
    Card(Option<CardAction>),
    Hands(Option<ItemId>),
    Portrait(Option<Pick>, Option<ItemId>),
    Activate(Option<Interaction>, bool),
    StaleActivation,
}

impl Intent {
    pub(super) fn pick(self) -> Option<Pick> {
        match self {
            Intent::Portrait(pick, _) => pick,
            _ => None,
        }
    }
}

impl Panel {
    pub(in crate::dashboard) fn cancel_target(&self) -> Option<ItemId> {
        self.actor
            .equipped_target()
            .filter(|_| self.actor.can_select())
    }

    fn activation(&self, id: ItemId) -> Intent {
        let action = self.actor.interaction(id);
        let allowed = match action {
            Some(Interaction::Equip) => self.actor.matches_hand(Control::Draw(id)),
            Some(Interaction::Stow) => self.actor.matches_hand(Control::Holster(id)),
            _ => true,
        };
        Intent::Activate(action, allowed)
    }

    pub(super) fn intent(&self, widget: Widget) -> Intent {
        match widget {
            Widget::Action(id, index) => match self.actions(id)[index] {
                Some(CardAction::Equip | CardAction::Dequip) => self.activation(id),
                other => Intent::Card(other),
            },
            Widget::Header(page) if page == self.state.hands().page => {
                Intent::Hands(self.actor.holster_target())
            }
            // With a drag the portrait invokes checkAction. A click on a
            // model can cancel a draw before the hands header is usable.
            Widget::Portrait => match self.drag {
                Some(drag) => self.activation(drag.id),
                None => {
                    let pick = self
                        .inventory_cursor()
                        .and_then(|c| self.portrait.as_ref()?.pick(self, c));
                    let hand = if pick == Some(Pick::Dequip) {
                        self.cancel_target()
                    } else {
                        None
                    };
                    Intent::Portrait(pick, hand)
                }
            },
            Widget::Item(id, _) => self.activation(id),
            _ => Intent::Plain,
        }
    }

    pub(super) fn current_press(&self, press: Press, right: bool) -> bool {
        press.revision == self.state.revision()
            && press.dragging == self.drag.map(|drag| drag.id)
            // Ctrl is sampled on the click. Starting an ordinary drag or
            // opening a card does not require the hand to have stayed ready.
            && ((matches!(press.widget, Widget::Item(..)) && !(right && self.control))
                || press.intent == self.intent(press.widget))
    }

    /// An obsolete press cannot become valid again if the hand switches
    /// back before release. Leave a still-valid logical drag on the cursor.
    pub(in crate::dashboard) fn reconcile_pointer(&mut self) {
        if self
            .context
            .is_some_and(|(id, _)| self.state.item(id).is_none())
        {
            self.context = None;
            self.card_scroll.release();
            self.pointer.clear();
            self.dirty = true;
        }
        for button in 0..2 {
            let Some(mut press) = self.pointer.pending[button] else {
                continue;
            };
            if press.revision == self.state.revision()
                && press.dragging == self.drag.map(|drag| drag.id)
            {
                // Mesh intersections belong to button down and up. A change of
                // hand alone cannot cancel a click on the same garment.
                let valid = match press.intent {
                    Intent::Portrait(Some(Pick::Dequip), hand) => hand == self.cancel_target(),
                    Intent::Portrait(..) => true,
                    _ => press.intent == self.intent(press.widget),
                };
                if valid {
                    continue;
                }
                if matches!(press.widget, Widget::Item(..)) {
                    // The player can still release without Ctrl to open
                    // this item's card. Only the activation went stale.
                    press.intent = Intent::StaleActivation;
                    self.pointer.pending[button] = Some(press);
                    continue;
                }
            }
            self.pointer.pending[button] = None;
            if matches!(press.widget, Widget::Action(..)) {
                self.pointer.focus = None;
            }
            self.dirty = true;
        }
    }
}
