//! Shared two-sided sweep for interaction, drop support and camera clearance.
use crate::{
    POSITION_LIMITS,
    collision::{Capsule, StaticTriangleScene, sweep_capsule_aabb, sweep_capsule_triangle},
    terrain::HeightField,
};
use glam::{DVec3, Vec3};
pub(super) const MARGIN: f64 = 0.002;
const MAX_CELLS: usize = 4096;

pub fn sphere_distance(
    origin: Vec3,
    direction: Vec3,
    length: f32,
    obstacles: &(impl crate::BoxSource + ?Sized),
    triangles: Option<&StaticTriangleScene>,
    terrain: Option<&HeightField>,
    radius: f64,
) -> f32 {
    let bounds = Vec3::from_array(POSITION_LIMITS);
    if !origin.is_finite()
        || origin.abs().cmpgt(bounds).any()
        || !direction.is_normalized()
        || !length.is_finite()
        || length <= 0.
        || length > 2. * bounds.length()
        || !obstacles.view().within_world()
    {
        return 0.;
    }
    let center = origin.as_dvec3();
    let delta = direction.as_dvec3() * f64::from(length);
    let feet = center - DVec3::Y * radius;
    let Ok(sphere) = Capsule::new(feet.to_array(), 2. * radius, radius) else {
        return 0.;
    };
    let low = center.min(center + delta) - DVec3::splat(radius);
    let high = center.max(center + delta) + DVec3::splat(radius);
    let mut nearest = f64::INFINITY;
    for (_, obstacle) in obstacles.view().query(low.to_array(), high.to_array()) {
        // Sweeps skip strict overlaps. A touch still allows tangent and separating travel.
        if sphere.overlaps_aabb(obstacle) {
            return 0.;
        }
        if let Some(hit) = sweep_capsule_aabb(&sphere, obstacle, delta.to_array()) {
            nearest = nearest.min(hit.fraction);
        }
    }
    if let Some(scene) = triangles {
        if scene.first_overlap_capsule(&sphere).is_some() {
            return 0.;
        }
        if let Some(hit) = scene.sweep_capsule(&sphere, delta.to_array()) {
            nearest = nearest.min(hit.fraction);
        }
    }
    if let Some(field) = terrain {
        nearest = nearest.min(terrain_fraction(field, &sphere, center, delta, low, high));
    }
    if nearest.is_infinite() {
        length
    } else {
        (f64::from(length) * nearest - MARGIN).max(0.) as f32
    }
}

fn terrain_fraction(
    field: &HeightField,
    sphere: &Capsule,
    center: DVec3,
    delta: DVec3,
    low: DVec3,
    high: DVec3,
) -> f64 {
    let (begin, end) = field.bounds();
    let mut first = [0; 2];
    let mut last = [0; 2];
    for (axis, component) in [0, 2].into_iter().enumerate() {
        let start = f64::from(begin[axis]);
        if high[component] < start || low[component] > f64::from(end[axis]) {
            return f64::INFINITY;
        }
        // Include neighbours at exact grid lines and f32-rounded vertices. Grid
        // spacing is at least 0.25 m, much larger than rounding at the world edge.
        let cell = |v: f64| ((v - start) / f64::from(field.spacing())).floor() as usize;
        let limit = field.dimensions()[axis] - 2;
        first[axis] = cell(low[component]).saturating_sub(1).min(limit);
        last[axis] = (cell(high[component]) + 1).min(limit);
    }
    let count = (last[0] - first[0] + 1).checked_mul(last[1] - first[1] + 1);
    if count.is_none_or(|n| n > MAX_CELLS) {
        return 0.;
    }
    let mut nearest = f64::INFINITY;
    for z in first[1]..=last[1] {
        for x in first[0]..=last[0] {
            let Some(cell) = field.cell_triangles(x, z) else {
                return 0.;
            };
            for triangle in cell {
                if triangle.iter().all(|p| f64::from(p[1]) < low.y)
                    || triangle.iter().all(|p| f64::from(p[1]) > high.y)
                {
                    continue;
                }
                if overlaps_triangle(center, triangle, sphere.radius()) {
                    return 0.;
                }
                if let Some(hit) = sweep_capsule_triangle(sphere, &triangle, delta.to_array()) {
                    nearest = nearest.min(hit.fraction);
                }
            }
        }
    }
    nearest
}

// The engine exposes overlap for a BVH, but only a sweep for single terrain
// triangles. Test the face, then the three closed edges, using the same strict
// interior tolerance as the native capsule query. HeightField cells have area.
fn overlaps_triangle(center: DVec3, triangle: [[f32; 3]; 3], radius: f64) -> bool {
    let [a, b, c] = triangle.map(|p| Vec3::from_array(p).as_dvec3());
    let normal = (b - a).cross(c - a);
    let plane = (center - a).dot(normal);
    let interior = (radius - 1e-9).powi(2);
    if plane * plane >= interior * normal.length_squared() {
        return false;
    }
    let mut inside = true;
    for (p, q) in [(a, b), (b, c), (c, a)] {
        let edge = q - p;
        let offset = center - p;
        if edge.cross(offset).dot(normal) < 0. {
            inside = false;
            let t = (edge.dot(offset) / edge.length_squared()).clamp(0., 1.);
            if (offset - t * edge).length_squared() < interior {
                return true;
            }
        }
    }
    inside
}
