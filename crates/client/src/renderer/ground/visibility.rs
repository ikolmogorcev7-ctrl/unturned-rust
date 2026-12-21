//! Coalescing applies only to the draw list. Every instance remains in the
//! inventory. The current interaction target reserves its place in a pile.
use super::{BTreeMap, DefinitionId, GroundItem, ItemId, Vec3};
use crate::renderer::culling::Frustum;
use glam::Mat4;
use native_engine::inventory::MAX_LOCAL_ITEMS;

pub(crate) const MAX_DISTANCE: f32 = 64.;
const CELL: f32 = 0.25;
const PER_CELL: u8 = 4;
/// 14 KiB of transforms, one upload at most per changed visibility set.
/// Also limit the product of triangle count and instance count for large models.
pub(super) const MAX_VISIBLE: usize = 512;
const MAX_VERTEX_WORK: u32 = 2 * 1024 * 1024;
pub(crate) type Instance = [f32; 7];

#[derive(Clone, Copy, Debug)]
pub(super) struct Range {
    pub first: u32,
    pub count: u32,
    pub half: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Draw {
    pub range: Range,
    pub start: u32,
    pub count: u32,
}

#[derive(Default)]
pub(super) struct Frame {
    #[cfg(test)]
    pub visits: usize,
    pub ranges: BTreeMap<DefinitionId, Range>,
    // Rebuild spatial buckets only if the drop list or focus changes.
    last: Vec<GroundItem>,
    drops: Vec<(GroundItem, Range)>,
    buckets: BTreeMap<[i32; 2], Vec<usize>>,
    feet: Vec3,
    target: Option<(ItemId, [f32; 3])>,
    candidates: Vec<(usize, f32)>,
    pub batches: Vec<Draw>,
    pub instances: Vec<Instance>,
    pub mask: Option<(Draw, [f32; 3])>,
}

impl Frame {
    pub fn set(
        &mut self,
        drops: &[GroundItem],
        feet: [f32; 3],
        selected: Option<(ItemId, [f32; 3])>,
    ) -> bool {
        self.feet = Vec3::from_array(feet);
        let previous = self.target.map(|t| t.0);
        self.target = selected;
        let target = selected.map(|t| t.0);
        let drops = &drops[..drops.len().min(MAX_LOCAL_ITEMS)];
        if previous == target && self.last == drops {
            return false;
        }
        self.last.clear();
        self.last.extend_from_slice(drops);
        self.drops.clear();
        self.buckets.clear();
        let mut cells = BTreeMap::<[i32; 3], u8>::new();
        // Insert the target first so the same placement is used for both
        // geometry and silhouette, even for thousands of coincident drops.
        for &drop in drops
            .iter()
            .filter(|d| Some(d.id) == target)
            .chain(drops.iter().filter(|d| Some(d.id) != target))
        {
            #[cfg(test)]
            {
                self.visits += 1;
            }
            let Some(&range) = self.ranges.get(&drop.kind) else {
                continue;
            };
            if !drop.rotation.is_normalized() || !drop.position.into_iter().all(f32::is_finite) {
                continue;
            }
            let cell = drop.position.map(|x| (x / CELL).floor() as i32);
            let count = cells.entry(cell).or_default();
            if *count < PER_CELL {
                if drops.len() >= 512 {
                    let [x, _, z] = drop.position.map(|x| (x / 32.).floor() as i32);
                    self.buckets
                        .entry([x, z])
                        .or_default()
                        .push(self.drops.len());
                }
                self.drops.push((drop, range));
                *count += 1;
            }
        }
        true
    }

    /// Only models retained after pile, frustum, distance and work limits.
    pub(super) fn drawn(&self) -> impl Iterator<Item = GroundItem> + '_ {
        self.candidates.iter().map(|&(i, _)| self.drops[i].0)
    }

    // Draws are grouped by material. Page admission instead prioritizes
    // the focused object and then the nearest visible objects.
    pub(super) fn page_order(&self) -> impl Iterator<Item = (u16, f32)> + '_ {
        self.candidates.iter().filter_map(|&(i, d)| {
            let (item, range) = self.drops[i];
            (range.first & crate::renderer::catalog::VIRTUAL != 0).then_some((item.kind, d))
        })
    }

    pub fn prepare(&mut self, vp: Mat4) {
        self.candidates.clear();
        self.batches.clear();
        self.instances.clear();
        self.mask = None;
        if self.drops.is_empty() {
            return;
        }
        let frustum = Frustum::new(vp);
        let focus = self.target.map(|t| t.0);
        let mut consider = |index: usize| {
            let (drop, mesh) = &self.drops[index];
            let p = Vec3::from_array(drop.position);
            let dist = self.feet.distance_squared(p);
            if dist > MAX_DISTANCE * MAX_DISTANCE {
                return;
            }
            // Enclose the same rotated box used by the mask and geometry.
            let half = glam::Mat3::from_quat(drop.rotation).abs() * mesh.half;
            let center = p + drop.rotation * Vec3::Y * mesh.half.y;
            if frustum.as_ref().is_some_and(|f| {
                !f.visible([(center - half).to_array(), (center + half).to_array()])
            }) {
                return;
            }
            self.candidates
                .push((index, if Some(drop.id) == focus { -1. } else { dist }));
        };
        if self.buckets.is_empty() || !self.feet.is_finite() {
            (0..self.drops.len()).for_each(consider);
        } else {
            // Include boundary contacts and a spare cell for floating-point rounding.
            let [x, _, z] = self.feet.to_array().map(|x| (x / 32.).floor() as i32);
            for u in x.saturating_sub(3)..=x.saturating_add(3) {
                for (_, indices) in self
                    .buckets
                    .range([u, z.saturating_sub(3)]..=[u, z.saturating_add(3)])
                {
                    indices.iter().copied().for_each(&mut consider);
                }
            }
        }
        let nearest = |a: &(usize, f32), b: &(usize, f32)| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0));
        if self.candidates.len() > MAX_VISIBLE {
            self.candidates.select_nth_unstable_by(MAX_VISIBLE, nearest);
            self.candidates.truncate(MAX_VISIBLE);
        }
        let drops = &self.drops;
        if self
            .candidates
            .iter()
            .map(|(i, _)| drops[*i].1.count)
            .sum::<u32>()
            > MAX_VERTEX_WORK
        {
            self.candidates.sort_unstable_by(nearest);
            let mut left = MAX_VERTEX_WORK;
            self.candidates.retain(|(i, _)| {
                let count = drops[*i].1.count;
                if count > left {
                    return false;
                }
                left -= count;
                true
            });
        }
        self.candidates
            .sort_unstable_by_key(|&(i, _)| (drops[i].0.kind, i));
        for &(i, _) in &self.candidates {
            let (drop, range) = drops[i];
            let start = self.instances.len() as u32;
            let [x, y, z] = drop.position;
            let [qx, qy, qz, qw] = drop.rotation.to_array();
            self.instances.push([x, y, z, qx, qy, qz, qw]);
            let draw = Draw {
                range,
                start,
                count: 1,
            };
            if let Some((id, color)) = self.target
                && drop.id == id
            {
                self.mask = Some((draw, color));
            }
            if let Some(batch) = self.batches.last_mut()
                && batch.range.first == range.first
            {
                batch.count += 1;
            } else {
                self.batches.push(draw);
            }
        }
    }
}
