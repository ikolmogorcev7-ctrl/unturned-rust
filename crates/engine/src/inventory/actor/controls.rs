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
    /// Clear the selection from the portrait, including during equip.
    Stow,
    /// An empty digit or the hands header targets the ready held
    /// instance. Delayed input must never put away its successor.
    Holster(ItemId),
    Bind {
        index: u8,
        item: Option<ItemId>,
    },
}

impl Control {
    pub fn valid(self) -> bool {
        !matches!(
            self,
            Self::Bind { index: 8.., .. } | Self::Craft { product: 0, .. } | Self::Holster(0)
        )
    }
}

/// A draw request closes the inventory even if a busy hand stops the change.
#[derive(Debug, Default)]
pub struct Response {
    pub edit: Option<Result<MoveResult, Reject>>,
    pub draw_requested: bool,
    pub binding: Option<Result<(u8, Option<ItemId>), Reject>>,
    pub stow: Option<Result<(), Reject>>,
}

impl Actor {
    pub fn quick_transfer(&self, id: ItemId) -> Action {
        let page = self
            .view
            .state
            .item(id)
            .and_then(|i| i.place)
            .map(|p| p.page);
        Action::Transfer(
            id,
            if page == Some(self.view.state.nearby().page) {
                self.view.state.hands().page
            } else {
                self.view.state.nearby().page
            },
        )
    }

    pub fn interaction(&self, id: ItemId) -> Option<Interaction> {
        let item = self.view.state.item(id)?;
        let place = item.place?;
        let rule = self.rules.get(item.kind)?;
        Some(if place.page == self.view.state.nearby().page {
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

    /// The portrait can cancel an unfinished selection. Empty digits,
    /// the item action and the hands header require a fully equipped hand.
    pub fn holster_target(&self) -> Option<ItemId> {
        self.equipped_target()
            .filter(|_| self.can_select() && self.view.equip_complete && !self.view.changing)
    }

    pub fn request_stow(&mut self) -> Result<(), Reject> {
        self.holster_target().ok_or(Reject::InvalidData)?;
        self.quick.selected = None;
        Ok(())
    }

    pub fn activate(&mut self, id: ItemId) -> Response {
        let revision = self.view.state.revision();
        let mut result = Response::default();
        match self.interaction(id) {
            Some(Interaction::Take) => {
                result.edit = self.apply(revision, self.quick_transfer(id), !self.view.climbing)
            }
            Some(Interaction::Wear) => {
                result.edit = self.apply(revision, Action::Wear(id), !self.view.climbing)
            }
            Some(Interaction::Stow) => {
                result.stow = Some(self.request_stow());
            }
            Some(action @ (Interaction::Equip | Interaction::SlotWeapon)) => {
                if action == Interaction::SlotWeapon {
                    result.edit = self.apply(revision, Action::SlotWeapon(id), !self.view.climbing);
                    if revision == self.view.state.revision() {
                        return result;
                    }
                }
                self.request_draw(id);
                result.draw_requested = true;
            }
            None if self.view.state.item(id).is_none() => {
                result.edit = Some(Err(Reject::UnknownItem));
            }
            Some(Interaction::DropOnly) | None => {}
        }
        result
    }

    pub fn control_at(&mut self, revision: u64, control: Control) -> Response {
        if revision != self.view.state.gameplay_revision() {
            return Response {
                edit: Some(Err(Reject::Stale)),
                binding: matches!(control, Control::Bind { .. }).then_some(Err(Reject::Stale)),
                ..Response::default()
            };
        }
        self.control_carried(control)
    }

    pub fn control_carried(&mut self, control: Control) -> Response {
        match control {
            Control::Craft { product, all } => {
                return Response {
                    edit: Some(self.craft(product, all)),
                    ..Response::default()
                };
            }
            Control::Holster(id) => {
                let stow = if self.held() == Some(id) {
                    self.request_stow()
                } else {
                    Err(Reject::InvalidData)
                };
                return Response {
                    stow: Some(stow),
                    ..Response::default()
                };
            }
            Control::Stow => {
                if self.can_select() {
                    self.quick.selected = None;
                }
            }
            Control::Bind { index, item } => {
                let result = if self.bind_slot(index.into(), item) {
                    Ok((index, item))
                } else if item.is_some_and(|id| {
                    // A host has no projected Nearby cells. Known loose
                    // instances are equally ineligible with either layout.
                    self.view.state.item(id).is_none() && self.view.state.ground_item(id).is_none()
                }) {
                    Err(Reject::UnknownItem)
                } else {
                    Err(Reject::InvalidData)
                };
                return Response {
                    binding: Some(result),
                    ..Response::default()
                };
            }
            Control::Activate(id) => {
                if self.view.state.ground_item(id).is_none() {
                    return self.activate(id);
                }
                return Response {
                    edit: Some(Err(Reject::InvalidData)),
                    ..Response::default()
                };
            }
        }
        Response::default()
    }
}
