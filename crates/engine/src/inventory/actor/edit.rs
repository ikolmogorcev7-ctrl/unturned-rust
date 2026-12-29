//! A single item mutation at a known inventory revision. The wire contains
//! only requests. A network client cannot grant items or certify its own reach.
use super::{Action, Actor, ItemId, MoveResult, Reject};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub revision: u64,
    pub action: Action,
}

impl Edit {
    pub fn valid(self) -> bool {
        match self.action {
            Action::Move(_, place) => place.turn < 4,
            Action::Swap {
                moving,
                other,
                turn,
            } => moving != other && turn < 4,
            Action::Give(_) | Action::Pickup(_) => false,
            _ => true,
        }
    }
}

/// Only the choice of hand depends on the draw clock. The placement
/// itself, its revision, and the request to close the panel do not.
#[derive(Clone, Copy)]
pub(crate) enum AfterPlacement {
    /// Ordinary game input. Test the hand after replacing the old occupant.
    CheckHand,
    /// A drag into a free weapon slot never sent an equip request.
    StoreOnly,
    /// An existing standalone command stream includes its draw implicitly.
    Recorded,
}

impl AfterPlacement {
    // A direct drag to an empty slot calls equip on the visible hand.
    // Ctrl + RMB and swaps ask the host to try after placement.
    fn local_drag(actor: &Actor, action: Action) -> Self {
        if matches!(action,Action::Move(_,to) if to.page<2) && !actor.can_request_equip() {
            Self::StoreOnly
        } else {
            Self::CheckHand
        }
    }

    // ReceiveSwapItem dequips the previous occupant before testing
    // ServerEquip, even if the displaced kind is usable from a bag.
    pub(super) fn draw(self, actor: &mut Actor, id: ItemId, displaced: bool) {
        // ReceiveDragItem 703–711 dequips the source cell even if the
        // destination permits the same ID. A new accepted draw must reset
        // its clock and pending buttons at the equipment step. A selection
        // change without a move retains the ordinary holster timing.
        if actor.in_hand == Some(id) && !matches!(self, Self::Recorded) {
            if actor.quick.selected == Some(id) {
                actor.quick.selected = None;
            }
            if matches!(self, Self::CheckHand) && actor.can_select() {
                actor.in_hand = None;
            }
        }
        if match self {
            Self::Recorded => true,
            Self::CheckHand => displaced || actor.can_request_equip(),
            Self::StoreOnly => false,
        } {
            actor.request_draw(id);
        }
    }
}

impl Actor {
    pub fn bindable(&self, id: ItemId) -> bool {
        self.view.state.item(id).is_some_and(|item| {
            item.place.is_some_and(|p| self.view.state.personal(p.page))
                && self.rules.get(item.kind).is_some_and(|r| {
                    r.usable && r.definition.slot.allows(self.view.state.hands().page)
                })
        })
    }

    /// An explicit player drag can stow an item and invalidate its binding.
    /// Automatic relocation keeps bindings to carried instances.
    pub fn drag(
        &mut self,
        revision: u64,
        action: Action,
        can_draw: bool,
    ) -> Option<Result<MoveResult, Reject>> {
        self.drag_with(
            revision,
            action,
            can_draw,
            AfterPlacement::local_drag(self, action),
        )
    }

    fn drag_with(
        &mut self,
        revision: u64,
        action: Action,
        can_draw: bool,
        after: AfterPlacement,
    ) -> Option<Result<MoveResult, Reject>> {
        let start = match action {
            Action::Move(id, to) => self
                .view
                .state
                .item(id)
                .and_then(|i| i.place)
                .map(|from| (id, from, to)),
            _ => None,
        };
        // The carried destination determines which instance can be requested
        // after a successful move. Never equip on a refused drag or a ground move.
        let draw = match action {
            Action::Move(id, _) => start.and_then(|(_, from, to)| {
                (from != to && from.page != self.view.state.nearby().page && to.page < 2)
                    .then_some(id)
            }),
            Action::Swap { moving, other, .. } => [moving, other].into_iter().find(|&id| {
                self.view
                    .state
                    .item(if id == moving { other } else { moving })
                    .and_then(|i| i.place)
                    .is_some_and(|p| p.page < 2)
            }),
            _ => None,
        };
        let mut result = self.apply(revision, action, can_draw)?;
        if result.is_ok()
            && let Some((id, from, to)) = start
            && from != to
            && from.page != self.view.state.nearby().page
        {
            if from.page != to.page || from.cell != to.cell {
                self.quick.unbind(id);
            }
            if to.page >= 2 && self.quick.selected == Some(id) {
                self.quick.selected = None;
            }
        }
        if let Ok(ref mut moved) = result
            && let Some(id) = draw
            && revision != self.view.state.revision()
        {
            moved.draw_requested = true;
            let displaced = match action {
                Action::Swap { moving, other, .. } => self
                    .in_hand
                    .is_some_and(|hand| hand == moving || hand == other),
                _ => false,
            };
            after.draw(self, id, displaced);
        }
        Some(result)
    }

    pub(crate) fn is_carried_edit(&self, action: Action) -> bool {
        let nearby = self.view.state.nearby().page;
        // Both distant and projected loose items require a ground command.
        // Leave genuinely missing IDs to the edit's UnknownItem check.
        let local = |id| self.view.state.ground_item(id).is_none();
        match action {
            Action::Move(id, p) => local(id) && p.page != nearby,
            Action::Transfer(id, page) => local(id) && page != nearby,
            Action::Swap { moving, other, .. } => local(moving) && local(other),
            Action::Wear(id) | Action::Remove(id) | Action::SlotWeapon(id) => local(id),
            Action::Pickup(_) | Action::Give(_) => false,
        }
    }

    /// A physical transfer with a checked release and reach. Explicit
    /// placement never auto-selects an item, even in a weapon slot.
    pub(crate) fn take_ground(
        &mut self,
        id: ItemId,
        to: Option<crate::inventory::Place>,
    ) -> Option<Result<MoveResult, Reject>> {
        let action = to.map_or(Action::Pickup(id), |place| Action::Move(id, place));
        if self.blocked_by_use(action) {
            return None;
        }
        let draw = to.is_none() && !self.view.climbing && !self.hands_busy();
        Some(self.view.state.take_ground(id, to).map(|()| {
            self.ground_revision = self.view.state.revision();
            self.quick.reconcile(&self.view.state);
            if draw {
                self.draw_acquired(id);
            }
            MoveResult {
                id,
                picked_up: true,
                draw_requested: false,
                sent_to_ground: false,
            }
        }))
    }

    /// The caller can only request changes to carried or worn instances.
    /// Ground transfers require a separate authoritative visibility check.
    pub fn edit_carried(&mut self, edit: Edit) -> Option<Result<MoveResult, Reject>> {
        self.edit_carried_with(edit, AfterPlacement::local_drag(self, edit.action))
    }

    pub(crate) fn edit_carried_with(
        &mut self,
        edit: Edit,
        after: AfterPlacement,
    ) -> Option<Result<MoveResult, Reject>> {
        if self.view.state.gameplay_revision() != edit.revision {
            return Some(Err(Reject::Stale));
        }
        if !edit.valid() || !self.is_carried_edit(edit.action) {
            return Some(Err(Reject::InvalidData));
        }
        self.drag_with(self.view.state.revision(), edit.action, false, after)
    }
}
