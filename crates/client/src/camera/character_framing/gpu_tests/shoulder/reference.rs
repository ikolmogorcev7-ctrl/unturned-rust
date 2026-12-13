//! Authored world-space controls for a wide, moving two-part shoulder view.
use native_engine::rig::Affine;
use serde::Serialize;

pub(super) const EXTENT: [u32; 2] = [860, 360];
pub(super) const TINTS: [[f32; 4]; 2] = [[0.75, 0.125, 0.25, 1.], [0.125, 0.375, 0.75, 1.]];
pub(super) const INDICES: [[u32; 12]; 2] = [[0, 1, 2, 0, 3, 1, 1, 3, 2, 2, 3, 0]; 2];
pub(super) const PATCH_RADIUS: u32 = 1;

type Point = [f64; 3];
type Scene = [[Point; 4]; 2];
type LocalMeshes = [[[f32; 3]; 4]; 2];
const MIN_EDGE_PX: f64 = 2.5;
const MIN_DEPTH_NDC: f64 = 0.00025;
const NEAR: f64 = 0.05;
const FAR: f64 = 300.;

const A_LOCAL: LocalMeshes = [
    [
        [-4., -1., 1.],
        [-1., -1., 1.5],
        [-2.625, 1.75, 1.25],
        [-2.5, -0.5, -1.25],
    ],
    [
        [0.5, -1.125, 0.75],
        [3.25, -0.75, 0.125],
        [1.75, 1.375, 0.5],
        [1.5, 0., -2.25],
    ],
];
const B_LOCAL: LocalMeshes = [
    A_LOCAL[0],
    [
        [1.75, -1.75, 2.25],
        [4.5, -1.375, 1.625],
        [3., 0.75, 2.],
        [2.75, -0.625, -0.75],
    ],
];

#[derive(Clone, Copy)]
pub(super) struct Phase {
    pub(super) label: &'static str,
    pub(super) eye: [f32; 3],
    pub(super) target: [f32; 3],
    pub(super) model_rows: [f32; 16],
    pub(super) positions: LocalMeshes,
}

const A: Phase = Phase {
    label: "right",
    eye: [3.875, 2.25, 8.5],
    target: [0., 0.125, 0.],
    model_rows: [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ],
    positions: A_LOCAL,
};
const B: Phase = Phase {
    label: "left",
    eye: [12.5, 3.25, 1.875],
    target: [4., 1.125, -2.],
    // Both meshes use the same quarter turn around Y and world translation.
    model_rows: [
        0., 0., 1., 4., 0., 1., 0., 1., -1., 0., 0., -2., 0., 0., 0., 1.,
    ],
    positions: B_LOCAL,
};
pub(super) const PHASES: [Phase; 3] = [
    A,
    B,
    Phase {
        label: "right-restored",
        ..A
    },
];

// These world coordinates are written separately from the input matrices.
// The oracle does not transform geometry with a production matrix.
const WORLD_A: Scene = [
    [
        [-4., -1., 1.],
        [-1., -1., 1.5],
        [-2.625, 1.75, 1.25],
        [-2.5, -0.5, -1.25],
    ],
    [
        [0.5, -1.125, 0.75],
        [3.25, -0.75, 0.125],
        [1.75, 1.375, 0.5],
        [1.5, 0., -2.25],
    ],
];
const WORLD_B: Scene = [
    [
        [5., 0., 2.],
        [5.5, 0., -1.],
        [5.25, 2.75, 0.625],
        [2.75, 0.5, 0.5],
    ],
    [
        [6.25, -0.75, -3.75],
        [5.625, -0.375, -6.5],
        [6., 1.75, -5.],
        [3.25, 0.375, -4.75],
    ],
];
const WORLD: [Scene; 3] = [WORLD_A, WORLD_B, WORLD_A];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Surface {
    Clear,
    Red,
    Blue,
}
use Surface::{Blue, Clear, Red};

impl Surface {
    fn rgba(self) -> [u8; 4] {
        // Standard sRGB transfer rounded once from the explicit linear colors.
        match self {
            Clear => [162, 203, 230, 255],
            Red => [225, 99, 137, 255],
            Blue => [99, 165, 225, 255],
        }
    }

    fn rgb_tolerance(self) -> u8 {
        if self == Clear { 1 } else { 2 }
    }
}

#[derive(Serialize)]
pub(super) struct Control {
    pub(super) label: &'static str,
    pub(super) center: [u32; 2],
    pub(super) expected: [[u8; 4]; 3],
    pub(super) rgb_tolerance: [u8; 3],
    pub(super) minimum_edge_margin_px: f64,
    pub(super) minimum_depth_margin_ndc: Option<f64>,
}

type Site = (&'static str, [u32; 2], [Surface; 3]);
const SITES: [Site; 7] = [
    ("clear", [24, 24], [Clear; 3]),
    ("red in both shoulders", [341, 184], [Red; 3]),
    ("blue in both shoulders", [510, 214], [Blue; 3]),
    ("left shoulder red", [354, 221], [Clear, Red, Clear]),
    ("moving element blue", [534, 173], [Clear, Blue, Clear]),
    (
        "moving element vacates old coverage",
        [472, 201],
        [Blue, Clear, Blue],
    ),
    ("wide aspect clear", [305, 221], [Clear; 3]),
];

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|axis| a[axis] - b[axis])
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(vector: Point) -> Point {
    let length = dot(vector, vector).sqrt();
    assert!(length > 0.);
    vector.map(|component| component / length)
}

fn depth_ndc(distance: f64) -> f64 {
    FAR / (FAR - NEAR) - FAR * NEAR / ((FAR - NEAR) * distance)
}

struct Camera {
    eye: Point,
    forward: Point,
    right: Point,
    up: Point,
    focal_x: f64,
    focal_y: f64,
}

impl Camera {
    fn new(eye: [f32; 3], target: [f32; 3], projection_aspect: f64) -> Self {
        let eye = eye.map(f64::from);
        let forward = unit(sub(target.map(f64::from), eye));
        let right = unit(cross(forward, [0., 1., 0.]));
        let up = cross(right, forward);
        let focal = 1. / (65_f64.to_radians() / 2.).tan();
        let [width, height] = EXTENT.map(f64::from);
        Self {
            eye,
            forward,
            right,
            up,
            focal_x: width * focal / (2. * projection_aspect),
            focal_y: height * focal / 2.,
        }
    }

    fn project(&self, scene: Scene) -> Scene {
        let [width, height] = EXTENT.map(f64::from);
        scene.map(|mesh| {
            mesh.map(|point| {
                let relative = sub(point, self.eye);
                let distance = dot(relative, self.forward);
                assert!(distance > NEAR && distance < FAR);
                [
                    width / 2. + self.focal_x * dot(relative, self.right) / distance,
                    height / 2. - self.focal_y * dot(relative, self.up) / distance,
                    depth_ndc(distance),
                ]
            })
        })
    }

    fn ray(&self, [x, y]: [u32; 2]) -> Point {
        let [width, height] = EXTENT.map(f64::from);
        let horizontal = (f64::from(x) + 0.5 - width / 2.) / self.focal_x;
        let vertical = (height / 2. - (f64::from(y) + 0.5)) / self.focal_y;
        // The ray has unit forward component, so the intersection parameter
        // is the view-axis distance used by the near/far projection.
        std::array::from_fn(|axis| {
            self.forward[axis] + horizontal * self.right[axis] + vertical * self.up[axis]
        })
    }

    fn sample(&self, scene: Scene, pixel: [u32; 2]) -> (Surface, Option<f64>) {
        let ray = self.ray(pixel);
        let depths: [Option<f64>; 2] = std::array::from_fn(|mesh| {
            INDICES[mesh]
                .chunks_exact(3)
                .filter_map(|indices| {
                    intersect(
                        self.eye,
                        ray,
                        [indices[0], indices[1], indices[2]]
                            .map(|index| scene[mesh][index as usize]),
                    )
                })
                .min_by(f64::total_cmp)
        });
        match depths {
            [None, None] => (Clear, None),
            [Some(_), None] => (Red, None),
            [None, Some(_)] => (Blue, None),
            [Some(a), Some(b)] => {
                let gap = (depth_ndc(a) - depth_ndc(b)).abs();
                assert!(gap >= MIN_DEPTH_NDC, "ambiguous depth at pixel {pixel:?}");
                (if a < b { Red } else { Blue }, Some(gap))
            }
        }
    }
}

fn camera_for(phase: Phase) -> Camera {
    Camera::new(
        phase.eye,
        phase.target,
        f64::from(EXTENT[0]) / f64::from(EXTENT[1]),
    )
}

/// View independently projected from explicit world vertices, in x/y/NDC depth.
pub(super) fn projected_vertices(phase_index: usize) -> Scene {
    camera_for(PHASES[phase_index]).project(WORLD[phase_index])
}

/// Double-sided world-space ray intersection, matching the diagnostic cull mode.
fn intersect(eye: Point, ray: Point, [a, b, c]: [Point; 3]) -> Option<f64> {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ray_cross_ac = cross(ray, ac);
    let determinant = dot(ab, ray_cross_ac);
    if determinant.abs() < 1e-12 {
        return None;
    }
    let origin_from_a = sub(eye, a);
    let u = dot(origin_from_a, ray_cross_ac) / determinant;
    let origin_cross_ab = cross(origin_from_a, ab);
    let v = dot(ray, origin_cross_ab) / determinant;
    let distance = dot(ac, origin_cross_ab) / determinant;
    (u >= 0. && v >= 0. && u + v <= 1. && distance > NEAR && distance < FAR).then_some(distance)
}

fn edge_margin(projected: Scene, [x, y]: [u32; 2]) -> f64 {
    let point = [f64::from(x) + 0.5, f64::from(y) + 0.5];
    let mut margin = f64::INFINITY;
    for mesh in projected {
        for (start, end) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
            let [a, b] = [mesh[start], mesh[end]];
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let signed_area = dx * (point[1] - a[1]) - dy * (point[0] - a[0]);
            margin = margin.min(signed_area.abs() / dx.hypot(dy));
        }
    }
    margin
}

fn patch_pixels([cx, cy]: [u32; 2]) -> impl Iterator<Item = [u32; 2]> {
    (cy - PATCH_RADIUS..=cy + PATCH_RADIUS)
        .flat_map(move |y| (cx - PATCH_RADIUS..=cx + PATCH_RADIUS).map(move |x| [x, y]))
}

pub(super) fn controls() -> [Control; SITES.len()] {
    let views = PHASES.map(camera_for);
    let projected = std::array::from_fn::<_, 3, _>(projected_vertices);
    SITES.map(|(label, center, expected)| {
        let mut minimum_edge_margin_px = f64::INFINITY;
        let mut minimum_depth_margin_ndc = None;
        for phase in 0..PHASES.len() {
            for pixel in patch_pixels(center) {
                let (surface, gap) = views[phase].sample(WORLD[phase], pixel);
                assert_eq!(surface, expected[phase], "{label} phase {phase} {pixel:?}");
                let margin = edge_margin(projected[phase], pixel);
                assert!(margin >= MIN_EDGE_PX, "{label} edge margin {margin}");
                minimum_edge_margin_px = minimum_edge_margin_px.min(margin);
                if let Some(gap) = gap {
                    minimum_depth_margin_ndc =
                        Some(minimum_depth_margin_ndc.map_or(gap, |old: f64| old.min(gap)));
                }
            }
        }
        Control {
            label,
            center,
            expected: expected.map(Surface::rgba),
            rgb_tolerance: expected.map(Surface::rgb_tolerance),
            minimum_edge_margin_px,
            minimum_depth_margin_ndc,
        }
    })
}

#[test]
fn authored_shape_stays_in_frame_and_switching_shoulders_has_parallax() {
    assert_eq!(EXTENT[0] * 1440, EXTENT[1] * 3440);
    assert_ne!(A.eye, B.eye);
    assert_ne!(A.target, B.target);
    assert_ne!(A.model_rows, B.model_rows);
    assert_eq!(A.positions[0], B.positions[0]);
    for (before, after) in A.positions[1].into_iter().zip(B.positions[1]) {
        assert_eq!(
            sub(after.map(f64::from), before.map(f64::from)),
            [1.25, -0.625, 1.5]
        );
    }
    // Inverse of the explicit common placement preserves the intended offset
    // from the same local target while only the signed lateral side changes.
    let local = |[x, y, z]: [f32; 3]| [-z - 2., y - 1., x - 4.];
    assert_eq!(local(B.eye), [-A.eye[0], A.eye[1], A.eye[2]]);
    assert_eq!(local(B.target), A.target);
    for (phase_index, phase) in PHASES.into_iter().enumerate() {
        let model = Affine::from_rows(phase.model_rows).unwrap();
        for (mesh, expected) in phase.positions.into_iter().zip(WORLD[phase_index]) {
            // This verification checks the explicit inputs. The oracle above
            // always uses its independently authored literal world vertices.
            for (point, world) in mesh.into_iter().zip(expected) {
                assert_eq!(model.transform_point(point).unwrap().map(f64::from), world);
            }
            let [a, b, c, d] = expected;
            assert!(dot(cross(sub(b, a), sub(c, a)), sub(d, a)).abs() > 1.);
        }
        for [x, y, z] in projected_vertices(phase_index).into_iter().flatten() {
            assert!(x > 290. && x < f64::from(EXTENT[0]) - 290.);
            assert!(y > 110. && y < f64::from(EXTENT[1]) - 110.);
            assert!(z > 0. && z < 1.);
        }
    }
    let [a_red, _] = projected_vertices(0);
    let [b_red, _] = projected_vertices(1);
    let front_shift = b_red[0][0] - a_red[0][0];
    let rear_shift = b_red[3][0] - a_red[3][0];
    assert!((front_shift - rear_shift).abs() > 20.);
    assert_eq!(projected_vertices(0), projected_vertices(2));
    let patches = controls();
    for phase in 0..PHASES.len() {
        for surface in [Clear, Red, Blue] {
            assert!(
                patches
                    .iter()
                    .any(|patch| patch.expected[phase] == surface.rgba())
            );
        }
    }
}

fn assert_mutation(
    center: [u32; 2],
    expected: Surface,
    wrong: Surface,
    altered_camera: Camera,
    altered_world: Scene,
) {
    let correct = camera_for(B);
    let projected = altered_camera.project(altered_world);
    assert_ne!(expected, wrong);
    for pixel in patch_pixels(center) {
        assert_eq!(correct.sample(WORLD_B, pixel).0, expected);
        assert_eq!(altered_camera.sample(altered_world, pixel).0, wrong);
        assert!(edge_margin(projected, pixel) >= MIN_EDGE_PX);
    }
}

#[test]
fn controls_distinguish_the_wrong_shoulder_and_frozen_camera() {
    let wrong_shoulder = Phase {
        eye: [12.5, 3.25, -5.875],
        ..B
    };
    assert_mutation([354, 221], Red, Clear, camera_for(wrong_shoulder), WORLD_B);
    assert_mutation([354, 221], Red, Clear, camera_for(A), WORLD_B);
}

#[test]
fn controls_distinguish_a_stale_element_or_a_stale_whole_figure() {
    // Left camera and common model are correct. These are the old blue local
    // vertices under that current model, with the independent movement omitted.
    const BLUE_WITHOUT_MOVEMENT: [Point; 4] = [
        [4.75, -0.125, -2.5],
        [4.125, 0.25, -5.25],
        [4.5, 2.375, -3.75],
        [1.75, 1., -3.5],
    ];
    assert_mutation(
        [472, 201],
        Clear,
        Blue,
        camera_for(B),
        [WORLD_B[0], BLUE_WITHOUT_MOVEMENT],
    );
    assert_mutation([354, 221], Red, Blue, camera_for(B), WORLD_A);
}

#[test]
fn controls_distinguish_a_16_by_9_projection_on_the_wide_viewport() {
    let wrong_aspect = Camera::new(B.eye, B.target, 16. / 9.);
    assert_mutation([305, 221], Clear, Red, wrong_aspect, WORLD_B);
}
