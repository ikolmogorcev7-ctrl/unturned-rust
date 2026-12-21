//! The offline seat lends the engine its existing actor and body store.
//! Pose notifications update only the visible instances and their index.
use super::*;
use native_engine::{World, simulation::CompletedSeat};

impl Dashboard {
    pub fn respawn(
        &mut self,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        spawn: [f32; 3],
        world: DropWorld<'_>,
    ) -> std::result::Result<bool, Reject> {
        let actor = self
            .active
            .as_deref_mut()
            .map(|(panel, _)| &mut panel.actor);
        Session::respawn_player(player, life, gestures, spawn, world, actor)
    }

    pub fn advance_player(
        &mut self,
        input: PlayerTick<'_>,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        yaw: f32,
    ) -> Result<TickOutcome> {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.simulate_player(input, player, life, gestures, yaw)
        } else {
            Session::advance_player(input, player, life, gestures, None, None)
                .map_err(|why| format!("Player step: {why:?}").into())
        }
    }

    pub fn completed<'a>(
        &'a self,
        world: &'a World,
        player: &'a Player,
        life: &'a Life,
        gestures: &'a HeldActions,
    ) -> Result<Option<CompletedSeat<'a>>> {
        self.active
            .as_deref()
            .map(|(panel, _)| panel.completed(world, player, life, gestures))
            .transpose()
    }

    pub fn present_bodies(&mut self) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.present_bodies();
        }
    }

    pub fn project_nearby(&mut self, player: &Player, sight: DropWorld<'_>) -> Result<()> {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            let eyes = native_engine::ground::InteractionRay::eyes(player);
            panel.project_nearby(eyes, |a, b| sight.visible(a, b))?;
        }
        Ok(())
    }
}

impl Panel {
    pub(super) fn completed<'a>(
        &'a self,
        world: &'a World,
        player: &'a Player,
        life: &'a Life,
        gestures: &'a HeldActions,
    ) -> Result<CompletedSeat<'a>> {
        CompletedSeat::offline(
            world,
            player,
            life,
            gestures,
            &self.actor,
            self.ground.as_ref().map(|g| &g.bodies),
        )
        .map_err(|why| format!("Incomplete item state: {why:?}").into())
    }

    #[cfg(test)]
    pub(super) fn advance_player(
        &mut self,
        input: PlayerTick<'_>,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        yaw: f32,
    ) -> Result<TickOutcome> {
        let done = self.simulate_player(input, player, life, gestures, yaw)?;
        self.present_bodies();
        Ok(done)
    }

    pub(super) fn simulate_player(
        &mut self,
        input: PlayerTick<'_>,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        yaw: f32,
    ) -> Result<TickOutcome> {
        let Some(g) = &mut self.ground else {
            return Session::advance_player(
                input,
                player,
                life,
                gestures,
                Some(self.hands()),
                None,
            )
            .map_err(|why| format!("Inventory step: {why:?}").into());
        };
        let ground = GroundTick {
            yaw,
            bodies: &mut g.bodies,
            legacy: Some(&g.shapes),
            updates: Some(&mut g.updates),
        };
        let hands = self.actor.hands(&g.waters, self.mode == Mode::Closed);
        Session::advance_player(input, player, life, gestures, Some(hands), Some(ground))
            .map_err(|why| format!("Item step: {why:?}").into())
    }

    pub(super) fn present_bodies(&mut self) {
        let Some(g) = &mut self.ground else { return };
        let mut rebuild = false;
        for update in g.updates.drain(..) {
            g.eyes = None;
            match update {
                BodyUpdate::Moved { id, base, rotation } => {
                    let index = g.slots[&id];
                    let slot = &mut g.render[index];
                    let next = GroundItem {
                        id,
                        kind: slot.kind,
                        position: base.to_array(),
                        rotation,
                    };
                    g.window.moved(index, slot, &next);
                    *slot = next;
                }
                BodyUpdate::Reset => {
                    g.slots.clear();
                    g.render.clear();
                    rebuild = true;
                }
                BodyUpdate::Published {
                    id,
                    kind,
                    base,
                    rotation,
                } => {
                    g.slots.insert(id, g.render.len());
                    g.render.push(GroundItem {
                        id,
                        kind: self.catalog[&kind].ground_id(),
                        position: base.to_array(),
                        rotation,
                    });
                }
                BodyUpdate::Released { kind, anchor } => {
                    self.sounds.queue(kind, Cue::World(anchor))
                }
            }
        }
        if rebuild {
            g.window.rebuild(&g.render);
        }
    }
}
