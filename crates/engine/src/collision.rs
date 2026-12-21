//! Static, two-sided triangle collision for box and upright capsule controllers.
//!
//! The BVH is built once. Boxes use continuous separating-axis tests; capsules
//! use continuous advancement of segment/triangle distance. Triangle bounds
//! remain a broad phase and never replace the actual collision geometry.

use crate::{Aabb, POSITION_LIMITS};
use std::fmt;

mod body_boxes;
pub use body_boxes::{BoxSource, BoxView, Obstacles};
mod capsule;
pub use capsule::{
    Capsule, overlaps_capsule_aabb, sweep_capsule_aabb, sweep_capsule_triangle,
    sweep_capsule_triangle_with_policy,
};

pub const MAX_STATIC_TRIANGLES: usize = 100_000;
const LEAF_SIZE: usize = 4;

#[derive(Clone, Debug)]
pub struct StaticTriangleScene {
    triangles: Vec<Triangle>,
    nodes: Vec<Node>,
    skipped_degenerate: usize,
}

#[derive(Clone, Debug)]
struct Triangle {
    vertices: [[f32; 3]; 3],
    source: usize,
}

#[derive(Clone, Debug)]
struct Node {
    bounds: Aabb,
    kind: NodeKind,
}

#[derive(Clone, Debug)]
enum NodeKind {
    Leaf { start: usize, end: usize },
    Branch { left: usize, right: usize },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CollisionError(pub &'static str);

impl fmt::Display for CollisionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid collision geometry: {}", self.0)
    }
}

impl std::error::Error for CollisionError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepHit {
    /// Parametric time in [0,1] along the requested displacement.
    pub fraction: f64,
    /// Separating axis opposing the motion, normalized. Edge contacts can have
    /// a different normal from the triangle's own plane.
    pub normal: [f64; 3],
    /// Actual triangle plane normal, oriented against the requested motion.
    /// A vertical face's top edge can have an upward SAT contact axis without
    /// being a walkable surface; support queries must distinguish the two.
    pub surface_normal: [f64; 3],
    /// Stable index from the constructor's input, before BVH reordering.
    pub triangle_index: usize,
}

/// Per-source-triangle query policy, selected by a caller's immutable metadata.
/// Movement's ordinary sweep remains two-sided. A triangulated source box can
/// use TwoSided independently from an authored MeshCollider sharing the BVH.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrianglePolicy {
    Ignore,
    TwoSided,
    /// Reject an authored winding normal whose dot with travel is positive.
    /// Parallel faces still reach the native sweep. This gate alone does not
    /// establish Unity/PhysX edge or initial-overlap equivalence.
    FrontFaceOnly,
}

impl StaticTriangleScene {
    /// Geometry is already transformed to world metres by the importer. Zero
    /// area triangles are counted and skipped; non-finite/out-of-bounds vertices
    /// and an excessive input count reject the entire scene.
    pub fn new(vertices: Vec<[[f32; 3]; 3]>) -> Result<Self, CollisionError> {
        if vertices.len() > MAX_STATIC_TRIANGLES {
            return Err(CollisionError("triangle budget exceeded"));
        }
        let mut triangles = Vec::with_capacity(vertices.len());
        let mut skipped_degenerate = 0;
        for (source, vertices) in vertices.into_iter().enumerate() {
            if vertices.iter().any(|vertex| {
                (0..3).any(|axis| {
                    !vertex[axis].is_finite() || vertex[axis].abs() > POSITION_LIMITS[axis]
                })
            }) {
                return Err(CollisionError("vertex exceeds finite world bounds"));
            }
            let points = vertices.map(|vertex| vertex.map(f64::from));
            let normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
            if dot(normal, normal) == 0.0 {
                skipped_degenerate += 1;
            } else {
                triangles.push(Triangle { vertices, source });
            }
        }
        // A non-root leaf contains >=2 triangles after median splitting at 4;
        // a binary tree therefore needs fewer nodes than input triangles.
        let mut nodes = Vec::with_capacity(triangles.len());
        if !triangles.is_empty() {
            build_bvh(&mut triangles, &mut nodes, 0, |t| (t.vertices, t.source));
        }
        Ok(Self {
            triangles,
            nodes,
            skipped_degenerate,
        })
    }

    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// Constructor input count, including degenerate triangles skipped by BVH.
    /// Policies use this count because hits retain original input indices.
    pub fn source_triangle_count(&self) -> usize {
        self.triangles.len() + self.skipped_degenerate
    }

    pub fn skipped_degenerate_count(&self) -> usize {
        self.skipped_degenerate
    }

    pub fn bounds(&self) -> Option<&Aabb> {
        self.nodes.first().map(|node| &node.bounds)
    }

    /// Visit nearby candidates in deterministic BVH order. The caller tests
    /// individual faces against its actual shape, including grazing contact.
    pub(crate) fn visit_bounds(
        &self,
        lo: [f32; 3],
        hi: [f32; 3],
        mut visit: impl FnMut([[f32; 3]; 3]),
    ) {
        if self.nodes.is_empty() {
            return;
        }
        // Median splits of MAX_STATIC_TRIANGLES need fewer than 18 entries.
        let mut stack = [0_usize; 32];
        let mut len = 1;
        while len > 0 {
            len -= 1;
            let node = &self.nodes[stack[len]];
            if (0..3)
                .any(|axis| hi[axis] < node.bounds.min[axis] || lo[axis] > node.bounds.max[axis])
            {
                continue;
            }
            match node.kind {
                NodeKind::Leaf { start, end } => {
                    for triangle in &self.triangles[start..end] {
                        visit(triangle.vertices);
                    }
                }
                NodeKind::Branch { left, right } => {
                    stack[len] = right;
                    stack[len + 1] = left;
                    len += 2;
                }
            }
        }
    }

    /// Strict intersection for validating a spawn. Merely touching a triangle
    /// is permitted; a triangle passing through the box interior is rejected.
    /// Returns the smallest source index, independent of the BVH's traversal.
    pub fn first_overlap_box(&self, center: [f64; 3], half: [f64; 3]) -> Option<usize> {
        if self.nodes.is_empty()
            || center.iter().chain(&half).any(|v| !v.is_finite())
            || half.iter().any(|v| *v <= 0.0)
        {
            return None;
        }
        let mut stack = [0_usize; 64];
        let mut stack_len = 1;
        let mut first: Option<usize> = None;
        while stack_len > 0 {
            stack_len -= 1;
            let node = &self.nodes[stack[stack_len]];
            if (0..3).any(|axis| {
                center[axis] + half[axis] <= f64::from(node.bounds.min[axis])
                    || center[axis] - half[axis] >= f64::from(node.bounds.max[axis])
            }) {
                continue;
            }
            match node.kind {
                NodeKind::Leaf { start, end } => {
                    for triangle in &self.triangles[start..end] {
                        if overlaps_triangle(center, half, triangle) {
                            first =
                                Some(first.map_or(triangle.source, |old| old.min(triangle.source)));
                        }
                    }
                }
                NodeKind::Branch { left, right } => {
                    stack[stack_len] = right;
                    stack[stack_len + 1] = left;
                    stack_len += 2;
                }
            }
        }
        first
    }

    /// Earliest two-sided contact for a translating, axis-aligned box. Zero
    /// motion, invalid inputs, and a box initially intersecting a triangle do
    /// not produce a sweep hit: initial overlap needs separate spawn validation.
    /// No allocations, locks or triangle copies are performed during a query.
    pub fn sweep_box(
        &self,
        center: [f64; 3],
        half: [f64; 3],
        displacement: [f64; 3],
    ) -> Option<SweepHit> {
        if self.nodes.is_empty()
            || center
                .iter()
                .chain(&half)
                .chain(&displacement)
                .any(|v| !v.is_finite())
            || half.iter().any(|v| *v <= 0.0)
            || displacement == [0.0; 3]
        {
            return None;
        }
        let min: [f64; 3] = std::array::from_fn(|axis| {
            center[axis].min(center[axis] + displacement[axis]) - half[axis]
        });
        let max: [f64; 3] = std::array::from_fn(|axis| {
            center[axis].max(center[axis] + displacement[axis]) + half[axis]
        });
        // Median splits, a four-triangle leaf and <=100k triangles guarantee
        // depth < 17. This fixed stack is deliberately larger than that bound.
        let mut stack = [0_usize; 64];
        let mut stack_len = 1;
        let mut nearest: Option<SweepHit> = None;
        while stack_len > 0 {
            stack_len -= 1;
            let node = &self.nodes[stack[stack_len]];
            if (0..3).any(|axis| {
                max[axis] < f64::from(node.bounds.min[axis])
                    || min[axis] > f64::from(node.bounds.max[axis])
            }) {
                continue;
            }
            match node.kind {
                NodeKind::Leaf { start, end } => {
                    for triangle in &self.triangles[start..end] {
                        if let Some(hit) = sweep_triangle(center, half, displacement, triangle)
                            && nearest.is_none_or(|old| {
                                hit.fraction < old.fraction
                                    || (hit.fraction == old.fraction
                                        && (dot(hit.surface_normal, displacement)
                                            < dot(old.surface_normal, displacement)
                                            || (dot(hit.surface_normal, displacement)
                                                == dot(old.surface_normal, displacement)
                                                && hit.triangle_index < old.triangle_index)))
                            })
                        {
                            nearest = Some(hit);
                        }
                    }
                }
                NodeKind::Branch { left, right } => {
                    stack[stack_len] = right;
                    stack[stack_len + 1] = left;
                    stack_len += 2;
                }
            }
        }
        nearest
    }
}

fn build_bvh<T, const N: usize>(
    items: &mut [T],
    nodes: &mut Vec<Node>,
    start: usize,
    geometry: impl Fn(&T) -> ([[f32; 3]; N], usize) + Copy,
) -> usize {
    let mut bounds = Aabb {
        min: [f32::INFINITY; 3],
        max: [f32::NEG_INFINITY; 3],
    };
    for item in items.iter() {
        for vertex in geometry(item).0 {
            for (axis, coordinate) in vertex.into_iter().enumerate() {
                bounds.min[axis] = bounds.min[axis].min(coordinate);
                bounds.max[axis] = bounds.max[axis].max(coordinate);
            }
        }
    }
    let index = nodes.len();
    let mut axis = 0;
    for candidate in 1..3 {
        if bounds.max[candidate] - bounds.min[candidate] > bounds.max[axis] - bounds.min[axis] {
            axis = candidate;
        }
    }
    nodes.push(Node {
        bounds,
        kind: NodeKind::Leaf {
            start,
            end: start + items.len(),
        },
    });
    if items.len() > LEAF_SIZE {
        let centroid =
            |points: [[f32; 3]; N]| points.iter().map(|p| f64::from(p[axis])).sum::<f64>();
        items.sort_unstable_by(|a, b| {
            let (a, ai) = geometry(a);
            let (b, bi) = geometry(b);
            centroid(a).total_cmp(&centroid(b)).then(ai.cmp(&bi))
        });
        let middle = items.len() / 2;
        let (left, right) = items.split_at_mut(middle);
        let left = build_bvh(left, nodes, start, geometry);
        let right = build_bvh(right, nodes, start + middle, geometry);
        nodes[index].kind = NodeKind::Branch { left, right };
    }
    index
}

fn sweep_triangle(
    center: [f64; 3],
    half: [f64; 3],
    displacement: [f64; 3],
    triangle: &Triangle,
) -> Option<SweepHit> {
    let points = triangle.vertices.map(|point| point.map(f64::from));
    let axes = separating_axes(points);
    let mut entry = f64::NEG_INFINITY;
    let mut exit = f64::INFINITY;
    let mut normal = [0.0; 3];
    for axis in axes {
        let length_squared = dot(axis, axis);
        if length_squared == 0.0 {
            continue;
        }
        let projected = points.map(|point| dot(point, axis));
        let radius: f64 = (0..3).map(|i| half[i] * axis[i].abs()).sum();
        let low = projected.into_iter().fold(f64::INFINITY, f64::min) - radius;
        let high = projected.into_iter().fold(f64::NEG_INFINITY, f64::max) + radius;
        let origin = dot(center, axis);
        let velocity = dot(displacement, axis);
        if velocity == 0.0 {
            if origin < low || origin > high {
                return None;
            }
            continue;
        }
        let mut near = (low - origin) / velocity;
        let mut far = (high - origin) / velocity;
        if near > far {
            std::mem::swap(&mut near, &mut far);
        }
        if near > entry {
            entry = near;
            let scale = -velocity.signum() / length_squared.sqrt();
            normal = axis.map(|component| component * scale);
        }
        exit = exit.min(far);
        if entry > exit {
            return None;
        }
    }
    // At an existing contact, motion away gives exit=0 and is unrestricted.
    // Negative entry describes an existing overlap, rather than a new contact.
    if entry < 0.0 || entry > 1.0 || exit <= 0.0 {
        return None;
    }
    let plane = axes[3];
    let plane_length = dot(plane, plane).sqrt();
    let orientation = if dot(plane, displacement) > 0.0 {
        -1.0
    } else {
        1.0
    };
    Some(SweepHit {
        fraction: entry,
        normal,
        surface_normal: plane.map(|component| component / plane_length * orientation),
        triangle_index: triangle.source,
    })
}

fn separating_axes(points: [[f64; 3]; 3]) -> [[f64; 3]; 13] {
    let edges = [
        sub(points[1], points[0]),
        sub(points[2], points[1]),
        sub(points[0], points[2]),
    ];
    let box_axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut axes = [[0.0; 3]; 13];
    axes[..3].copy_from_slice(&box_axes);
    axes[3] = cross(edges[0], edges[1]);
    for (edge_index, edge) in edges.into_iter().enumerate() {
        for (axis_index, axis) in box_axes.into_iter().enumerate() {
            axes[4 + edge_index * 3 + axis_index] = cross(edge, axis);
        }
    }
    axes
}

fn overlaps_triangle(center: [f64; 3], half: [f64; 3], triangle: &Triangle) -> bool {
    let points = triangle.vertices.map(|point| point.map(f64::from));
    for axis in separating_axes(points) {
        if dot(axis, axis) == 0.0 {
            continue;
        }
        let projected = points.map(|point| dot(point, axis));
        let radius: f64 = (0..3).map(|i| half[i] * axis[i].abs()).sum();
        let low = projected.into_iter().fold(f64::INFINITY, f64::min);
        let high = projected.into_iter().fold(f64::NEG_INFINITY, f64::max);
        let origin = dot(center, axis);
        if origin + radius <= low || origin - radius >= high {
            return false;
        }
    }
    true
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| a[axis] - b[axis])
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(axis: usize, plane: f32, radius: f32) -> Vec<[[f32; 3]; 3]> {
        let others: Vec<_> = (0..3).filter(|other| *other != axis).collect();
        let point = |a, b| {
            let mut point = [0.0; 3];
            point[axis] = plane;
            point[others[0]] = a;
            point[others[1]] = b;
            point
        };
        vec![
            [
                point(-radius, -radius),
                point(-radius, radius),
                point(radius, radius),
            ],
            [
                point(-radius, -radius),
                point(radius, radius),
                point(radius, -radius),
            ],
        ]
    }

    #[test]
    fn two_sided_faces_catch_fast_sweeps_and_permit_retreat() {
        for axis in 0..3 {
            for plane in [-3000.125_f32, -0.003, 0.0, 3000.125] {
                // Y vertices must stay within the narrower vertical world.
                if axis == 1 && plane.abs() > POSITION_LIMITS[1] {
                    continue;
                }
                for sign in [-1.0, 1.0] {
                    for reversed in [false, true] {
                        let mut vertices = quad(axis, plane, 10.0);
                        if reversed {
                            for face in &mut vertices {
                                face.swap(0, 2);
                            }
                        }
                        let scene = StaticTriangleScene::new(vertices).unwrap();
                        let mut center = [0.0; 3];
                        center[axis] = f64::from(plane) - sign * 2.0;
                        let mut displacement = [0.0; 3];
                        displacement[axis] = sign * 10.0;
                        let hit = scene.sweep_box(center, [0.4; 3], displacement).unwrap();
                        assert!((hit.fraction - 0.16).abs() < 1e-10);
                        assert_eq!(hit.normal[axis], -sign);
                        center[axis] = f64::from(plane) - sign * 0.4;
                        displacement[axis] *= -1.0;
                        assert!(scene.sweep_box(center, [0.4; 3], displacement).is_none());
                    }
                }
            }
        }
    }

    #[test]
    fn triangle_bounds_are_not_substituted_for_actual_surface() {
        let scene =
            StaticTriangleScene::new(vec![[[0.0; 3], [4.0, 0.0, 0.0], [0.0, 0.0, 4.0]]]).unwrap();
        assert!(
            scene
                .sweep_box([3.5, 2.0, 3.5], [0.25, 0.5, 0.25], [0.0, -4.0, 0.0])
                .is_none()
        );
        let hit = scene
            .sweep_box([1.0, 2.0, 1.0], [0.25, 0.5, 0.25], [0.0, -4.0, 0.0])
            .unwrap();
        assert_eq!(hit.fraction, 0.375);
    }

    #[test]
    fn a_vertical_triangle_edge_is_not_a_walkable_face() {
        let scene = StaticTriangleScene::new(vec![
            [[0.0, 0.0, -2.0], [0.0, 1.2, 2.0], [0.0, 1.2, -2.0]],
            [[0.0, 0.0, -2.0], [0.0, 0.0, 2.0], [0.0, 1.2, 2.0]],
        ])
        .unwrap();
        let hit = scene
            .sweep_box([0.1, 3.0, 0.0], [0.4, 1.0, 0.4], [0.0, -3.0, 0.0])
            .unwrap();
        assert_eq!(hit.normal[1], 1.0);
        assert_eq!(hit.surface_normal[1], 0.0);
    }

    #[test]
    fn equal_time_floor_and_vertical_edge_prefer_the_real_support_face() {
        let mut triangles = vec![
            [[0.0, 0.0, -2.0], [0.0, 1.2, 2.0], [0.0, 1.2, -2.0]],
            [[0.0, 0.0, -2.0], [0.0, 0.0, 2.0], [0.0, 1.2, 2.0]],
        ];
        triangles.extend([
            [[0.0, 1.2, -2.0], [0.0, 1.2, 2.0], [2.0, 1.2, 2.0]],
            [[0.0, 1.2, -2.0], [2.0, 1.2, 2.0], [2.0, 1.2, -2.0]],
        ]);
        for reversed in [false, true] {
            let mut input = triangles.clone();
            if reversed {
                for triangle in &mut input {
                    triangle.swap(0, 2);
                }
            }
            let scene = StaticTriangleScene::new(input).unwrap();
            let hit = scene
                .sweep_box([0.1, 3.0, 0.0], [0.4, 1.0, 0.4], [0.0, -3.0, 0.0])
                .unwrap();
            assert!(hit.triangle_index >= 2);
            assert_eq!(hit.surface_normal[1], 1.0);
        }
    }

    #[test]
    fn slanted_wall_uses_continuous_edge_normal_axes() {
        let scene = StaticTriangleScene::new(vec![
            [
                [-10.0, -10.0, -10.0],
                [10.0, -10.0, 10.0],
                [10.0, 10.0, 10.0],
            ],
            [
                [-10.0, -10.0, -10.0],
                [10.0, 10.0, 10.0],
                [-10.0, 10.0, -10.0],
            ],
        ])
        .unwrap();
        for sign in [-1.0, 1.0] {
            let hit = scene
                .sweep_box(
                    [-sign * 3.0, 1.0, 0.0],
                    [0.4, 1.0, 0.4],
                    [sign * 10.0, 0.0, 0.0],
                )
                .unwrap();
            assert!((hit.fraction - 0.22).abs() < 1e-10);
            assert!((hit.normal[0] + sign / 2.0_f64.sqrt()).abs() < 1e-10);
        }
    }

    #[test]
    fn bvh_sweeps_match_brute_force_with_stable_triangle_indices() {
        let mut vertices = Vec::new();
        for x in -12..12 {
            for z in -12..12 {
                let [x, z] = [x as f32 * 3.0, z as f32 * 3.0];
                vertices.push([[x, 0.0, z], [x, 0.0, z + 2.0], [x + 2.0, 1.0, z + 2.0]]);
            }
        }
        let scene = StaticTriangleScene::new(vertices).unwrap();
        for i in 0..300 {
            let center = [
                (i % 31) as f64 * 2.3 - 35.0,
                3.0,
                (i % 29) as f64 * 2.5 - 35.0,
            ];
            let half = [0.4, 1.0, 0.4];
            let delta = [0.3, -5.0, -0.2];
            let reference = scene
                .triangles
                .iter()
                .filter_map(|tri| sweep_triangle(center, half, delta, tri))
                .min_by(|a, b| {
                    a.fraction
                        .total_cmp(&b.fraction)
                        .then_with(|| {
                            dot(a.surface_normal, delta).total_cmp(&dot(b.surface_normal, delta))
                        })
                        .then(a.triangle_index.cmp(&b.triangle_index))
                });
            assert_eq!(scene.sweep_box(center, half, delta), reference);
        }
    }

    #[test]
    fn spawn_overlap_distinguishes_strict_intersection_contact_and_empty_corner() {
        let scene =
            StaticTriangleScene::new(vec![[[0.0; 3], [4.0, 0.0, 0.0], [0.0, 0.0, 4.0]]]).unwrap();
        assert_eq!(scene.first_overlap_box([1.0, 0.0, 1.0], [0.4; 3]), Some(0));
        assert_eq!(scene.first_overlap_box([1.0, 0.4, 1.0], [0.4; 3]), None);
        assert_eq!(scene.first_overlap_box([1.0, -0.4, 1.0], [0.4; 3]), None);
        assert_eq!(scene.first_overlap_box([3.5, 0.0, 3.5], [0.25; 3]), None);
        assert_eq!(scene.first_overlap_box([f64::NAN; 3], [0.4; 3]), None);
    }

    #[test]
    fn invalid_and_degenerate_inputs_are_bounded_and_do_not_panic() {
        assert!(StaticTriangleScene::new(vec![[[f32::NAN; 3]; 3]]).is_err());
        assert!(StaticTriangleScene::new(vec![[[5000.0; 3]; 3]]).is_err());
        assert!(StaticTriangleScene::new(vec![[[0.0; 3]; 3]; MAX_STATIC_TRIANGLES + 1]).is_err());
        let scene = StaticTriangleScene::new(vec![[[0.0; 3]; 3]]).unwrap();
        assert_eq!(scene.triangle_count(), 0);
        assert_eq!(scene.skipped_degenerate_count(), 1);
        assert!(scene.sweep_box([0.0; 3], [0.4; 3], [1.0; 3]).is_none());
        let scene = StaticTriangleScene::new(quad(1, 0.0, 2.0)).unwrap();
        assert!(scene.sweep_box([0.0; 3], [0.4; 3], [f64::NAN; 3]).is_none());
        assert!(scene.sweep_box([0.0; 3], [0.0; 3], [1.0; 3]).is_none());
    }
}
