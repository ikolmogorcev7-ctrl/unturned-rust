//! Authored native skin controls and independent scalar screen projection.

use native_engine::rig::{
    Affine, Influences, PreparedSkin, RendererFrames, RigError, RigInstance, Skeleton, SkinBinding,
    SkinOutput, SkinUpdateError,
};

pub(super) const EXTENT: [u32; 2] = [160, 120];
pub(super) const EYE: [f32; 3] = [0., 0., 6.];
pub(super) const TARGET: [f32; 3] = [0.; 3];
pub(super) const TINTS: [[f32; 4]; 2] = [[0.75, 0.125, 0.25, 1.], [0.125, 0.375, 0.75, 1.]];

type Position = [f32; 3];
type Triangle = [Position; 3];
type Scene = [Triangle; 2];
type ScreenPoint = [f64; 3];
type ScreenScene = [[ScreenPoint; 3]; 2];

const LEFT_INPUT: Triangle = [[-1.25, -1., 0.], [1., -0.875, 0.], [-0.5, 1.375, 0.]];
const RIGHT_INPUT: [Position; 4] = [
    [-1., -1.125, 0.],
    [1.375, -0.75, 0.],
    [0.5, 1.5, 0.],
    [8192., 0., 0.],
];
const RENDER_NODES: [usize; 2] = [1, 2];
const INSTANCE: Position = [0.25, -0.125, 0.];
const LEFT_FRAME: Position = [-2.5, 0.125, 0.];
const RIGHT_FRAME: Position = [2.125, -0.125, 0.];

// Renderer-local expectations are fixed dyadic values. In B, each moving child
// contributes a different fraction of its translation to each indexed vertex.
const LEFT_B: Triangle = [[-1.25, -1., 0.], [2.25, -0.25, 0.], [0.125, 1.6875, 0.]];
const RIGHT_B: [Position; 4] = [
    [-2.25, -0.125, 0.],
    [1.375, -0.75, 0.],
    [-0.125, 2., 0.],
    [8192., 0., 0.],
];
const LEFT_REJECTED: Triangle = [[-1.25, -1., 0.], [-1., -1.625, 0.], [-1.5, 1., 0.]];

const FRAME_TRANSLATIONS: [[Position; 2]; 2] = [
    [LEFT_FRAME, RIGHT_FRAME],
    [[-2., 0.625, 0.], [2.625, 0.375, 0.]],
];

// These independently authored world vertices never come from RigInstance,
// projective matrices or bytes read from Vulkan.
const A: Scene = [
    [[-3.75, -0.875, 0.], [-1.5, -0.75, 0.], [-3., 1.5, 0.]],
    [[1.125, -1.25, 0.], [3.5, -0.875, 0.], [2.625, 1.375, 0.]],
];
const B: Scene = [
    [[-3.25, -0.375, 0.], [0.25, 0.375, 0.], [-1.875, 2.3125, 0.]],
    [[0.375, 0.25, 0.], [4., -0.375, 0.], [2.5, 2.375, 0.]],
];
const REJECTED_WITH_OLD_FRAME: Triangle = [[-3.25, -0.375, 0.], [-3., -1., 0.], [-3.5, 1.625, 0.]];
const REJECTED_WITH_PENDING_FRAME: Triangle =
    [[-3.75, -1.375, 0.], [-3.5, -2., 0.], [-4., 0.625, 0.]];

#[derive(Clone, Copy)]
enum PoseSample {
    A,
    B,
    Rejected { overflow: bool },
}

fn translation(value: Position) -> Affine {
    Affine::from_trs(value, [0., 0., 0., 1.], [1.; 3]).unwrap()
}

fn mixed(child_weight: f32) -> Influences {
    Influences {
        indices: [0, 1, 0, 0],
        weights: [1. - child_weight, child_weight, 0., 0.],
    }
}

pub(super) struct Fixture {
    rig: RigInstance,
    skins: [PreparedSkin; 2],
    outputs: [SkinOutput; 2],
}

pub(super) struct Published<'a> {
    pub(super) revision: u64,
    pub(super) positions: [&'a [Position]; 2],
    pub(super) worlds: [Affine; 2],
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    revision: u64,
    pose_world_bits: [[u32; 16]; 6],
    renderer_world_bits: [[u32; 16]; 2],
    palette_bits: [Vec<[u32; 16]>; 2],
    position_bits: [Vec<[u32; 3]>; 2],
}

impl Fixture {
    pub(super) fn new() -> Self {
        // Root 0 moves the two explicit renderer nodes. Nodes 3 and 4 drive
        // their weighted corners. Node 5 influences only the unindexed guard.
        let skeleton = Skeleton::new(&[None, Some(0), Some(0), Some(1), Some(2), Some(2)]).unwrap();
        let bindings = [
            SkinBinding::new(skeleton.clone(), 1, &[1, 3], &[Affine::IDENTITY; 2]).unwrap(),
            SkinBinding::new(skeleton.clone(), 2, &[2, 4, 5], &[Affine::IDENTITY; 3]).unwrap(),
        ];
        let rig = RigInstance::new(skeleton, &bindings).unwrap();
        let skins = [
            PreparedSkin::new(
                bindings[0].clone(),
                &LEFT_INPUT,
                &[mixed(0.), mixed(1.), mixed(0.5)],
            )
            .unwrap(),
            PreparedSkin::new(
                bindings[1].clone(),
                &RIGHT_INPUT,
                &[
                    mixed(1.),
                    mixed(0.),
                    mixed(0.5),
                    Influences {
                        indices: [2, 0, 0, 0],
                        weights: [1., 0., 0., 0.],
                    },
                ],
            )
            .unwrap(),
        ];
        let outputs = skins.each_ref().map(|mesh| SkinOutput::new(mesh).unwrap());
        Self {
            rig,
            skins,
            outputs,
        }
    }

    fn update(&mut self, sample: PoseSample) -> Result<(), SkinUpdateError> {
        let (root, left_child, right_child, fault_x) = match sample {
            PoseSample::A => ([-0.25, 0.125, 0.], [0.; 3], [0.; 3], 1.),
            PoseSample::B => ([0.25, 0.625, 0.], [1.25, 0.625, 0.], [-1.25, 1., 0.], 1.),
            PoseSample::Rejected { overflow } => (
                [-0.25, -0.375, 0.],
                [-2., -0.75, 0.],
                [-1.25, 1., 0.],
                if overflow { 1e35 } else { 1. },
            ),
        };
        let fault_bone = Affine::from_trs([0.; 3], [0., 0., 0., 1.], [fault_x, 1., 1.]).unwrap();
        let locals = [
            translation(root),
            translation(LEFT_FRAME),
            translation(RIGHT_FRAME),
            translation(left_child),
            translation(right_child),
            fault_bone,
        ];
        self.rig.update_skinned(
            &locals,
            translation(INSTANCE),
            RendererFrames::Nodes(&RENDER_NODES),
            &self.skins.each_ref(),
            &mut self.outputs,
            None,
        )
    }

    pub(super) fn publish_a(&mut self) {
        self.update(PoseSample::A).unwrap();
        self.check_success(0, [&LEFT_INPUT, &RIGHT_INPUT], A);
    }

    pub(super) fn publish_b(&mut self) {
        self.update(PoseSample::B).unwrap();
        self.check_success(1, [&LEFT_B, &RIGHT_B], B);
    }

    pub(super) fn reject_update(&mut self) -> SkinUpdateError {
        let before = self.snapshot();
        // The huge diagonal is an invertible, finite affine. Multiplying the
        // unindexed fourth point by it overflows after mesh 0 has staged.
        let error = self
            .update(PoseSample::Rejected { overflow: true })
            .unwrap_err();
        assert_eq!(
            error,
            SkinUpdateError::Skin {
                index: 1,
                error: RigError::VertexFailure(3)
            }
        );
        assert_eq!(
            self.snapshot(),
            before,
            "the failed update leaked visible CPU state"
        );
        error
    }

    pub(super) fn published(&self) -> Published<'_> {
        let frame = self.rig.frame().unwrap();
        Published {
            revision: frame.revision(),
            positions: self
                .outputs
                .each_ref()
                .map(|output| output.positions().unwrap()),
            worlds: std::array::from_fn(|i| frame.renderer(i).unwrap().world()),
        }
    }

    fn snapshot(&self) -> Snapshot {
        let frame = self.rig.frame().unwrap();
        let published = self.published();
        Snapshot {
            revision: published.revision,
            pose_world_bits: std::array::from_fn(|node| {
                frame
                    .pose()
                    .world(node)
                    .unwrap()
                    .to_cols()
                    .map(f32::to_bits)
            }),
            renderer_world_bits: published
                .worlds
                .map(|affine| affine.to_cols().map(f32::to_bits)),
            palette_bits: std::array::from_fn(|slot| {
                frame
                    .renderer(slot)
                    .unwrap()
                    .palette()
                    .matrices()
                    .unwrap()
                    .iter()
                    .map(|affine| affine.to_cols().map(f32::to_bits))
                    .collect()
            }),
            position_bits: published.positions.map(|vertices| {
                vertices
                    .iter()
                    .map(|vertex| vertex.map(f32::to_bits))
                    .collect()
            }),
        }
    }

    fn check_success(&self, phase: usize, local: [&[Position]; 2], world: Scene) {
        let published = self.published();
        let frame = self.rig.frame().unwrap();
        let root = [[0.; 3], [0.5, 0.5, 0.]][phase];
        assert_eq!(
            frame.pose().world(0).unwrap().to_cols(),
            translation(root).to_cols()
        );
        for (mesh, positions) in published.positions.into_iter().enumerate() {
            assert_eq!(positions, local[mesh]);
            assert_eq!(
                published.worlds[mesh].to_cols(),
                translation(FRAME_TRANSLATIONS[phase][mesh]).to_cols()
            );
            for (&vertex, predicted) in positions.iter().zip(world[mesh]) {
                assert_eq!(
                    published.worlds[mesh].transform_point(vertex).unwrap(),
                    predicted
                );
            }
        }
    }
}

fn project(world: Scene) -> ScreenScene {
    let [width, height] = EXTENT.map(f64::from);
    // Both camera inputs are on the Z axis. For this fixed camera the view
    // basis is world X, world Y and -Z; no core matrix code is needed.
    let focal_pixels = height / (2. * (65_f64.to_radians() / 2.).tan());
    let near = 0.05;
    let far = 300.;
    world.map(|triangle| {
        triangle.map(|vertex| {
            let [x, y, z] = vertex.map(f64::from);
            let w = f64::from(EYE[2]) - z;
            assert!(near < w && w < far);
            [
                width / 2. + focal_pixels * x / w,
                height / 2. - focal_pixels * y / w,
                far / (far - near) - far * near / ((far - near) * w),
            ]
        })
    })
}

/// Screen X/Y and NDC depth calculated from the literal world-space fixture.
pub(super) fn projected_triangles(phase_index: usize) -> ScreenScene {
    project([A, B][phase_index])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    Clear,
    Left,
    Right,
}

use Surface::{Clear, Left, Right};

impl Surface {
    fn rgba(self) -> [u8; 4] {
        match self {
            Clear => [162, 203, 230, 255],
            Left => [225, 99, 137, 255],
            Right => [99, 165, 225, 255],
        }
    }

    fn tolerance(self) -> u8 {
        if self == Clear { 1 } else { 2 }
    }
}

pub(super) struct Control {
    pub(super) label: &'static str,
    pub(super) center: [u32; 2],
    pub(super) expected: [[u8; 4]; 2],
    pub(super) rgb_tolerance: [u8; 2],
    pub(super) minimum_edge_margin_px: f64,
}

const MIN_EDGE_PX: f64 = 2.;
const SITES: [(&str, [u32; 2], [Surface; 2]); 7] = [
    ("clear", [2, 2], [Clear, Clear]),
    ("left released", [45, 67], [Left, Clear]),
    ("right released", [116, 72], [Right, Clear]),
    (
        "left expanded and retained on failure",
        [60, 43],
        [Clear, Left],
    ),
    ("right expanded", [132, 55], [Clear, Right]),
    ("left persistent", [39, 57], [Left, Left]),
    ("right persistent", [120, 55], [Right, Right]),
];

fn cross(a: ScreenPoint, b: ScreenPoint, p: ScreenPoint) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

fn sample(scene: ScreenScene, pixel: [u32; 2]) -> (Surface, f64) {
    let point = [f64::from(pixel[0]) + 0.5, f64::from(pixel[1]) + 0.5, 0.];
    let mut surface = Clear;
    let mut edge_margin = f64::INFINITY;
    for ([a, b, c], mesh_surface) in scene.into_iter().zip([Left, Right]) {
        let area = cross(a, b, c);
        assert!(area.abs() > 25.);
        let distances = [(a, b), (b, c), (c, a)].map(|(from, to)| {
            let length = (to[0] - from[0]).hypot(to[1] - from[1]);
            cross(from, to, point) * area.signum() / length
        });
        for distance in distances {
            edge_margin = edge_margin.min(distance.abs());
        }
        if distances.into_iter().all(|distance| distance > 0.) {
            assert_eq!(
                surface, Clear,
                "the authored control must not overlap both triangles"
            );
            surface = mesh_surface;
        }
    }
    (surface, edge_margin)
}

fn patch_pixels([cx, cy]: [u32; 2]) -> impl Iterator<Item = [u32; 2]> {
    (cy - 1..=cy + 1).flat_map(move |y| (cx - 1..=cx + 1).map(move |x| [x, y]))
}

pub(super) fn controls() -> [Control; 7] {
    let phases = [projected_triangles(0), projected_triangles(1)];
    SITES.map(|(label, center, surfaces)| {
        let mut minimum_edge_margin_px = f64::INFINITY;
        for (scene, surface) in phases.into_iter().zip(surfaces) {
            for pixel in patch_pixels(center) {
                let (found, margin) = sample(scene, pixel);
                assert_eq!(found, surface, "{label} {pixel:?}");
                minimum_edge_margin_px = minimum_edge_margin_px.min(margin);
            }
        }
        assert!(
            minimum_edge_margin_px >= MIN_EDGE_PX,
            "{label}: {minimum_edge_margin_px}"
        );
        Control {
            label,
            center,
            expected: surfaces.map(Surface::rgba),
            rgb_tolerance: surfaces.map(Surface::tolerance),
            minimum_edge_margin_px,
        }
    })
}

#[test]
fn authored_pose_updates_keep_complete_cpu_publication_and_recover() {
    let mut fixture = Fixture::new();
    fixture.publish_a();
    let a = fixture.snapshot();
    assert_eq!(a.revision, 1);
    fixture.publish_b();
    let b = fixture.snapshot();
    assert_eq!(b.revision, 2);
    for mesh in 0..2 {
        assert_ne!(b.position_bits[mesh], a.position_bits[mesh]);
        assert_ne!(b.renderer_world_bits[mesh], a.renderer_world_bits[mesh]);
        assert_ne!(b.palette_bits[mesh], a.palette_bits[mesh]);
    }
    fixture.reject_update();
    assert_eq!(fixture.snapshot(), b);
    fixture.publish_a();
    assert_eq!(fixture.snapshot(), Snapshot { revision: 3, ..a });
}

#[test]
fn failed_first_mesh_candidate_would_change_the_retained_b_pixels() {
    let mut fixture = Fixture::new();
    fixture.publish_b();
    let old_model = fixture.published().worlds[0];
    // Run the same requested pose with only the fault scale repaired. This
    // proves the earlier, successfully staged mesh differs from published B.
    fixture
        .update(PoseSample::Rejected { overflow: false })
        .unwrap();
    let candidate = fixture.published();
    assert_eq!(candidate.positions[0], LEFT_REJECTED);
    let model = candidate.worlds[0];
    assert_eq!(model.to_cols(), translation([-2.5, -0.375, 0.]).to_cols());
    for (vertex, (with_old, with_pending)) in LEFT_REJECTED.into_iter().zip(
        REJECTED_WITH_OLD_FRAME
            .into_iter()
            .zip(REJECTED_WITH_PENDING_FRAME),
    ) {
        assert_eq!(old_model.transform_point(vertex).unwrap(), with_old);
        assert_eq!(model.transform_point(vertex).unwrap(), with_pending);
    }
    let b = projected_triangles(1);
    for failed in [REJECTED_WITH_OLD_FRAME, REJECTED_WITH_PENDING_FRAME] {
        let partial = project([failed, B[1]]);
        for pixel in patch_pixels([60, 43]) {
            assert_eq!(sample(b, pixel).0, Left);
            let (surface, margin) = sample(partial, pixel);
            assert_eq!(surface, Clear);
            assert!(margin >= MIN_EDGE_PX);
        }
    }
}

#[test]
fn control_rendering_detects_both_independent_shape_changes() {
    controls();
    for (mesh, (center, surface)) in [([60, 43], Left), ([132, 55], Right)]
        .into_iter()
        .enumerate()
    {
        let mut rigid = B;
        // A translation that matches the first vertex cannot match the new
        // shape: the other two vertices use different child weights.
        rigid[mesh] = A[mesh]
            .map(|p| std::array::from_fn(|axis| p[axis] + B[mesh][0][axis] - A[mesh][0][axis]));
        let rigid = project(rigid);
        let b = projected_triangles(1);
        for pixel in patch_pixels(center) {
            assert_eq!(sample(b, pixel).0, surface);
            let (wrong, margin) = sample(rigid, pixel);
            assert_eq!(wrong, Clear);
            assert!(margin >= MIN_EDGE_PX);
        }
    }
}
