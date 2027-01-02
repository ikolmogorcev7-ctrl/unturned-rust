//! The offline seat lends the engine its existing actor and body store.
//! Pose notifications update only the visible instances and their index.
use super::*;
use crate::vision::VisionInput;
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
        vision: &mut VisionInput,
    ) -> Result<TickOutcome> {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.simulate_player(input, player, life, gestures, yaw, vision)
        } else {
            let done = Session::advance_player(input, player, life, gestures, None, None)
                .map_err(|why| format!("Player step: {why:?}"))?;
            vision.finish_tick(done.before_dose, life.vision());
            Ok(done)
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

    pub fn present_bodies(&mut self) -> Result<()> {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.present_bodies()?;
        }
        Ok(())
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
        let done = self.simulate_player(
            input,
            player,
            life,
            gestures,
            yaw,
            &mut VisionInput::new(Some(0)),
        )?;
        self.present_bodies()?;
        Ok(done)
    }

    pub(super) fn simulate_player(
        &mut self,
        input: PlayerTick<'_>,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        yaw: f32,
        vision: &mut VisionInput,
    ) -> Result<TickOutcome> {
        let done = if let Some(g) = &mut self.ground {
            // The engine replaces last tick's updates. Remember a gap even
            // when the next tick has no changes (e.g. the last pickup).
            g.rebuild_pending |= !g.updates.is_empty();
            let ground = GroundTick {
                yaw,
                bodies: &mut g.bodies,
                legacy: Some(&g.shapes),
                updates: Some(&mut g.updates),
            };
            let hands = self.actor.hands(&g.waters, self.mode == Mode::Closed);
            let tick = input.tick;
            let done =
                Session::advance_player(input, player, life, gestures, Some(hands), Some(ground))
                    .map_err(|why| format!("Item step: {why:?}"))?;
            if matches!(g.updates.first(), Some(BodyUpdate::Reset)) {
                g.releases_from.get_or_insert(tick);
            }
            if !g.updates.is_empty() {
                g.eyes = None;
            }
            done
        } else {
            Session::advance_player(input, player, life, gestures, Some(self.hands()), None)
                .map_err(|why| format!("Inventory step: {why:?}"))?
        };
        // Changing the physical mapping may enqueue an action. Commit it
        // before lending the completed seat, even with no visible frame.
        if vision.finish_tick(done.before_dose, life.vision()) {
            let target = self.use_target(life);
            self.actor.buttons.swap_held(target, life);
        }
        Ok(done)
    }

    pub(super) fn present_bodies(&mut self) -> Result<()> {
        let Some(g) = &mut self.ground else {
            return Ok(());
        };
        if std::mem::take(&mut g.rebuild_pending) {
            // Recover from the authoritative bodies once. Old sounds cannot
            // be replayed, and current release cues must play only once.
            g.rebuild_from_bodies(&self.actor.state, &self.catalog)?;
            for update in g.updates.drain(..) {
                if let BodyUpdate::Released { kind, anchor } = update {
                    self.sounds.queue(kind, Cue::World(anchor));
                }
            }
            return Ok(());
        }
        let mut rebuild = false;
        for update in g.updates.drain(..) {
            match update {
                BodyUpdate::Moved { id, base, rotation } => {
                    let &index = g.slots.get(&id).ok_or("Unpublished item movement")?;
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
        Ok(())
    }
}
