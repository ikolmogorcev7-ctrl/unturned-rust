//! One simulation step per seat. Single-player drops are committed after
//! movement, including consumption and spills, before any presentation work.
//! A roster commits shared bodies separately, once after its last seat.
use super::{Actor, DefinitionId, DropWorld, ItemId, ItemSession, Reject, Shape, Vec3};
use crate::{Simulator, regions::Window};
use std::collections::BTreeMap;

/// Optional observations for the completed tick. Drain this reusable buffer
/// before stepping again. No output is needed to advance the simulation.
pub enum BodyUpdate {
    Reset,
    Published {
        id: ItemId,
        kind: DefinitionId,
        base: Vec3,
        rotation: glam::Quat,
    },
    Moved {
        id: ItemId,
        base: Vec3,
        rotation: glam::Quat,
    },
    Released {
        kind: DefinitionId,
        anchor: Vec3,
    },
}

pub struct GroundTick<'a> {
    pub bodies: &'a mut ItemSession,
    pub yaw: f32,
    /// Fallback for older offline profiles without physical rules.
    pub legacy: Option<&'a BTreeMap<DefinitionId, Shape>>,
    pub updates: Option<&'a mut Vec<BodyUpdate>>,
}

impl GroundTick<'_> {
    pub(in crate::simulation) fn finish(
        self,
        tick: u64,
        actor: &Actor,
        feet: Vec3,
        simulator: &Simulator,
        world: DropWorld<'_>,
        regions: Option<&Window>,
    ) -> Result<(), Reject> {
        let Self {
            bodies,
            yaw,
            legacy,
            mut updates,
        } = self;
        if let Some(out) = &mut updates {
            out.clear();
        }
        let revision = actor.ground_revision();
        let rebuild = bodies.published != Some(revision);
        // Old bodies move first. New releases start at the owner's final pose
        // and cannot fall until the next step. A rebuild subsumes moved poses.
        bodies
            .physics
            .step_in(Some(simulator), world, feet, regions, |body| {
                if !rebuild && let Some(out) = &mut updates {
                    out.push(BodyUpdate::Moved {
                        id: body.id,
                        base: body.base,
                        rotation: body.rotation,
                    });
                }
            });
        if !rebuild {
            return Ok(());
        }
        if let Some(out) = &mut updates {
            out.push(BodyUpdate::Reset);
        }
        bodies.reconcile_in(
            &actor.state,
            feet,
            yaw,
            crate::ground::ReleaseScene { tick, world },
            |kind| match actor.rules().get(kind)?.ground {
                Some(rule) => rule.shape().ok(),
                None => legacy?.get(&kind).copied(),
            },
            |item, body, audible| {
                if let Some(out) = &mut updates {
                    out.push(BodyUpdate::Published {
                        id: item.id,
                        kind: item.kind,
                        base: body.base,
                        rotation: body.rotation,
                    });
                    if audible {
                        out.push(BodyUpdate::Released {
                            kind: item.kind,
                            anchor: body.anchor,
                        });
                    }
                }
            },
        )?;
        bodies.published = Some(revision);
        Ok(())
    }
}
