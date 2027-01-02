//! Immutable bounding hierarchy. Leaves store source indices, never reordered draw ranges.
use super::Frustum;
use crate::scene::StaticObject;

type Bounds = [[f32; 3]; 2];

struct Node {
    bounds: Bounds,
    first: usize,
    end: usize,
    right: Option<usize>,
}

pub(crate) struct Tree {
    order: Vec<usize>,
    nodes: Vec<Node>,
}

impl Tree {
    pub(crate) fn build(objects: &[StaticObject]) -> Option<Self> {
        if objects.len() < 512 {
            return None;
        }
        let mut tree = Self {
            order: (0..objects.len()).collect(),
            nodes: Vec::new(),
        };
        tree.partition(objects, 0, objects.len());
        Some(tree)
    }
    fn partition(&mut self, objects: &[StaticObject], first: usize, end: usize) -> usize {
        let mut bounds = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
        for &i in &self.order[first..end] {
            for (axis, &low) in objects[i].bounds[0].iter().enumerate() {
                bounds[0][axis] = bounds[0][axis].min(low);
                bounds[1][axis] = bounds[1][axis].max(objects[i].bounds[1][axis]);
            }
        }
        let here = self.nodes.len();
        self.nodes.push(Node {
            bounds,
            first,
            end,
            right: None,
        });
        if end - first > 16 {
            let span = |a: usize| bounds[1][a] - bounds[0][a];
            let axis = (0..3).max_by(|&a, &b| span(a).total_cmp(&span(b))).unwrap();
            let middle = (first + end) / 2;
            let center = |i: usize| objects[i].bounds[0][axis] + objects[i].bounds[1][axis];
            self.order[first..end].select_nth_unstable_by(middle - first, |&a, &b| {
                center(a).total_cmp(&center(b)).then(a.cmp(&b))
            });
            self.partition(objects, first, middle);
            let right = self.partition(objects, middle, end);
            self.nodes[here].right = Some(right);
        }
        here
    }
    pub(super) fn classify(&self, objects: &[StaticObject], f: &Frustum, words: &mut [u64]) {
        words.fill(0);
        self.visit(0, objects, f, words);
    }
    fn visit(&self, node: usize, objects: &[StaticObject], f: &Frustum, words: &mut [u64]) {
        let n = &self.nodes[node];
        if !f.visible(n.bounds) {
            return;
        }
        // The negative corner is the lower bound for each plane. For a
        // straddling node retain the same conservative per-object test.
        let inside = f.planes.iter().all(|p| {
            let mut distance = p.equation[3];
            for i in 0..3 {
                distance += p.equation[i] * f64::from(n.bounds[usize::from(p.equation[i] < 0.)][i]);
            }
            distance >= 0.
        });
        if !inside && let Some(right) = n.right {
            self.visit(node + 1, objects, f, words);
            self.visit(right, objects, f, words);
            return;
        }
        for &i in &self.order[n.first..n.end] {
            if inside || f.visible(objects[i].bounds) {
                words[i / 64] |= 1 << (i % 64);
            }
        }
    }
}
