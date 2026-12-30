//! Loose item physics. The inventory assigns stable IDs. Position and reach
//! exist from insertion, including during map admission. Contacts depend only
//! on static geometry, so disjoint falls can run independently.
use super::{Body, DropWorld, Fall, ItemId, Shape, Vec3};
use crate::{Aabb, Simulator, inventory::MAX_LOCAL_ITEMS};
use std::collections::{BTreeMap, VecDeque};

const PARALLEL_MIN: usize = 96;
/// Admission is based on simulated ticks, never wall-clock time or worker count.
const INITIAL_BATCH: usize = 96;
const MAP_BATCH: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    Map,
    Released,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InsertError {
    Duplicate,
    Limit,
    Invalid,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Motion {
    id: ItemId,
    shape: Shape,
    fall: Fall,
    asleep: bool,
}

impl Motion {
    fn advance(&mut self, world: DropWorld<'_>, flat: bool) {
        self.asleep = self.fall.step_with_floor(self.shape, world, flat);
    }
}

mod spatial;
pub use spatial::VisibleBodies;
#[derive(Default)]
pub struct Dynamics {
    #[cfg(test)]
    pub(crate) reconciliations: usize,
    // Observed work is not part of gameplay or the serialized state.
    advanced: u64,
    // Canonical ID order for picking and publication is independent of task order.
    published: BTreeMap<ItemId, Body>,
    index: spatial::Index,
    pub(super) retained_ids: std::collections::HashSet<ItemId>,
    active: Vec<Motion>,
    pending: VecDeque<Motion>,
    sleeping: Vec<Motion>,
    pending_region: Option<crate::regions::Centers>,
    // Actual initial feet from the fixed map. Recomputed on restore, never
    // serialized or taken from a moving player.
    pub(crate) spawn: Option<Vec3>,
    pub(super) flat: bool,
    prioritize: bool,
    focus: Vec3,
}

impl Dynamics {
    pub fn standalone() -> Self {
        Self {
            flat: true,
            ..Self::default()
        }
    }

    pub fn len(&self) -> usize {
        self.published.len()
    }
    pub fn is_empty(&self) -> bool {
        self.published.is_empty()
    }

    pub fn get(&self, id: ItemId) -> Option<&Body> {
        self.published.get(&id)
    }

    pub fn values(&self) -> impl ExactSizeIterator<Item = &Body> {
        self.published.values()
    }

    pub(crate) fn following(&self, id: ItemId) -> Option<&Body> {
        use std::ops::Bound::{Excluded, Unbounded};
        self.published
            .range((Excluded(id), Unbounded))
            .next()
            .or_else(|| self.published.first_key_value())
            .map(|(_, b)| b)
    }

    pub(crate) fn below_plane(&self) -> Option<ItemId> {
        self.active
            .iter()
            .chain(&self.pending)
            .find(|m| m.fall.below_plane(m.shape))
            .map(|m| m.id)
    }

    pub fn awake(&self) -> usize {
        self.active.len()
    }

    /// Cumulative body updates since creation or restore, modulo 2^64.
    /// Bodies retained outside the active window are excluded.
    pub fn advanced_total(&self) -> u64 {
        self.advanced
    }

    /// Physical centers and linear velocities of awake bodies, including
    /// bodies temporarily outside the window. No storage is allocated.
    pub fn active_motion(&self) -> impl ExactSizeIterator<Item = (ItemId, Vec3, Vec3)> + '_ {
        self.active.iter().map(|m| {
            let (center, velocity) = m.fall.linear_motion();
            (m.id, center, velocity)
        })
    }

    pub fn waiting(&self) -> usize {
        self.pending.len()
    }

    pub fn insert(
        &mut self,
        id: ItemId,
        shape: Shape,
        fall: Fall,
        origin: Origin,
    ) -> Result<Body, InsertError> {
        if self.published.contains_key(&id) {
            return Err(InsertError::Duplicate);
        }
        let count = self.published.len() + 1;
        if count > MAX_LOCAL_ITEMS {
            return Err(InsertError::Limit);
        }
        let body = Self::prepare(id, shape, fall)?;
        Ok(self.commit(body, shape, fall, origin))
    }

    pub(super) fn prepare(id: ItemId, shape: Shape, fall: Fall) -> Result<Body, InsertError> {
        let body = fall.body(id, shape);
        if !body.base.is_finite()
            || !body.visual.is_finite()
            || !body.pivot.is_finite()
            || !body.anchor.is_finite()
            || !body.center.is_finite()
            || !body.rotation.is_normalized()
            || !shape.orientation.is_normalized()
            || !shape.half.is_finite()
            || shape.half.min_element() <= 0.
            || shape.half.max_element() > 4.
        {
            return Err(InsertError::Invalid);
        }
        Ok(body)
    }

    pub(super) fn commit(&mut self, body: Body, shape: Shape, fall: Fall, origin: Origin) -> Body {
        let id = body.id;
        let count = self.len() + 1;
        let motion = Motion {
            id,
            shape,
            fall,
            asleep: false,
        };
        // Reserve during insertion, not while committing worker results.
        self.active.reserve(count - self.active.len());
        self.sleeping.reserve(count - self.sleeping.len());
        match origin {
            Origin::Map => {
                self.pending.push_back(motion);
                self.prioritize = true;
            }
            Origin::Released => self.active.push(motion),
        }
        self.index.add(&body);
        self.published.insert(id, body);
        body
    }

    /// Retire picked up or unloaded items from all phases, including sleepers.
    pub fn retain(&mut self, mut keep: impl FnMut(ItemId) -> bool) {
        let n = self.published.len();
        self.published.retain(|&id, body| {
            if keep(id) {
                true
            } else {
                self.index.remove(body);
                false
            }
        });
        if n != self.published.len() {
            let present = |m: &Motion| self.published.contains_key(&m.id);
            self.active.retain(present);
            self.pending.retain(present);
            self.sleeping.retain(present);
        }
    }

    pub fn remove(&mut self, id: ItemId) -> Option<Body> {
        let body = self.published.remove(&id)?;
        self.index.remove(&body);
        self.active.retain(|m| m.id != id);
        self.pending.retain(|m| m.id != id);
        self.sleeping.retain(|m| m.id != id);
        Some(body)
    }

    /// Conservative wake on a changed support (a removed bridge, for example).
    /// The closed interval includes touching faces and the contact skin.
    pub fn wake_in(&mut self, changed: Aabb) -> usize {
        let min = Vec3::from_array(changed.min);
        let max = Vec3::from_array(changed.max);
        if !min.is_finite() || !max.is_finite() || min.cmpgt(max).any() {
            return 0;
        }
        let first = self.active.len();
        let mut i = 0;
        while i < self.sleeping.len() {
            let b = &self.published[&self.sleeping[i].id];
            let radius = b.half.length() + super::contact::SKIN;
            let nearest = b.center.clamp(min, max);
            if nearest.distance_squared(b.center) <= radius * radius {
                let mut m = self.sleeping.swap_remove(i);
                m.fall.wake();
                m.asleep = false;
                self.active.push(m);
            } else {
                i += 1;
            }
        }
        self.active.len() - first
    }

    // Admission and worker dispatch must use the same pose. The audio
    // anchor may be in the next cell when the collider has a local offset.
    fn covered(
        poses: &BTreeMap<ItemId, Body>,
        id: ItemId,
        region: Option<&crate::regions::Window>,
    ) -> bool {
        region.is_none_or(|w| poses[&id].covered_by(w))
    }

    fn admit(&mut self, focus: Vec3, region: Option<&crate::regions::Window>) {
        if self.pending.is_empty() {
            return;
        }
        let count = if self.prioritize {
            INITIAL_BATCH
        } else {
            MAP_BATCH
        };
        let center = region.map(|w| w.centers());
        let rank = self.prioritize || focus.distance_squared(self.focus) >= 64.;
        let outside = |m: &Motion| !Self::covered(&self.published, m.id, region);
        if rank {
            self.prioritize = false;
            self.focus = focus;
            // Keep the normal small map's original order. Give interaction-range
            // items priority on large maps, breaking equal distances by ID.
            if self.pending.len() > count {
                let ranked = self.pending.make_contiguous();

                ranked.sort_unstable_by(|a, b| {
                    let distance = |m: &Motion| m.fall.anchor.distance_squared(focus);
                    distance(a).total_cmp(&distance(b)).then(a.id.cmp(&b.id))
                });
            }
        }
        if rank || self.pending_region != center {
            self.pending_region = center;
            if region.is_some() {
                // Stable partition only on a change of window or ranking.
                // Otherwise inspecting the front suffices even for an idle map.
                self.pending.make_contiguous().sort_by_key(outside);
            }
        }
        let ready = self
            .pending
            .iter()
            .take(count)
            .take_while(|m| !outside(m))
            .count();
        self.active.extend(self.pending.drain(..ready));
    }

    /// Only changed poses are published. All reads and worker writes finish
    /// before the first callback. No Rayon dispatch for small or idle sets.
    pub fn step(
        &mut self,
        simulator: Option<&Simulator>,
        world: DropWorld<'_>,
        focus: Vec3,
        publish: impl FnMut(&Body),
    ) -> usize {
        self.step_in(simulator, world, focus, None, publish)
    }

    pub(crate) fn step_in(
        &mut self,
        simulator: Option<&Simulator>,
        world: DropWorld<'_>,
        focus: Vec3,
        region: Option<&crate::regions::Window>,
        mut publish: impl FnMut(&Body),
    ) -> usize {
        let flat = self.uses_plane(world);
        self.admit(focus, region);
        let n = self.active.len();
        if n == 0 {
            return 0;
        }
        let recovery = world.recovery_floor(self.spawn, region);
        let available = |m: &Motion| Self::covered(&self.published, m.id, region);
        let advance = |m: &mut Motion| {
            if available(m) {
                m.advance(world, flat);
                if let Some(floor) = recovery
                    && floor.return_if_lost(m.id, &mut m.fall, m.shape)
                {
                    m.asleep = false;
                }
            }
        };
        if let Some(sim) = simulator {
            sim.executor()
                .for_each_indexed(&mut self.active, PARALLEL_MIN, 16, |_, m| advance(m));
        } else {
            for m in &mut self.active {
                advance(m);
            }
        }
        let mut next = 0;
        let mut advanced = 0;
        for i in 0..n {
            let m = &self.active[i];
            if !Self::covered(&self.published, m.id, region) {
                self.active.swap(i, next);
                next += 1;
                continue;
            }
            advanced += 1;
            let mut body = m.fall.body(m.id, m.shape);
            if let Some(previous) = self.published.get_mut(&m.id) {
                body.appeared = previous.appeared;
                self.index.update(previous, &body);
                *previous = body;
                publish(previous);
            }
            if !m.asleep {
                self.active.swap(i, next);
                next += 1;
            }
        }
        self.sleeping.extend(self.active.drain(next..));
        self.advanced = self.advanced.wrapping_add(advanced as u64);
        advanced
    }
}

#[cfg(test)]
mod tests;

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MotionSave {
    active: Vec<Motion>,
    pending: VecDeque<Motion>,
    sleeping: Vec<Motion>,
    prioritize: bool,
    focus: Vec3,
}
impl Dynamics {
    pub(crate) fn freeze(&self) -> MotionSave {
        MotionSave {
            active: self.active.clone(),
            pending: self.pending.clone(),
            sleeping: self.sleeping.clone(),
            prioritize: self.prioritize,
            focus: self.focus,
        }
    }
    /// Run once at startup, before a fresh session can be stepped. A
    /// queued item must be checked too, even if it starts falling later.
    pub(crate) fn invalid_spawn(&self, world: DropWorld<'_>, complete_map: bool) -> bool {
        // Active items can slide off a real support and fall towards a
        // lower platform. Do not treat them as new authored spawns.
        self.pending.iter().any(|m| {
            m.fall.enclosed(m.shape, world)
                || (complete_map && !m.fall.has_landing_surface(m.shape, world))
        }) || self.active.iter().any(|m| m.fall.enclosed(m.shape, world))
    }

    fn uses_plane(&self, world: DropWorld<'_>) -> bool {
        self.flat && world.terrain.is_none()
    }

    /// Recheck geometry once per change of a group's loaded regions.
    /// No conclusions about support can be drawn from distant, unloaded cells.
    pub(crate) fn ready_in(&self, window: &crate::regions::Window, world: DropWorld<'_>) -> bool {
        let clear = |m: &Motion| !m.fall.enclosed(m.shape, world);
        let covered = |m: &Motion| Self::covered(&self.published, m.id, Some(window));
        // A solid enclosing the whole body is already conclusive in the
        // guard row. Absence of support is not. Pending map entries have
        // not yet been simulated and require an actual landing surface.
        self.pending
            .iter()
            .all(|m| clear(m) && (!covered(m) || m.fall.has_landing_surface(m.shape, world)))
            && self.active.iter().all(clear)
            && self.sleeping.iter().all(|m| {
                clear(m)
                    && (!covered(m)
                        || m.fall
                            .can_rest_with_floor(m.shape, world, self.uses_plane(world)))
            })
    }

    /// A complete map or a standalone floor is available. Streaming windows
    /// and old host snapshots are not subject to this additional test.
    pub(crate) fn supported_on_map(&self, world: DropWorld<'_>) -> bool {
        !self.invalid_spawn(world, true)
            && self.sleeping.iter().all(|m| {
                m.fall
                    .can_rest_with_floor(m.shape, world, self.uses_plane(world))
            })
    }

    pub(crate) fn resume(
        mut data: MotionSave,
        actor: &crate::inventory::actor::Actor,
        terrain: Option<&crate::terrain::HeightField>,
    ) -> Result<Self, crate::inventory::Reject> {
        use crate::inventory::Reject::InvalidData;
        let mut d = Self::standalone();
        // Inventory-only profiles can show Nearby records without simulating
        // physical objects. They cannot acquire motion records on restore.
        let physical = actor.rules().physical_ground();
        let expected = if physical {
            actor.state.ground_items().count()
        } else {
            0
        };
        if data.active.len() + data.pending.len() + data.sleeping.len() != expected {
            return Err(InvalidData);
        }
        if expected > 0 {
            let kind_for = actor.state.saved_ground_kinds();
            use super::fall::Phase;
            for (phase, motion) in data
                .active
                .iter_mut()
                .map(|m| (Phase::Active, m))
                .chain(data.pending.iter_mut().map(|m| (Phase::Pending, m)))
                .chain(data.sleeping.iter_mut().map(|m| (Phase::Sleeping, m)))
            {
                let kind = kind_for(motion.id).ok_or(InvalidData)?;
                let shape = actor
                    .rules()
                    .get(kind)
                    .and_then(|r| r.ground)
                    .ok_or(InvalidData)?
                    .shape()?;
                if motion.shape != shape || !motion.fall.valid_phase(shape, phase, motion.asleep) {
                    return Err(InvalidData);
                }
                // Validate the original record before recovering older v3 releases
                // that crossed the horizontal world limit.
                motion
                    .fall
                    .constrain_horizontal(shape, phase == Phase::Pending);
                let body = Self::prepare(motion.id, shape, motion.fall).map_err(|_| InvalidData)?;
                if d.published.insert(motion.id, body).is_some() {
                    return Err(InvalidData);
                }
                d.index.add(&body);
            }
        }
        if let Some(terrain) = terrain {
            data.sleeping.retain_mut(|m| {
                if !m.fall.parked_off_edge(m.shape, terrain) {
                    return true;
                }
                m.asleep = false;
                m.fall.wake();
                data.active.push(m.clone());
                false
            });
        }
        d.active = data.active;
        d.pending = data.pending;
        d.sleeping = data.sleeping;
        d.prioritize = data.prioritize;
        d.focus = data.focus;
        Ok(d)
    }
}
