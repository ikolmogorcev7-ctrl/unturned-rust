//! Short point queries against the same immutable surfaces used by ground
//! items. A camera clearance sweep has a skin and cannot identify the exact
//! point on either side of a water boundary.
use super::DropWorld;
use crate::{Aabb, POSITION_LIMITS};
use glam::{DVec3, Vec3};

impl DropWorld<'_> {
    /// Nearest physical surface along an interaction ray, including the end.
    /// Search only the small terrain rectangle and BVH leaves along this ray.
    pub fn first_surface(self, origin: Vec3, direction: Vec3, reach: f32) -> Option<f32> {
        if !origin.is_finite()
            || origin.abs().cmpgt(Vec3::from_array(POSITION_LIMITS)).any()
            || !direction.is_normalized()
            || !(0.0..=6.).contains(&reach)
            || reach == 0.
        {
            return None;
        }
        let start = origin.as_dvec3();
        let dir = direction.as_dvec3();
        let mut nearest = f64::INFINITY;
        for (_, b) in self.boxes.view().sweep(
            start.to_array(),
            [0.; 3],
            (dir * f64::from(reach)).to_array(),
        ) {
            if let Some(t) = ray_box(start, dir, b) {
                nearest = nearest.min(t);
            }
        }
        // Outward rounding is only for broad phase. Exact distances have no margin.
        let end = origin + direction * reach;
        let lo = origin.min(end).map(f32::next_down);
        let hi = origin.max(end).map(f32::next_up);
        let mut test = |vertices: [[f32; 3]; 3]| {
            let [a, b, c] = vertices.map(|v| Vec3::from(v).as_dvec3());
            let e = b - a;
            let f = c - a;
            let p = dir.cross(f);
            let det = e.dot(p);
            if det.abs() < 1e-14 {
                return;
            }
            let delta = start - a;
            let u = delta.dot(p) / det;
            if !(0.0..=1.0).contains(&u) {
                return;
            }
            let q = delta.cross(e);
            let v = dir.dot(q) / det;
            if v < 0. || u + v > 1. {
                return;
            }
            let t = f.dot(q) / det;
            if t >= 0. {
                nearest = nearest.min(t);
            }
        };
        if let Some(scene) = self.triangles {
            scene.visit_bounds(lo.to_array(), hi.to_array(), &mut test);
        }
        if let Some(field) = self.terrain {
            let [ox, oz] = field.origin();
            let [nx, nz] = field.dimensions();
            let range = |a: f32, b: f32, o: f32, n: usize| {
                let index = |v: f32| ((v - o) / field.spacing()).floor() as usize;
                index(a).saturating_sub(1)..=index(b).min(n - 2)
            };
            for z in range(lo.z, hi.z, oz, nz) {
                for x in range(lo.x, hi.x, ox, nx) {
                    if let Some(pair) = field.cell_triangles(x, z) {
                        pair.into_iter().for_each(&mut test);
                    }
                }
            }
        }
        (nearest <= f64::from(reach)).then_some(nearest as f32)
    }
}

fn ray_box(origin: DVec3, dir: DVec3, b: &Aabb) -> Option<f64> {
    let mut enter = f64::NEG_INFINITY;
    let mut exit = f64::INFINITY;
    for i in 0..3 {
        let low = f64::from(b.min[i]) - origin[i];
        let high = f64::from(b.max[i]) - origin[i];
        if dir[i] == 0. {
            if low > 0. || high < 0. {
                return None;
            }
        } else {
            let a = low / dir[i];
            let b = high / dir[i];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
        }
    }
    // A ray starting inside a collider does not hit its exit face.
    (enter >= 0. && enter <= exit).then_some(enter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{collision::StaticTriangleScene, terrain::HeightField};

    #[test]
    fn exact_reach_and_first_obstruction_across_all_three_surface_types() {
        let field = HeightField::new([0., 0.], 1., [3, 3], vec![0.; 9]).unwrap();
        let eye = Vec3::new(1., 3., 1.);
        let mut view = DropWorld {
            terrain: Some(&field),
            ..Default::default()
        };
        assert_eq!(view.first_surface(eye, -Vec3::Y, 3.), Some(3.));
        assert_eq!(view.first_surface(eye, -Vec3::Y, 2.999), None);
        assert_eq!(view.first_surface(eye, Vec3::ZERO, 3.), None);
        let scene =
            StaticTriangleScene::new(vec![[[0., 1., 0.], [0., 1., 3.], [3., 1., 0.]]]).unwrap();
        view.triangles = Some(&scene);
        assert_eq!(view.first_surface(eye, -Vec3::Y, 3.), Some(2.));
        view.boxes = &[Aabb {
            min: [0., 1.5, 0.],
            max: [2., 2., 2.],
        }];
        assert_eq!(view.first_surface(eye, -Vec3::Y, 3.), Some(1.));
        assert_eq!(view.first_surface(eye, Vec3::X, 3.), None);
        assert_eq!(view.first_surface(eye, Vec3::splat(f32::NAN), 3.), None);
    }
}
