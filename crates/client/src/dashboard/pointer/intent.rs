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

    // Called only immediately across a successful local projection. The
    // actor and personal inventory are unchanged. Keep the action from
    // mouse down. A change of column scroll can move a grid cell under
    // the pointer without changing the widget representing that page.
    pub(in crate::dashboard) fn retain_personal_click(&mut self, before: u64, scroll: [f32; 2]) {
        let state = &self.actor.state;
        let nearby = state.nearby().page;
        let revision = state.revision();
        if let Some(drag) = &mut self.drag
            && drag.revision == before
            && drag.origin.page != nearby
            && state.item(drag.id).and_then(|item| item.place) == Some(drag.origin)
        {
            drag.revision = revision;
        }
        for press in self.pointer.pending.iter_mut().flatten() {
            if press.revision != before {
                continue;
            }
            let keep = match press.widget {
                Widget::Item(_, page) => page != nearby,
                Widget::Action(id, _) | Widget::Dismiss(id) => state
                    .item(id)
                    .is_some_and(|i| i.place.is_none_or(|p| p.page != nearby)),
                // A drop targets the whole area. The new contents do not
                // matter, but mouse up must still land on the same widget.
                Widget::Grid(page) => {
                    page < 2 || page == nearby || scroll[0] == self.layout.scroll[0]
                }
                _ => true,
            };
            if keep {
                press.revision = revision;
            }
        }
        self.cancel_obsolete_drag();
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
