//! Inventory controls expressed as item IDs and slot numbers.
//! The client interprets a pointer or a key. Only the actor chooses the effect.
use super::{Action, Actor, ItemId, MoveResult, Reject};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interaction {
    Take,
    Wear,
    Equip,
    Stow,
    SlotWeapon,
    DropOnly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Control {
    Activate(ItemId),
    Craft {
        product: super::DefinitionId,
        all: bool,
    },
    Stow,
    Bind {
        index: u8,
        item: Option<ItemId>,
    },
}

impl Control {
    pub fn valid(self) -> bool {
        !matches!(
            self,
            Self::Bind { index: 8.., .. } | Self::Craft { product: 0, .. }
        )
    }
}

/// A draw request closes the inventory even if a busy hand stops the change.
#[derive(Debug, Default)]
pub struct Response {
    pub edit: Option<Result<MoveResult, Reject>>,
    pub draw_requested: bool,
}

impl Actor {
    pub fn quick_transfer(&self, id: ItemId) -> Action {
        let page = self.state.item(id).and_then(|i| i.place).map(|p| p.page);
        Action::Transfer(
            id,
            if page == Some(self.state.nearby().page) {
                self.state.hands().page
            } else {
                self.state.nearby().page
            },
        )
    }

    pub fn interaction(&self, id: ItemId) -> Option<Interaction> {
        let item = self.state.item(id)?;
        let place = item.place?;
        let rule = self.rules.get(item.kind)?;
        Some(if place.page == self.state.nearby().page {
            Interaction::Take
        } else if rule.definition.storage.is_some() {
            Interaction::Wear
        } else if !rule.usable {
            Interaction::DropOnly
        } else if !rule.definition.slot.allows(place.page) {
            Interaction::SlotWeapon
        } else if self.quick.selected == Some(id) {
            Interaction::Stow
        } else {
            Interaction::Equip
        })
    }

    pub fn choose_slot(&mut self, slot: usize) -> bool {
        if slot >= 10 || !self.can_select() {
            return false;
        }
        self.quick.toggle(slot)
    }

    pub fn request_draw(&mut self, id: ItemId) {
        if self.can_select() && self.interaction(id) == Some(Interaction::Equip) {
            self.quick.selected = Some(id);
        }
    }

    pub fn bind_slot(&mut self, index: usize, item: Option<ItemId>) -> bool {
        if index >= 8 {
            return false;
        }
        match item {
            Some(id) if self.bindable(id) => self.quick.assign(index, id),
            Some(_) => return false,
            None => self.quick.clear(index),
        }
        true
    }

    /// The caller owns the current local proximity query. A remote request
    /// cannot authorize pickup from a client's projected inventory.
    pub fn activate(&mut self, id: ItemId) -> Response {
        let revision = self.state.revision();
        let mut result = Response::default();
        match self.interaction(id) {
            Some(Interaction::Take) => {
                result.edit = self.apply(revision, self.quick_transfer(id), !self.climbing)
            }
            Some(Interaction::Wear) => {
                result.edit = self.apply(revision, Action::Wear(id), !self.climbing)
            }
            Some(Interaction::Stow) => {
                if self.can_select()
                    && self.in_hand == Some(id)
                    && self.equip_complete
                    && !self.changing
                {
                    self.quick.selected = None;
                }
            }
            Some(action @ (Interaction::Equip | Interaction::SlotWeapon)) => {
                if action == Interaction::SlotWeapon {
                    result.edit = self.apply(revision, Action::SlotWeapon(id), !self.climbing);
                    if revision == self.state.revision() {
                        return result;
                    }
                }
                self.request_draw(id);
                result.draw_requested = true;
            }
            Some(Interaction::DropOnly) | None => {}
        }
        result
    }

    pub fn control_at(&mut self, revision: u64, control: Control) -> Response {
        if revision != self.state.gameplay_revision() {
            return Response {
                edit: Some(Err(Reject::Stale)),
                draw_requested: false,
            };
        }
        self.control_carried(control)
    }

    pub fn control_carried(&mut self, control: Control) -> Response {
        match control {
            Control::Craft { product, all } => {
                return Response {
                    edit: Some(self.craft(product, all)),
                    draw_requested: false,
                };
            }
            Control::Stow => {
                if self.can_select() {
                    self.quick.selected = None;
                }
            }
            Control::Bind { index, item } => {
                self.bind_slot(index.into(), item);
            }
            Control::Activate(id) => {
                if self.interaction(id) != Some(Interaction::Take) {
                    return self.activate(id);
                }
                return Response {
                    edit: Some(Err(Reject::InvalidData)),
                    draw_requested: false,
                };
            }
        }
        Response::default()
    }
}
