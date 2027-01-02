//! Model lifetimes own simulation. A camera reads a selection without advancing
//! it. No model data, texture I/O or device state belongs to this layer.
use crate::{
    item_billboards::{self as draw, Camera, Light, Order, Quad},
    item_particles::{
        self as particles, Billboard, Forces, Instance, LIMIT, ParticleBank, Source, View,
        Visibility,
    },
};
use glam::Mat4;

/// The simulation can continue while the window is minimized. Preserve
/// live emitters but skip the invisible interval instead of replaying it.
pub fn presentation_step(
    previous: &mut Option<f64>,
    now: f64,
    units_per_second: f64,
) -> Option<f64> {
    let elapsed = now - previous.unwrap_or(now);
    let seconds = elapsed / units_per_second;
    if !now.is_finite() || elapsed < 0. || !seconds.is_finite() || units_per_second <= 0. {
        return None;
    }
    *previous = Some(now);
    Some(if seconds > 1. { 0. } else { seconds })
}

pub const MAX_SOURCES: usize = 64;
/// Submit out[..count].chunks(item_billboards::MAX_QUADS), in order.
pub const MAX_OUTPUT: usize = MAX_SOURCES * LIMIT;

/// Fresh caller-issued token for one creation of one model. Keep it through
/// visibility changes. Never recycle it while any reference could survive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Key(pub u64);

#[derive(Clone, Copy, Debug)]
pub enum Step {
    Hold,
    Advance {
        seconds: f64,
        time_scale: f64,
        /// Supply the rotation product before scaling, even at zero scale.
        forces: Forces,
    },
}

/// Camera-specific selection. The caller resolves visibility, including
/// LOD ties. Depth is the signed axial group distance, increasing away.
#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub key: Key,
    pub world_from_node: Mat4,
    pub visibility: Visibility,
    pub depth: f32,
}

#[derive(Debug)]
pub enum Error {
    Duplicate(Key),
    Missing(Key),
    StaleFrame(Key),
    SnapshotStepped(Key),
    InvalidGroup(Key),
    TooManySources,
    Storage,
    Capacity {
        needed: usize,
    },
    Particle(Key, particles::Error),
    Geometry {
        key: Option<Key>,
        error: draw::Error,
    },
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "item emitters: {self:?}")
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;

struct Slot {
    key: Key,
    instance: Instance,
    frame: Option<u64>,
    snapshot: bool,
    // Stage a complete group before committing any caller-visible output.
    quads: [Quad; LIMIT],
}
const _: () = assert!(
    size_of::<Slot>() <= 3072 && MAX_SOURCES <= u64::BITS as usize && LIMIT <= draw::MAX_QUADS
);

pub struct Emitters {
    bank: Option<ParticleBank>,
    slots: Vec<Slot>,
}

impl Emitters {
    /// Replace the owner as a unit on a successful profile change.
    pub fn new(bank: Option<ParticleBank>) -> Self {
        Self {
            bank,
            slots: Vec::new(),
        }
    }

    pub fn bank(&self) -> Option<&ParticleBank> {
        self.bank.as_ref()
    }

    /// Retained slot payload, including scratch. Excludes bank and camera output.
    pub fn slot_bytes(&self) -> usize {
        self.slots.capacity() * size_of::<Slot>()
    }

    fn index(&self, key: Key) -> Result<usize> {
        self.slots
            .iter()
            .position(|s| s.key == key)
            .ok_or(Error::Missing(key))
    }

    pub fn get(&self, key: Key) -> Option<&Instance> {
        self.index(key).ok().map(|i| &self.slots[i].instance)
    }

    fn candidate(
        &self,
        key: Key,
        source: Source<'_>,
        seed: u64,
        forces: Forces,
    ) -> Result<Option<Slot>> {
        if self.get(key).is_some() {
            return Err(Error::Duplicate(key));
        }
        let Some(bank) = self.bank() else {
            return Ok(None);
        };
        let instance = bank
            .spawn(source, seed, forces)
            .map_err(|e| Error::Particle(key, e))?;
        Ok(instance.map(|instance| Slot {
            key,
            instance,
            frame: None,
            snapshot: source.view == View::Inventory,
            quads: [[draw::Vertex::default(); 4]; LIMIT],
        }))
    }

    /// False means there is no effect. Only true consumes a live key.
    pub fn attach(
        &mut self,
        key: Key,
        source: Source<'_>,
        seed: u64,
        forces: Forces,
    ) -> Result<bool> {
        let Some(slot) = self.candidate(key, source, seed, forces)? else {
            return Ok(false);
        };
        self.insert(slot)?;
        Ok(true)
    }

    /// Ground recipes carry the validated simulation rules and no bank borrow.
    pub fn attach_ground(
        &mut self,
        key: Key,
        recipe: particles::GroundRecipe,
        seed: u64,
        forces: Forces,
    ) -> Result<()> {
        if self.get(key).is_some() {
            return Err(Error::Duplicate(key));
        }
        let instance = recipe
            .spawn(seed, forces)
            .map_err(|e| Error::Particle(key, e))?;
        self.insert(Slot {
            key,
            instance,
            frame: None,
            snapshot: false,
            quads: [[draw::Vertex::default(); 4]; LIMIT],
        })
    }

    fn insert(&mut self, slot: Slot) -> Result<()> {
        if self.slots.len() == MAX_SOURCES {
            return Err(Error::TooManySources);
        }
        if self.slots.len() == self.slots.capacity() {
            // Acquire the candidate before touching any existing slot. Bound
            // actual capacity as well as requested capacity, including on growth.
            let count = (self.slots.len() * 2).clamp(1, MAX_SOURCES);
            let mut next = Vec::new();
            next.try_reserve_exact(count).map_err(|_| Error::Storage)?;
            if next.capacity() > count {
                return Err(Error::Storage);
            }
            next.append(&mut self.slots);
            self.slots = next;
        }
        self.slots.push(slot);
        Ok(())
    }

    /// Atomic replacement, even when full. On false the new model has no
    /// emitter and the previous one is gone. On error the old lifetime remains.
    pub fn replace(
        &mut self,
        old: Key,
        new: Key,
        source: Source<'_>,
        seed: u64,
        forces: Forces,
    ) -> Result<bool> {
        let i = self.index(old)?;
        if let Some(slot) = self.candidate(new, source, seed, forces)? {
            self.slots[i] = slot;
            Ok(true)
        } else {
            self.slots.swap_remove(i);
            Ok(false)
        }
    }

    pub fn remove(&mut self, key: Key) -> Result<()> {
        let i = self.index(key)?;
        self.slots.swap_remove(i);
        Ok(())
    }

    /// Drop the entire scene's state and scratch. Keep the immutable bank.
    pub fn clear(&mut self) {
        self.slots = Vec::new();
    }

    /// One decision per lifetime and simulation frame. Hold consumes the
    /// frame too. An invalid update can be retried with the same number.
    /// Temporary inventory models allow at most one interval before capture.
    pub fn step(&mut self, key: Key, frame: u64, step: Step) -> Result<()> {
        let i = self.index(key)?;
        let slot = &mut self.slots[i];
        if slot.frame.is_some_and(|last| last >= frame) {
            return Err(Error::StaleFrame(key));
        }
        if slot.snapshot && slot.frame.is_some() {
            return Err(Error::SnapshotStepped(key));
        }
        if let Step::Advance {
            seconds,
            time_scale,
            forces,
        } = step
        {
            slot.instance
                .advance(seconds, time_scale, forces)
                .map_err(|e| Error::Particle(key, e))?;
        }
        slot.frame = Some(frame);
        Ok(())
    }

    /// Gather a subset of live models. Caller owns the previous valid
    /// count and slice until success. Only scratch is changed by a camera.
    pub fn collect(
        &mut self,
        camera: &Camera,
        light: Light,
        groups: &[Group],
        out: &mut [Quad],
    ) -> Result<usize> {
        self.collect_world(camera, light, groups, &[], 0., out)
    }

    /// Insert the already projected third-person attachment as one atomic
    /// transparent group. At equal depth the opaque scene's item order wins.
    pub fn collect_world(
        &mut self,
        camera: &Camera,
        light: Light,
        groups: &[Group],
        held: &[Quad],
        held_depth: f32,
        out: &mut [Quad],
    ) -> Result<usize> {
        if !held_depth.is_finite() || held.len() > LIMIT {
            return Err(Error::Storage);
        }
        if groups.len() > MAX_SOURCES {
            return Err(Error::TooManySources);
        }
        #[derive(Default, Copy, Clone)]
        struct Prepared {
            ordinal: usize,
            index: usize,
            count: usize,
        }
        let mut seen = 0u64;
        let mut order = [Prepared::default(); MAX_SOURCES];
        let mut visible = 0;
        let mut total = 0;
        let mut live = [Billboard::default(); LIMIT];
        for (ordinal, group) in groups.iter().enumerate() {
            let key = group.key;
            let index = self.index(key)?;
            let bit = 1u64 << index;
            if seen & bit != 0 {
                return Err(Error::Duplicate(key));
            }
            seen |= bit;
            let pose = group.world_from_node;
            // GPU-061 gates by visibility first. Validate hidden poses too,
            // so a closed camera cannot mask a broken model input.
            if !group.depth.is_finite()
                || pose.row(3) != glam::Vec4::W
                || !pose.to_cols_array().iter().all(|v| v.abs() <= 1e12)
            {
                return Err(Error::InvalidGroup(key));
            }
            let slot = &mut self.slots[index];
            let n = slot
                .instance
                .collect(pose, group.visibility, &mut live)
                .map_err(|e| Error::Particle(key, e))?;
            if n == 0 {
                continue;
            }
            let count = draw::build(camera, light, Order::Submitted, &live[..n], &mut slot.quads)
                .map_err(|error| Error::Geometry {
                key: Some(key),
                error,
            })?;
            if count == 0 {
                continue;
            }
            order[visible] = Prepared {
                ordinal,
                index,
                count,
            };
            visible += 1;
            total += count;
        }
        total += held.len();
        if visible == 0 && held.is_empty() {
            // Preserve the builder's light validation for an empty selection.
            return draw::build(camera, light, Order::Submitted, &[], &mut [])
                .map_err(|error| Error::Geometry { key: None, error });
        }
        if total > out.len() {
            return Err(Error::Capacity { needed: total });
        }
        // No per-particle sorting. Numeric ties (+0 and -0 included) follow
        // caller order, independent of swap_remove and storage growth.
        let order = &mut order[..visible];
        order.sort_unstable_by(|a, b| {
            let da = groups[a.ordinal].depth;
            let db = groups[b.ordinal].depth;
            if da == db {
                a.ordinal.cmp(&b.ordinal)
            } else {
                db.total_cmp(&da)
            }
        });
        let mut written = 0;
        let mut pending = held;
        for &Prepared {
            ordinal,
            index: slot,
            count: n,
            ..
        } in order.iter()
        {
            if !pending.is_empty() && groups[ordinal].depth < held_depth {
                out[written..written + pending.len()].copy_from_slice(pending);
                written += pending.len();
                pending = &[];
            }
            out[written..written + n].copy_from_slice(&self.slots[slot].quads[..n]);
            written += n;
        }
        out[written..total].copy_from_slice(pending);
        Ok(total)
    }
}
