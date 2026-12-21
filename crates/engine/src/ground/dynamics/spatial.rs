//! Centers and interaction pivots can be offset independently. With half extents
//! <= 4, every hit is at most 6 + sqrt(3)*4 m from the eye to the center.
//! A one-cell halo covers that bound even at corners and for rotated colliders.
use super::{Body, Dynamics, ItemId, Vec3};
use std::collections::{BTreeSet, HashMap};
type Cell = [i32; 3];
fn cell(p: Vec3) -> Cell {
    (p / 16.).floor().as_ivec3().to_array()
}
fn keys(b: &Body) -> [Cell; 2] {
    [cell(b.center), cell(b.pivot)]
}

#[derive(Default)]
pub(super) struct Index(HashMap<Cell, BTreeSet<ItemId>>);
impl Index {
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
        let [x, y, z] = cell(eye);
        let halo = |v: i32| v.saturating_sub(1)..=v.saturating_add(1);
        halo(x)
            .flat_map(move |i| halo(y).flat_map(move |j| halo(z).map(move |k| [i, j, k])))
            .filter_map(|key| self.index.0.get(&key).map(|ids| (key, ids)))
            .flat_map(move |(key, ids)| {
                ids.iter().filter_map(move |id| {
                    let b = self.get(*id)?;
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
