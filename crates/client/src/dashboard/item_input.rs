//! Window input captures an ID and revision. The fixed tick dispatches
//! one request and consumes its receipt, even when no frame is drawn.
use super::*;
use native_engine::{
    Player,
    ground::{DropWorld, InteractionRay},
    inventory::actor::{Control, Recipe},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PendingItem {
    Grid(GridCommand, Option<usize>),
    Control(u64, Control),
    Recipe(u64, Recipe, bool),
    Slot(usize),
    HandsHeader,
    Grant(u64, DefinitionId, u16),
}

impl Dashboard {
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
    pub(super) fn queue_control(&mut self, action: Control) {
        self.queue_item(PendingItem::Control(self.state.gameplay_revision(), action));
    }
    pub(super) fn queue_item(&mut self, request: PendingItem) {
        use PendingItem::{Grid, Slot};
        if let Some(prior) = self.pending_item {
            match (prior, request) {
                (Grid(cmd, None), Slot(key)) | (Slot(key), Grid(cmd, None))
                    if cmd.allows_slot(&self.actor) =>
                {
                    self.pending_item = Some(Grid(cmd, Some(key)));
                    return;
                }
                (Grid(a, Some(_)), Grid(b, None)) if a == b => return,
                (Grid(_, Some(a)), Slot(b)) if a == b => return,
                _ if prior == request => return,
                _ => {}
            }
            self.show_message(
                MessageScope::Inventory,
                reason(Reject::InvalidData),
                Instant::now(),
            );
        } else {
            self.pending_item = Some(request);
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
        let Some(request) = self.pending_item.take() else {
            return false;
        };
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
                    self.notice = error.map(reason);
                    if error.is_none() && self.context.map(|c| c.0) == id {
                        self.context = None;
                    }
                }
                self.dirty = true;
            }
            _ if !alive => return false,
            PendingItem::Recipe(revision, recipe, all) => {
                self.commit_recipe(tick, revision, recipe, all)
            }
            PendingItem::Grid(cmd, slot) => self.commit_grid(
                cmd,
                Some(ItemView {
                    feet: player.position.into(),
                    // Nearby uses the eye, not the direction of a ray pick.
                    ray: InteractionRay::from_player(player, glam::Vec3::NEG_Z, false),
                    trigger: None,
                    sight: world,
                }),
                slot,
            ),
            PendingItem::Slot(slot) => {
                self.dirty |= self.item_command(ItemCommand::Slot(slot)).slot_changed;
            }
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
        alive
    }
}
