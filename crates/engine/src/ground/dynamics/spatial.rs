//! Centers and interaction pivots can be offset independently. With half extents
//! <= 4, every hit is at most 6 + sqrt(3)*4 m from the eye to the center.
//! A one-cell halo covers that bound even at corners and for rotated colliders.
use super::{Body, Dynamics, ItemId, Vec3};
use crate::RegionCoordinate;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::OnceLock,
};
type Cell = [i32; 3];
fn cell(p: Vec3) -> Cell {
    (p / 16.).floor().as_ivec3().to_array()
}
fn keys(b: &Body) -> [Cell; 2] {
    [cell(b.center), cell(b.pivot)]
}

#[derive(Default)]
pub(super) struct Index {
    fine: Fine,
    // Built on the first observation only. Do not copy the map or
    // rebuild the entire group interest set on each position update.
    regions: OnceLock<Regional>,
}
#[derive(Default)]
struct Fine(HashMap<Cell, BTreeSet<ItemId>>);
impl Fine {
    pub(super) fn add(&mut self, b: &Body) {
        let [a, z] = keys(b);
        self.0.entry(a).or_default().insert(b.id);
        if z != a {
            self.0.entry(z).or_default().insert(b.id);
        }
    }
    pub(super) fn remove(&mut self, b: &Body) {
        for key in keys(b) {
            if let Some(bucket) = self.0.get_mut(&key) {
                bucket.remove(&b.id);
                if bucket.is_empty() {
                    self.0.remove(&key);
                }
            }
        }
    }
    pub(super) fn update(&mut self, old: &Body, new: &Body) {
        if keys(old) != keys(new) {
            self.remove(old);
            self.add(new)
        }
    }
}

impl Dynamics {
    pub fn candidates(&self, eye: Vec3) -> impl Iterator<Item = &Body> {
        self.index.fine.candidates(&self.published, eye)
    }
    pub fn nearby(&self, eye: Vec3, clear: impl FnMut(Vec3, Vec3) -> bool) -> BTreeSet<ItemId> {
        self.index.fine.nearby(&self.published, eye, clear)
    }
}

/// Interaction index for already published positions. There is no fall
/// queue, ownership transition or simulation clock on the receiving side.
#[derive(Default)]
pub struct VisibleBodies {
    bodies: BTreeMap<ItemId, Body>,
    index: Fine,
}

impl VisibleBodies {
    pub fn get(&self, id: ItemId) -> Option<&Body> {
        self.bodies.get(&id)
    }
    pub fn values(&self) -> impl ExactSizeIterator<Item = &Body> {
        self.bodies.values()
    }
    pub fn candidates(&self, eye: Vec3) -> impl Iterator<Item = &Body> {
        self.index.candidates(&self.bodies, eye)
    }
    /// Query one small neighborhood using the same eye-to-pivot
    /// distance and eye-to-visual obstruction check as a local session.
    pub fn nearby(&self, eye: Vec3, clear: impl FnMut(Vec3, Vec3) -> bool) -> BTreeSet<ItemId> {
        self.index.nearby(&self.bodies, eye, clear)
    }
    pub fn remove(&mut self, id: ItemId) {
        if let Some(old) = self.bodies.remove(&id) {
            self.index.remove(&old);
        }
    }
    pub fn put(&mut self, body: Body) {
        if let Some(old) = self.bodies.insert(body.id, body) {
            self.index.update(&old, &body);
        } else {
            self.index.add(&body);
        }
    }
}

impl Fine {
    // All rays in this query have the same eye. The visual point, not
    // the anchor or the pivot, is the end of the obstruction test.
    fn nearby(
        &self,
        bodies: &BTreeMap<ItemId, Body>,
        eye: Vec3,
        mut clear: impl FnMut(Vec3, Vec3) -> bool,
    ) -> BTreeSet<ItemId> {
        let mut rays = HashMap::new();
        self.candidates(bodies, eye)
            .filter(|body| {
                body.nearby(eye, |from, to| {
                    *rays
                        .entry(to.to_array().map(f32::to_bits))
                        .or_insert_with(|| clear(from, to))
                })
            })
            .map(|b| b.id)
            .collect()
    }
    fn candidates<'a>(
        &'a self,
        bodies: &'a BTreeMap<ItemId, Body>,
        eye: Vec3,
    ) -> impl Iterator<Item = &'a Body> {
        let [x, y, z] = cell(eye);
        let halo = |v: i32| v.saturating_sub(1)..=v.saturating_add(1);
        halo(x)
            .flat_map(move |i| halo(y).flat_map(move |j| halo(z).map(move |k| [i, j, k])))
            .filter_map(|key| self.0.get(&key).map(|ids| (key, ids)))
            .flat_map(move |(key, ids)| {
                ids.iter().filter_map(move |id| {
                    let b = bodies.get(id)?;
                    let c = cell(b.center);
                    // If both buckets are visited only the center bucket emits the ID.
                    (key == c
                        || !halo(x).contains(&c[0])
                        || !halo(y).contains(&c[1])
                        || !halo(z).contains(&c[2]))
                    .then_some(b)
                })
            })
    }
}

#[derive(Default)]
struct Regional(BTreeMap<RegionCoordinate, BTreeSet<ItemId>>);

impl Regional {
    fn add(&mut self, body: &Body) {
        if let Some(key) = body.region() {
            self.0.entry(key).or_default().insert(body.id);
        }
    }
    fn remove(&mut self, body: &Body) {
        if let Some(key) = body.region()
            && let Some(bucket) = self.0.get_mut(&key)
        {
            bucket.remove(&body.id);
            if bucket.is_empty() {
                self.0.remove(&key);
            }
        }
    }
}

impl Index {
    pub(super) fn add(&mut self, body: &Body) {
        self.fine.add(body);
        if let Some(cells) = self.regions.get_mut() {
            cells.add(body);
        }
    }
    pub(super) fn remove(&mut self, body: &Body) {
        self.fine.remove(body);
        if let Some(cells) = self.regions.get_mut() {
            cells.remove(body);
        }
    }
    pub(super) fn update(&mut self, old: &Body, new: &Body) {
        self.fine.update(old, new);
        // F32 rounding at a region boundary need not coincide with a
        // change to a fine cell. A vertical fall never changes membership.
        if let Some(cells) = self.regions.get_mut()
            && (old.center.x != new.center.x || old.center.z != new.center.z)
            && old.region() != new.region()
        {
            cells.remove(old);
            cells.add(new);
        }
    }
}

impl Body {
    fn region(&self) -> Option<RegionCoordinate> {
        RegionCoordinate::checked(self.center.to_array())
    }
    pub(crate) fn published_center(&self) -> [f32; 3] {
        self.center.to_array()
    }
}

impl Dynamics {
    /// Local 3×3 square from the body's collider center, independent of
    /// the sound anchor and of other players' collision guard windows.
    pub(crate) fn visible_bodies(&self, cell: RegionCoordinate) -> impl Iterator<Item = &Body> {
        let map = self.index.regions.get_or_init(|| {
            let mut cells = Regional::default();
            for body in self.values() {
                cells.add(body);
            }
            cells
        });
        let band = |v: u8| v.saturating_sub(1)..=v.saturating_add(1).min(crate::WORLD_SIZE - 1);
        band(cell.x)
            .flat_map(move |x| band(cell.y).map(move |y| RegionCoordinate { x, y }))
            .filter_map(move |key| map.0.get(&key))
            .flatten()
            .map(move |id| self.get(*id).expect("only published bodies are indexed"))
    }
}
