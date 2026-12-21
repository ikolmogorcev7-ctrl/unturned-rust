//! Third-person camera clearance. Radius and nearest-hit selection follow
//! PlayerLook.cs:1087–1129 in U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203.
//! Native geometry is two-sided. Initial penetration and invalid input
//! block travel. Perspective and simulation state are independent of this query.
use glam::Vec3;
#[cfg(test)]
use native_engine::Aabb;
pub(crate) use native_engine::ground::sphere_distance;
use native_engine::{collision::StaticTriangleScene, terrain::HeightField};

// Keep the f32 radius exact when the simulation puts an eye one radius above a floor.
const RADIUS: f64 = 0.39_f32 as f64;
const MARGIN: f64 = 0.002;

pub(super) fn safe_distance(
    origin: Vec3,
    direction: Vec3,
    length: f32,
    obstacles: &(impl native_engine::BoxSource + ?Sized),
    triangles: Option<&StaticTriangleScene>,
    terrain: Option<&HeightField>,
) -> f32 {
    let free = sphere_distance(
        origin, direction, length, obstacles, triangles, terrain, RADIUS,
    );
    // Player::step uses a flat floor only in the absence of a heightfield.
    // The demo floor has no AABB. A terrain scene may extend below zero.
    if terrain.is_none() && direction.y < 0. {
        let hit = (f64::from(origin.y) - RADIUS) / -f64::from(direction.y);
        if hit <= f64::from(length) {
            return free.min((hit - MARGIN).max(0.) as f32);
        }
    }
    free
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(x: f32) -> Aabb {
        Aabb {
            min: [x, -2., -4.],
            max: [x + 0.01, 2., 4.],
        }
    }

    fn mesh(x: f32) -> StaticTriangleScene {
        StaticTriangleScene::new(vec![[[x, -4., -4.], [x, 4., -4.], [x, 0., 4.]]]).unwrap()
    }

    fn flat() -> HeightField {
        HeightField::new([0., 0.], 0.25, [5, 5], vec![0.; 25]).unwrap()
    }

    fn near(distance: f32, expected: f32) {
        assert!(
            (distance - expected).abs() < 1e-5,
            "{distance} != {expected}"
        );
    }

    #[test]
    fn nearest_obstacle_wins_from_either_side_and_only_hits_pay_margin() {
        let scene = mesh(2.);
        let cast =
            |eye, dir, boxes: &[Aabb]| safe_distance(eye, dir, 4., boxes, Some(&scene), None);
        near(cast(Vec3::ZERO, Vec3::X, &[wall(3.), wall(1.)]), 0.608);
        near(cast(Vec3::ZERO, Vec3::X, &[wall(3.)]), 1.608);
        near(cast(Vec3::X * 4., -Vec3::X, &[]), 1.608);
        assert_eq!(cast(Vec3::ZERO, -Vec3::X, &[]), 4.);
    }

    #[test]
    fn initial_touch_allows_sliding_and_leaving_but_overlap_never_tunnels() {
        let scene = mesh(0.39);
        let walls = [wall(0.39)];
        for (boxes, triangles) in [(&walls[..], None), (&[][..], Some(&scene))] {
            let cast = |eye, dir| safe_distance(eye, dir, 2., boxes, triangles, None);
            assert_eq!(cast(Vec3::ZERO, Vec3::Z), 2.);
            assert_eq!(cast(Vec3::ZERO, -Vec3::X), 2.);
            assert_eq!(cast(Vec3::ZERO, Vec3::X), 0.);
            assert_eq!(cast(Vec3::X * 0.1, Vec3::X), 0.);
        }
    }

    #[test]
    fn sliding_along_floor_still_hits_the_wall_ahead() {
        let floor = Aabb {
            min: [-3., -1., -3.],
            max: [3., 0., 3.],
        };
        let obstacles = [floor, wall(1.)];
        let eye = Vec3::Y * 0.39;
        near(
            safe_distance(eye, Vec3::X, 2., &obstacles, None, None),
            0.608,
        );
        assert_eq!(safe_distance(eye, -Vec3::Y, 2., &obstacles, None, None), 0.);
    }

    #[test]
    fn terrain_is_two_sided_and_covers_the_last_corner_outside_the_grid() {
        let field = flat();
        let cast =
            |x, y, z, dir| safe_distance(Vec3::new(x, y, z), dir, 3., &[], None, Some(&field));
        for (x, z) in [(0.01, 0.2), (0.2, 0.01), (0.5, 0.5), (1., 1.)] {
            near(cast(x, 2., z, -Vec3::Y), 1.608);
            near(cast(x, -2., z, Vec3::Y), 1.608);
        }
        assert_eq!(cast(0.5, 0.39, 0.5, Vec3::X), 3.);
        assert_eq!(cast(0.5, 0.39, 0.5, -Vec3::Y), 0.);
        assert_eq!(cast(0.5, 0.3, 0.5, -Vec3::Y), 0.);
        assert_eq!(cast(1.2, 0.1, 1.2, -Vec3::Y), 0.);
        near(
            cast(1.2, 2., 1.2, -Vec3::Y),
            2. - (0.39_f32.powi(2) - 0.08).sqrt() - 0.002,
        );
        assert_eq!(cast(1.3, 2., 1.3, -Vec3::Y), 3.);
    }

    #[test]
    fn projected_segment_reaches_a_distant_ridge_before_the_last_cell() {
        let mut heights = vec![0.; 17 * 5];
        for row in heights.as_chunks_mut::<17>().0 {
            row[12] = 2.;
        }
        let field = HeightField::new([0., 0.], 0.25, [17, 5], heights).unwrap();
        let distance = safe_distance(Vec3::new(0., 1., 0.5), Vec3::X, 4., &[], None, Some(&field));
        // The rising face is y=8(x-2.75). Offset it by the sphere radius.
        near(distance, 2.875 - 0.39 * 65_f32.sqrt() / 8. - 0.002);
    }

    #[test]
    fn invalid_inputs_and_excessive_terrain_work_fail_closed() {
        for (eye, dir, length) in [
            (Vec3::NAN, Vec3::X, 1.),
            (Vec3::ZERO, Vec3::ZERO, 1.),
            (Vec3::ZERO, Vec3::NAN, 1.),
            (Vec3::ZERO, Vec3::X, f32::INFINITY),
            (Vec3::ZERO, Vec3::X, -1.),
        ] {
            assert_eq!(safe_distance(eye, dir, length, &[], None, None), 0.);
        }
        assert_eq!(
            safe_distance(Vec3::ZERO, Vec3::X, 1., &[wall(f32::NAN)], None, None),
            0.
        );
        let field = HeightField::new([0., 0.], 0.25, [100, 100], vec![0.; 10_000]).unwrap();
        let diagonal = (Vec3::X + Vec3::Z).normalize();
        assert_eq!(
            safe_distance(Vec3::Y, diagonal, 40., &[], None, Some(&field)),
            0.
        );
    }

    #[test]
    fn indexed_camera_catches_a_moved_wall_and_rejects_bad_distant_bounds() {
        let mut obstacles = native_engine::Obstacles::from(vec![wall(5.); 1024]);
        let cast =
            |s: &dyn native_engine::BoxSource| safe_distance(Vec3::Y, Vec3::X, 2., s, None, None);
        assert_eq!(cast(&obstacles), 2.);
        obstacles[777] = wall(1.);
        assert_eq!(cast(&obstacles), cast(&obstacles.as_slice()));
        assert!(cast(&obstacles) < 1.);
        obstacles[900].max[1] = f32::INFINITY;
        assert_eq!(cast(&obstacles), 0.);
    }
}
