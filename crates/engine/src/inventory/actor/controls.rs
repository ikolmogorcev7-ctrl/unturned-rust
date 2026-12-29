//! Inventory controls expressed as item IDs and slot numbers.
//! The client interprets a pointer or a key. Only the actor chooses the effect.
use super::{Action, Actor, AfterPlacement, ItemId, MoveResult, Reject};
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
    /// Unconditional selection control used in existing command streams.
    Stow,
    /// Explicit clicks must not toggle in the other direction after a delay.
    Draw(ItemId),
    /// The portrait can interrupt an unfinished draw, but only on the
    /// instance actually pictured in the player's hand.
    CancelDraw(ItemId),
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
            Self::Bind { index: 8.., .. }
                | Self::Craft { product: 0, .. }
                | Self::Holster(0)
                | Self::Draw(0)
                | Self::CancelDraw(0)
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

    /// PlayerEquipment.equip and ServerEquip both test the draw at
    /// execution time. During release the completed draw still allows
    /// another selection.
    pub fn can_request_equip(&self) -> bool {
        self.can_select()
            && (self.held().is_none() || self.view.equip_complete || !self.clock.has_duration())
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

    /// Re-evaluated both on the displayed seat and at execution. A
    /// number key, an explicit action and a raw toggle are distinct.
    pub fn matches_hand(&self, control: Control) -> bool {
        match control {
            Control::Draw(id) => {
                self.can_request_equip() && self.interaction(id) == Some(Interaction::Equip)
            }
            Control::Holster(id) => self.holster_target() == Some(id),
            Control::CancelDraw(id) => self.can_select() && self.equipped_target() == Some(id),
            _ => true,
        }
    }

    pub fn request_stow(&mut self) -> Result<(), Reject> {
        self.holster_target().ok_or(Reject::InvalidData)?;
        self.quick.selected = None;
        Ok(())
    }

    pub fn activate(&mut self, id: ItemId) -> Response {
        self.activate_with(id, AfterPlacement::CheckHand)
    }

    fn activate_with(&mut self, id: ItemId, after: AfterPlacement) -> Response {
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
                    let hand = self.held().and_then(|held| self.state.item(held)?.place);
                    result.edit = self.apply(revision, Action::SlotWeapon(id), !self.view.climbing);
                    if revision == self.view.state.revision() {
                        return result;
                    }
                    let displaced = hand.is_some_and(|old| {
                        old.page < 2 && self.state.weapon(old.page).is_some_and(|w| w.id == id)
                    });
                    after.draw(self, id, displaced);
                } else {
                    self.request_draw(id);
                }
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
        self.control_at_with(revision, control, AfterPlacement::CheckHand)
    }

    pub(crate) fn control_at_with(
        &mut self,
        revision: u64,
        control: Control,
        after: AfterPlacement,
    ) -> Response {
        if revision != self.view.state.gameplay_revision() {
            return Response {
                edit: Some(Err(Reject::Stale)),
                binding: matches!(control, Control::Bind { .. }).then_some(Err(Reject::Stale)),
                ..Response::default()
            };
        }
        self.control_carried_with(control, after)
    }

    pub fn control_carried(&mut self, control: Control) -> Response {
        self.control_carried_with(control, AfterPlacement::CheckHand)
    }

    fn control_carried_with(&mut self, control: Control, after: AfterPlacement) -> Response {
        match control {
            Control::Craft { product, all } => {
                return Response {
                    edit: Some(self.craft(product, all)),
                    ..Response::default()
                };
            }
            Control::Draw(id) => {
                if self.matches_hand(control) {
                    self.request_draw(id);
                    return Response {
                        draw_requested: true,
                        ..Response::default()
                    };
                }
            }
            Control::Holster(_) | Control::CancelDraw(_) => {
                let stow = if self.matches_hand(control) {
                    self.quick.selected = None;
                    Ok(())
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
                    return self.activate_with(id, after);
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
