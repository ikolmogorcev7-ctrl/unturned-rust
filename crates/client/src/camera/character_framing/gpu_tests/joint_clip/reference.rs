//! Authored joint clip and an independent scalar reference for its two meshes.

use native_engine::{
    animation_clip::{BoundClip, Channel, Playback, Track},
    animation_curve::{ScalarHermiteCurve, ScalarHermiteKey},
    rig::{
        Affine, Influences, PreparedSkin, RendererFrames, RigInstance, Skeleton, SkinBinding,
        SkinOutput,
    },
};
use serde::Serialize;
use std::sync::Arc;

pub(super) const EXTENT: [u32; 2] = [320, 240];
pub(super) const EYE: [f32; 3] = [0., 0., 8.];
pub(super) const TARGET: [f32; 3] = [0.; 3];
pub(super) const INDICES: [u32; 3] = [0, 1, 2];
pub(super) const TINTS: [[f32; 4]; 2] = [[0.75, 0.125, 0.25, 1.], [0.125, 0.375, 0.75, 1.]];
pub(super) const PATCH_RADIUS: u32 = 1;
const MIN_EDGE_PX: f64 = 2.5;
const POSITION_ERROR: f64 = 1e-5;
const DURATION: u32 = 4;
const RENDER_NODES: [usize; 2] = [0, 0];
const TRACK_NODES: [usize; 2] = [1, 2];
const PIVOT: f32 = 2.;

type Positions = [[f32; 3]; 3];
type Point = [f64; 3];
type Triangle = [Point; 3];
type Scene = [Triangle; 2];
const INPUT: [Positions; 2] = [
    [[-4.5, -1.625, 0.], [-1.25, -1.25, 0.], [-3.875, 1.875, 0.]],
    [[0.625, -1., 0.], [4., -0.75, 0.], [2.375, 1.875, 0.]],
];
// Red vertices blend the root and parent. Blue vertices blend the root and
// child. The parent's translation is inherited by the child's weighted term.
const WEIGHTS: [[f32; 3]; 2] = [[0.25, 1., 0.5], [0.25, 0.75, 1.]];

#[derive(Clone, Copy)]
pub(super) struct Phase {
    pub(super) label: &'static str,
    pub(super) ticks: u64,
    pub(super) alpha: f32,
    pub(super) time: f32,
}

pub(super) const PHASES: [Phase; 5] = [
    Phase {
        label: "start",
        ticks: 0,
        alpha: 0.,
        time: 0.,
    },
    Phase {
        label: "whole",
        ticks: 1,
        alpha: 1.,
        time: 1.,
    },
    Phase {
        label: "fractional",
        ticks: 2,
        alpha: 0.5,
        time: 1.5,
    },
    Phase {
        label: "late",
        ticks: 3,
        alpha: 1.,
        time: 3.,
    },
    Phase {
        label: "loop-return",
        ticks: 4,
        alpha: 1.,
        time: 0.,
    },
];

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct SampleInfo {
    pub(super) time: f32,
    pub(super) parent_tx: f32,
    pub(super) child_rz: f32,
    pub(super) revision: u64,
}

pub(super) struct Published<'a> {
    pub(super) revision: u64,
    pub(super) positions: [&'a [[f32; 3]]; 2],
    pub(super) worlds: [Affine; 2],
}

pub(super) struct Fixture {
    skeleton: Arc<Skeleton>,
    clip: BoundClip,
    rig: RigInstance,
    meshes: [PreparedSkin; 2],
    outputs: [SkinOutput; 2],
    rest: [Affine; 3],
}

fn translation_x(x: f32) -> Affine {
    Affine::from_trs([x, 0., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap()
}

fn endpoint_curve(start_slope: f32, end_slope: f32) -> ScalarHermiteCurve {
    ScalarHermiteCurve::try_new(&[
        ScalarHermiteKey {
            time: 0.,
            value: 0.,
            in_derivative: start_slope,
            out_derivative: start_slope,
        },
        ScalarHermiteKey {
            time: DURATION as f32,
            value: 0.,
            in_derivative: end_slope,
            out_derivative: end_slope,
        },
    ])
    .unwrap()
}

impl Fixture {
    pub(super) fn new() -> Self {
        let skeleton = Skeleton::new(&[None, Some(0), Some(1)]).unwrap();
        let clip = BoundClip::bind(
            skeleton.clone(),
            DURATION,
            Playback::Loop,
            vec![
                Track {
                    node: 2,
                    channel: Channel::Rz,
                    curve: endpoint_curve(-96., -96.),
                },
                Track {
                    node: 1,
                    channel: Channel::Tx,
                    curve: endpoint_curve(2., -2.),
                },
            ],
        )
        .unwrap();
        assert!(clip.nodes().eq(TRACK_NODES));
        let bindings = [
            SkinBinding::new(skeleton.clone(), 0, &[0, 1], &[Affine::IDENTITY; 2]).unwrap(),
            SkinBinding::new(
                skeleton.clone(),
                0,
                &[0, 2],
                &[Affine::IDENTITY, translation_x(-PIVOT)],
            )
            .unwrap(),
        ];
        let rig = RigInstance::new(skeleton.clone(), &bindings).unwrap();
        let meshes = std::array::from_fn(|mesh| {
            let influences = WEIGHTS[mesh].map(|weight| Influences {
                indices: [0, 1, 0, 0],
                weights: [1. - weight, weight, 0., 0.],
            });
            PreparedSkin::new(bindings[mesh].clone(), &INPUT[mesh], &influences).unwrap()
        });
        let outputs = meshes.each_ref().map(|mesh| SkinOutput::new(mesh).unwrap());
        Self {
            skeleton,
            clip,
            rig,
            meshes,
            outputs,
            rest: [Affine::IDENTITY, Affine::IDENTITY, translation_x(PIVOT)],
        }
    }

    pub(super) fn sample(&mut self, phase: Phase) -> SampleInfo {
        let sample = self
            .clip
            .sample(&self.skeleton, phase.ticks, phase.alpha)
            .unwrap();
        let time = sample.time_ticks;
        // The loop's final authored key also has value zero. Check the clock
        // explicitly so endpoint clamping cannot pass on the restored image.
        assert_eq!(
            time.to_bits(),
            phase.time.to_bits(),
            "clock at {}",
            phase.label
        );
        assert_eq!(sample.joints.len(), TRACK_NODES.len());
        let parent_tx = sample.joints[0].value(Channel::Tx);
        let child_rz = sample.joints[1].value(Channel::Rz);
        let motion = motion_at(f64::from(phase.time));
        assert_eq!(f64::from(parent_tx), motion.parent_tx);
        assert_eq!(f64::from(child_rz), motion.child_rz);
        let mut locals = self.rest;
        for (node, delta) in TRACK_NODES.into_iter().zip(sample.joints) {
            locals[node] = delta
                .local(self.rest[node], self.rest[node], [1.; 3])
                .unwrap();
        }
        self.rig
            .update_skinned(
                &locals,
                Affine::IDENTITY,
                RendererFrames::Nodes(&RENDER_NODES),
                &self.meshes.each_ref(),
                &mut self.outputs,
                None,
            )
            .unwrap();

        let published = self.published();
        assert_eq!(published.worlds, [Affine::IDENTITY; 2]);
        let expected = reference_pose(motion, WEIGHTS, TransformOrder::ParentAfterChild);
        for (mesh, (actual, triangle)) in published.positions.into_iter().zip(expected).enumerate()
        {
            assert_eq!(actual.len(), triangle.len());
            for (vertex, (actual, want)) in actual.iter().zip(triangle).enumerate() {
                for (axis, (&value, expected)) in actual.iter().zip(want).enumerate() {
                    assert!(
                        (f64::from(value) - expected).abs() <= POSITION_ERROR,
                        "{} slot {mesh} vertex {vertex} axis {axis}: expected {expected}, got {value}",
                        phase.label,
                    );
                }
            }
        }
        SampleInfo {
            time,
            parent_tx,
            child_rz,
            revision: published.revision,
        }
    }

    pub(super) fn published(&self) -> Published<'_> {
        let frame = self.rig.frame().unwrap();
        Published {
            revision: frame.revision(),
            positions: self
                .outputs
                .each_ref()
                .map(|output| output.positions().unwrap()),
            worlds: std::array::from_fn(|slot| frame.renderer(slot).unwrap().world()),
        }
    }
}

#[derive(Clone, Copy)]
struct Motion {
    parent_tx: f64,
    child_rz: f64,
}

/// Closed forms specified by the two endpoint values and slopes. This path
/// never samples a Hermite curve or takes a matrix or world position from the rig.
fn motion_at(t: f64) -> Motion {
    Motion {
        parent_tx: t * (4. - t) / 2.,
        child_rz: 12. * t * (4. - t) * (t - 2.),
    }
}

#[derive(Clone, Copy)]
enum TransformOrder {
    ParentAfterChild,
    ParentBeforeChild,
}

/// Blend against the fixed rest contribution. A child-space point is rotated
/// around the authored pivot, then inherits the parent's translation.
fn reference_pose(motion: Motion, weights: [[f32; 3]; 2], order: TransformOrder) -> Scene {
    let pivot = f64::from(PIVOT);
    let (sin, cos) = motion.child_rz.to_radians().sin_cos();
    let parent = motion.parent_tx;
    std::array::from_fn(|mesh| {
        std::array::from_fn(|vertex| {
            let [x, y, z] = INPUT[mesh][vertex].map(f64::from);
            let w = f64::from(weights[mesh][vertex]);
            if mesh == 0 {
                return [x + w * parent, y, z];
            }
            let (before, after) = match order {
                TransformOrder::ParentAfterChild => (0., parent),
                TransformOrder::ParentBeforeChild => (parent, 0.),
            };
            let centered = x - pivot + before;
            let bone_x = pivot + centered * cos - y * sin + after;
            let bone_y = centered * sin + y * cos;
            [(1. - w) * x + w * bone_x, (1. - w) * y + w * bone_y, z]
        })
    })
}

fn authored_pose(time: f64) -> Scene {
    reference_pose(motion_at(time), WEIGHTS, TransformOrder::ParentAfterChild)
}

fn focal_pixels() -> f64 {
    f64::from(EXTENT[1]) / (2. * (65_f64.to_radians() / 2.).tan())
}

fn project(scene: Scene) -> Scene {
    let [width, height] = EXTENT.map(f64::from);
    let eye_z = f64::from(EYE[2]);
    let (near, far) = (0.05, 300.);
    scene.map(|triangle| {
        triangle.map(|[x, y, z]| {
            let w = eye_z - z;
            let depth = far / (far - near) * (1. - near / w);
            [
                width / 2. + x * focal_pixels() / w,
                height / 2. - y * focal_pixels() / w,
                depth,
            ]
        })
    })
}

pub(super) fn projected_triangles(phase_index: usize) -> Scene {
    project(authored_pose(f64::from(PHASES[phase_index].time)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Surface {
    Clear,
    Red,
    Blue,
}

use Surface::{Blue, Clear, Red};

impl Surface {
    fn rgba(self) -> [u8; 4] {
        // sRGB-encoded bytes of the authored linear colors and opaque clear.
        match self {
            Clear => [162, 203, 230, 255],
            Red => [225, 99, 137, 255],
            Blue => [99, 165, 225, 255],
        }
    }

    fn rgb_tolerance(self) -> u8 {
        match self {
            Clear => 1,
            Red | Blue => 2,
        }
    }
}

struct Site {
    label: &'static str,
    center: [u32; 2],
    surfaces: [Surface; 5],
}

// Coordinates and classifications were fixed from the f64 fixture before
// running the GPU. Each site covers all nine centers in a 3×3 square.
const SITES: [Site; 8] = [
    Site {
        label: "clear",
        center: [2, 58],
        surfaces: [Clear; 5],
    },
    Site {
        label: "red-at-rest",
        center: [73, 93],
        surfaces: [Red, Clear, Clear, Clear, Red],
    },
    Site {
        label: "blue-at-rest",
        center: [221, 104],
        surfaces: [Blue, Clear, Clear, Blue, Blue],
    },
    Site {
        label: "parent-and-red-weights",
        center: [91, 87],
        surfaces: [Clear, Red, Red, Red, Clear],
    },
    Site {
        label: "blue-and-transform-order",
        center: [264, 112],
        surfaces: [Clear, Blue, Blue, Blue, Clear],
    },
    Site {
        label: "fractional-only",
        center: [274, 145],
        surfaces: [Clear, Clear, Blue, Clear, Clear],
    },
    Site {
        label: "child-rotation",
        center: [263, 127],
        surfaces: [Clear, Blue, Blue, Clear, Clear],
    },
    Site {
        label: "blue-weights-and-parent",
        center: [237, 96],
        surfaces: [Clear, Clear, Clear, Blue, Clear],
    },
];

#[derive(Serialize)]
pub(super) struct Control {
    pub(super) label: &'static str,
    pub(super) center: [u32; 2],
    pub(super) expected: [[u8; 4]; 5],
    pub(super) rgb_tolerance: [u8; 5],
    pub(super) minimum_edge_margin_px: f64,
}

fn edge(a: Point, b: Point, p: Point) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

fn inside(triangle: Triangle, p: Point) -> bool {
    let [a, b, c] = triangle;
    let area = edge(a, b, c);
    assert!(area != 0.);
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .all(|(a, b)| edge(a, b, p) * area > 0.)
}

fn surface_at(scene: Scene, [x, y]: [u32; 2]) -> Surface {
    // Intersect the actual pixel-center ray with the authored z=0 plane.
    // The test triangles are planar, remain separated, and stay in the view.
    let [width, height] = EXTENT.map(f64::from);
    let ray_scale = f64::from(EYE[2]) / focal_pixels();
    let hit = [
        (f64::from(x) + 0.5 - width / 2.) * ray_scale,
        (height / 2. - f64::from(y) - 0.5) * ray_scale,
        0.,
    ];
    match scene.map(|triangle| inside(triangle, hit)) {
        [true, false] => Red,
        [false, true] => Blue,
        [false, false] => Clear,
        [true, true] => panic!("ambiguous equal-depth overlap at {x},{y}"),
    }
}

fn edge_margin(projected: Scene, [x, y]: [u32; 2]) -> f64 {
    let p = [f64::from(x) + 0.5, f64::from(y) + 0.5, 0.];
    projected
        .into_iter()
        .flat_map(|[a, b, c]| [(a, b), (b, c), (c, a)])
        .map(|(a, b)| edge(a, b, p).abs() / (b[0] - a[0]).hypot(b[1] - a[1]))
        .fold(f64::INFINITY, f64::min)
}

fn patch_pixels([cx, cy]: [u32; 2]) -> impl Iterator<Item = [u32; 2]> {
    (cy - PATCH_RADIUS..=cy + PATCH_RADIUS)
        .flat_map(move |y| (cx - PATCH_RADIUS..=cx + PATCH_RADIUS).map(move |x| [x, y]))
}

pub(super) fn controls() -> [Control; SITES.len()] {
    let scenes = PHASES.map(|phase| authored_pose(f64::from(phase.time)));
    SITES.map(|site| {
        let mut minimum_edge_margin_px = f64::INFINITY;
        for (scene, surface) in scenes.into_iter().zip(site.surfaces) {
            let projected = project(scene);
            for pixel in patch_pixels(site.center) {
                assert_eq!(
                    surface_at(scene, pixel),
                    surface,
                    "{} {pixel:?}",
                    site.label
                );
                minimum_edge_margin_px = minimum_edge_margin_px.min(edge_margin(projected, pixel));
            }
        }
        assert!(
            minimum_edge_margin_px >= MIN_EDGE_PX,
            "{} edge margin {minimum_edge_margin_px}",
            site.label
        );
        Control {
            label: site.label,
            center: site.center,
            expected: site.surfaces.map(Surface::rgba),
            rgb_tolerance: site.surfaces.map(Surface::rgb_tolerance),
            minimum_edge_margin_px,
        }
    })
}

#[test]
fn common_native_clip_publishes_both_meshes_and_wraps_to_exact_start() {
    let mut fixture = Fixture::new();
    let mut start_positions = [[[0_u32; 3]; 3]; 2];
    for (index, phase) in PHASES.into_iter().enumerate() {
        let sample = fixture.sample(phase);
        let published = fixture.published();
        assert_eq!(sample.revision, index as u64 + 1);
        assert_eq!(sample.revision, published.revision);
        let positions = published.positions.map(|mesh| {
            Positions::try_from(mesh)
                .unwrap()
                .map(|vertex| vertex.map(f32::to_bits))
        });
        if index == 0 {
            start_positions = positions;
        } else if index == PHASES.len() - 1 {
            assert_eq!(sample.time.to_bits(), 0_f32.to_bits());
            assert_eq!(positions, start_positions);
        } else {
            for (actual, initial) in positions.into_iter().zip(start_positions) {
                assert_ne!(actual, initial, "{} did not move both meshes", phase.label);
            }
        }
    }
}

fn reject_alternative(phase_index: usize, center: [u32; 2], alternative: Scene, wrong: Surface) {
    let phase = PHASES[phase_index];
    let authored = authored_pose(f64::from(phase.time));
    let projected = project(alternative);
    for pixel in patch_pixels(center) {
        assert_eq!(
            surface_at(alternative, pixel),
            wrong,
            "{} alternative {pixel:?}",
            phase.label
        );
        assert_ne!(
            surface_at(authored, pixel),
            wrong,
            "{} alternative {pixel:?}",
            phase.label
        );
        assert!(edge_margin(projected, pixel) >= MIN_EDGE_PX);
    }
}

#[test]
fn controls_reject_a_stale_mesh_and_corrupted_bone_weights() {
    controls();
    for (mesh, center) in [[91, 87], [264, 112]].into_iter().enumerate() {
        let mut stale = authored_pose(1.);
        stale[mesh] = authored_pose(0.)[mesh];
        reject_alternative(1, center, stale, Clear);
    }
    let rigid = WEIGHTS.map(|mesh| mesh.map(|weight| if weight < 0.5 { 0. } else { 1. }));
    let rigid = reference_pose(motion_at(1.), rigid, TransformOrder::ParentAfterChild);
    reject_alternative(1, [91, 87], rigid, Clear);
    let uniform = reference_pose(
        motion_at(1.5),
        [[0.5; 3]; 2],
        TransformOrder::ParentAfterChild,
    );
    reject_alternative(2, [237, 96], uniform, Blue);
}

#[test]
fn controls_reject_lost_fraction_swapped_transforms_and_missing_bones() {
    for wrong_time in [1., 2.] {
        reject_alternative(2, [274, 145], authored_pose(wrong_time), Clear);
    }
    let late = motion_at(3.);
    let swapped = reference_pose(late, WEIGHTS, TransformOrder::ParentBeforeChild);
    reject_alternative(3, [264, 112], swapped, Clear);

    let mut missing_parent = authored_pose(3.);
    missing_parent[1] = reference_pose(
        Motion {
            parent_tx: 0.,
            ..late
        },
        WEIGHTS,
        TransformOrder::ParentAfterChild,
    )[1];
    reject_alternative(3, [237, 96], missing_parent, Clear);
    let no_rotation = reference_pose(
        Motion {
            child_rz: 0.,
            ..late
        },
        WEIGHTS,
        TransformOrder::ParentAfterChild,
    );
    reject_alternative(3, [263, 127], no_rotation, Blue);
}
