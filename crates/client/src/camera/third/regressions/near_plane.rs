//! Player near plane at walls. See GPU-038.md for U3 SDK c8f74c43 sources,
//! the native projection and the known first-person overhang failure.
use super::{
    Aabb, Follow, Frame, KeyCode, PlayerStance, RATES, Start, StaticTriangleScene, Vec3, View,
    frame,
};
use crate::camera::{CameraHeight, CameraMotion, eye_position};
use crate::renderer::PLAYER_FOV;
use glam::DVec3;
use native_engine::{collision::Capsule, stance::STANCE_RADIUS};

// Retain the renderer's two-level PLAYER_FOV import in this CPU test.
#[path = "../../../renderer/character"]
mod character {
    #[allow(
        dead_code,
        clippy::duplicate_mod,
        reason = "Exercise the actual private player projection without widening the renderer API"
    )]
    mod plan;
    pub(super) use plan::validate_player_camera;
}

const WIDE: [u32; 2] = [3440, 1440];
const HD: [u32; 2] = [1920, 1080];
const EPS_M: f64 = 5e-6;

struct Plane {
    center: DVec3,
    corners: [DVec3; 4],
}

impl Plane {
    fn new(view: View, size: [u32; 2]) -> Self {
        let vp = character::validate_player_camera(view.eye, view.target, size)
            .unwrap()
            .as_dmat4();
        let inverse = vp.inverse();
        let eye = view.eye.as_dvec3();
        let forward = (view.target.as_dvec3() - eye).normalize();
        let right = forward.cross(DVec3::Y).normalize();
        let up = right.cross(forward);
        // Independent extents at 80 mm, vertical 100 degrees. The projected
        // Y flip changes corner labels on screen but leaves the rectangle intact.
        let half_y = 0.08 * 50_f64.to_radians().tan();
        let half_x = half_y * f64::from(size[0]) / f64::from(size[1]);
        let unproject = |x, y| {
            let point = inverse.project_point3(DVec3::new(x, y, 0.));
            let expected = eye + 0.08 * forward + x * half_x * right + y * half_y * up;
            assert!(
                point.distance(expected) < EPS_M,
                "{point:?} vs {expected:?}"
            );
            point
        };
        let far = vp.project_point3(eye + forward * 300.);
        assert!((far.z - 1.).abs() < 2e-7);
        Self {
            center: unproject(0., 0.),
            corners: [
                unproject(-1., -1.),
                unproject(1., -1.),
                unproject(1., 1.),
                unproject(-1., 1.),
            ],
        }
    }

    // Clip the whole rectangle against all six closed half-spaces. This also
    // handles a zero-thickness sheet and intersections with no corner inside.
    fn intersects(&self, solid: &Aabb) -> bool {
        let mut polygon = self.corners.to_vec();
        let mut clipped = Vec::with_capacity(10);
        for axis in 0..3 {
            for (bound, sign) in [(solid.min[axis], 1.), (solid.max[axis], -1.)] {
                let distance = |p: DVec3| (p[axis] - f64::from(bound)) * sign;
                let mut a = *polygon.last().unwrap();
                for &b in &polygon {
                    let (da, db) = (distance(a), distance(b));
                    if (da < 0.) != (db < 0.) {
                        clipped.push(a.lerp(b, da / (da - db)));
                    }
                    if db >= 0. {
                        clipped.push(b);
                    }
                    a = b;
                }
                if clipped.is_empty() {
                    return false;
                }
                std::mem::swap(&mut polygon, &mut clipped);
                clipped.clear();
            }
        }
        true
    }

    // Positive on the intended side of an axis-aligned face. The extreme
    // corner also detects passage beyond an entire thin wall in one step.
    fn gap(&self, axis: usize, face: f32, below: bool) -> f64 {
        let sign = if below { 1. } else { -1. };
        self.corners
            .iter()
            .map(|p| sign * (f64::from(face) - p[axis]))
            .fold(f64::INFINITY, f64::min)
    }
}

fn inside(p: DVec3, b: &Aabb) -> bool {
    (0..3).all(|i| (f64::from(b.min[i])..=f64::from(b.max[i])).contains(&p[i]))
}

#[test]
fn detects_a_patch_inside_the_frame_and_a_fully_crossed_sheet() {
    let v = Follow::new(Start::First).update(frame(60, Vec3::ZERO, PlayerStance::Stand));
    for size in [HD, WIDE] {
        let plane = Plane::new(v, size);
        let mut patch = Aabb {
            min: [0.04, 1.77, -0.081],
            max: [0.06, 1.79, -0.079],
        };
        assert!(!inside(plane.center, &patch));
        assert!(plane.corners.iter().all(|&p| !inside(p, &patch)));
        assert!(plane.intersects(&patch));
        patch.min[2] += 0.01;
        patch.max[2] += 0.01;
        assert!(!plane.intersects(&patch));
        assert!(plane.gap(2, patch.max[2], false) < 0.);
    }
}

// Characterization of an actual failure. The capsule fits under this lip.
// The first-person vertical sweep misses it laterally by 2 mm. Keep the
// signed error visible until the owner changes the camera in a separate task.
#[test]
fn reproduces_first_person_clipping_at_a_thin_overhang_in_ultrawide() {
    let lip = Aabb {
        min: [0.252, 1.17, -0.03],
        max: [0.256, 1.25, 0.03],
    };
    let walls = [
        lip,
        Aabb {
            min: [-4., 0., 0.41],
            max: [4., 3., 0.42],
        },
    ];
    let lip = &walls[0];
    let stance = PlayerStance::Crouch;
    let capsule = Capsule::new(
        [0.; 3],
        f64::from(stance.native_height()),
        f64::from(STANCE_RADIUS),
    )
    .unwrap();
    assert!(walls.iter().all(|w| !capsule.overlaps_aabb(w)));
    for hz in RATES {
        for start in [Start::First, Start::Right] {
            let mut camera = Follow::new(start);
            let solids = if start == Start::First {
                &walls[..1]
            } else {
                &walls[..]
            };
            let (eye, clamped) = eye_position(Vec3::ZERO, stance.eye_height(), solids, None);
            assert!(!clamped);
            let v = camera.update(Frame {
                eye,
                yaw: 28.65438_f32.to_radians(),
                pitch: -50_f32.to_radians(),
                obstacles: solids,
                ..frame(hz, Vec3::ZERO, stance)
            });
            assert!(!v.show_body && v.eye == eye && v.constrained == (start == Start::Right));
            let hd = Plane::new(v, HD);
            let wide = Plane::new(v, WIDE);
            let gap = hd.gap(0, lip.min[0], true);
            let entrance = wide.gap(0, lip.min[0], true);
            let exit = wide.gap(0, lip.max[0], true);
            assert!(!hd.intersects(lip) && gap > 0.043);
            assert!(!inside(wide.center, lip) && wide.corners.iter().all(|&p| !inside(p, lip)));
            assert!(wide.intersects(lip));
            assert!((entrance + 0.007544182).abs() < EPS_M && (exit + 0.003544182).abs() < EPS_M);
            // Half a pixel in from each edge. Show that the ray to a real
            // sample crosses both faces before reaching the near rectangle.
            let [_, bottom, corner, left] = wide.corners;
            let pixel = corner
                + (left - corner) / (2. * f64::from(WIDE[0]))
                + (bottom - corner) / (2. * f64::from(WIDE[1]));
            let origin = eye.as_dvec3();
            for x in [lip.min[0], lip.max[0]] {
                let t = (f64::from(x) - origin.x) / (pixel.x - origin.x);
                assert!(0. < t && t < 1.);
                let hit = origin.lerp(pixel, t);
                for axis in [1, 2] {
                    assert!(
                        hit[axis] > f64::from(lip.min[axis])
                            && hit[axis] < f64::from(lip.max[axis])
                    );
                }
            }
            eprintln!(
                "known first-person clipping hz={hz} start={start:?} eye={eye:?} hd_mm={:.5} wide_mm={:.5} beyond_mm={:.5} pixel_beyond_mm={:.5}",
                gap * 1000.,
                entrance * 1000.,
                -exit * 1000.,
                (pixel.x - f64::from(lip.max[0])) * 1000.
            );
        }
    }
}

fn update_eye(height: &mut CameraHeight, frame: &mut Frame<'_>) -> bool {
    let desired = height.update(frame.stance.eye_height(), frame.dt);
    let (eye, clamped) = eye_position(frame.feet, desired, frame.obstacles, frame.triangles);
    if clamped {
        height.limit(eye.y - frame.feet.y);
    }
    frame.eye = eye;
    clamped
}

#[derive(Default)]
struct Minimum {
    samples: usize,
    mm: f64,
    eye: [f32; 3],
    frame: usize,
    face: &'static str,
}

impl Minimum {
    fn record(&mut self, step: usize, v: View, gap: f64, face: &'static str) {
        if self.samples == 0 || gap * 1000. < self.mm {
            self.mm = gap * 1000.;
            self.eye = v.eye.to_array();
            self.frame = step;
            self.face = face;
        }
        self.samples += 1;
    }

    fn report(&self, hz: usize, width: u32, mode: &str) {
        assert!(self.samples > 0);
        eprintln!(
            "plane hz={hz} width={width} mode={mode} n={} mm={:.6} eye={:?} frame={} face={}",
            self.samples, self.mm, self.eye, self.frame, self.face
        );
    }
}

fn trajectory(tick: usize) -> [f32; 3] {
    // At 60 simulation ticks/s approach the corner three times in six
    // seconds. A standing capsule still has 10 mm of horizontal clearance.
    let d = 0.41 + (tick % 120).abs_diff(60) as f32 / 30.;
    [-d, 0., -d]
}

#[test]
fn approach_and_leave_corner_during_fast_shoulder_changes_and_height_transitions() {
    // z=0 is an actual two-triangle sheet. Its exact union is the zero-depth
    // box used only by the independent plane test. x=0 bounds the other wall.
    let [a, b, c, d] = [[-8., -3., 0.], [8., -3., 0.], [8., 6., 0.], [-8., 6., 0.]];
    let sheet = StaticTriangleScene::new(vec![[a, b, c], [a, c, d]]).unwrap();
    let z_wall = Aabb { min: a, max: c };
    let solids = [
        Aabb {
            min: [0., -3., -8.],
            max: [0.01, 6., 8.],
        },
        Aabb {
            min: [-8., -0.01, -8.],
            max: [8., 0., 8.],
        },
    ];
    use PlayerStance::{Crouch, Prone, Stand};
    for hz in RATES {
        for size in [HD, WIDE] {
            let [mut body, mut fallback, mut manual] = [(); 3].map(|_| Minimum::default());
            for start in [Start::Right, Start::First] {
                let mut camera = Follow::new(start);
                let mut height = CameraHeight::new(Stand.eye_height());
                let mut motion = CameraMotion::new(trajectory(0));
                let mut recorded = 0;
                let mut shoulder_sign_changes = 0;
                let mut side = 1_f32;
                let mut visible = start == Start::Right;
                let mut returns = 0;
                let mut limited = [false; 2];
                for i in 1..=6 * hz {
                    let tick = i * 60 / hz;
                    while recorded < tick {
                        recorded += 1;
                        motion.record_tick(trajectory(recorded));
                    }
                    let feet = motion.sample((i * 60 % hz) as f64 / hz as f64);
                    let stance = [Stand, Crouch, Prone, Prone, Crouch, Stand][(i - 1) / hz];
                    let limit = stance.pitch_limits_radians()[1].min(1.569);
                    let phase = std::f32::consts::PI * i as f32 / hz as f32;
                    let mut f = Frame {
                        yaw: std::f32::consts::FRAC_PI_4 * ((0.5 * phase).sin() - 1.),
                        pitch: limit * phase.sin(),
                        obstacles: &solids,
                        triangles: Some(&sheet),
                        ..frame(hz, feet, stance)
                    };
                    assert!(!update_eye(&mut height, &mut f));
                    let eye = f.eye;
                    // Q/E alternate six times per second at all three rates.
                    let interval = hz / 6;
                    if (i - 1) % interval == 0 {
                        camera.press(if ((i - 1) / interval) % 2 == 0 {
                            KeyCode::KeyQ
                        } else {
                            KeyCode::KeyE
                        });
                    }
                    let v = camera.update(f);
                    shoulder_sign_changes += usize::from(v.shoulder * side < 0.);
                    side = v.shoulder;
                    returns += usize::from(!visible && v.show_body);
                    visible = v.show_body;
                    let mode = if v.show_body {
                        assert_eq!(start, Start::Right);
                        limited[0] |= v.constrained && v.eye.x > -0.393;
                        limited[1] |= v.constrained && v.eye.z > -0.393;
                        &mut body
                    } else {
                        assert_eq!(v.eye, eye);
                        assert_eq!(v.constrained, start == Start::Right);
                        assert_eq!(v.distance, 0.);
                        if v.constrained {
                            &mut fallback
                        } else {
                            &mut manual
                        }
                    };
                    let plane = Plane::new(v, size);
                    let mut closest = (f64::INFINITY, "");
                    for (axis, below, solid, name) in [
                        (0, true, &solids[0], "wall"),
                        (2, true, &z_wall, "sheet"),
                        (1, false, &solids[1], "floor"),
                    ] {
                        // Each broad face fully spans the projected corners.
                        // A signed support gap therefore measures true clearance.
                        let face = if below {
                            solid.min[axis]
                        } else {
                            solid.max[axis]
                        };
                        let gap = plane.gap(axis, face, below);
                        let center_gap = if below {
                            face - v.eye[axis]
                        } else {
                            v.eye[axis] - face
                        };
                        for k in 0..3 {
                            if k != axis {
                                let span = f64::from(solid.min[k])..=f64::from(solid.max[k]);
                                assert!(plane.corners.iter().all(|p| span.contains(&p[k])));
                            }
                        }
                        assert!(center_gap >= (if visible { 0.39 } else { 0.25 }) - 1e-5);
                        assert!(
                            gap > EPS_M && !plane.intersects(solid),
                            "{hz} {size:?} {i} {name} {gap} {v:?}"
                        );
                        if gap < closest.0 {
                            closest = (gap, name);
                        }
                    }
                    mode.record(i, v, closest.0, closest.1);
                }
                if start == Start::Right {
                    assert_eq!(limited, [true; 2]);
                    assert!(returns >= 3 && visible);
                    assert_eq!(shoulder_sign_changes, 36);
                } else {
                    assert_eq!(shoulder_sign_changes, 0);
                }
            }
            assert_eq!(body.samples + fallback.samples, 6 * hz);
            assert_eq!(manual.samples, 6 * hz);
            body.report(hz, size[0], "third");
            fallback.report(hz, size[0], "auto");
            manual.report(hz, size[0], "manual");
        }
    }
}

#[test]
fn thin_low_ceilings_cap_the_smoothed_eye_on_the_first_frame() {
    for hz in RATES {
        for size in [HD, WIDE] {
            let mut min = Minimum::default();
            for (stance, roof) in [(PlayerStance::Crouch, 1.30), (PlayerStance::Prone, 0.90)] {
                let solids = [Aabb {
                    min: [-5., roof, -5.],
                    max: [5., roof + 0.01, 5.],
                }];
                let mut camera = Follow::new(Start::First);
                let mut height = CameraHeight::new(PlayerStance::Stand.eye_height());
                for i in 1..=hz {
                    let mut f = Frame {
                        pitch: 40_f32.to_radians().min(stance.pitch_limits_radians()[1]),
                        obstacles: &solids,
                        ..frame(hz, Vec3::ZERO, stance)
                    };
                    let limited = update_eye(&mut height, &mut f);
                    let v = camera.update(f);
                    assert!(!v.show_body && !v.constrained);
                    if i == 1 {
                        assert!(limited);
                        assert!((roof - v.eye.y - 0.2501).abs() < 1e-6);
                    }
                    let plane = Plane::new(v, size);
                    let gap = plane.gap(1, roof, true);
                    assert!(gap >= 0.2501 - 0.08 / 50_f64.to_radians().cos() - EPS_M);
                    assert!(!plane.intersects(&solids[0]));
                    min.record(i, v, gap, stance.as_str());
                }
            }
            min.report(hz, size[0], "ceiling");
        }
    }
}
