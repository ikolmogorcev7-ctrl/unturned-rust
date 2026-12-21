//! One owner for loose bodies and pending releases. Both the local and host
//! drivers lend their existing inventory to a command. Rendering consumes its
//! receipt and can be skipped entirely without changing item ownership.
use super::{Actor, Control, DropWorld, Edit, InventoryPlayer, ItemId, Reject, Vec3};
use crate::{
    ground::{
        Body, Dynamics, GroundAction, GroundRequest, InteractionRay, MapSpawn, Release, Shape,
    },
    inventory::{
        Action, DefinitionId, Inventory, Item,
        actor::{MoveResult, Response},
    },
};
use std::collections::BTreeSet;

pub struct ItemSession {
    pub(super) physics: Dynamics,
    // More than one local edit can precede the next fixed physics step.
    manual: BTreeSet<ItemId>,
}
impl Default for ItemSession {
    fn default() -> Self {
        Self {
            physics: Dynamics::standalone(),
            manual: BTreeSet::new(),
        }
    }
}

// Read-only queries never give a presentation layer authority to remove a body.
impl std::ops::Deref for ItemSession {
    type Target = Dynamics;
    fn deref(&self) -> &Dynamics {
        &self.physics
    }
}

pub struct ItemView<'a> {
    pub feet: Vec3,
    pub ray: InteractionRay,
    pub trigger: Option<f32>,
    pub sight: DropWorld<'a>,
}

/// Only Ground, Carried and Control can originate on the wire. The local
/// projection has an additional revision for changes to the Nearby grid.
pub enum ItemCommand<'a> {
    Ground(GroundRequest, Option<ItemView<'a>>),
    Carried(Edit),
    Control(u64, Control),
    Projected(Edit, bool),
    Drag(Edit),
    Activate(ItemId),
}

impl ItemCommand<'_> {
    /// Translate the UI revision only after checking it. Dragging from an
    /// outdated projection must never target a newer inventory.
    fn resolve(self, actor: &Actor) -> Self {
        let state = &actor.state;
        let revision = state.gameplay_revision();
        match self {
            Self::Drag(edit)
                if edit.revision == state.revision() && actor.is_carried_edit(edit.action) =>
            {
                Self::Carried(Edit { revision, ..edit })
            }
            Self::Projected(
                Edit {
                    revision: local,
                    action: Action::Transfer(id, page),
                },
                _,
            ) if local == state.revision()
                && page == state.nearby().page
                && actor.rules().physical_ground() =>
            {
                Self::Ground(
                    GroundRequest {
                        revision,
                        id,
                        action: GroundAction::Drop,
                    },
                    None,
                )
            }
            other => other,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Pickup {
    pub id: ItemId,
    pub kind: DefinitionId,
    pub anchor: Vec3,
    pub gesture: bool,
}

#[derive(Default)]
pub struct ItemEvents {
    pub response: Response,
    pub pickup: Option<Pickup>,
}

impl InventoryPlayer {
    pub fn item_command(
        &mut self,
        ground: Option<&mut ItemSession>,
        cmd: ItemCommand<'_>,
    ) -> ItemEvents {
        let actor = &mut self.inventory;
        let mut gesture = !actor.climbing;
        let mut response = Response::default();
        match cmd.resolve(actor) {
            ItemCommand::Ground(request, view) => {
                response.edit = match ground.as_deref() {
                    Some(g) => g.interact(actor, request, view),
                    None => Some(Err(Reject::InvalidData)),
                };
            }
            ItemCommand::Carried(edit) => response.edit = actor.edit_carried(edit),
            ItemCommand::Control(revision, control) => {
                response = actor.control_at(revision, control)
            }
            ItemCommand::Activate(id) => response = actor.activate(id),
            ItemCommand::Drag(edit) => {
                response.edit = actor.drag(edit.revision, edit.action, gesture);
            }
            ItemCommand::Projected(edit, can_draw) => {
                gesture &= can_draw;
                response.edit = actor.apply(edit.revision, edit.action, can_draw);
            }
        }
        let mut pickup = None;
        if let Some(Ok(moved)) = response.edit
            && let Some(g) = ground
        {
            if moved.picked_up {
                g.manual.remove(&moved.id);
                if let Some(body) = g.physics.remove(moved.id)
                    && let Some(item) = actor.state.item(moved.id)
                {
                    pickup = Some(Pickup {
                        id: moved.id,
                        kind: item.kind,
                        anchor: body.anchor,
                        gesture,
                    });
                }
            } else if moved.sent_to_ground {
                g.manual.insert(moved.id);
            }
        }
        ItemEvents { response, pickup }
    }
}

impl ItemSession {
    /// Publish authored spawns and initially loose inventory at the actual
    /// spawn point, before any input, movement, or step of the fall solver.
    pub fn initialize(
        &mut self,
        actor: &Actor,
        feet: Vec3,
        world: DropWorld<'_>,
        shape: impl Fn(DefinitionId) -> Option<Shape>,
        mut publish: impl FnMut(Item, Body),
    ) -> Result<(), Reject> {
        self.reconcile(
            &actor.state,
            feet,
            0.,
            shape,
            |p, delta, r| world.settle(p, delta, r),
            |item, body, _| publish(item, body),
        )
    }

    pub fn place(
        &mut self,
        actor: &mut Actor,
        spawn: MapSpawn,
        shape: Shape,
        rng: &mut crate::random::Rng,
    ) -> Result<Body, Reject> {
        actor.place_map_item(&mut self.physics, spawn.resolve(rng)?, shape)
    }

    fn interact(
        &self,
        actor: &mut Actor,
        request: GroundRequest,
        view: Option<ItemView<'_>>,
    ) -> Option<Result<MoveResult, Reject>> {
        if actor.using.is_some() && request.action == GroundAction::Pick {
            return Some(Err(Reject::InvalidData));
        }
        if request.revision != actor.state.gameplay_revision() {
            return Some(Err(Reject::Stale));
        }
        let id = request.id;
        let action = match request.action {
            GroundAction::Drop => {
                if actor.state.ground_item(id).is_some()
                    || !actor.state.item(id).is_some_and(|item| {
                        actor
                            .rules()
                            .get(item.kind)
                            .is_some_and(|r| r.ground.is_some())
                    })
                {
                    return Some(Err(Reject::InvalidData));
                }
                Action::Transfer(id, actor.state.nearby().page)
            }
            other => {
                let Some(body) = self.get(id) else {
                    return Some(Err(Reject::UnknownItem));
                };
                let Some(ItemView {
                    feet,
                    ray,
                    trigger,
                    sight: world,
                }) = view
                else {
                    return Some(Err(Reject::InvalidData));
                };
                let allowed = match other {
                    GroundAction::Nearby => body.nearby(ray.eye, |a, b| world.visible(a, b)),
                    _ => {
                        ray.item(self.candidates(ray.eye), trigger, |a, b| {
                            world.visible(a, b)
                        }) == Some(id)
                    }
                };
                if !allowed || !body.within_pickup_range(feet) {
                    return Some(Err(Reject::InvalidData));
                }
                Action::Pickup(id)
            }
        };
        actor.apply(actor.state.revision(), action, !actor.climbing)
    }

    pub fn step(
        &mut self,
        sim: Option<&crate::Simulator>,
        world: DropWorld<'_>,
        focus: Vec3,
        publish: impl FnMut(&Body),
    ) -> usize {
        self.physics.step(sim, world, focus, publish)
    }

    /// The fixed step advances old bodies first. New releases use the final
    /// pose of their owner and are published only after the whole set validates.
    pub fn reconcile(
        &mut self,
        state: &Inventory,
        feet: Vec3,
        yaw: f32,
        shape: impl Fn(DefinitionId) -> Option<Shape>,
        support: impl Fn(Vec3, Vec3, f32) -> Vec3,
        publish: impl FnMut(Item, Body, bool),
    ) -> Result<(), Reject> {
        self.physics.reconcile(
            state,
            Release {
                feet,
                yaw,
                manual: &|id| self.manual.contains(&id),
            },
            shape,
            support,
            publish,
        )?;
        self.manual.clear();
        Ok(())
    }

    pub(super) fn take_manual(&mut self, id: ItemId) -> bool {
        self.manual.remove(&id)
    }
}
