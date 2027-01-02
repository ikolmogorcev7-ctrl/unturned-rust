//! Continuous separating-axis test for a box translated straight down.
//! An overlap with its bounding sphere or a single side face is not a floor.
use glam::{DVec3, Mat3, Vec3};

pub(super) fn below(face: [[f32; 3]; 3], center: Vec3, frame: Mat3, half: Vec3) -> bool {
    // Use box space. Work in f64 so nearly parallel edge axes and terrain
    // seams several kilometres from the origin keep the same sign.
    let inverse = frame.transpose().as_dmat3();
    let down = inverse * (-DVec3::Y);
    let v = face.map(|p| inverse * (Vec3::from_array(p).as_dvec3() - center.as_dvec3()));
    let edges = [v[1] - v[0], v[2] - v[1], v[0] - v[2]];
    let normal = edges[0].cross(-edges[2]);
    let approach = normal.dot(down);
    if approach.abs() <= 1e-8 * normal.length() || normal.dot(v[0]) * approach < 0. {
        return false;
    }
    let half = half.as_dvec3();
    let mut enter = 0_f64;
    let mut leave = f64::from(center.y) + f64::from(crate::POSITION_LIMITS[1]);
    let mut overlap = |axis: DVec3| {
        let [a, b, c] = v.map(|p| p.dot(axis));
        let radius = half.dot(axis.abs());
        let low = a.min(b).min(c) - radius;
        let high = a.max(b).max(c) + radius;
        let speed = down.dot(axis);
        if speed.abs() <= 1e-12 * axis.length() {
            return low <= 0. && high >= 0.;
        }
        let (a, b) = (low / speed, high / speed);
        enter = enter.max(a.min(b));
        leave = leave.min(a.max(b));
        enter <= leave
    };
    // Face normals and all nine edge pairs must overlap at one time.
    overlap(normal)
        && DVec3::AXES
            .into_iter()
            .all(|axis| overlap(axis) && edges.iter().all(|e| overlap(e.cross(axis))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_face_intersecting_the_rotated_footprint_can_catch_the_box() {
        let frame = Mat3::from_rotation_y(std::f32::consts::FRAC_PI_4);
        let half = Vec3::splat(0.05);
        let hit = |face| below(face, Vec3::Y, frame, half);
        // Both horizontal coordinates are inside the AABB of this tilted
        // square, but their sum exceeds the projection along a diagonal.
        assert!(!hit([
            [0.048, 0., 0.048],
            [0.06, 0., 0.048],
            [0.048, 0., 0.06]
        ]));
        let [a, b, c] = [[0.064, 0., -0.01], [0.064, 0., 0.01], [0.1, 0., 0.]];
        assert!(hit([a, b, c]));
        assert!(hit([a, c, b]));
        assert!(!hit([a, b, c].map(|[x, _, z]| [x, 1.08, z])));
        assert!(!hit([[0., 0., -1.], [0., 0., 1.], [0., 2., 0.]]));
    }
}
