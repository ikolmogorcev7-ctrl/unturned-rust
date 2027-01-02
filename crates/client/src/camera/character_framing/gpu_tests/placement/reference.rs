//! Author-defined world points and scalar f64 placement reference.

pub(super) const EXTENT: [u32; 2] = [160, 120];
pub(super) const LOCAL: [[f32; 3]; 3] =
    [[-1.75, -1.375, 0.], [1.625, -1., 0.], [-0.4375, 1.4375, 0.]];
pub(super) const WORLD: [[f32; 3]; 3] = [[-2.25, -1.375, 0.], [1.875, -1., 0.], [0.75, 1.625, 0.]];
pub(super) const CHARACTER_TINT: [f32; 4] = [0.75, 0.125, 0.25, 1.];

type Point = [f64; 3];
type Triangle = [Point; 3];

// Literal results authored separately from the input matrices. C maps
// (x, y, z) to (z + 0.375, y + 0.125, -x - 0.875).
const CHARACTER_A_WORLD: Triangle = [
    [-1.5, -1.375, 0.625],
    [1.875, -1., 0.625],
    [-0.1875, 1.4375, 0.625],
];
const CHARACTER_C_WORLD: Triangle = [
    [0.375, -1.25, 0.875],
    [0.375, -0.875, -2.5],
    [0.375, 1.5625, -0.4375],
];

#[derive(Clone, Copy)]
pub(super) struct Phase {
    pub(super) label: &'static str,
    pub(super) eye: [f32; 3],
    pub(super) target: [f32; 3],
    pub(super) model_rows: [f32; 16],
    character_world: Triangle,
}
const A: Phase = Phase {
    label: "A",
    eye: [-1.625, 0.625, 4.5],
    target: [0.; 3],
    model_rows: [
        1., 0., 0., 0.25, 0., 1., 0., 0., 0., 0., 1., 0.625, 0., 0., 0., 1.,
    ],
    character_world: CHARACTER_A_WORLD,
};
const B: Phase = Phase {
    label: "B",
    eye: [3.5, 0.875, 4.],
    ..A
};
const C: Phase = Phase {
    label: "C",
    model_rows: [
        0., 0., 1., 0.375, 0., 1., 0., 0.125, -1., 0., 0., -0.875, 0., 0., 0., 1.,
    ],
    character_world: CHARACTER_C_WORLD,
    ..B
};
pub(super) const PHASES: [Phase; 4] = [
    A,
    B,
    C,
    Phase {
        label: "return-A",
        ..A
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Surface {
    Background,
    World,
    Character,
}
impl Surface {
    pub(super) fn expected_rgba(self) -> [u8; 4] {
        // Manually rounded standard sRGB transfer applied to the explicit
        // linear clear [.36,.60,.79], world [.125,.25,.75] and CHARACTER_TINT.
        match self {
            Self::Background => [162, 203, 230, 255],
            Self::World => [99, 137, 225, 255],
            Self::Character => [225, 99, 137, 255],
        }
    }

    pub(super) fn rgb_tolerance(self) -> u8 {
        if self == Self::Background { 1 } else { 2 }
    }
}

pub(super) struct Control {
    pub(super) label: &'static str,
    pub(super) center: [u32; 2],
    pub(super) expected: [Surface; 4],
    pub(super) edge_margin_px: f64,
    pub(super) depth_margin_ndc: Option<f64>,
}

// Shared screen patches selected before capture. Every patch is 3x3 and their
// edge and depth distance lower bounds apply to all nine pixels in all phases.
const MIN_EDGE_PX: f64 = 2.;
const MIN_DEPTH_NDC: f64 = 0.00025;
use Surface::{Background, Character, World};
const SITES: [(&str, [u32; 2], [Surface; 4]); 7] = [
    ("clear", [2, 2], [Background; 4]),
    (
        "world-only-in-A",
        [46, 83],
        [World, Background, Background, World],
    ),
    (
        "world-only-in-C",
        [71, 68],
        [Character, Character, World, Character],
    ),
    (
        "mesh-only-in-B",
        [70, 42],
        [Background, Character, Background, Background],
    ),
    ("model-matrix-witness", [82, 74], [Character; 4]),
    (
        "shared-depth-flip",
        [87, 72],
        [Character, Character, World, Character],
    ),
    (
        "camera-witness",
        [93, 58],
        [Character, World, World, Character],
    ),
];

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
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

fn normalized(vector: Point) -> Point {
    let length = dot(vector, vector).sqrt();
    assert!(length > 0.);
    vector.map(|component| component / length)
}

fn project(phase: Phase, extent: [u32; 2], character_world: Triangle) -> [Triangle; 2] {
    let [width, height] = extent.map(f64::from);
    let eye = phase.eye.map(f64::from);
    let forward = normalized(sub(phase.target.map(f64::from), eye));
    let right = normalized(cross(forward, [0., 1., 0.]));
    let up = cross(right, forward);
    let focal_pixels = height / (2. * (65_f64.to_radians() / 2.).tan());
    let near = 0.05;
    let far = 300.;
    let project_vertex = |position| {
        let relative = sub(position, eye);
        let distance = dot(relative, forward);
        assert!(near < distance && distance < far);
        [
            width / 2. + focal_pixels * dot(relative, right) / distance,
            height / 2. - focal_pixels * dot(relative, up) / distance,
            far / (far - near) - far * near / ((far - near) * distance),
        ]
    };
    [
        character_world.map(project_vertex),
        WORLD.map(|point| project_vertex(point.map(f64::from))),
    ]
}

/// Screen x/y followed by Vulkan NDC z. The character is first, then the world.
pub(super) fn projected_triangles(phase_index: usize, extent: [u32; 2]) -> [Triangle; 2] {
    let phase = PHASES[phase_index];
    project(phase, extent, phase.character_world)
}

fn screen_edge(a: Point, b: Point, p: Point) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

struct TriangleSample {
    inside: bool,
    edge_margin_px: f64,
    depth: f64,
}

fn sample_triangle([a, b, c]: Triangle, [x, y]: [u32; 2]) -> TriangleSample {
    let pixel = [f64::from(x) + 0.5, f64::from(y) + 0.5, 0.];
    let area = screen_edge(a, b, c);
    assert!(area.abs() > 100., "diagnostic triangle collapsed");
    let edge_tests = [(b, c), (c, a), (a, b)].map(|(start, end)| {
        let signed_area = screen_edge(start, end, pixel);
        let line_length = (end[0] - start[0]).hypot(end[1] - start[1]);
        (signed_area / area, signed_area.abs() / line_length)
    });
    let edge_margin_px = edge_tests
        .iter()
        .map(|test| test.1)
        .fold(f64::INFINITY, f64::min);
    let [w0, w1, w2] = edge_tests.map(|test| test.0);
    // Vulkan depth uses linear screen-space interpolation of the perspective-
    // divided z. Interpolating camera-space distance gives a different result.
    let depth = w0 * a[2] + w1 * b[2] + w2 * c[2];
    TriangleSample {
        inside: w0 > 0. && w1 > 0. && w2 > 0.,
        edge_margin_px,
        depth,
    }
}

struct Sample {
    character: TriangleSample,
    world: TriangleSample,
}

impl Sample {
    fn new([character, world]: [Triangle; 2], pixel: [u32; 2]) -> Self {
        Self {
            character: sample_triangle(character, pixel),
            world: sample_triangle(world, pixel),
        }
    }

    fn overlap_depth_gap(&self) -> Option<f64> {
        (self.character.inside && self.world.inside)
            .then_some((self.character.depth - self.world.depth).abs())
    }

    fn visible(&self) -> Surface {
        if self.character.inside && (!self.world.inside || self.character.depth < self.world.depth)
        {
            Character
        } else if self.world.inside {
            World
        } else {
            Background
        }
    }
}

pub(super) fn controls(extent: [u32; 2]) -> [Control; SITES.len()] {
    assert_eq!(
        extent, EXTENT,
        "fixed control pixels require the authored extent"
    );
    let phases: [_; 4] = std::array::from_fn(|index| projected_triangles(index, extent));
    SITES.map(|(label, center, expected)| {
        let mut edge_margin_px = f64::INFINITY;
        let mut depth_margin_ndc = None;
        for (triangles, surface) in phases.into_iter().zip(expected) {
            for y in center[1] - 1..=center[1] + 1 {
                for x in center[0] - 1..=center[0] + 1 {
                    let sample = Sample::new(triangles, [x, y]);
                    assert_eq!(sample.visible(), surface, "{label} ({x},{y})");
                    edge_margin_px = edge_margin_px
                        .min(sample.character.edge_margin_px)
                        .min(sample.world.edge_margin_px);
                    if let Some(gap) = sample.overlap_depth_gap() {
                        depth_margin_ndc =
                            Some(depth_margin_ndc.map_or(gap, |old: f64| old.min(gap)));
                    }
                }
            }
        }
        assert!(
            edge_margin_px >= MIN_EDGE_PX,
            "{label} edge {edge_margin_px}"
        );
        if let Some(gap) = depth_margin_ndc {
            assert!(gap >= MIN_DEPTH_NDC, "{label} depth {gap}");
        }
        Control {
            label,
            center,
            expected,
            edge_margin_px,
            depth_margin_ndc,
        }
    })
}

#[test]
fn authored_points_and_control_patches_are_consistent() {
    assert_eq!(A.model_rows, B.model_rows);
    assert_eq!((B.eye, B.target), (C.eye, C.target));
    assert_ne!(A.eye, B.eye);
    for phase in PHASES {
        assert_ne!(phase.eye[0], phase.target[0]);
        let model = native_engine::rig::Affine::from_rows(phase.model_rows).unwrap();
        for (local, world) in LOCAL.into_iter().zip(phase.character_world) {
            assert_eq!(model.transform_point(local).unwrap().map(f64::from), world);
        }
    }
    let patches = controls(EXTENT);
    for (phase, _) in PHASES.iter().enumerate() {
        for surface in [Background, World, Character] {
            assert!(patches.iter().any(|patch| patch.expected[phase] == surface));
        }
        let [_, [a, b, c]] = projected_triangles(phase, EXTENT);
        assert!(screen_edge(a, b, c) < 0., "world winding faces camera");
    }
    assert_eq!(
        projected_triangles(0, EXTENT),
        projected_triangles(3, EXTENT)
    );
}

#[test]
fn model_patch_discriminates_omitted_repeated_and_reordered_model() {
    let local = LOCAL.map(|point| point.map(f64::from));
    let omitted_pixel = [70, 42];
    assert_eq!(
        Sample::new(projected_triangles(1, EXTENT), omitted_pixel).visible(),
        Character
    );
    let omitted = Sample::new(project(B, EXTENT, local), omitted_pixel);
    assert_eq!(omitted.visible(), Background);
    assert!(omitted.character.edge_margin_px > 1.);

    let translate = |[x, y, z]: Point| [x + 0.375, y + 0.125, z - 0.875];
    let rotate = |[x, y, z]: Point| [z, y, -x];
    let pixel = [82, 74];
    assert_eq!(
        Sample::new(projected_triangles(2, EXTENT), pixel).visible(),
        Character
    );
    for (mutation, character_world) in [
        (
            "M*M",
            CHARACTER_C_WORLD.map(|point| translate(rotate(point))),
        ),
        ("Ry*T", local.map(|point| rotate(translate(point)))),
    ] {
        let mutant = Sample::new(project(C, EXTENT, character_world), pixel);
        assert_eq!(mutant.visible(), World, "{mutation}");
        assert!(mutant.character.edge_margin_px >= MIN_EDGE_PX, "{mutation}");
    }
}

#[test]
fn camera_patch_discriminates_using_the_previous_view() {
    let pixel = [93, 58];
    assert_eq!(
        Sample::new(projected_triangles(1, EXTENT), pixel).visible(),
        World
    );
    let stale = project(A, EXTENT, CHARACTER_A_WORLD);
    assert_eq!(Sample::new(stale, pixel).visible(), Character);
}

#[test]
fn overlapping_patch_discriminates_reversed_and_missing_depth_test() {
    for y in 71..=73 {
        for x in 86..=88 {
            let b = Sample::new(projected_triangles(1, EXTENT), [x, y]);
            let c = Sample::new(projected_triangles(2, EXTENT), [x, y]);
            assert!(b.overlap_depth_gap().unwrap() >= MIN_DEPTH_NDC);
            assert!(c.overlap_depth_gap().unwrap() >= MIN_DEPTH_NDC);
            assert!(b.character.depth < b.world.depth);
            assert!(c.world.depth < c.character.depth);
            assert_eq!(b.visible(), Character);
            assert_eq!(c.visible(), World);
            // Reversed comparison selects world in B. Draw order with depth
            // disabled instead selects character in C because it draws last.
            let reversed = if b.character.depth > b.world.depth {
                Character
            } else {
                World
            };
            let draw_order = if c.character.inside { Character } else { World };
            assert_ne!(b.visible(), reversed);
            assert_ne!(c.visible(), draw_order);
        }
    }
}
