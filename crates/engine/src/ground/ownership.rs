//! Physical ownership of loose items. Callers supply an inventory and scene,
//! never a render transform, a thumbnail or a list of drawn objects.
use super::{Body, DropWorld, Dynamics, InteractionRay, Origin, Shape, scatter, sphere_distance};
use crate::inventory::{
    Action, DefinitionId, Inventory, Item, ItemId, Reject,
    actor::{Actor, MoveResult},
};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
const RAY_RADIUS: f64 = 0.00001;

/// Authored or saved condition takes precedence and advances no random stream.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MapSpawn {
    pub kind: DefinitionId,
    pub position: [f32; 3],
    pub yaw: f32,
    pub quality: Option<u8>,
    #[serde(default)]
    pub world_quality: super::WorldQuality,
    pub fill_percent: u8,
}
impl MapSpawn {
    fn fixed(self, quality: u8) -> LooseSpawn {
        LooseSpawn {
            kind: self.kind,
            position: self.position,
            yaw: self.yaw,
            quality,
            fill_percent: self.fill_percent,
        }
    }
    pub fn valid(self) -> bool {
        self.world_quality.valid() && self.fixed(self.quality.unwrap_or(100)).valid()
    }
    pub fn resolve(self, rng: &mut crate::random::Rng) -> Result<LooseSpawn, Reject> {
        if !self.valid() {
            return Err(Reject::InvalidData);
        }
        Ok(self.fixed(self.world_quality.spawn(self.quality, rng)))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LooseSpawn {
    pub kind: DefinitionId,
    pub position: [f32; 3],
    pub yaw: f32,
    pub quality: u8,
    pub fill_percent: u8,
}
impl LooseSpawn {
    pub fn valid(self) -> bool {
        let p = Vec3::from_array(self.position);
        p.is_finite()
            && !p
                .abs()
                .cmpgt(Vec3::from_array(crate::POSITION_LIMITS))
                .any()
            && self.yaw.is_finite()
            && self.quality <= 100
            && self.fill_percent <= 100
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GroundAction {
    Pick,
    Nearby,
    Drop,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GroundRequest {
    pub revision: u64,
    pub id: ItemId,
    pub action: GroundAction,
}

pub struct Release<'a> {
    pub feet: Vec3,
    pub yaw: f32,
    pub manual: &'a dyn Fn(ItemId) -> bool,
}

impl Dynamics {
    pub fn place(
        &mut self,
        state: &mut Inventory,
        spawn: LooseSpawn,
        shape: Shape,
    ) -> Result<Body, Reject> {
        if !spawn.valid() || self.len() >= crate::inventory::MAX_LOCAL_ITEMS {
            return Err(Reject::InvalidData);
        }
        let id = state.pending_id();
        if self.get(id).is_some() {
            return Err(Reject::InvalidData);
        }
        let fall = shape.spawn(id, spawn.position.into(), spawn.yaw, 0);
        let body = Self::prepare(id, shape, fall).map_err(|_| Reject::InvalidData)?;
        state.spawn_ground(
            state.revision(),
            spawn.kind,
            spawn.quality,
            spawn.fill_percent,
        )?;
        Ok(self.commit(body, shape, fall, Origin::Map))
    }
    /// One deterministic pass on a changed inventory. Nearby layout does not enter the seed.
    pub fn reconcile(
        &mut self,
        state: &Inventory,
        release: Release<'_>,
        shape: impl Fn(DefinitionId) -> Option<Shape>,
        support: impl Fn(Vec3, Vec3, f32) -> Vec3,
        publish: impl FnMut(Item, Body, bool),
    ) -> Result<(), Reject> {
        self.reconcile_sources(
            state,
            |id| {
                Some((
                    release.feet,
                    release.yaw,
                    (release.manual)(id),
                    state.gameplay_revision(),
                ))
            },
            shape,
            support,
            publish,
        )
    }
    pub(crate) fn reconcile_sources(
        &mut self,
        state: &Inventory,
        source: impl Fn(ItemId) -> Option<(Vec3, f32, bool, u64)>,
        shape: impl Fn(DefinitionId) -> Option<Shape>,
        support: impl Fn(Vec3, Vec3, f32) -> Vec3,
        mut publish: impl FnMut(Item, Body, bool),
    ) -> Result<(), Reject> {
        #[cfg(test)]
        {
            self.reconciliations += 1;
        }
        let mut pending = Vec::new();
        let mut count = 0;
        let mut cache = HashMap::new();
        for item in state.ground_items() {
            let id = item.id;

            count += 1;
            if count > crate::inventory::MAX_LOCAL_ITEMS {
                return Err(Reject::InvalidData);
            }
            if self.get(id).is_none() {
                let (feet, yaw, manual, generation) = source(id).ok_or(Reject::InvalidData)?;
                let (offset, angle) = scatter(id, generation, yaw, !manual);
                let shape = shape(item.kind).ok_or(Reject::InvalidData)?;
                let key = (
                    feet.to_array().map(f32::to_bits),
                    offset.to_array().map(f32::to_bits),
                    item.kind,
                );
                let base = *cache
                    .entry(key)
                    .or_insert_with(|| support(feet, offset, shape.half.max_element()));
                let fall = shape.spawn(id, base, angle, generation);
                let body = Self::prepare(id, shape, fall).map_err(|_| Reject::InvalidData)?;
                pending.push((body, shape, fall, manual));
            }
        }
        // No pruning, insertion or callbacks until every new body is valid.
        if !self.is_empty() {
            let mut ids = std::mem::take(&mut self.retained_ids);
            ids.clear();
            ids.extend(state.ground_items().map(|item| item.id));
            self.retain(|id| ids.contains(&id));
            self.retained_ids = ids;
        }
        let mut new = pending.into_iter().peekable();
        for item in state.ground_items() {
            let cue = if new.peek().is_some_and(|p| p.0.id == item.id) {
                let (body, shape, fall, manual) = new.next().unwrap();
                self.commit(body, shape, fall, Origin::Released);
                manual
            } else {
                false
            };
            publish(item, *self.get(item.id).unwrap(), cue);
        }
        Ok(())
    }
    /// Only server-owned geometry can authorize a wire request. Do not rely on
    /// a cached focus, a sender's coordinates or membership of a UI projection.
    pub fn interact(
        &self,
        actor: &mut Actor,
        request: GroundRequest,
        feet: Vec3,
        ray: InteractionRay,
        trigger: Option<f32>,
        world: DropWorld<'_>,
    ) -> Option<Result<MoveResult, Reject>> {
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
}
impl DropWorld<'_> {
    pub fn visible(self, from: Vec3, to: Vec3) -> bool {
        let d = to - from;
        d.try_normalize().is_some_and(|dir| {
            sphere_distance(
                from,
                dir,
                d.length(),
                self.boxes,
                self.triangles,
                self.terrain,
                RAY_RADIUS,
            ) >= d.length()
        })
    }
    /// The drop starts half a metre in front of the player. Clamp its path
    /// before a wall, then find its initial anchor. Contact is solved separately.
    pub fn settle(self, feet: Vec3, offset: Vec3, radius: f32) -> Vec3 {
        let start = feet + Vec3::Y;
        let clearance = radius.clamp(0.1, 0.5);
        let mut above = start;
        if let Some(dir) = offset.try_normalize() {
            let distance = sphere_distance(
                start,
                dir,
                offset.length() + clearance,
                self.boxes,
                self.triangles,
                self.terrain,
                RAY_RADIUS,
            );
            above += dir * (distance - clearance).clamp(0., offset.length());
        }
        // A release from the playable heightfield must still have terrain
        // under it. Shorten the same swept segment, never slide past a wall.
        if let Some(terrain) = self.terrain {
            let (lo, hi) = terrain.bounds();
            let delta = above - start;
            let mut fraction = 1.0_f32;
            for (i, axis) in [0, 2].into_iter().enumerate() {
                let v = delta[axis];
                let bound = if v > 0. {
                    hi[i] - clearance
                } else {
                    lo[i] + clearance
                };
                if v != 0. {
                    fraction = fraction.min(((bound - start[axis]) / v).max(0.));
                }
            }
            above = start + delta * fraction;
        }
        // Keep the sphere of the original downward query. Remove its radius
        // and the collision query's 2 mm skin from the resting height.
        let depth = (above.y + 1024.).clamp(0.1, 2048.);
        let travel = sphere_distance(
            above,
            -Vec3::Y,
            depth,
            self.boxes,
            self.triangles,
            self.terrain,
            0.1,
        );
        if travel <= 0. || travel >= depth {
            return if self.terrain.is_none() {
                above.with_y(0.)
            } else {
                above - Vec3::Y
            };
        }
        above - Vec3::Y * (travel + 0.102)
    }
}
