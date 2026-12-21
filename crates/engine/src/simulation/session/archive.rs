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
impl Session {
    /// Saves rebuild ladders exclusively from the bound profile.
    pub fn valid_controller(&self) -> bool {
        self.actor.climbing == self.player.is_climbing()
            && self
                .gestures
                .committed(&self.player, self.life.alive() && !self.actor.hands_busy())
            && self
                .player
                .valid_for_restore(self.map.as_ref().map_or(0, |m| m.ladders.len()))
            && self
                .actor
                .buttons
                .valid_at(self.world.tick, &self.life, &self.actor)
    }
    pub fn freeze(&self) -> SessionSave {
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
            physics: self.loose.bodies.freeze(),
            cursor: self.loose.cursor,
            recent: self.loose.recent.freeze(),
            changed_id: self.loose.changed_id,
            ack: self.loose.ack,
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
