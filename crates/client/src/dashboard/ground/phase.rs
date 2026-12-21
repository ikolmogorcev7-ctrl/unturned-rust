//! The offline seat lends the engine its existing actor and body store.
//! Pose notifications update only the visible instances and their index.
use super::*;

impl Dashboard {
    pub fn advance_player(
        &mut self,
        sim: &Simulator,
        input: PlayerTick<'_>,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        yaw: f32,
    ) -> Result<TickOutcome> {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.advance_player(sim, input, player, life, gestures, yaw)
        } else {
            Session::advance_player(input, player, life, gestures, None, None)
                .map_err(|why| format!("Player step: {why:?}").into())
        }
    }

    pub fn project_nearby(&mut self, player: &Player, sight: DropWorld<'_>) -> Result<()> {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            let eyes = Vec3::from_array(player.position) + Vec3::Y * player.eye_height();
            panel.project_nearby(eyes, |a, b| sight.visible(a, b))?;
        }
        Ok(())
    }
}

impl Panel {
    pub(super) fn advance_player(
        &mut self,
        sim: &Simulator,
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
            world: input.world,
            regions: None,
            simulator: sim,
            yaw,
            bodies: &mut g.bodies,
            legacy: Some(&g.shapes),
            updates: Some(&mut g.updates),
        };
        let hands = self.actor.hands(&g.waters, self.mode == Mode::Closed);
        let done =
            Session::advance_player(input, player, life, gestures, Some(hands), Some(ground))
                .map_err(|why| format!("Item step: {why:?}"))?;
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
        Ok(done)
    }
}
