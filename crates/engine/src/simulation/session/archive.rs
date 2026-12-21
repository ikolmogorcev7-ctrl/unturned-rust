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
    buttons: Buttons,
    physics: crate::ground::MotionSave,
    cursor: ItemId,
    recent: std::collections::VecDeque<(ItemId, u8)>,
    changed_id: Option<ItemId>,
    ack: Option<(u64, ItemId, bool)>,
}
impl Session {
    pub fn freeze(&self) -> SessionSave {
        SessionSave {
            world: self.world.clone(),
            player: self.player.clone(),
            life: self.life.clone(),
            gestures: self.gestures.clone(),
            kit: self.actor.freeze(),
            buttons: self.actor.buttons.clone(),
            physics: self.loose.bodies.freeze(),
            cursor: self.loose.cursor,
            recent: self.loose.recent.clone(),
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
        if !self.life.valid_at(self.world.tick)
            || !self.buttons.valid_at(self.world.tick, &self.life)
            || self.recent.len() > roster::MAX_PLAYERS * 3
            || self.recent.iter().any(|p| !(1..=3).contains(&p.1))
            || self.ack.is_some_and(|p| p.0 > self.world.tick)
            || self
                .player
                .position
                .iter()
                .zip(crate::POSITION_LIMITS)
                .any(|(x, max)| x.abs() > max)
        {
            return Err(Reject::InvalidData);
        }
        let mut game = Session::new(self.world, scenario)?;
        game.actor
            .inventory
            .restore(self.kit, game.world.tick, &self.life)?;
        game.actor.buttons = self.buttons;
        game.gestures.restore(self.gestures)?;
        game.life = self.life;
        game.player = self.player;
        game.loose.bodies = crate::ground::Dynamics::resume(self.physics, &game.actor)?;
        game.loose.cursor = self.cursor;
        game.loose.recent = self.recent;
        game.loose.changed_id = self.changed_id;
        game.loose.ack = self.ack;
        Ok(game)
    }
}
