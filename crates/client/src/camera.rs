//! Presentation between fixed simulation snapshots. Never feeds positions back
//! into physics or predicts a position beyond the most recent collision result.
use crate::projection::{EYE_CONTACT_MARGIN, EYE_SWEEP_RADIUS};
use glam::Vec3;
use native_engine::{
    Aabb, PLAYER_EYE_HEIGHT, collision::StaticTriangleScene, stance::EYE_HEIGHT_LERP_RATE,
};

const EYE_SWEEP_START: f64 = 0.1;
const EYE_SWEEP_LENGTH: f64 = 1.4;

pub struct CameraMotion {
    previous: Vec3,
    current: Vec3,
}

impl CameraMotion {
    pub fn new(position: [f32; 3]) -> Self {
        Self {
            previous: Vec3::from_array(position),
            current: Vec3::from_array(position),
        }
    }
    pub fn record_tick(&mut self, position: [f32; 3]) {
        self.previous = self.current;
        self.current = Vec3::from_array(position);
    }
    pub fn sample(&self, alpha: f64) -> Vec3 {
        let alpha = if alpha.is_finite() {
            alpha.clamp(0., 1.) as f32
        } else {
            1.
        };
        self.previous.lerp(self.current, alpha)
    }
}

/// First-person eye interpolation from U3 SDK PlayerLook.cs:1234-1235 at
/// c8f74c43e229e0510f246b17c0650c050ae0d203. The collider changes height at a
/// simulation tick; this presentation state changes smoothly at render rate.
pub struct CameraHeight {
    current: f32,
}

impl CameraHeight {
    pub fn new(initial: f32) -> Self {
        Self {
            current: valid_eye_height(initial).unwrap_or(PLAYER_EYE_HEIGHT),
        }
    }

    /// Unity's Lerp clamps its interpolation factor to [0,1]. Invalid timing
    /// does not advance the interpolation or introduce a non-finite position.
    pub fn update(&mut self, target: f32, dt: f32) -> f32 {
        if let Some(target) = valid_eye_height(target)
            && dt.is_finite()
            && dt >= 0.0
        {
            let alpha = (EYE_HEIGHT_LERP_RATE * dt).clamp(0.0, 1.0);
            self.current += (target - self.current) * alpha;
        }
        self.current
    }

    pub fn height(&self) -> f32 {
        self.current
    }

    /// Source obstruction handling modifies the stored eye height, so the
    /// next frame interpolates from the constrained position. Call this after
    /// eye_position reports a ceiling cap, using eye.y - feet.y.
    pub fn limit(&mut self, max_height: f32) {
        if let Some(max_height) = valid_eye_height(max_height) {
            self.current = self.current.min(max_height);
        }
    }
}

fn valid_eye_height(height: f32) -> Option<f32> {
    (height.is_finite() && height >= 0.0).then_some(height)
}

/// Prevents the smoothed first-person eye from passing through a low ceiling
/// immediately after the body shrinks. U3 SDK PlayerLook.cs:1776-1792 sweeps a
/// radius .25 sphere upward from feet+.1 by 1.4m, ignoring initial overlaps.
/// Here a swept .25 AABB conservatively approximates that sphere on the native
/// blocking geometry; separate SDK camera layer masks are not yet imported.
/// Triangle winding does not affect the native two-sided sweep. The result is
/// (world eye position, whether a ceiling constrained the requested height).
pub fn eye_position(
    feet: Vec3,
    height: f32,
    obstacles: &(impl native_engine::BoxSource + ?Sized),
    triangles: Option<&StaticTriangleScene>,
) -> (Vec3, bool) {
    let height = valid_eye_height(height).unwrap_or(PLAYER_EYE_HEIGHT);
    let origin = [
        f64::from(feet.x),
        f64::from(feet.y) + EYE_SWEEP_START,
        f64::from(feet.z),
    ];
    let mut first = triangles.and_then(|scene| {
        scene
            .sweep_box(origin, [EYE_SWEEP_RADIUS; 3], [0.0, EYE_SWEEP_LENGTH, 0.0])
            .map(|hit| hit.fraction)
    });
    for (_, obstacle) in
        obstacles
            .view()
            .sweep(origin, [EYE_SWEEP_RADIUS; 3], [0., EYE_SWEEP_LENGTH, 0.])
    {
        if let Some(fraction) = upward_box_contact(origin, obstacle) {
            first = Some(first.map_or(fraction, |previous| previous.min(fraction)));
        }
    }
    let capped = first.map_or(height, |fraction| {
        // The swept box center at contact already equals surfaceY - radius
        // on a flat ceiling. Subtracting the radius again would lower the eye
        // by an extra .25m. A tiny native contact margin avoids f32 overlap.
        let cap = EYE_SWEEP_START + fraction * EYE_SWEEP_LENGTH - EYE_CONTACT_MARGIN;
        height.min(cap.max(0.0) as f32)
    });
    (feet + Vec3::Y * capped, capped < height)
}

/// Upward sweep against a Minkowski-expanded obstacle. Initial overlap is
/// ignored, just like SphereCast: the initial cast volume intersects the floor
/// below the feet and must still be able to discover a ceiling above it.
fn upward_box_contact(origin: [f64; 3], obstacle: &Aabb) -> Option<f64> {
    if obstacle
        .min
        .iter()
        .zip(&obstacle.max)
        .any(|(&min, &max)| !min.is_finite() || !max.is_finite() || min >= max)
    {
        return None;
    }
    let min: [f64; 3] = obstacle
        .min
        .map(|value| f64::from(value) - EYE_SWEEP_RADIUS);
    let max: [f64; 3] = obstacle
        .max
        .map(|value| f64::from(value) + EYE_SWEEP_RADIUS);
    if [0, 2]
        .into_iter()
        .any(|axis| origin[axis] < min[axis] || origin[axis] > max[axis])
    {
        return None;
    }
    let entry = (min[1] - origin[1]) / EYE_SWEEP_LENGTH;
    let exit = (max[1] - origin[1]) / EYE_SWEEP_LENGTH;
    ((0.0..=1.0).contains(&entry) && exit > 0.0).then_some(entry)
}

/// Diagnostic for the near-camera point used by stance smoke tests. This small
/// .05m box detects actual clipping; it is not proof of full view-frustum or
/// source spherecast parity. Exact contact with a surface is not an overlap.
pub fn camera_overlaps_solids(
    eye: Vec3,
    obstacles: &(impl native_engine::BoxSource + ?Sized),
    triangles: Option<&StaticTriangleScene>,
) -> bool {
    const HALF_SIZE: f64 = 0.05;
    if !eye.is_finite() {
        return true;
    }
    let center = eye.to_array().map(f64::from);
    obstacles
        .view()
        .sweep(center, [HALF_SIZE; 3], [0.; 3])
        .any(|(_, obstacle)| {
            (0..3).all(|axis| {
                center[axis] + HALF_SIZE > f64::from(obstacle.min[axis])
                    && center[axis] - HALF_SIZE < f64::from(obstacle.max[axis])
            })
        })
        || triangles.is_some_and(|scene| scene.first_overlap_box(center, [HALF_SIZE; 3]).is_some())
}

pub(crate) mod character_framing;
pub(crate) mod lean;
pub(crate) mod obstruction;
pub(crate) mod third;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_at_144_and_240_hz_has_no_fixed_tick_plateaus() {
        for hz in [144, 240] {
            let mut motion = CameraMotion::new([0.; 3]);
            let mut ticks = 0;
            let mut previous = 0.;
            let step = 1. / 60.;
            for frame in 1..=hz {
                let time = frame as f64 / hz as f64;
                let due = (time / step + 1e-10).floor() as u32;
                while ticks < due {
                    ticks += 1;
                    motion.record_tick([ticks as f32 * 7. / 60., 0., 0.]);
                }
                let sample = motion.sample((time - ticks as f64 * step) / step).x;
                let expected = (7. * (time - step)).max(0.) as f32;
                assert!(
                    (sample - expected).abs() < 0.00001,
                    "{hz}Hz frame {frame}: {sample} vs {expected}"
                );
                if time > step + 1. / hz as f64 {
                    assert!(
                        (sample - previous - 7. / hz as f32).abs() < 0.00001,
                        "A rendered frame stalled or jumped at {hz}Hz"
                    );
                }
                previous = sample;
            }
            assert_eq!(
                ticks, 60,
                "render frequency must not change simulation speed"
            );
        }
    }

    #[test]
    fn presentation_stops_at_collision_result_and_never_extrapolates() {
        let mut motion = CameraMotion::new([0., 5., 0.]);
        motion.record_tick([0.1, 5., 0.]);
        for alpha in [-1., 0., 0.5, 1., 2., f64::NAN] {
            let p = motion.sample(alpha);
            assert!((0. ..=0.1).contains(&p.x));
            assert_eq!(p.y, 5.);
        }
        motion.record_tick([0.1, 5., 0.]);
        assert_eq!(motion.sample(0.5), Vec3::new(0.1, 5., 0.));
    }

    fn ceiling(height: f32) -> Aabb {
        Aabb {
            min: [-3.0, height, -3.0],
            max: [3.0, height + 0.25, 3.0],
        }
    }

    fn plane_at_height(height: f32) -> Vec<[[f32; 3]; 3]> {
        vec![
            [
                [-3.0, height, -3.0],
                [3.0, height, -3.0],
                [3.0, height, 3.0],
            ],
            [
                [-3.0, height, -3.0],
                [3.0, height, 3.0],
                [-3.0, height, 3.0],
            ],
        ]
    }

    #[test]
    fn eye_height_uses_source_lerp_and_feedback_from_ceiling_constraint() {
        let mut height = CameraHeight::new(1.75);
        let first = height.update(1.2, 1.0 / 60.0);
        assert!((first - (1.75 + (1.2 - 1.75) * 4.0 / 60.0)).abs() < 0.000001);
        assert_eq!(height.update(0.35, 0.0), first);
        assert_eq!(height.update(0.35, f32::NAN), first);
        assert_eq!(height.update(0.35, -1.0), first);
        assert_eq!(height.update(f32::NAN, 1.0), first);
        assert!((height.update(0.35, 1.0) - 0.35).abs() < 0.000001);
        height.limit(0.3);
        let after_cap = height.update(1.75, 1.0 / 60.0);
        assert!((after_cap - (0.3 + (1.75 - 0.3) * 4.0 / 60.0)).abs() < 0.000001);
        assert_eq!(CameraHeight::new(f32::NAN).update(1.75, 0.0), 1.75);
    }

    #[test]
    fn rapid_body_shrink_cannot_leave_camera_above_low_aabb_or_triangle_ceiling() {
        for (clearance, target) in [(1.5, 1.2), (1.05, 0.35)] {
            let obstacle = ceiling(clearance);
            let scene = StaticTriangleScene::new(plane_at_height(clearance)).unwrap();
            for use_triangles in [false, true] {
                let mut height = CameraHeight::new(1.75);
                for frame in 0..240 {
                    let requested = height.update(target, 1.0 / 240.0);
                    let (eye, clamped) = eye_position(
                        Vec3::ZERO,
                        requested,
                        if use_triangles {
                            &[][..]
                        } else {
                            std::slice::from_ref(&obstacle)
                        },
                        use_triangles.then_some(&scene),
                    );
                    assert!(eye.y + EYE_SWEEP_RADIUS as f32 <= clearance);
                    assert!(
                        scene
                            .first_overlap_box(eye.to_array().map(f64::from), [EYE_SWEEP_RADIUS; 3])
                            .is_none()
                    );
                    if frame == 0 {
                        assert!(clamped);
                        assert!((eye.y - (clearance - 0.25)).abs() < 0.0002);
                    }
                    if clamped {
                        height.limit(eye.y);
                    }
                }
            }
        }
    }

    #[test]
    fn upward_camera_sweep_ignores_initial_floor_overlap_and_selects_nearest_ceiling() {
        let floor = Aabb {
            min: [-3.0, -1.0, -3.0],
            max: [3.0, 0.0, 3.0],
        };
        let floor_scene = StaticTriangleScene::new(plane_at_height(0.0)).unwrap();
        assert_eq!(
            eye_position(
                Vec3::ZERO,
                1.75,
                std::slice::from_ref(&floor),
                Some(&floor_scene)
            ),
            (Vec3::new(0.0, 1.75, 0.0), false)
        );
        let obstacles = [floor, ceiling(1.5), ceiling(1.05)];
        let (eye, clamped) = eye_position(Vec3::ZERO, 1.75, &obstacles, Some(&floor_scene));
        assert!(clamped);
        assert!((eye.y - 0.8).abs() < 0.0002);
    }

    #[test]
    fn sloped_triangle_ceiling_blocks_camera_from_either_winding() {
        let vertices = [
            [[-2.0, 0.9, -2.0], [2.0, 1.7, -2.0], [2.0, 1.7, 2.0]],
            [[-2.0, 0.9, -2.0], [2.0, 1.7, 2.0], [-2.0, 0.9, 2.0]],
        ];
        let mut previous = None;
        for reverse in [false, true] {
            let triangles = vertices
                .iter()
                .map(|triangle| {
                    let mut triangle = *triangle;
                    if reverse {
                        triangle.swap(1, 2);
                    }
                    triangle
                })
                .collect();
            let scene = StaticTriangleScene::new(triangles).unwrap();
            let (eye, clamped) = eye_position(Vec3::ZERO, 1.75, &[], Some(&scene));
            assert!(clamped);
            // At X=-.25 the sloped ceiling reaches Y=1.25; the conservative
            // box must leave its upper corner below that surface.
            assert!((eye.y - 1.0).abs() < 0.0002);
            assert!(
                scene
                    .first_overlap_box(eye.to_array().map(f64::from), [EYE_SWEEP_RADIUS; 3])
                    .is_none()
            );
            if let Some(previous) = previous {
                assert_eq!(eye, previous);
            }
            previous = Some(eye);
        }
    }

    #[test]
    fn near_camera_diagnostic_detects_clipping_and_accepts_low_clear_eye() {
        let ceiling = ceiling(1.05);
        let scene = StaticTriangleScene::new(plane_at_height(1.05)).unwrap();
        let floor = Aabb {
            min: [-3.0, -1.0, -3.0],
            max: [3.0, 0.0, 3.0],
        };
        for use_triangles in [false, true] {
            let obstacles = if use_triangles {
                std::slice::from_ref(&floor)
            } else {
                std::slice::from_ref(&ceiling)
            };
            let triangles = use_triangles.then_some(&scene);
            assert!(camera_overlaps_solids(
                Vec3::new(0.0, 1.05, 0.0),
                obstacles,
                triangles,
            ));
            assert!(!camera_overlaps_solids(
                Vec3::new(0.0, 0.35, 0.0),
                obstacles,
                triangles,
            ));
            let (eye, clamped) = eye_position(Vec3::ZERO, 1.75, obstacles, triangles);
            assert!(clamped);
            assert!(!camera_overlaps_solids(eye, obstacles, triangles));
        }
        assert!(camera_overlaps_solids(Vec3::NAN, &[], None));
    }
}
