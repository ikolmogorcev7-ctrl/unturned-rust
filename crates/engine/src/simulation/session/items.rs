//! One owner for loose bodies and pending releases. Both the local and host
//! drivers lend their existing inventory to a command. Rendering consumes its
//! receipt and can be skipped entirely without changing item ownership.
use super::{Actor, Control, DropWorld, Edit, InventoryPlayer, ItemId, Reject, Vec3};
use crate::{
    ground::{
        Body, Dynamics, GroundAction, GroundRequest, InteractionRay, MapSpawn, PickupTarget,
        Release, Shape,
    },
    inventory::{
        Action, DefinitionId, Grant, Inventory, Item,
        actor::{AfterPlacement, MoveResult, Response},
    },
};
use std::collections::BTreeSet;

pub struct ItemSession {
    pub(super) physics: Dynamics,
    // Last ownership revision represented by the single-player bodies.
    // Nearby projection and private cell edits do not change this revision.
    pub(super) published: Option<u64>,
    // More than one local edit can precede the next fixed physics step.
    manual: BTreeSet<ItemId>,
}
impl Default for ItemSession {
    fn default() -> Self {
        Self {
            physics: Dynamics::standalone(),
            published: None,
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

/// A query against the scene at execution time. Only aimed interactions
/// compete with ladders. Nearby remains a distance and visibility check.
pub struct ItemView<'a> {
    player: &'a crate::Player,
    aim: Option<(InteractionRay, &'a [crate::ladder::LadderVolume])>,
    sight: DropWorld<'a>,
}

impl<'a> ItemView<'a> {
    pub fn aimed(
        player: &'a crate::Player,
        controls: crate::simulation::AimInput<'_>,
        ladders: &'a [crate::ladder::LadderVolume],
        sight: DropWorld<'a>,
    ) -> Self {
        Self {
            player,
            aim: Some((controls.view(player), ladders)),
            sight,
        }
    }

    pub fn nearby(player: &'a crate::Player, sight: DropWorld<'a>) -> Self {
        Self {
            player,
            aim: None,
            sight,
        }
    }
}

/// Only Ground, Carried, Slot and Control can originate on the wire. The local
/// projection has an additional revision for changes to the Nearby grid.
pub enum ItemCommand<'a> {
    Ground(GroundRequest, Option<ItemView<'a>>),
    Carried(Edit, Option<usize>),
    Control {
        tick: u64,
        alive: bool,
        revision: u64,
        action: Control,
    },
    Slot(usize),
    HandsHeader,
    // Offline administration is never decoded from a player packet.
    Grant {
        revision: u64,
        kind: DefinitionId,
        count: u16,
    },
    Grid(GridCommand, Option<ItemView<'a>>, Option<usize>),
}

mod phase;
pub use phase::{BodyUpdate, GroundTick};
mod grid;
pub use grid::GridCommand;

#[derive(Debug, PartialEq)]
pub struct Pickup {
    pub id: ItemId,
    /// Appearance of the actual body removed by this action.
    pub appeared: u64,
    pub kind: DefinitionId,
    pub anchor: Vec3,
    pub gesture: bool,
}

#[derive(Default)]
pub struct ItemEvents {
    pub response: Response,
    pub pickup: Option<Pickup>,
    pub binding: Option<super::BindingAck>,
    pub slot_changed: bool,
    pub grant: Option<Result<Grant, Reject>>,
}

impl InventoryPlayer {
    pub fn item_command(
        &mut self,
        ground: Option<&mut ItemSession>,
        cmd: ItemCommand<'_>,
    ) -> ItemEvents {
        self.item_command_with(ground, cmd, AfterPlacement::CheckHand)
    }

    pub(super) fn item_command_with(
        &mut self,
        ground: Option<&mut ItemSession>,
        cmd: ItemCommand<'_>,
        after: AfterPlacement,
    ) -> ItemEvents {
        use crate::inventory::TurnRules;
        let actor = &mut self.inventory;
        // A legacy panel can have separate collider data without any
        // shapes in its item rules. Only a real world can recover a drop.
        let previous = actor.state.turn_rules;
        if previous == TurnRules::Grid && ground.is_some() {
            actor.view.state.turn_rules = TurnRules::World;
        }
        let mut events = ItemEvents::default();
        let mut slot = None;
        let mut gesture = !actor.climbing;
        let mut response = Response::default();
        match cmd {
            ItemCommand::Ground(request, view) => {
                response.edit = match ground.as_deref() {
                    Some(g) => g.interact(actor, request, view),
                    None => Some(Err(Reject::InvalidData)),
                };
            }
            ItemCommand::Carried(edit, key) => {
                response.edit = actor.edit_carried_with(edit, after);
                slot = key;
            }
            ItemCommand::Control {
                tick,
                alive,
                revision,
                action,
            } => {
                if alive {
                    response = actor.control_at_with(revision, action, after);
                }
                if let Control::Bind { index, item } = action {
                    let result = response.binding.unwrap_or(Err(Reject::InvalidData));
                    response.binding = Some(result);
                    let ack = super::BindingAck(tick, index, item, result.err());
                    actor.binding = Some(ack);
                    events.binding = Some(ack);
                }
            }
            ItemCommand::Slot(key) => slot = Some(key),
            ItemCommand::HandsHeader => response.stow = Some(actor.request_stow()),
            ItemCommand::Grant {
                revision,
                kind,
                count,
            } => {
                events.grant = Some(if revision != actor.state.gameplay_revision() {
                    Err(Reject::Stale)
                } else {
                    actor.grant(actor.state.revision(), kind, count)
                });
            }
            ItemCommand::Grid(intent, view, key) => {
                slot = key.filter(|_| intent.allows_slot(actor));
                if let GridCommand::Apply(_, can_draw) = intent {
                    gesture &= can_draw;
                }
                response = intent.execute(actor, ground.as_deref(), view);
            }
        }
        actor.view.state.turn_rules = previous;
        // The shortcut resolves against the resulting layout, even if the
        // move failed. A successful move may have removed its binding.
        events.slot_changed = slot.is_some_and(|key| actor.choose_slot(key));
        if let Some(Ok(moved)) = response.edit
            && let Some(g) = ground
        {
            if moved.picked_up {
                g.manual.remove(&moved.id);
                if let Some(body) = g.physics.remove(moved.id)
                    && let Some(item) = actor.state.item(moved.id)
                {
                    events.pickup = Some(Pickup {
                        id: moved.id,
                        appeared: body.appeared,
                        kind: item.kind,
                        anchor: body.anchor,
                        gesture,
                    });
                }
            } else if moved.sent_to_ground {
                g.manual.insert(moved.id);
            }
        }
        events.response = response;
        events
    }
}

impl ItemSession {
    pub fn initialized(&self) -> bool {
        self.published.is_some()
    }

    /// Publish authored spawns and initially loose inventory at the actual
    /// spawn point, before any input, movement, or step of the fall solver.
    pub fn initialize(
        &mut self,
        actor: &Actor,
        feet: Vec3,
        world: DropWorld<'_>,
        shape: impl Fn(DefinitionId) -> Option<Shape>,
        publish: impl FnMut(Item, Body),
    ) -> Result<(), Reject> {
        self.initialize_in(actor, feet, world, true, shape, publish)
    }

    /// A partially loaded region cannot disprove the existence of a
    /// distant platform. Its local solids must still be respected.
    pub(super) fn initialize_in(
        &mut self,
        actor: &Actor,
        feet: Vec3,
        world: DropWorld<'_>,
        complete_map: bool,
        shape: impl Fn(DefinitionId) -> Option<Shape>,
        mut publish: impl FnMut(Item, Body),
    ) -> Result<(), Reject> {
        // Authored bodies have a fixed pose. Nothing, including the first
        // callback, can escape if any of their start points are invalid.
        if self.physics.invalid_spawn(world, complete_map) {
            return Err(Reject::Occupied);
        }
        self.physics.reconcile_sources(
            &actor.state,
            |_| Some((feet, 0., false, actor.state.gameplay_revision())),
            shape,
            |a, b, r| world.initial_support(a, b, r),
            Some(crate::ground::ReleaseScene { tick: 0, world }),
            |item, body, _| publish(item, body),
        )?;
        self.manual.clear();
        self.physics.spawn = Some(feet);
        self.published = Some(actor.ground_revision());
        Ok(())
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
        if actor.using.is_some() && request.action.aimed() {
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
                if let Err(why) = self.check_reach(id, other, view) {
                    return Some(Err(why));
                }
                if let GroundAction::Take { target, .. } = other {
                    let to = match target {
                        PickupTarget::Cell(place) => Some(place),
                        PickupTarget::Aim | PickupTarget::Nearby => None,
                    };
                    return actor.take_ground(id, to);
                }
                Action::Pickup(id)
            }
        };
        actor.apply(actor.state.revision(), action, !actor.climbing)
    }

    fn check_reach(
        &self,
        id: ItemId,
        action: GroundAction,
        view: Option<ItemView<'_>>,
    ) -> Result<(), Reject> {
        let Some(body) = self.get(id) else {
            return Err(Reject::UnknownItem);
        };
        let Some(ItemView { player, aim, sight }) = view else {
            return Err(Reject::InvalidData);
        };
        if let GroundAction::Take { appeared, .. } = action
            && appeared != body.appeared
        {
            return Err(Reject::Stale);
        }
        let allowed = match action {
            GroundAction::Nearby
            | GroundAction::Take {
                target: PickupTarget::Nearby | PickupTarget::Cell(_),
                ..
            } => body.nearby(InteractionRay::eyes(player), |a, b| sight.visible(a, b)),
            GroundAction::Pick
            | GroundAction::Take {
                target: PickupTarget::Aim,
                ..
            } => {
                let (ray, ladders) = aim.ok_or(Reject::InvalidData)?;
                matches!(
                    ray.target(player, ladders, sight, self.candidates(ray.eye)),
                    Some(crate::ground::RayTarget::Item(target)) if target == id
                )
            }
            GroundAction::Drop => false,
        };
        if !allowed || !body.within_pickup_range(player.position.into()) {
            return Err(Reject::InvalidData);
        }
        Ok(())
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

    fn reconcile_in(
        &mut self,
        state: &Inventory,
        feet: Vec3,
        yaw: f32,
        site: crate::ground::ReleaseScene<'_>,
        shape: impl Fn(DefinitionId) -> Option<Shape>,
        publish: impl FnMut(Item, Body, bool),
    ) -> Result<(), Reject> {
        self.physics.reconcile_sources(
            state,
            |id| {
                Some((
                    feet,
                    yaw,
                    self.manual.contains(&id),
                    state.gameplay_revision(),
                ))
            },
            shape,
            |a, b, r| site.world.settle(a, b, r),
            Some(site),
            publish,
        )?;
        self.manual.clear();
        Ok(())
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
