//! A generation owns both source order and the derived spatial index. Edits
//! invalidate the index before returning a mutable reference. A saved world
//! contains only the source array. Unchanged snapshots share both via Arc.
use super::{Aabb, Node, NodeKind, build_bvh};
use crate::{BODY_HALF_SIZE, POSITION_LIMITS, regions::Mask};
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, OnceLock};

const INDEX_MIN: usize = 16;

#[derive(Default, Debug)]
struct Generation {
    boxes: Vec<Aabb>,
    tree: OnceLock<Tree>,
}

impl Clone for Generation {
    fn clone(&self) -> Self {
        Self {
            boxes: self.boxes.clone(),
            ..Self::default()
        }
    }
}

#[derive(Default, Clone, Debug, serde::Deserialize)]
#[serde(from = "Vec<Aabb>")]
pub struct Obstacles(Arc<Generation>);

impl serde::Serialize for Obstacles {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.boxes.serialize(serializer)
    }
}

impl From<Vec<Aabb>> for Obstacles {
    fn from(boxes: Vec<Aabb>) -> Self {
        Self(Arc::new(Generation {
            boxes,
            ..Generation::default()
        }))
    }
}

impl FromIterator<Aabb> for Obstacles {
    fn from_iter<I: IntoIterator<Item = Aabb>>(iter: I) -> Self {
        Vec::from_iter(iter).into()
    }
}

#[cfg(test)]
thread_local! {
    static FULL_CHECKS:std::cell::Cell<usize>=const {std::cell::Cell::new(0)};
}
#[cfg(test)]
impl Obstacles {
    pub(crate) fn take_full_checks() -> usize {
        FULL_CHECKS.with(|n| n.replace(0))
    }
}

impl PartialEq for Obstacles {
    fn eq(&self, rhs: &Self) -> bool {
        if Arc::ptr_eq(&self.0, &rhs.0) {
            return true;
        }
        #[cfg(test)]
        FULL_CHECKS.with(|n| n.set(n.get() + 1));
        self.0.boxes == rhs.0.boxes
    }
}

impl Deref for Obstacles {
    type Target = Vec<Aabb>;
    fn deref(&self) -> &Self::Target {
        &self.0.boxes
    }
}

impl DerefMut for Obstacles {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let data = Arc::make_mut(&mut self.0);
        data.tree.take();
        &mut data.boxes
    }
}

impl<'a> IntoIterator for &'a Obstacles {
    type Item = &'a Aabb;
    type IntoIter = std::slice::Iter<'a, Aabb>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Slices are a scan reference and remain convenient for tiny fixtures.
/// The view borrows the same generation as its bounds, even after cloning.
pub trait BoxSource: Sync {
    fn view(&self) -> BoxView<'_>;
}

impl<T: BoxSource + ?Sized> BoxSource for &T {
    fn view(&self) -> BoxView<'_> {
        (**self).view()
    }
}
impl BoxSource for [Aabb] {
    fn view(&self) -> BoxView<'_> {
        BoxView {
            all: self,
            index: None,
            layers: None,
        }
    }
}
impl<const N: usize> BoxSource for [Aabb; N] {
    fn view(&self) -> BoxView<'_> {
        self.as_slice().view()
    }
}
impl BoxSource for Vec<Aabb> {
    fn view(&self) -> BoxView<'_> {
        self.as_slice().view()
    }
}
impl BoxSource for Obstacles {
    fn view(&self) -> BoxView<'_> {
        let index = (self.len() >= INDEX_MIN).then(|| self.0.tree.get_or_init(|| Tree::new(self)));
        BoxView {
            all: self,
            index,
            layers: None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct BoxView<'a> {
    all: &'a [Aabb],
    index: Option<&'a Tree>,
    layers: Option<(&'a [Mask], Mask)>,
}

fn invalid(b: &Aabb) -> bool {
    (0..3).any(|i| !b.min[i].is_finite() || !b.max[i].is_finite() || b.min[i] >= b.max[i])
}
fn outside(b: &Aabb) -> bool {
    (0..3).any(|i| b.min[i] < -POSITION_LIMITS[i] || b.max[i] > POSITION_LIMITS[i])
}

// A nearby capsule usually touches a handful of boxes. Keep the candidate
// IDs in the iterator itself. For a broad query, spill once and retain the
// complete list. This is a storage threshold, never a limit on contacts.
#[derive(Default)]
struct Candidates {
    inline: [usize; 16],
    count: usize,
    spill: Vec<usize>,
}
impl Candidates {
    fn push(&mut self, id: usize) {
        if let Some(slot) = self.inline.get_mut(self.count) {
            *slot = id;
        } else {
            if self.spill.is_empty() {
                self.spill.reserve(2 * self.inline.len());
                self.spill.extend_from_slice(&self.inline);
            }
            self.spill.push(id);
        }
        self.count += 1;
    }
    fn sort(&mut self) {
        if self.spill.is_empty() {
            self.inline[..self.count].sort_unstable();
        } else {
            self.spill.sort_unstable();
        }
    }
    fn at(&self, index: usize) -> usize {
        if self.spill.is_empty() {
            self.inline[index]
        } else {
            self.spill[index]
        }
    }
}

impl<'a> BoxView<'a> {
    pub(crate) fn filtered(mut self, layers: &'a [Mask], mask: Mask) -> Self {
        debug_assert_eq!(layers.len(), self.all.len());
        self.layers = Some((layers, mask));
        self
    }
    fn accepts(self, id: usize) -> bool {
        self.layers
            .is_none_or(|(layers, mask)| layers[id].intersects(mask))
    }

    /// Unfiltered source data. Query results always use its original ordinals.
    pub fn all(self) -> &'a [Aabb] {
        self.all
    }
    /// Conservative even for a filtered view. A masked box can only
    /// postpone recovery. Indexed maps need no per-tick scan of obstacles.
    pub(crate) fn minimum_y(self) -> f32 {
        if let Some(node) = self.index.and_then(|tree| tree.nodes.first()) {
            node.bounds.min[1]
        } else {
            self.all
                .iter()
                .map(|b| b.min[1])
                .fold(f32::INFINITY, f32::min)
        }
    }

    pub fn invalid(self) -> Option<usize> {
        self.index
            .map_or_else(|| self.all.iter().position(invalid), |tree| tree.invalid)
    }
    pub fn within_world(self) -> bool {
        self.index.map_or_else(
            || !self.all.iter().any(|b| invalid(b) || outside(b)),
            |tree| tree.valid_world,
        )
    }

    /// Closed bounds and original indices. Sorting only the candidates
    /// preserves contact reduction, material lookup and equal-distance ties.
    pub fn query(self, lo: [f64; 3], hi: [f64; 3]) -> impl Iterator<Item = (usize, &'a Aabb)> {
        let overlap = move |b: &Aabb| {
            (0..3).all(|i| f64::from(b.max[i]) >= lo[i] && f64::from(b.min[i]) <= hi[i])
        };
        let mut ids = Candidates::default();
        if let Some(tree) = self.index {
            tree.traverse(0, &overlap, &mut |id| {
                if self.accepts(id) && overlap(&self.all[id]) {
                    ids.push(id);
                }
            });
            ids.sort();
        }
        let count = if self.index.is_some() {
            ids.count
        } else {
            self.all.len()
        };
        (0..count).filter_map(move |i| {
            if self.index.is_some() {
                let id = ids.at(i);
                Some((id, &self.all[id]))
            } else {
                let b = &self.all[i];
                (self.accepts(i) && overlap(b)).then_some((i, b))
            }
        })
    }

    pub fn sweep(
        self,
        origin: [f64; 3],
        half: [f64; 3],
        delta: [f64; 3],
    ) -> impl Iterator<Item = (usize, &'a Aabb)> {
        self.query(
            std::array::from_fn(|i| (origin[i] + delta[i].min(0.) - half[i]).next_down()),
            std::array::from_fn(|i| (origin[i] + delta[i].max(0.) + half[i]).next_up()),
        )
    }

    #[inline(always)]
    pub(crate) fn resolve(
        self,
        position: [f32; 3],
        axis: usize,
        delta: f32,
        mut visit: impl FnMut(&Aabb),
    ) {
        let Some(tree) = self.index else {
            for (id, b) in self.all.iter().enumerate() {
                if self.accepts(id) {
                    visit(b);
                }
            }
            return;
        };
        let min = position.map(|x| x - BODY_HALF_SIZE);
        let max = position.map(|x| x + BODY_HALF_SIZE);
        let overlaps = |b: &Aabb| {
            (0..3).all(|i| {
                if i == axis {
                    b.min[i] - max[i] <= delta.max(0.) && b.max[i] - min[i] >= delta.min(0.)
                } else {
                    b.min[i] < max[i] && b.max[i] > min[i]
                }
            })
        };
        // Each candidate only narrows the allowed distance along this axis.
        tree.traverse(0, &overlaps, &mut |id| {
            if self.accepts(id) {
                visit(&self.all[id]);
            }
        });
    }
}

#[derive(Debug)]
struct Tree {
    entries: Vec<usize>,
    nodes: Vec<Node>,
    invalid: Option<usize>,
    valid_world: bool,
}
impl Tree {
    fn new(boxes: &[Aabb]) -> Self {
        let mut entries: Vec<usize> = (0..boxes.len()).collect();
        let mut nodes = Vec::with_capacity(entries.len());
        build_bvh(&mut entries, &mut nodes, 0, |&i| {
            ([boxes[i].min, boxes[i].max], i)
        });
        let invalid = boxes.iter().position(invalid);
        let valid_world = invalid.is_none() && !boxes.iter().any(outside);
        Self {
            entries,
            nodes,
            invalid,
            valid_world,
        }
    }

    fn traverse(
        &self,
        node: usize,
        overlaps: &impl Fn(&Aabb) -> bool,
        visit: &mut impl FnMut(usize),
    ) {
        let node = &self.nodes[node];
        if !overlaps(&node.bounds) {
            return;
        }
        match node.kind {
            NodeKind::Leaf { start, end } => {
                self.entries[start..end].iter().copied().for_each(visit)
            }
            NodeKind::Branch { left, right } => {
                self.traverse(left, overlaps, visit);
                self.traverse(right, overlaps, visit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_SPEED_COMPONENT, Simulator, World};

    #[test]
    fn indexed_batches_follow_the_serial_sweep_after_edits_and_reordering() {
        let mut initial = World::demo(7, 1024);
        for i in 0..256 {
            let x = (i % 16) as f32 * 2. - 16.;
            let z = (i / 16) as f32 * 2. - 16.;
            initial.obstacles.push(Aabb {
                min: [x, 0., z],
                max: [x + 1., 5., z + 1.],
            });
        }
        assert!(initial.obstacles.view().index.is_some());
        for (i, body) in initial.bodies.iter_mut().enumerate() {
            if i % 5 == 0 {
                let speed = if i % 2 == 0 {
                    MAX_SPEED_COMPONENT
                } else {
                    -MAX_SPEED_COMPONENT
                };
                body.velocity = [speed, -speed, speed];
            }
        }
        // Start on a slab boundary and sweep diagonally into its corner.
        initial.bodies[0].position = [-0.5, 1., 0.];
        initial.bodies[0].velocity = [40., 1., -40.];
        for workers in [1, 2, 4, 8] {
            let sim = Simulator::new(workers).unwrap();
            let mut world = initial.clone();
            for tick in 0..4 {
                if tick == 1 {
                    world.obstacles.reverse();
                }
                if tick == 2 {
                    world.obstacles[13] = Aabb {
                        min: [-30., 0., -30.],
                        max: [30., 1., 30.],
                    };
                }
                let mut reference = world.clone();
                Simulator::step_serial(&mut reference);
                sim.step(&mut world);
                assert_eq!(world.checksum(), reference.checksum());
                assert_eq!(world, reference);
            }
        }
    }

    fn grid() -> Obstacles {
        (0..4096)
            .map(|id| {
                let x = (id % 64) as f32 - 32.;
                let z = (id / 64) as f32 - 32.;
                Aabb {
                    min: [x, -2., z],
                    max: [x + 1., 0., z + 1.],
                }
            })
            .collect()
    }

    #[test]
    fn snapshot_reuses_the_tree_until_an_edit_and_serializes_only_source_order() {
        let mut world = World::demo(3, 0);
        world.obstacles = grid();
        let first = world.clone();
        let index = first.obstacles.view().index.unwrap();
        assert!(std::ptr::eq(index, world.obstacles.view().index.unwrap()));
        let json = world.to_json().unwrap();
        let encoded: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            encoded["obstacles"],
            serde_json::to_value(first.obstacles.as_slice()).unwrap()
        );
        assert_eq!(World::from_json(&json).unwrap(), world);
        world.obstacles[1].max[1] = 7.;
        assert!(!std::ptr::eq(index, world.obstacles.view().index.unwrap()));
        assert_ne!(world.checksum(), first.checksum());
        let search = |s: &Obstacles| {
            s.view()
                .query([-30.75, 7., -31.75], [-30.5, 7., -31.5])
                .count()
        };
        assert_eq!(search(&first.obstacles), 0);
        assert_eq!(search(&world.obstacles), 1);
        world.obstacles[1].max[1] = 0.;
        assert_eq!(search(&world.obstacles), 0);
        assert_eq!(first, world);
    }

    #[test]
    fn closed_bounds_dense_ties_and_metadata_indices_match_authoring_order() {
        use crate::motion_audio::ground::{GroundKind, ProbePolicies, probe_filtered};
        let mut obstacles = grid();
        let scene = crate::collision::StaticTriangleScene::new(vec![]).unwrap();
        let mut mask = vec![true; obstacles.len()];
        let at_origin = |o: &Obstacles| {
            o.view()
                .query([0.; 3], [0.; 3])
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        let ids = at_origin(&obstacles);
        assert_eq!(ids, [2015, 2016, 2079, 2080]);
        mask[ids[0]] = false;
        let probe = |s: &dyn BoxSource| {
            probe_filtered(
                [0., 0.0625, 0.],
                s,
                &scene,
                None,
                ProbePolicies {
                    boxes: &mask,
                    triangles: &[],
                    terrain: true,
                },
            )
        };
        assert_eq!(probe(&obstacles), probe(&obstacles.as_slice()));
        assert_eq!(
            probe(&obstacles).unwrap().unwrap().kind,
            GroundKind::Box { index: ids[1] }
        );
        obstacles[4095].min[0] = f32::NAN;
        assert!(probe(&obstacles).is_err());
        assert_eq!(probe(&obstacles), probe(&obstacles.as_slice()));
    }

    #[test]
    fn capsule_stairs_stance_ray_and_wall_match_scan_each_tick() {
        use crate::{Player, PlayerInput, PlayerStance, ground::DropWorld};
        use glam::Vec3;
        let mut obstacles = grid();
        for i in 1..5 {
            let x = i as f32;
            obstacles.push(Aabb {
                min: [x, 0., -1.],
                max: [x + 1., x * 0.15, 1.],
            });
        }
        obstacles.push(Aabb {
            min: [6., 0., -4.],
            max: [6.25, 4., 4.],
        });
        let mut a = Player::spawn([0.; 3]);
        let mut b = a.clone();
        for tick in 0..240 {
            let input = PlayerInput {
                wish_direction: [1., 0.1],
                jump: tick == 65,
                ..Default::default()
            };
            if tick == 125 || tick == 160 {
                let stance = if tick == 125 {
                    PlayerStance::Crouch
                } else {
                    PlayerStance::Stand
                };
                a.request_stance(stance);
                b.request_stance(stance);
            }
            if tick == 120 {
                obstacles.reverse();
            }
            a.step(input, &obstacles);
            b.step(input, obstacles.as_slice());
            assert_eq!(a, b, "tick {tick}");
            let cast = |boxes: &dyn BoxSource| {
                DropWorld {
                    boxes,
                    ..Default::default()
                }
                .first_surface(Vec3::from_array(a.position) + Vec3::Y, Vec3::X, 6.)
            };
            assert_eq!(cast(&obstacles), cast(&obstacles.as_slice()));
        }
    }
}
