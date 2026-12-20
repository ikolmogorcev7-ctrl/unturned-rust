//! Loose item physics. The inventory assigns stable IDs. Position and reach
//! exist from insertion, including during map admission. Contacts depend only
//! on static geometry, so disjoint falls can run independently.
use super::{Body, DropWorld, Fall, ItemId, Shape, Vec3};
use crate::{Aabb, Simulator, inventory::MAX_LOCAL_ITEMS};
use rayon::prelude::*;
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

struct Motion {
    id: ItemId,
    shape: Shape,
    fall: Fall,
    asleep: bool,
}

impl Motion {
    fn advance(&mut self, world: DropWorld<'_>) {
        self.asleep = self.fall.step(self.shape, world);
    }
}

#[derive(Default)]
pub struct Dynamics {
    // Canonical ID order for picking and publication is independent of task order.
    published: BTreeMap<ItemId, Body>,
    active: Vec<Motion>,
    pending: VecDeque<Motion>,
    sleeping: Vec<Motion>,
    prioritize: bool,
    focus: Vec3,
}

impl Dynamics {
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

    pub fn awake(&self) -> usize {
        self.active.len()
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
        self.published.insert(id, body);
        Ok(body)
    }

    /// Retire picked up or unloaded items from all phases, including sleepers.
    pub fn retain(&mut self, mut keep: impl FnMut(ItemId) -> bool) {
        let n = self.published.len();
        self.published.retain(|&id, _| keep(id));
        if n != self.published.len() {
            let present = |m: &Motion| self.published.contains_key(&m.id);
            self.active.retain(present);
            self.pending.retain(present);
            self.sleeping.retain(present);
        }
    }

    pub fn remove(&mut self, id: ItemId) -> Option<Body> {
        let body = self.published.remove(&id)?;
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

    fn admit(&mut self, focus: Vec3) {
        if self.pending.is_empty() {
            return;
        }
        let count = if self.prioritize {
            INITIAL_BATCH
        } else {
            MAP_BATCH
        };
        if self.prioritize || focus.distance_squared(self.focus) >= 64. {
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
        self.active
            .extend(self.pending.drain(..count.min(self.pending.len())));
    }

    /// Only changed poses are published. All reads and worker writes finish
    /// before the first callback. No Rayon dispatch for small or idle sets.
    pub fn step(
        &mut self,
        simulator: Option<&Simulator>,
        world: DropWorld<'_>,
        focus: Vec3,
        mut publish: impl FnMut(&Body),
    ) -> usize {
        self.admit(focus);
        let n = self.active.len();
        if n == 0 {
            return 0;
        }
        if let Some(sim) = simulator.filter(|s| n >= PARALLEL_MIN && s.workers() > 1) {
            let active = &mut self.active;
            sim.pool.install(|| {
                active
                    .par_iter_mut()
                    .with_min_len(16)
                    .for_each(|m| m.advance(world))
            });
        } else {
            for m in &mut self.active {
                m.advance(world);
            }
        }
        let mut next = 0;
        for i in 0..n {
            let m = &self.active[i];
            let body = m.fall.body(m.id, m.shape);
            if let Some(previous) = self.published.get_mut(&m.id) {
                *previous = body;
                publish(previous);
            }
            if !m.asleep {
                self.active.swap(i, next);
                next += 1;
            }
        }
        self.sleeping.extend(self.active.drain(next..));
        n
    }
}

#[cfg(test)]
mod tests;
