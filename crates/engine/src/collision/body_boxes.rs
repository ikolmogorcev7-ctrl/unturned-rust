use super::{Aabb, Node, NodeKind, build_bvh};
use crate::BODY_HALF_SIZE;

/// One immutable broad phase shared by every worker in a large batch.
/// The public obstacle vector can change (even in place) between ticks.
pub(crate) struct BodyBoxes<'a> {
    entries: Vec<(usize, &'a Aabb)>,
    nodes: Vec<Node>,
}

impl<'a> BodyBoxes<'a> {
    pub(crate) fn for_tick(boxes: &'a [Aabb], bodies: usize) -> Option<Self> {
        if bodies < 1024 || boxes.len() < 256 {
            return None;
        }
        let mut entries: Vec<_> = boxes.iter().enumerate().collect();
        let mut nodes = Vec::with_capacity(entries.len());
        build_bvh(&mut entries, &mut nodes, 0, |&(source, b)| {
            ([b.min, b.max], source)
        });
        Some(Self { entries, nodes })
    }

    /// Axis order is significant. Query again after each resolved movement.
    /// A node may straddle the body even if one of its children is ahead.
    /// Use the same subtractions as the narrow phase to avoid rounding gaps.
    pub(crate) fn visit(
        &self,
        position: [f32; 3],
        axis: usize,
        delta: f32,
        mut visit: impl FnMut(&Aabb),
    ) {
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
        self.traverse(0, &overlaps, &mut visit);
    }

    fn traverse(
        &self,
        node: usize,
        overlaps: &impl Fn(&Aabb) -> bool,
        visit: &mut impl FnMut(&Aabb),
    ) {
        let node = &self.nodes[node];
        if !overlaps(&node.bounds) {
            return;
        }
        match node.kind {
            NodeKind::Leaf { start, end } => {
                for &(_, obstacle) in &self.entries[start..end] {
                    visit(obstacle);
                }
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
        assert!(BodyBoxes::for_tick(&initial.obstacles[..255], 1024).is_none());
        assert!(BodyBoxes::for_tick(&initial.obstacles, 1023).is_none());
        assert!(BodyBoxes::for_tick(&initial.obstacles, 1024).is_some());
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
}
