//! A completed tick. Runtime indexes, geometry, resources and worker pools
//! are deliberately rebuilt on resume, never deserialized from a client.
use super::*;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSave {
    // Provenance is minted by the live actor. A serialized inner state
    // must pass through the bound loader before it can be published again.
    #[serde(skip)]
    rules_sha256: Option<[u8; 32]>,
    world: World,
    player: Player,
    life: Life,
    gestures: crate::gestures::HeldActions,
    kit: crate::inventory::actor::Kit,
    buttons: SavedButtons,
    physics: crate::ground::MotionSave,
    cursor: ItemId,
    recent: std::collections::VecDeque<(ItemId, u8)>,
    changed_id: Option<ItemId>,
    ack: Option<(u64, ItemId, bool)>,
}
// Retain the v3 field layout while the live clock belongs to the actor.
#[derive(Serialize, Deserialize)]
pub(super) struct SavedButtons {
    #[serde(flatten)]
    input: Buttons,
    clock: crate::inventory::equipment::EquipClock,
}
impl SavedButtons {
    pub(super) fn capture(actor: &InventoryPlayer) -> Self {
        Self {
            input: actor.buttons.clone(),
            clock: actor.inventory.clock.clone(),
        }
    }

    pub(super) fn install(
        self,
        actor: &mut InventoryPlayer,
        kit: crate::inventory::actor::Kit,
        tick: u64,
        life: &Life,
        legacy_clicks: bool,
    ) -> Result<(), Reject> {
        actor.inventory.clock = self.clock;
        actor.inventory.restore(kit, tick, life)?;
        actor.buttons = if legacy_clicks {
            self.input.restore_v3(&actor.inventory, life)
        } else {
            self.input
        };
        Ok(())
    }
}
/// Borrow the already-committed state of a single seat. Neither view
/// resources nor a second simulation are needed to inspect it. Only an
/// explicit freeze copies the state for a writer.
#[derive(Clone, Copy)]
pub struct CompletedSeat<'a> {
    world: &'a World,
    player: &'a Player,
    life: &'a Life,
    gestures: &'a crate::gestures::HeldActions,
    actor: &'a InventoryPlayer,
    ground: Option<&'a items::ItemSession>,
    // Delivery state exists only in a host session. An offline checkpoint
    // starts with an empty delivery queue, never with invented receipts.
    delivery: Option<&'a loose::Loose>,
}

/// Only input latches can change between the clock step and a window
/// closing. Preserve them without copying bodies, inventory or the map.
pub struct CommittedInput {
    tick: u64,
    revision: u64,
    gestures: crate::gestures::HeldActions,
    buttons: Buttons,
}

/// Validated state moved to the local driver. No in-memory replica of
/// Session or network delivery data is kept by the presentation layer.
pub struct OfflineSeat {
    pub map: Option<crate::simulation::geometry::Map>,
    pub world: World,
    pub player: Player,
    pub life: Life,
    pub gestures: crate::gestures::HeldActions,
    pub actor: InventoryPlayer,
    pub ground: Option<items::ItemSession>,
}

impl Session {
    pub fn completed(&self) -> CompletedSeat<'_> {
        CompletedSeat {
            world: &self.world,
            player: &self.player,
            life: &self.life,
            gestures: &self.gestures,
            actor: &self.actor,
            ground: self.loose.enabled.then_some(&self.loose.bodies),
            delivery: Some(&self.loose),
        }
    }

    /// Saves rebuild ladders exclusively from the bound profile.
    pub fn valid_controller(&self) -> bool {
        self.completed()
            .valid_controller(self.map.as_ref().map_or(0, |m| m.ladders.len()))
    }

    pub fn freeze(&self) -> SessionSave {
        self.completed().freeze()
    }
}

impl<'a> CompletedSeat<'a> {
    /// Call after advancing the world, before projecting Nearby or
    /// consuming body notifications. A transfer awaiting physics is not
    /// a complete state, even if the actor already owns the new item.
    pub fn offline(
        world: &'a World,
        player: &'a Player,
        life: &'a Life,
        gestures: &'a crate::gestures::HeldActions,
        actor: &'a InventoryPlayer,
        ground: Option<&'a items::ItemSession>,
    ) -> Result<Self, Reject> {
        if ground.map_or_else(
            || actor.rules().physical_ground(),
            |g| g.published != Some(actor.ground_revision()),
        ) {
            return Err(Reject::InvalidData);
        }
        Ok(Self {
            world,
            player,
            life,
            gestures,
            actor,
            ground,
            delivery: None,
        })
    }

    pub fn world(self) -> &'a World {
        self.world
    }
    pub fn player(self) -> &'a Player {
        self.player
    }
    pub fn life(self) -> &'a Life {
        self.life
    }
    pub fn gestures(self) -> &'a crate::gestures::HeldActions {
        self.gestures
    }
    pub fn actor(self) -> &'a InventoryPlayer {
        self.actor
    }
    pub fn ground(self) -> Option<&'a items::ItemSession> {
        self.ground
    }

    pub fn valid_controller(self, ladder_count: usize) -> bool {
        valid_controller(
            self.world.tick,
            self.player,
            self.life,
            self.gestures,
            self.actor,
            ladder_count,
        )
    }

    pub fn committed_input(self) -> CommittedInput {
        CommittedInput {
            tick: self.world.tick,
            revision: self.actor.state.gameplay_revision(),
            gestures: self.gestures.clone(),
            buttons: self.actor.buttons.clone(),
        }
    }

    /// The window can close after dispatching *part* of the next batch
    /// (look, focus loss or a gesture already queued). Only the previous
    /// completed sample belongs to the saved tick.
    pub fn freeze_offline(self, input: CommittedInput) -> Result<SessionSave, Reject> {
        if self.delivery.is_some()
            || input.tick != self.world.tick
            || input.revision != self.actor.state.gameplay_revision()
        {
            return Err(Reject::InvalidData);
        }
        let mut state = self.freeze();
        state.gestures = input.gestures;
        state.buttons.input = input.buttons;
        Ok(state)
    }

    pub fn freeze(self) -> SessionSave {
        SessionSave {
            rules_sha256: self.actor.rules().source_sha256(),
            world: self.world.clone(),
            player: self.player.clone(),
            life: self.life.clone(),
            gestures: self.gestures.clone(),
            kit: self.actor.freeze(),
            buttons: SavedButtons::capture(self.actor),
            physics: self.ground.map(|b| b.freeze()).unwrap_or_default(),
            cursor: self.delivery.map_or(0, |d| d.cursor),
            recent: self.delivery.map(|d| d.recent.freeze()).unwrap_or_default(),
            changed_id: self.delivery.and_then(|d| d.changed_id),
            ack: self.delivery.and_then(|d| d.ack),
        }
    }
}

pub(super) fn valid_controller(
    tick: u64,
    player: &Player,
    life: &Life,
    gestures: &crate::gestures::HeldActions,
    actor: &InventoryPlayer,
    ladder_count: usize,
) -> bool {
    actor.climbing == player.is_climbing()
        && gestures.committed(player, life.alive() && !actor.hands_busy())
        && player.valid_for_restore(ladder_count)
        && actor.buttons.valid_at(tick, life, actor)
}

impl SessionSave {
    pub(super) fn player_position(&self) -> [f32; 3] {
        self.player.position
    }

    pub fn rules_sha256(&self) -> Option<[u8; 32]> {
        self.rules_sha256
    }

    pub fn world(&self) -> &World {
        &self.world
    }
    /// Offline slots never carry an acknowledgement or a retransmission.
    /// A physical hold cannot survive a closed window. Release it without
    /// cancelling a click already accepted for this exact instance.
    pub fn restore_offline(self, scenario: &Scenario) -> Result<OfflineSeat, Reject> {
        if self.cursor != 0
            || !self.recent.is_empty()
            || self.changed_id.is_some()
            || self.ack.is_some()
        {
            return Err(Reject::InvalidData);
        }
        let mut game = self.rebuild(scenario, false)?;
        // A valid spawn says nothing about the player's saved location.
        // Query the restored stance, including the complete rounded foot at
        // heightfield edges. Airborne and climbing players need no contact.
        if let Some(map) = &game.map {
            let world = DropWorld {
                boxes: &game.world.obstacles,
                terrain: Some(&map.terrain),
                triangles: Some(&map.triangles),
            };
            if !game.player.valid_saved_pose(world, &map.ladders)
                || !game.loose.bodies.supported_on_map(world)
            {
                return Err(Reject::InvalidData);
            }
        }
        game.actor.buttons.levels(false, false, None);
        Ok(OfflineSeat {
            map: game.map,
            world: game.world,
            player: game.player,
            life: game.life,
            gestures: game.gestures,
            actor: game.actor,
            ground: game.loose.enabled.then_some(game.loose.bodies),
        })
    }

    pub fn restore(self, scenario: &Scenario) -> Result<Session, Reject> {
        self.rebuild(scenario, true)
    }

    pub(super) fn rebuild(
        self,
        scenario: &Scenario,
        legacy_clicks: bool,
    ) -> Result<Session, Reject> {
        // Preserve the source across in-memory handoffs too. Deserialized
        // sessions have already been checked against the outer file header.
        if self.rules_sha256.is_some() && self.rules_sha256 != scenario.rules().source_sha256() {
            return Err(Reject::InvalidData);
        }
        if !self.life.valid_at(self.world.tick) || self.ack.is_some_and(|p| p.0 > self.world.tick) {
            return Err(Reject::InvalidData);
        }
        // Both authored drops and initial Nearby records are superseded
        // by the saved inventory and physics. Do not scatter them again.
        let mut game = Session::prepare(self.world, scenario)?.0;
        self.buttons.install(
            &mut game.actor,
            self.kit,
            game.world.tick,
            &self.life,
            legacy_clicks,
        )?;
        game.gestures.restore(self.gestures)?;
        game.life = self.life;
        let spawn = game.player.position;
        game.player = self.player;
        if !game.valid_controller() {
            return Err(Reject::InvalidData);
        }
        game.loose.bodies.physics = crate::ground::Dynamics::resume(
            self.physics,
            &game.actor,
            game.map.as_ref().map(|m| &m.terrain),
        )?;
        game.loose.bodies.physics.spawn = Some(spawn.into());
        game.loose.bodies.published = Some(game.actor.ground_revision());
        game.loose.cursor = self.cursor;
        game.loose.recent = loose::Changes::resume(self.recent)?;
        game.loose.changed_id = self.changed_id;
        game.loose.ack = self.ack;
        Ok(game)
    }
}
