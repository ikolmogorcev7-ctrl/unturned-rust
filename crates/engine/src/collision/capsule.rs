//! Upright capsule queries against static convex primitives and triangle BVH.
//! The capsule is the radius-expanded vertical center segment. Continuous
//! queries advance along separating planes of the exact segment/shape distance;
//! they do not replace the rounded foot with a box or a sampled trajectory.
use super::{
    CollisionError, NodeKind, StaticTriangleScene, SweepHit, TrianglePolicy, cross, dot, sub,
};
use crate::Aabb;

const DISTANCE_EPSILON: f64 = 1e-9;
const MAX_ADVANCES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    feet: [f64; 3],
    height: f64,
    radius: f64,
}

impl Capsule {
    pub fn new(feet: [f64; 3], height: f64, radius: f64) -> Result<Self, CollisionError> {
        if feet.iter().any(|v| !v.is_finite() || v.abs() > 8192.0)
            || !height.is_finite()
            || !radius.is_finite()
            || radius < 0.000001
            || height < 2.0 * radius
            || height > 1024.0
        {
            return Err(CollisionError("invalid upright capsule"));
        }
        Ok(Self {
            feet,
            height,
            radius,
        })
    }
    pub fn feet(&self) -> [f64; 3] {
        self.feet
    }
    pub fn height(&self) -> f64 {
        self.height
    }
    pub fn radius(&self) -> f64 {
        self.radius
    }
    pub fn with_feet(self, feet: [f64; 3]) -> Result<Self, CollisionError> {
        Self::new(feet, self.height, self.radius)
    }
    pub fn overlaps_aabb(&self, obstacle: &Aabb) -> bool {
        overlaps_capsule_aabb(self, obstacle)
    }
    fn segment(&self, delta: [f64; 3], time: f64) -> [[f64; 3]; 2] {
        let feet = add(self.feet, scale(delta, time));
        [
            add(feet, [0.0, self.radius, 0.0]),
            add(feet, [0.0, self.height - self.radius, 0.0]),
        ]
    }
    /// Reject distant boxes once per sweep before the narrow phase. Keep
    /// authored order for coincident faces and include the solver tolerance.
    pub(crate) fn sweep_candidates<'a>(
        &self,
        boxes: &'a [Aabb],
        delta: [f64; 3],
    ) -> impl Iterator<Item = &'a Aabb> + use<'a> {
        let (min, max) = self.bounds(delta);
        boxes.iter().filter(move |b| {
            (0..3).all(|axis| {
                max[axis] + DISTANCE_EPSILON >= f64::from(b.min[axis])
                    && min[axis] - DISTANCE_EPSILON <= f64::from(b.max[axis])
            })
        })
    }

    fn bounds(&self, delta: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        // Compute feet directly rather than (feet+height/2)-height/2. Exact
        // native f32 floor heights must stay exact when converted to f64; a
        // cancellation error here would turn tangent travel into a false hit.
        let low = [-self.radius, 0.0, -self.radius];
        let high = [self.radius, self.height, self.radius];
        (
            std::array::from_fn(|i| self.feet[i].min(self.feet[i] + delta[i]) + low[i]),
            std::array::from_fn(|i| self.feet[i].max(self.feet[i] + delta[i]) + high[i]),
        )
    }
}

impl StaticTriangleScene {
    /// Strict overlap, with touching surfaces permitted. Returns the smallest
    /// original triangle index, independent of BVH ordering. No query allocation.
    pub fn first_overlap_capsule(&self, capsule: &Capsule) -> Option<usize> {
        let bounds = capsule.bounds([0.0; 3]);
        let segment = capsule.segment([0.0; 3], 0.0);
        let mut first: Option<usize> = None;
        self.visit_capsule_bounds(bounds, |triangle| {
            let points = triangle.vertices.map(|p| p.map(f64::from));
            let closest = segment_triangle(segment, points);
            if strictly_overlapping(closest, capsule.radius) {
                first = Some(first.map_or(triangle.source, |old| old.min(triangle.source)));
            }
        });
        first
    }

    /// Earliest two-sided contact. Initial strict overlaps are ignored, as for
    /// sweep_box; callers must validate spawning/resizing separately. An initial
    /// touch permits separating/tangent motion but stops inward motion at t=0.
    pub fn sweep_capsule(&self, capsule: &Capsule, delta: [f64; 3]) -> Option<SweepHit> {
        self.sweep_capsule_with_policy(capsule, delta, |_| TrianglePolicy::TwoSided)
    }

    /// Earliest accepted contact, with policy evaluated inside BVH traversal
    /// before a triangle can replace the nearest result. Filtering only a final
    /// nearest hit would hide farther valid surfaces behind ignored candidates.
    /// The callback receives the original input index, including any gaps left
    /// by skipped degenerate triangles. It is not called for degenerate records.
    /// Return a stable policy for each index; BVH visit order is not a source
    /// priority and must not affect eligibility.
    /// No allocations or new BVHs are needed for a query.
    pub fn sweep_capsule_with_policy(
        &self,
        capsule: &Capsule,
        delta: [f64; 3],
        mut policy: impl FnMut(usize) -> TrianglePolicy,
    ) -> Option<SweepHit> {
        if !valid_motion(delta) {
            return None;
        }
        let (min, max) = capsule.bounds([0.0; 3]);
        let mut nearest = None;
        self.visit_capsule_bounds(capsule.bounds(delta), |triangle| {
            let policy = policy(triangle.source);
            if policy == TrianglePolicy::Ignore {
                return;
            }
            let points = triangle.vertices.map(|p| p.map(f64::from));
            // Use authored winding before oriented_face turns the normal
            // against travel. Box-derived triangles can opt out of this gate.
            let front_face = if policy == TrianglePolicy::FrontFaceOnly {
                let face = cross(sub(points[1], points[0]), sub(points[2], points[0]));
                if dot(face, delta) > 0.0 {
                    return;
                }
                Some(face)
            } else {
                None
            };
            // A stationary axis with touching/disjoint projection proves that
            // this convex primitive cannot enter the capsule's interior during
            // the entire translation. No tolerance or closing-speed guess is
            // involved. Inward endpoint contact remains valid on moving axes.
            if (0..3).any(|axis| {
                delta[axis] == 0.0
                    && (points.iter().all(|p| min[axis] >= p[axis])
                        || points.iter().all(|p| max[axis] <= p[axis]))
            }) {
                return;
            }
            if let Some(contact) = conservative_sweep(capsule.radius, delta, |time| {
                segment_triangle(capsule.segment(delta, time), points)
            }) {
                let hit = SweepHit {
                    fraction: contact.time,
                    normal: contact.normal,
                    surface_normal: oriented_face(
                        front_face.unwrap_or_else(|| {
                            cross(sub(points[1], points[0]), sub(points[2], points[0]))
                        }),
                        delta,
                    ),
                    triangle_index: triangle.source,
                };
                if nearest.is_none_or(|old| earlier(hit, old, delta)) {
                    nearest = Some(hit);
                }
            }
        });
        nearest
    }

    fn visit_capsule_bounds(
        &self,
        (min, max): ([f64; 3], [f64; 3]),
        mut visit: impl FnMut(&super::Triangle),
    ) {
        if self.nodes.is_empty() {
            return;
        }
        // Same balanced <=100k triangle tree as sweep_box: depth <17, so this
        // stack has ample room and never grows with the number of visited leaves.
        let mut stack = [0_usize; 64];
        let mut len = 1;
        while len > 0 {
            len -= 1;
            let node = &self.nodes[stack[len]];
            if (0..3).any(|i| {
                max[i] < f64::from(node.bounds.min[i]) || min[i] > f64::from(node.bounds.max[i])
            }) {
                continue;
            }
            match node.kind {
                NodeKind::Leaf { start, end } => {
                    for triangle in &self.triangles[start..end] {
                        visit(triangle);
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
}

/// AABB primitive contact uses usize::MAX as its non-triangle source index.
/// `normal` is the radial capsule contact normal, while `surface_normal` is an
/// actual box face; support and contact sliding must not conflate them.
pub fn sweep_capsule_aabb(capsule: &Capsule, obstacle: &Aabb, delta: [f64; 3]) -> Option<SweepHit> {
    if !valid_box(obstacle) || !valid_motion(delta) {
        return None;
    }
    let (min, max) = capsule.bounds([0.0; 3]);
    if (0..3).any(|axis| {
        delta[axis] == 0.0
            && (min[axis] >= f64::from(obstacle.max[axis])
                || max[axis] <= f64::from(obstacle.min[axis]))
    }) {
        return None;
    }
    let contact = conservative_sweep(capsule.radius, delta, |time| {
        segment_box(capsule.segment(delta, time), obstacle)
    })?;
    Some(SweepHit {
        fraction: contact.time,
        normal: contact.normal,
        surface_normal: box_face(contact.pair.shape, obstacle, delta),
        triangle_index: usize::MAX,
    })
}

pub fn overlaps_capsule_aabb(capsule: &Capsule, obstacle: &Aabb) -> bool {
    valid_box(obstacle)
        && strictly_overlapping(
            segment_box(capsule.segment([0.0; 3], 0.0), obstacle),
            capsule.radius,
        )
}

/// Continuous capsule contact with one finite, two-sided triangle, without
/// constructing a scene or allocating query memory. The source index is
/// usize::MAX because this primitive does not own an indexed triangle array.
pub fn sweep_capsule_triangle(
    capsule: &Capsule,
    triangle: &[[f32; 3]; 3],
    delta: [f64; 3],
) -> Option<SweepHit> {
    sweep_capsule_triangle_with_policy(capsule, triangle, delta, TrianglePolicy::TwoSided)
}

/// Single-triangle variant with the same explicit policy as the BVH query.
/// FrontFaceOnly uses the raw winding normal; returned surface normals retain
/// the existing convention of facing against travel.
pub fn sweep_capsule_triangle_with_policy(
    capsule: &Capsule,
    triangle: &[[f32; 3]; 3],
    delta: [f64; 3],
    policy: TrianglePolicy,
) -> Option<SweepHit> {
    if policy == TrianglePolicy::Ignore
        || !valid_motion(delta)
        || triangle.iter().flatten().any(|v| !v.is_finite())
    {
        return None;
    }
    let points = triangle.map(|p| p.map(f64::from));
    let face = cross(sub(points[1], points[0]), sub(points[2], points[0]));
    if dot(face, face) == 0.0 || (policy == TrianglePolicy::FrontFaceOnly && dot(face, delta) > 0.0)
    {
        return None;
    }
    let (min, max) = capsule.bounds([0.0; 3]);
    if (0..3).any(|axis| {
        delta[axis] == 0.0
            && (points.iter().all(|p| min[axis] >= p[axis])
                || points.iter().all(|p| max[axis] <= p[axis]))
    }) {
        return None;
    }
    let contact = conservative_sweep(capsule.radius, delta, |time| {
        segment_triangle(capsule.segment(delta, time), points)
    })?;
    Some(SweepHit {
        fraction: contact.time,
        normal: contact.normal,
        surface_normal: oriented_face(face, delta),
        triangle_index: usize::MAX,
    })
}

#[derive(Clone, Copy)]
struct Closest {
    segment: [f64; 3],
    shape: [f64; 3],
}
impl Closest {
    fn squared(self) -> f64 {
        let d = sub(self.segment, self.shape);
        dot(d, d)
    }
}
struct Contact {
    time: f64,
    normal: [f64; 3],
    pair: Closest,
}

/// Distance to a convex set is convex under translation. Its closest-point
/// normal gives a separating plane: gap / closing_speed cannot advance past
/// first contact. The normal is recomputed at every step. Iteration exhaustion
/// returns the last separated pose conservatively rather than tunnelling.
fn conservative_sweep(
    radius: f64,
    delta: [f64; 3],
    distance: impl Fn(f64) -> Closest,
) -> Option<Contact> {
    let mut time = 0.0;
    let mut previous: Option<Contact> = None;
    for iteration in 0..MAX_ADVANCES {
        let pair = distance(time);
        let squared = pair.squared();
        let length = squared.sqrt();
        if iteration == 0 && length < radius - DISTANCE_EPSILON {
            return None;
        }
        if length < radius - DISTANCE_EPSILON {
            return previous;
        }
        let normal = scale(sub(pair.segment, pair.shape), 1.0 / length);
        let closing = -dot(normal, delta);
        // Tangent/separating initial contacts cannot later approach this same
        // convex primitive. A sub-picometre approach is below query tolerance.
        if closing <= 1e-12 {
            return None;
        }
        let contact = Contact { time, normal, pair };
        let gap = length - radius;
        if gap <= DISTANCE_EPSILON {
            return Some(contact);
        }
        let next = time + gap / closing;
        if next > 1.0 {
            return None;
        }
        if next <= time {
            return Some(contact);
        }
        previous = Some(contact);
        time = next;
    }
    previous
}

fn strictly_overlapping(closest: Closest, radius: f64) -> bool {
    let interior = (radius - DISTANCE_EPSILON).max(0.0);
    closest.squared() < interior * interior
}
fn valid_motion(delta: [f64; 3]) -> bool {
    delta.iter().all(|v| v.is_finite()) && dot(delta, delta).is_finite() && dot(delta, delta) > 0.0
}
fn valid_box(obstacle: &Aabb) -> bool {
    obstacle
        .min
        .iter()
        .zip(&obstacle.max)
        .all(|(&a, &b)| a.is_finite() && b.is_finite() && a <= b)
}
fn earlier(a: SweepHit, b: SweepHit, delta: [f64; 3]) -> bool {
    a.fraction < b.fraction
        || (a.fraction == b.fraction
            && (dot(a.surface_normal, delta) < dot(b.surface_normal, delta)
                || (dot(a.surface_normal, delta) == dot(b.surface_normal, delta)
                    && a.triangle_index < b.triangle_index)))
}
fn oriented_face(normal: [f64; 3], delta: [f64; 3]) -> [f64; 3] {
    let sign = if dot(normal, delta) > 0.0 { -1.0 } else { 1.0 };
    scale(normal, sign / dot(normal, normal).sqrt())
}
fn box_face(point: [f64; 3], obstacle: &Aabb, delta: [f64; 3]) -> [f64; 3] {
    let mut best = [0.0; 3];
    let mut opposition = f64::INFINITY;
    for i in 0..3 {
        for (bound, sign) in [(obstacle.min[i], -1.0), (obstacle.max[i], 1.0)] {
            if point[i] == f64::from(bound) {
                let mut n = [0.0; 3];
                n[i] = sign;
                let d = dot(n, delta);
                if d < opposition {
                    opposition = d;
                    best = n;
                }
            }
        }
    }
    best
}

fn segment_box([a, b]: [[f64; 3]; 2], obstacle: &Aabb) -> Closest {
    // Both endpoints have the same X/Z. Their Y interval either overlaps the
    // box, or its nearest endpoint is above/below the nearest horizontal face.
    let low = f64::from(obstacle.min[1]);
    let high = f64::from(obstacle.max[1]);
    let y = if a[1] > high {
        a[1]
    } else if b[1] < low {
        b[1]
    } else {
        ((a[1] + b[1]) * 0.5).clamp(low.max(a[1]), high.min(b[1]))
    };
    let segment = [a[0], y, a[2]];
    Closest {
        segment,
        shape: std::array::from_fn(|i| {
            segment[i].clamp(f64::from(obstacle.min[i]), f64::from(obstacle.max[i]))
        }),
    }
}

fn segment_triangle(segment: [[f64; 3]; 2], triangle: [[f64; 3]; 3]) -> Closest {
    let [a, b, c] = triangle;
    let n = cross(sub(b, a), sub(c, a));
    let direction = sub(segment[1], segment[0]);
    let denom = dot(n, direction);
    if denom != 0.0 {
        let time = dot(n, sub(a, segment[0])) / denom;
        if (0.0..=1.0).contains(&time) {
            let point = add(segment[0], scale(direction, time));
            if inside_triangle(point, triangle, n) {
                return Closest {
                    segment: point,
                    shape: point,
                };
            }
        }
    }
    let mut best = Closest {
        segment: segment[0],
        shape: point_triangle(segment[0], triangle, n),
    };
    let second = Closest {
        segment: segment[1],
        shape: point_triangle(segment[1], triangle, n),
    };
    if second.squared() < best.squared() {
        best = second;
    }
    for edge in [[a, b], [b, c], [c, a]] {
        let pair = segment_segment(segment, edge);
        if pair.squared() < best.squared() {
            best = pair;
        }
    }
    best
}

fn point_triangle(point: [f64; 3], triangle: [[f64; 3]; 3], normal: [f64; 3]) -> [f64; 3] {
    let projected = sub(
        point,
        scale(
            normal,
            dot(normal, sub(point, triangle[0])) / dot(normal, normal),
        ),
    );
    if projected.iter().all(|v| v.is_finite()) && inside_triangle(projected, triangle, normal) {
        return projected;
    }
    let [a, b, c] = triangle;
    let mut best = a;
    let mut distance = f64::INFINITY;
    for edge in [[a, b], [b, c], [c, a]] {
        let candidate = point_segment(point, edge);
        let d = sub(point, candidate);
        let squared = dot(d, d);
        if squared < distance {
            best = candidate;
            distance = squared;
        }
    }
    best
}
fn inside_triangle(point: [f64; 3], triangle: [[f64; 3]; 3], normal: [f64; 3]) -> bool {
    let [a, b, c] = triangle;
    [[a, b], [b, c], [c, a]]
        .into_iter()
        .all(|[p, q]| dot(normal, cross(sub(q, p), sub(point, p))) >= 0.0)
}
fn point_segment(point: [f64; 3], [a, b]: [[f64; 3]; 2]) -> [f64; 3] {
    let d = sub(b, a);
    let length = dot(d, d);
    if length == 0.0 {
        a
    } else {
        add(
            a,
            scale(d, (dot(sub(point, a), d) / length).clamp(0.0, 1.0)),
        )
    }
}
fn segment_segment([p, q]: [[f64; 3]; 2], [a, b]: [[f64; 3]; 2]) -> Closest {
    let u = sub(q, p);
    let v = sub(b, a);
    let r = sub(p, a);
    let uu = dot(u, u);
    let vv = dot(v, v);
    let uv = dot(u, v);
    let ur = dot(u, r);
    let vr = dot(v, r);
    if uu == 0.0 {
        return Closest {
            segment: p,
            shape: point_segment(p, [a, b]),
        };
    }
    if vv == 0.0 {
        return Closest {
            segment: point_segment(a, [p, q]),
            shape: a,
        };
    }
    let denominator = uu * vv - uv * uv;
    let mut s = if denominator > 0.0 {
        ((uv * vr - ur * vv) / denominator).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut t = (uv * s + vr) / vv;
    if t < 0.0 {
        t = 0.0;
        s = (-ur / uu).clamp(0.0, 1.0);
    } else if t > 1.0 {
        t = 1.0;
        s = ((uv - ur) / uu).clamp(0.0, 1.0);
    }
    Closest {
        segment: add(p, scale(u, s)),
        shape: add(a, scale(v, t)),
    }
}
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}
fn scale(a: [f64; 3], factor: f64) -> [f64; 3] {
    a.map(|v| v * factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn individual_triangle_primitive_matches_scene_and_rejects_malformed_geometry() {
        let triangle = [[-2.0, 0.0, -2.0], [0.0, 0.0, 2.0], [2.0, 0.0, -2.0]];
        let scene = StaticTriangleScene::new(vec![triangle]).unwrap();
        let capsule = Capsule::new([0.0, 2.0, 0.0], 2.0, 0.4).unwrap();
        for delta in [[0.0, -4.0, 0.0], [0.3, -4.0, 0.2], [0.0, 1.0, 0.0]] {
            let a = sweep_capsule_triangle(&capsule, &triangle, delta);
            let b = scene.sweep_capsule(&capsule, delta);
            assert_eq!(
                a.map(|h| (h.fraction, h.normal, h.surface_normal)),
                b.map(|h| (h.fraction, h.normal, h.surface_normal))
            );
        }
        assert!(sweep_capsule_triangle(&capsule, &[[0.0; 3]; 3], [0.0, -4.0, 0.0]).is_none());
        let mut bad = triangle;
        bad[0][0] = f32::NAN;
        assert!(sweep_capsule_triangle(&capsule, &bad, [0.0, -4.0, 0.0]).is_none());
    }

    fn capsule(feet: [f64; 3]) -> Capsule {
        Capsule::new(feet, 2.0, 0.4).unwrap()
    }
    fn plane(axis: usize, level: f32) -> Vec<[[f32; 3]; 3]> {
        let others: Vec<_> = (0..3).filter(|i| *i != axis).collect();
        let p = |a, b| {
            let mut p = [0.0; 3];
            p[axis] = level;
            p[others[0]] = a;
            p[others[1]] = b;
            p
        };
        vec![
            [p(-20.0, -20.0), p(20.0, -20.0), p(20.0, 20.0)],
            [p(-20.0, -20.0), p(20.0, 20.0), p(-20.0, 20.0)],
        ]
    }
    fn assert_close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 2e-8, "{actual} vs {expected}");
    }
    #[test]
    fn candidate_filter_keeps_every_sweep_hit_in_input_order() {
        let obstacles: Vec<_> = (-8..=8)
            .flat_map(|x| {
                (-8..=8).map(move |z| Aabb {
                    min: [x as f32, -0.5, z as f32],
                    max: [x as f32 + 0.5, 1.5, z as f32 + 0.5],
                })
            })
            .collect();
        for feet in [[0.75, 0., 0.25], [0.7500000005, 0., 0.25], [1., 3., -2.]] {
            let c = Capsule::new(feet, 1.8, 0.25).unwrap();
            for delta in [
                [-0.1, 0., 0.],
                [3., -4., -5.],
                [0., -3., 0.],
                [-20., 0., 4.],
                [0.; 3],
            ] {
                let hits = |b: &Aabb| {
                    sweep_capsule_aabb(&c, b, delta).map(|h| (b.min, h.fraction, h.normal))
                };
                let expected: Vec<_> = obstacles.iter().filter_map(hits).collect();
                let actual: Vec<_> = c
                    .sweep_candidates(&obstacles, delta)
                    .filter_map(hits)
                    .collect();
                assert_eq!(actual, expected);
            }
        }
    }

    fn box_mesh(bounds: &Aabb) -> Vec<[[f32; 3]; 3]> {
        let mut triangles = Vec::new();
        for axis in 0..3 {
            let others: Vec<_> = (0..3).filter(|i| *i != axis).collect();
            for value in [bounds.min[axis], bounds.max[axis]] {
                let p = |u: bool, v: bool| {
                    let mut p = bounds.min;
                    p[axis] = value;
                    p[others[0]] = if u {
                        bounds.max[others[0]]
                    } else {
                        bounds.min[others[0]]
                    };
                    p[others[1]] = if v {
                        bounds.max[others[1]]
                    } else {
                        bounds.min[others[1]]
                    };
                    p
                };
                triangles.extend([
                    [p(false, false), p(true, false), p(true, true)],
                    [p(false, false), p(true, true), p(false, true)],
                ]);
            }
        }
        triangles
    }

    #[test]
    fn dimensions_are_bounded_and_prone_is_a_sphere() {
        let prone = Capsule::new([1.0, 2.0, 3.0], 0.8, 0.4).unwrap();
        assert_eq!(prone.segment([0.0; 3], 0.0), [[1.0, 2.4, 3.0]; 2]);
        assert_eq!(prone.height(), 0.8);
        assert_eq!(prone.radius(), 0.4);
        assert_eq!(
            prone.with_feet([4.0, 5.0, 6.0]).unwrap().feet(),
            [4.0, 5.0, 6.0]
        );
        for (height, radius) in [
            (0.79, 0.4),
            (2.0, 0.0),
            (2.0, f64::NAN),
            (f64::INFINITY, 0.4),
            (1025.0, 0.4),
            (1e-10, 1e-12),
        ] {
            assert!(Capsule::new([0.0; 3], height, radius).is_err());
        }
        assert!(Capsule::new([f64::NAN, 0.0, 0.0], 2.0, 0.4).is_err());
    }

    #[test]
    fn analytic_wall_floor_and_ceiling_match_aabb_and_both_triangle_windings() {
        for (axis, level, feet, delta, expected) in [
            (0, 0.0, [-2.0, 0.0, 0.0], [4.0, 0.0, 0.0], 0.4),
            (1, 0.0, [0.0, 2.0, 0.0], [0.0, -4.0, 0.0], 0.5),
            (1, 3.0, [0.0, 0.0, 0.0], [0.0, 2.0, 0.0], 0.5),
        ] {
            let capsule = capsule(feet);
            let mut bounds = Aabb {
                min: [-20.0; 3],
                max: [20.0; 3],
            };
            if delta[axis] > 0.0 {
                bounds.min[axis] = level;
            } else {
                bounds.max[axis] = level;
            }
            let primitive = sweep_capsule_aabb(&capsule, &bounds, delta).unwrap();
            assert_close(primitive.fraction, expected);
            assert_close(primitive.normal[axis], -delta[axis].signum());
            for reversed in [false, true] {
                let mut vertices = plane(axis, level);
                if reversed {
                    for triangle in &mut vertices {
                        triangle.swap(0, 2);
                    }
                }
                let scene = StaticTriangleScene::new(vertices).unwrap();
                let hit = scene.sweep_capsule(&capsule, delta).unwrap();
                assert_close(hit.fraction, expected);
                assert_close(hit.normal[axis], -delta[axis].signum());
                assert_close(hit.surface_normal[axis], -delta[axis].signum());
            }
        }
    }

    #[test]
    fn initial_touch_permits_separation_and_tangent_but_blocks_inward_motion() {
        let resting = capsule([0.0; 3]);
        let floor = Aabb {
            min: [-10.0, -1.0, -10.0],
            max: [10.0, 0.0, 10.0],
        };
        let scene = StaticTriangleScene::new(plane(1, 0.0)).unwrap();
        assert!(!resting.overlaps_aabb(&floor));
        assert_eq!(scene.first_overlap_capsule(&resting), None);
        for delta in [[0.0, 2.0, 0.0], [2.0, 0.0, 1.0]] {
            assert!(sweep_capsule_aabb(&resting, &floor, delta).is_none());
            assert!(scene.sweep_capsule(&resting, delta).is_none());
        }
        assert_eq!(
            sweep_capsule_aabb(&resting, &floor, [0.0, -2.0, 0.0])
                .unwrap()
                .fraction,
            0.0
        );
        assert_eq!(
            scene
                .sweep_capsule(&resting, [0.0, -2.0, 0.0])
                .unwrap()
                .fraction,
            0.0
        );
        let penetrating = capsule([0.0, -0.01, 0.0]);
        assert!(penetrating.overlaps_aabb(&floor));
        assert!(scene.first_overlap_capsule(&penetrating).is_some());
        assert!(
            scene
                .sweep_capsule(&penetrating, [0.0, -2.0, 0.0])
                .is_none()
        );
    }

    #[test]
    fn fast_sweeps_cannot_tunnel_through_a_thin_obstacle() {
        let moving = capsule([-100.0, 0.0, 0.0]);
        let delta = [200.0, 0.0, 0.0];
        let wall = Aabb {
            min: [0.0, -2.0, -2.0],
            max: [0.001, 4.0, 2.0],
        };
        let scene = StaticTriangleScene::new(box_mesh(&wall)).unwrap();
        for hit in [
            sweep_capsule_aabb(&moving, &wall, delta).unwrap(),
            scene.sweep_capsule(&moving, delta).unwrap(),
        ] {
            assert_close(hit.fraction, 0.498);
            let pose = moving
                .with_feet(add(moving.feet(), scale(delta, hit.fraction)))
                .unwrap();
            assert!(!pose.overlaps_aabb(&wall));
        }
    }

    #[test]
    fn rounded_foot_hits_table_corner_with_upward_radial_normal_before_flat_box() {
        let table = Aabb {
            min: [0.0, 0.0, -2.0],
            max: [2.0, 1.1875, 2.0],
        };
        let scene = StaticTriangleScene::new(box_mesh(&table)).unwrap();
        let moving = capsule([-1.0, 1.05, 0.0]);
        let delta = [2.0, 0.0, 0.0];
        let b = 1.05 + 0.4 - 1.1875;
        let horizontal = (0.4_f64.powi(2) - b * b).sqrt();
        let expected = (1.0 - horizontal) / 2.0;
        for hit in [
            sweep_capsule_aabb(&moving, &table, delta).unwrap(),
            scene.sweep_capsule(&moving, delta).unwrap(),
        ] {
            assert_close(hit.fraction, expected);
            assert_close(hit.normal[1], b / 0.4);
            assert!(hit.normal[0] < 0.0 && hit.normal[1] > 0.0);
            assert_close(dot(hit.normal, hit.normal), 1.0);
            let pose = moving
                .with_feet(add(moving.feet(), scale(delta, hit.fraction)))
                .unwrap();
            assert!(!pose.overlaps_aabb(&table));
            assert!(
                pose.feet()[0] > -0.4 && pose.feet()[1] < 1.1875,
                "the capsule fits where its rectangular foot would overlap"
            );
        }
        let prone = Capsule::new(moving.feet(), 0.8, 0.4).unwrap();
        assert_close(
            sweep_capsule_aabb(&prone, &table, delta).unwrap().fraction,
            expected,
        );
    }

    #[test]
    fn radial_diagonal_corner_is_not_a_square_footprint() {
        let block = Aabb {
            min: [0.0, 0.0, 0.0],
            max: [2.0, 2.0, 2.0],
        };
        let moving = Capsule::new([-1.0, 0.0, -1.0], 0.8, 0.4).unwrap();
        let hit = sweep_capsule_aabb(&moving, &block, [2.0, 0.0, 2.0]).unwrap();
        assert_close(hit.fraction, (1.0 - 0.4 / 2.0_f64.sqrt()) / 2.0);
        assert_close(hit.normal[0], -1.0 / 2.0_f64.sqrt());
        assert_close(hit.normal[2], -1.0 / 2.0_f64.sqrt());
    }

    #[test]
    fn near_corner_grazing_native_step_height_is_free_without_weakening_overlap() {
        let step = Aabb {
            min: [0.0, 0.0, -1.0],
            max: [10.0, 0.2, 1.0],
        };
        // Use the actual f32 geometry/pose/radius values from the controller.
        // Decimal .2 in f64 is 2.98nm below this native collision plane.
        let sphere = Capsule::new(
            [-3.6880374e-7, f64::from(step.max[1]), 0.0],
            f64::from(0.8_f32),
            f64::from(0.4_f32),
        )
        .unwrap();
        let scene = StaticTriangleScene::new(box_mesh(&step)).unwrap();
        let delta = [0.025, 0.0, 0.0];
        assert!(sweep_capsule_aabb(&sphere, &step, delta).is_none());
        assert!(scene.sweep_capsule(&sphere, delta).is_none());
        for t in [0.0, 0.00001, 0.1, 0.5, 1.0] {
            let pose = sphere
                .with_feet(add(sphere.feet(), scale(delta, t)))
                .unwrap();
            assert!(!pose.overlaps_aabb(&step));
            assert!(scene.first_overlap_capsule(&pose).is_none());
        }
        // With a real inward component this projection is not a separating
        // proof. The sweep must still stop before genuine penetration.
        let inward = [0.025, -0.0001, 0.0];
        assert!(sweep_capsule_aabb(&sphere, &step, inward).is_some());
        assert!(scene.sweep_capsule(&sphere, inward).is_some());
        let penetrating = sphere
            .with_feet([0.02, f64::from(step.max[1]) - 0.00001, 0.0])
            .unwrap();
        assert!(penetrating.overlaps_aabb(&step));
        assert!(scene.first_overlap_capsule(&penetrating).is_some());
    }

    #[test]
    fn segment_interior_can_intersect_a_face_far_from_endpoints_and_edges() {
        let scene = StaticTriangleScene::new(plane(1, 1.1)).unwrap();
        let standing = capsule([0.0; 3]);
        assert!(scene.first_overlap_capsule(&standing).is_some());
        assert!(scene.sweep_capsule(&standing, [0.0, 1.0, 0.0]).is_none());
        let sphere = Capsule::new([0.0; 3], 0.8, 0.4).unwrap();
        assert!(scene.first_overlap_capsule(&sphere).is_none());
    }

    #[test]
    fn invalid_or_zero_motion_never_returns_nonfinite_contacts() {
        let scene = StaticTriangleScene::new(plane(0, 0.0)).unwrap();
        for delta in [
            [0.0; 3],
            [f64::NAN, 0.0, 0.0],
            [f64::INFINITY, 0.0, 0.0],
            [f64::MAX; 3],
        ] {
            assert!(
                scene
                    .sweep_capsule(&capsule([-1.0, 0.0, 0.0]), delta)
                    .is_none()
            );
        }
    }

    #[test]
    fn bvh_queries_match_bruteforce_for_sweeps_overlaps_and_stable_source_ids() {
        let mut vertices = Vec::new();
        for x in -3..=3 {
            let block = Aabb {
                min: [x as f32 * 3.0, -1.0, -2.0],
                max: [x as f32 * 3.0 + 1.0, 1.2, 2.0],
            };
            vertices.extend(box_mesh(&block));
        }
        let scene = StaticTriangleScene::new(vertices).unwrap();
        let mut seed = 0x932a5d19_u64;
        let mut random = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((seed >> 32) as u32) as f64 / u32::MAX as f64
        };
        for _ in 0..150 {
            let capsule = capsule([
                random() * 24.0 - 12.0,
                random() * 4.0 - 1.0,
                random() * 8.0 - 4.0,
            ]);
            let delta = [
                random() * 12.0 - 6.0,
                random() * 4.0 - 2.0,
                random() * 8.0 - 4.0,
            ];
            let mut reference = None;
            let mut overlap: Option<usize> = None;
            for triangle in &scene.triangles {
                let points = triangle.vertices.map(|p| p.map(f64::from));
                if strictly_overlapping(
                    segment_triangle(capsule.segment([0.0; 3], 0.0), points),
                    capsule.radius,
                ) {
                    overlap = Some(overlap.map_or(triangle.source, |old| old.min(triangle.source)));
                }
                if let Some(contact) = conservative_sweep(capsule.radius, delta, |time| {
                    segment_triangle(capsule.segment(delta, time), points)
                }) {
                    let hit = SweepHit {
                        fraction: contact.time,
                        normal: contact.normal,
                        surface_normal: oriented_face(
                            cross(sub(points[1], points[0]), sub(points[2], points[0])),
                            delta,
                        ),
                        triangle_index: triangle.source,
                    };
                    if reference.is_none_or(|old| earlier(hit, old, delta)) {
                        reference = Some(hit);
                    }
                }
            }
            assert_eq!(scene.first_overlap_capsule(&capsule), overlap);
            assert_eq!(scene.sweep_capsule(&capsule, delta), reference);
        }
    }
}
