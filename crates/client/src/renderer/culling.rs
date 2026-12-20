//! Conservative CPU frustum culling for immutable imported render geometry.
//! No allocation, vertex writes or revision changes occur while selecting draws.
use crate::scene::SceneGeometry;
use glam::{DMat4, Mat4};
use std::ops::Range;

// GPU-074 is staged independently of DeviceContext and renderer call sites.
#[allow(
    dead_code,
    reason = "LOD metadata is supplied by the caller when available"
)]
#[path = "culling/levels.rs"]
pub(crate) mod levels;
#[allow(
    dead_code,
    reason = "GPU-074 renderer integration is staged separately"
)]
#[path = "culling/visibility.rs"]
mod visibility;
#[allow(
    unused_imports,
    reason = "GPU-074 renderer integration is staged separately"
)]
pub(crate) use visibility::Visibility;
#[cfg(test)]
#[path = "culling/tests.rs"]
mod frame_tests;
#[cfg(test)]
#[path = "culling/probe.rs"]
mod probe;

pub(super) struct Frustum {
    planes: [Plane; 6],
}

struct Plane {
    equation: [f64; 4],
    /// Bounds the original clip dot products before coefficient cancellation.
    roundoff: [f64; 4],
}

impl Frustum {
    pub(super) fn new(matrix: Mat4) -> Option<Self> {
        if !matrix.is_finite() {
            return None;
        }
        let values = matrix.to_cols_array().map(f64::from);
        // Finite but singular transforms do not define a usable camera volume.
        let determinant = DMat4::from_cols_array(&values).determinant();
        if !determinant.is_finite() || determinant == 0. {
            return None;
        }
        let row: [[f64; 4]; 4] =
            std::array::from_fn(|r| std::array::from_fn(|c| values[c * 4 + r]));
        // Vulkan homogeneous clip: -w <= x,y <= w, 0 <= z <= w.
        // The SPIR-V Y flip exchanges top/bottom but leaves this volume equal.
        let combined = |axis: usize, sign: f64| Plane {
            equation: std::array::from_fn(|i| row[3][i] + sign * row[axis][i]),
            roundoff: std::array::from_fn(|i| row[3][i].abs() + row[axis][i].abs()),
        };
        let planes = [
            combined(0, 1.),
            combined(0, -1.),
            combined(1, 1.),
            combined(1, -1.),
            Plane {
                equation: row[2],
                roundoff: row[2].map(f64::abs),
            },
            combined(2, -1.),
        ];
        if planes.iter().any(|p| {
            p.equation.iter().any(|v| !v.is_finite()) || p.equation[..3].iter().all(|&v| v == 0.)
        }) {
            return None;
        }
        Some(Self { planes })
    }

    pub(super) fn visible(&self, bounds: [[f32; 3]; 2]) -> bool {
        if (0..3).any(|axis| {
            !bounds[0][axis].is_finite()
                || !bounds[1][axis].is_finite()
                || bounds[0][axis] > bounds[1][axis]
        }) {
            return true;
        }
        for plane in &self.planes {
            // The positive corner maximizes the plane equation over the box.
            let terms: [f64; 3] = std::array::from_fn(|axis| {
                plane.equation[axis]
                    * f64::from(bounds[usize::from(plane.equation[axis] >= 0.)][axis])
            });
            let distance = terms.iter().sum::<f64>() + plane.equation[3];
            // Allow f32 GPU matrix-multiply rounding and cancellation at large
            // world coordinates. Touching and uncertain boxes stay visible.
            let magnitude = (0..3)
                .map(|axis| {
                    plane.roundoff[axis]
                        * f64::from(bounds[0][axis].abs().max(bounds[1][axis].abs()))
                })
                .sum::<f64>()
                + plane.roundoff[3];
            let tolerance = (magnitude + 1.) * 32. * f64::from(f32::EPSILON);
            if distance < -tolerance {
                return false;
            }
        }
        true
    }
}

/// Per-frame static submission counts, including the uncullable terrain in
/// vertices/draw_calls. Empty instance ranges and dynamic bodies are excluded.
/// Main/report wiring is owned by Agent1; the GPU QA harness reads these locally.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct DrawStats {
    pub submitted_objects: usize,
    pub culled_objects: usize,
    pub submitted_vertices: usize,
    pub culled_vertices: usize,
    pub draw_calls: usize,
    pub range_fallback: bool,
}

/// Emits the static object tail in original primitive order. The caller draws
/// terrain, then dynamic bodies, before invoking this function. Adjacent visible
/// ranges are merged without allocation; an uncertain layout uses one full draw.
pub(crate) fn for_each_object_draw(
    geometry: &SceneGeometry,
    matrix: Mat4,
    enabled: bool,
    mut emit: impl FnMut(Range<u32>),
) -> DrawStats {
    let floor = geometry.floor_vertices();
    let end = geometry.static_vertices().len();
    let mut stats = DrawStats {
        submitted_objects: geometry.imported_object_count().unwrap_or(0),
        submitted_vertices: floor,
        draw_calls: usize::from(floor != 0),
        range_fallback: geometry.imported_object_count().is_some()
            && geometry.static_objects().is_none(),
        ..DrawStats::default()
    };
    let selected = geometry
        .static_objects()
        .filter(|_| enabled)
        .and_then(|objects| Frustum::new(matrix).map(|frustum| (frustum, objects)));
    if let Some((frustum, objects)) = selected {
        let mut pending: Option<Range<u32>> = None;
        for object in objects {
            if frustum.visible(object.bounds) {
                stats.submitted_vertices += object.vertex_count as usize;
                let range = object.first_vertex..object.first_vertex + object.vertex_count;
                if let Some(previous) = &mut pending {
                    if previous.end == range.start {
                        previous.end = range.end;
                        continue;
                    }
                    emit(previous.clone());
                    stats.draw_calls += 1;
                }
                pending = Some(range);
            } else {
                stats.submitted_objects -= 1;
                stats.culled_objects += 1;
                stats.culled_vertices += object.vertex_count as usize;
            }
        }
        if let Some(range) = pending {
            emit(range);
            stats.draw_calls += 1;
        }
    } else if end > floor {
        emit(floor as u32..end as u32);
        stats.submitted_vertices += end - floor;
        stats.draw_calls += 1;
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec3, Vec4};

    fn point(p: [f32; 3]) -> [[f32; 3]; 2] {
        [p, p]
    }

    #[test]
    fn all_six_vulkan_planes_keep_tangent_bounds() {
        let f = Frustum::new(Mat4::IDENTITY).unwrap();
        for inside in [
            [0., 0., 0.5],
            [-1., 0., 0.5],
            [1., 0., 0.5],
            [0., -1., 0.5],
            [0., 1., 0.5],
            [0., 0., 0.],
            [0., 0., 1.],
        ] {
            assert!(f.visible(point(inside)), "{inside:?}");
        }
        for outside in [
            [-1.01, 0., 0.5],
            [1.01, 0., 0.5],
            [0., -1.01, 0.5],
            [0., 1.01, 0.5],
            [0., 0., -0.01],
            [0., 0., 1.01],
        ] {
            assert!(!f.visible(point(outside)), "{outside:?}");
        }
        assert!(f.visible([[-2.; 3], [2.; 3]]));
        for bounds in [
            [[-1.1, -0.1, 0.4], [-0.9, 0.1, 0.6]],
            [[0.9, -0.1, 0.4], [1.1, 0.1, 0.6]],
            [[-0.1, -1.1, 0.4], [0.1, -0.9, 0.6]],
            [[-0.1, 0.9, 0.4], [0.1, 1.1, 0.6]],
            [[-0.1, -0.1, -0.1], [0.1, 0.1, 0.1]],
            [[-0.1, -0.1, 0.9], [0.1, 0.1, 1.1]],
        ] {
            assert!(f.visible(bounds), "straddling box {bounds:?}");
        }
    }

    #[test]
    fn perspective_near_far_camera_inside_rotation_and_aspect() {
        let projection = |aspect| Mat4::perspective_rh(90_f32.to_radians(), aspect, 1., 10.);
        let f = Frustum::new(projection(1.)).unwrap();
        for z in [-1., -10.] {
            assert!(f.visible(point([0., 0., z])));
        }
        for z in [-0.9, -10.1, 1.] {
            assert!(!f.visible(point([0., 0., z])));
        }
        assert!(f.visible([[-2., -2., -2.], [2., 2., 2.]]));
        assert!(!f.visible(point([3., 0., -2.])));
        assert!(
            Frustum::new(projection(2.))
                .unwrap()
                .visible(point([3., 0., -2.]))
        );
        let view = Mat4::look_at_rh(Vec3::new(8., 3., 5.), Vec3::new(9., 3., 5.), Vec3::Y);
        let f = Frustum::new(projection(1.) * view).unwrap();
        assert!(f.visible(point([10., 3., 5.])));
        assert!(!f.visible(point([6., 3., 5.])));
    }

    #[test]
    fn invalid_matrices_and_bounds_remain_conservative() {
        for m in [
            Mat4::ZERO,
            Mat4::from_cols(Vec4::NAN, Vec4::Y, Vec4::Z, Vec4::W),
            Mat4::from_cols(Vec4::splat(f32::INFINITY), Vec4::Y, Vec4::Z, Vec4::W),
            Mat4::from_scale(Vec3::new(1., 0., 1.)),
        ] {
            assert!(Frustum::new(m).is_none());
        }
        let f = Frustum::new(Mat4::IDENTITY).unwrap();
        assert!(f.visible([[f32::NAN; 3], [1.; 3]]));
        assert!(f.visible([[1.; 3], [0.; 3]]));
        // Uncertain f32 boundary calculations must not pop a touching object.
        assert!(f.visible(point([1. + f32::EPSILON, 0., 0.5])));
    }

    #[test]
    fn far_plane_rounding_uses_original_clip_rows_before_subtraction() {
        let m = Mat4::perspective_rh(65_f32.to_radians(), 1., 0.05, 300.);
        let p = Vec3::new(0., 0., -300.1633);
        let clip = m * p.extend(1.);
        assert!(
            clip.z <= clip.w,
            "f32 clip must retain the regression point: {clip}"
        );
        assert!(Frustum::new(m).unwrap().visible(point(p.to_array())));
        for eye in [Vec3::ZERO, Vec3::new(7000., 12., -3000.)] {
            for yaw in [
                0_f32,
                0.7,
                std::f32::consts::FRAC_PI_2,
                std::f32::consts::PI,
            ] {
                let forward = Vec3::new(yaw.sin(), 0., -yaw.cos());
                let matrix = m * Mat4::look_at_rh(eye, eye + forward, Vec3::Y);
                let frustum = Frustum::new(matrix).unwrap();
                for step in -500..=500 {
                    let p = eye + forward * (300. + step as f32 * 0.001);
                    let clip = matrix * p.extend(1.);
                    if clip.w > 0. && clip.z >= 0. && clip.z <= clip.w {
                        assert!(
                            frustum.visible(point(p.to_array())),
                            "{eye} {yaw} {step} {clip}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn transformed_visible_points_are_never_rejected() {
        // Independent clip-coordinate oracle over different camera rotations,
        // positions/aspects and world points; no plane-extraction duplication.
        for aspect in [0.5, 1., 2.4] {
            for yaw in [
                0_f32,
                0.7,
                std::f32::consts::FRAC_PI_2,
                std::f32::consts::PI,
            ] {
                let eye = Vec3::new(7000., 11., -3000.);
                let forward = Vec3::new(yaw.sin(), 0., -yaw.cos());
                let m = Mat4::perspective_rh(65_f32.to_radians(), aspect, 0.05, 300.)
                    * Mat4::look_at_rh(eye, eye + forward, Vec3::Y);
                let f = Frustum::new(m).unwrap();
                for x in -15..=15 {
                    for y in -4..=4 {
                        for z in -15..=15 {
                            let p = eye + Vec3::new(x as f32 * 7., y as f32 * 3., z as f32 * 7.);
                            let clip = m * p.extend(1.);
                            if clip.w > 0.
                                && clip.x.abs() <= clip.w
                                && clip.y.abs() <= clip.w
                                && clip.z >= 0.
                                && clip.z <= clip.w
                            {
                                assert!(f.visible(point(p.to_array())), "{aspect} {yaw} {p}");
                            }
                        }
                    }
                }
            }
        }
    }
}
