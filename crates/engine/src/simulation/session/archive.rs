//! A completed tick. Runtime indexes, geometry, resources and worker pools
//! are deliberately rebuilt on resume, never deserialized from a client.
use super::*;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSave {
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
struct SavedButtons {
    #[serde(flatten)]
    input: Buttons,
    clock: crate::inventory::equipment::EquipClock,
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
        self.actor.climbing == self.player.is_climbing()
            && self
                .gestures
                .committed(self.player, self.life.alive() && !self.actor.hands_busy())
            && self.player.valid_for_restore(ladder_count)
            && self
                .actor
                .buttons
                .valid_at(self.world.tick, self.life, self.actor)
    }

    pub fn freeze(self) -> SessionSave {
        SessionSave {
            world: self.world.clone(),
            player: self.player.clone(),
            life: self.life.clone(),
            gestures: self.gestures.clone(),
            kit: self.actor.freeze(),
            buttons: SavedButtons {
                input: self.actor.buttons.clone(),
                clock: self.actor.inventory.clock.clone(),
            },
            physics: self.ground.map(|b| b.freeze()).unwrap_or_default(),
            cursor: self.delivery.map_or(0, |d| d.cursor),
            recent: self.delivery.map(|d| d.recent.freeze()).unwrap_or_default(),
            changed_id: self.delivery.and_then(|d| d.changed_id),
            ack: self.delivery.and_then(|d| d.ack),
        }
    }
}

impl SessionSave {
    pub fn world(&self) -> &World {
        &self.world
    }
    pub fn restore(self, scenario: &Scenario) -> Result<Session, Reject> {
        if !self.life.valid_at(self.world.tick) || self.ack.is_some_and(|p| p.0 > self.world.tick) {
            return Err(Reject::InvalidData);
        }
        // Both authored drops and initial Nearby records are superseded
        // by the saved inventory and physics. Do not scatter them again.
        let mut game = Session::prepare(self.world, scenario)?.0;
        game.actor.inventory.clock = self.buttons.clock;
        game.actor
            .inventory
            .restore(self.kit, game.world.tick, &self.life)?;
        game.actor.buttons = self
            .buttons
            .input
            .restore_v3(&game.actor.inventory, &self.life);
        game.gestures.restore(self.gestures)?;
        game.life = self.life;
        game.player = self.player;
        if !game.valid_controller() {
            return Err(Reject::InvalidData);
        }
        game.loose.bodies.physics = crate::ground::Dynamics::resume(
            self.physics,
            &game.actor,
            game.map.as_ref().map(|m| &m.terrain),
        )?;
        game.loose.bodies.published = Some(game.actor.ground_revision());
        game.loose.cursor = self.cursor;
        game.loose.recent = loose::Changes::resume(self.recent)?;
        game.loose.changed_id = self.changed_id;
        game.loose.ack = self.ack;
        Ok(game)
    }
}
