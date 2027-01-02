//! Window input captures an ID and revision. The fixed tick dispatches
//! one request and consumes its receipt, even when no frame is drawn.
use super::*;
use native_engine::{
    Player,
    ground::DropWorld,
    inventory::actor::{Control, Recipe},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Digit {
    Assigned(usize),
    Inactive(usize),
}

impl Digit {
    // All sampled digits participate in the same-tick conflict rule.
    // Only a digit with an assignment can resolve after a personal drag.
    fn selection(self) -> Option<usize> {
        match self {
            Self::Assigned(key) => Some(key),
            Self::Inactive(_) => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PendingItem {
    Grid(GridCommand, Option<Digit>),
    Control(u64, Control),
    Recipe(u64, Recipe, bool),
    Slot(Digit),
    HandsHeader,
    Grant(u64, DefinitionId, u16),
}

pub(super) struct QueuedItem {
    request: PendingItem,
    // A receipt can dismiss only the screen which issued its request.
    may_close: bool,
    conflict: bool,
}

fn binding_error(why: Reject) -> &'static str {
    match why {
        Reject::Stale => "Inventory changed. Try again.",
        Reject::UnknownItem => "Item no longer available",
        _ => "Cannot bind this item",
    }
}

impl Dashboard {
    pub fn turn_actions(
        &self,
        life: &native_engine::life::Life,
        respawned: bool,
    ) -> native_engine::simulation::TurnActions {
        self.active.as_deref().map_or_else(
            || native_engine::simulation::TurnActions::new(life.alive(), respawned, false, None),
            |(p, _)| p.turn_actions(life, respawned),
        )
    }

    pub fn commit_item_input(
        &mut self,
        tick: u64,
        alive: bool,
        player: &Player,
        world: DropWorld<'_>,
    ) -> bool {
        self.active
            .as_deref_mut()
            .is_some_and(|(p, _)| p.commit_item_input(tick, alive, player, world))
    }
}

impl Panel {
    pub(super) fn turn_actions(
        &self,
        life: &native_engine::life::Life,
        respawned: bool,
    ) -> native_engine::simulation::TurnActions {
        native_engine::simulation::TurnActions::new(
            life.alive(),
            respawned,
            self.pending_item.is_some(),
            Some(&self.actor),
        )
    }
    // A click can have finished before the first visibility pass. Carry
    // the exact edit over this one projection only. Never renew a stale
    // request, a pickup, or a request that could swap a world instance.
    pub(super) fn retain_personal_edit(&mut self, before: u64) {
        let Some(QueuedItem {
            request: PendingItem::Grid(cmd, _),
            ..
        }) = &mut self.pending_item
        else {
            return;
        };
        if cmd.revision() != before {
            return;
        }
        let state = &self.actor.state;
        let nearby = state.nearby().page;
        let personal = |id| {
            state
                .item(id)
                .is_some_and(|i| i.place.is_none_or(|p| p.page != nearby))
        };
        let current = state.revision();
        match cmd {
            GridCommand::Activate { revision, id } if personal(*id) => *revision = current,
            GridCommand::Apply(edit, _) | GridCommand::Drag(edit) => {
                let valid = match edit.action {
                    Action::Move(id, to) => to.page != nearby && personal(id),
                    Action::Swap { moving, other, .. } => personal(moving) && personal(other),
                    Action::SlotWeapon(id)
                    | Action::Transfer(id, _)
                    | Action::Wear(id)
                    | Action::Remove(id) => personal(id),
                    Action::Pickup(_) | Action::Give(_) => false,
                };
                if valid {
                    edit.revision = current;
                }
            }
            _ => {}
        }
    }
    pub(super) fn keep_new_screen(&mut self) {
        if let Some(queued) = self.pending_item.as_mut() {
            queued.may_close = false;
        }
    }
    pub(super) fn queue_control(&mut self, action: Control) {
        self.queue_item(PendingItem::Control(self.state.gameplay_revision(), action));
    }
    pub(super) fn queue_item(&mut self, request: PendingItem) {
        use PendingItem::{Grid, Slot};
        if let Some(queued) = self.pending_item.as_mut() {
            let prior = queued.request;
            match (prior, request) {
                (Grid(cmd, None), Slot(key)) | (Slot(key), Grid(cmd, None))
                    if cmd.allows_slot(&self.actor) =>
                {
                    if matches!(prior, Slot(_)) {
                        queued.may_close = true;
                    }
                    queued.request = Grid(cmd, Some(key));
                    return;
                }
                (Grid(a, Some(_)), Grid(b, None)) if a == b => return,
                (Grid(_, Some(a)), Slot(b)) if a == b => return,
                _ if prior == request => return,
                _ => {}
            }
            queued.conflict = true;
        } else {
            self.pending_item = Some(QueuedItem {
                request,
                may_close: true,
                conflict: false,
            });
        }
    }

    pub(super) fn commit_item_input(
        &mut self,
        tick: u64,
        alive: bool,
        player: &Player,
        world: DropWorld<'_>,
    ) -> bool {
        // Process releases before scoring any press still held at the boundary.
        self.dirty |= self.pointer.held_tick(self.cursor);
        let Some(QueuedItem {
            request,
            may_close,
            conflict,
        }) = self.pending_item.take()
        else {
            return false;
        };
        if conflict {
            // Only a rejection produced by this request belongs in its receipt.
            self.message = None;
        }
        match request {
            PendingItem::Control(revision, action) => {
                let event = self.item_command(ItemCommand::Control {
                    tick,
                    alive,
                    revision,
                    action,
                });
                if let Some(native_engine::simulation::BindingAck(_, _, id, error)) = event.binding
                {
                    self.notice = None;
                    if let Some(why) = error {
                        self.show_message(
                            MessageScope::Binding,
                            binding_error(why),
                            Instant::now(),
                        );
                    } else {
                        self.dismiss_message(MessageScope::Binding);
                        if may_close && self.context.map(|c| c.0) == id {
                            self.context = None;
                        }
                    }
                }
                self.dirty = true;
            }
            _ if !alive => {}
            PendingItem::Recipe(revision, recipe, all) => {
                self.commit_recipe(tick, revision, recipe, all)
            }
            PendingItem::Grid(cmd, slot) => self.commit_grid(
                cmd,
                Some(ItemView::nearby(player, world)),
                slot.and_then(Digit::selection),
                may_close,
            ),
            PendingItem::Slot(Digit::Assigned(slot)) => {
                self.dirty |= self.item_command(ItemCommand::Slot(slot)).slot_changed;
            }
            PendingItem::Slot(Digit::Inactive(_)) => {}
            PendingItem::HandsHeader => {
                let event = self.item_command(ItemCommand::HandsHeader);
                self.dirty |= event.response.stow == Some(Ok(()));
            }
            PendingItem::Grant(revision, kind, count) => {
                let event = self.item_command(ItemCommand::Grant {
                    revision,
                    kind,
                    count,
                });
                if let Some(result) = event.grant {
                    self.present_grant(kind, count, result);
                }
            }
        }
        if conflict {
            if let Some(message) = self.message.as_mut() {
                message.text = format!(
                    "{}. Second action skipped",
                    message.text.trim_end_matches('.')
                )
                .into();
            } else {
                self.show_message(
                    MessageScope::Conflict,
                    "Another item action is pending",
                    Instant::now(),
                );
            }
        }
        alive
    }
}
