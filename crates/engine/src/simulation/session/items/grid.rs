//! Local pointer commands retain their projection revision until the tick.
//! The wire never accepts a projected cell as evidence of reach.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GridCommand {
    Apply(Edit, bool),
    Drag(Edit),
    Activate { revision: u64, id: ItemId },
}

impl GridCommand {
    pub fn revision(self) -> u64 {
        match self {
            Self::Activate { revision, .. } => revision,
            Self::Apply(edit, _) | Self::Drag(edit) => edit.revision,
        }
    }

    fn source(self) -> Option<ItemId> {
        match self {
            Self::Activate { id, .. } => Some(id),
            Self::Apply(edit, _) | Self::Drag(edit) => match edit.action {
                Action::Transfer(id, _)
                | Action::Move(id, _)
                | Action::Wear(id)
                | Action::Pickup(id) => Some(id),
                _ => None,
            },
        }
    }

    /// A personal drag can share a tick with a shortcut, just like
    /// Command.inventory + Command.slot. Physical transfers stay exclusive.
    pub fn allows_slot(self, actor: &Actor) -> bool {
        matches!(self, Self::Drag(edit) if edit.valid() && actor.is_carried_edit(edit.action))
            && !self.needs_world(actor)
    }

    pub fn needs_world(self, actor: &Actor) -> bool {
        let nearby = actor.state.nearby().page;
        let release = match self {
            Self::Apply(edit, _) | Self::Drag(edit) => match edit.action {
                Action::Transfer(_, page) => page == nearby,
                Action::Move(_, place) => place.page == nearby,
                Action::Wear(_) | Action::Remove(_) => true,
                _ => false,
            },
            Self::Activate { id, .. } => {
                actor.interaction(id) == Some(crate::inventory::actor::Interaction::Wear)
            }
        };
        release
            || self
                .source()
                .is_some_and(|id| actor.state.ground_item(id).is_some())
    }

    pub(super) fn execute(
        self,
        actor: &mut Actor,
        ground: Option<&ItemSession>,
        view: Option<ItemView<'_>>,
    ) -> Response {
        let mut response = Response::default();
        if actor.rules().physical_ground() && ground.is_none() && self.needs_world(actor) {
            response.edit = Some(Err(Reject::InvalidData));
            return response;
        }
        if self.revision() != actor.state.revision() {
            response.edit = Some(Err(Reject::Stale));
            return response;
        }
        let revision = actor.state.gameplay_revision();
        if let Some(g) = ground {
            if let Some(id) = self
                .source()
                .filter(|&id| actor.state.ground_item(id).is_some())
            {
                // Only an actual projected cell can originate a grid command.
                // Ray picks use Ground instead and need no open inventory.
                if actor.state.item(id).is_none() {
                    response.edit = Some(Err(Reject::UnknownItem));
                    return response;
                }
                let take = match self {
                    Self::Activate { .. } => Some(PickupTarget::Nearby),
                    Self::Drag(Edit {
                        action: Action::Move(_, to),
                        ..
                    }) if to.page != actor.state.nearby().page => Some(PickupTarget::Cell(to)),
                    Self::Apply(edit, _) | Self::Drag(edit) if matches!(edit.action, Action::Transfer(_, page) if page == actor.state.hands().page) => {
                        Some(PickupTarget::Nearby)
                    }
                    _ => None,
                };
                if let Some(target) = take {
                    response.edit = match g.get(id) {
                        Some(body) => g.interact(actor, body.take(revision, target), view),
                        None => Some(Err(Reject::UnknownItem)),
                    };
                    return response;
                }
                // Remaining local edits still require physical reach.
                if let Err(why) = g.check_reach(id, GroundAction::Nearby, view) {
                    response.edit = Some(Err(why));
                    return response;
                }
            } else if let Self::Apply(
                Edit {
                    action: Action::Transfer(id, page),
                    ..
                },
                _,
            ) = self
                && page == actor.state.nearby().page
                && actor.rules().physical_ground()
            {
                response.edit = g.interact(
                    actor,
                    GroundRequest {
                        revision,
                        id,
                        action: GroundAction::Drop,
                    },
                    None,
                );
                return response;
            }
        }
        response.edit = match self {
            Self::Activate { id, .. }
                if !actor.can_request_equip()
                    && actor.interaction(id)
                        == Some(crate::inventory::actor::Interaction::Equip) =>
            {
                // checkEquip closes the issuing inventory even if equip
                // refuses the draw. Do not select or remember a later switch.
                response.draw_requested = true;
                return response;
            }
            Self::Activate { id, .. } => return actor.activate(id),
            Self::Drag(edit) if actor.is_carried_edit(edit.action) => {
                actor.edit_carried(Edit { revision, ..edit })
            }
            Self::Drag(edit) => actor.drag(edit.revision, edit.action, !actor.climbing),
            Self::Apply(edit, can_draw) => actor.apply(edit.revision, edit.action, can_draw),
        };
        response
    }
}
