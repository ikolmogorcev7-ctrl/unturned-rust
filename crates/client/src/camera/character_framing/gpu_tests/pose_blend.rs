//! Compare native scalar clip blending and hierarchical skinning on the CPU.
mod reference;

use glam::Quat;
use native_engine::{
    animation_clip::{BoundClip, Channel, JointDelta, Playback, Track},
    animation_curve::{ScalarHermiteCurve, ScalarHermiteKey},
    rig::{
        Affine, Influences, PreparedSkin, RendererFrames, RigInstance, Skeleton, SkinBinding,
        SkinOutput,
    },
};
use reference::{Blend, Point, SEGMENT_LENGTH, TOLERANCE, length, max_error};
use std::f32::consts::FRAC_PI_2;

const CLIPS: [[[f32; 6]; 2]; 2] = [
    [
        [35., -25., 15., 0.25, -0.5, 0.125],
        [-20., 40., -30., -0.125, 0.25, 0.375],
    ],
    [
        [-65., 42., 70., -0.375, 0.5, -0.25],
        [80., -55., 125., 0.5, -0.125, -0.25],
    ],
];
const CHANNELS: [Channel; 6] = [
    Channel::Rx,
    Channel::Ry,
    Channel::Rz,
    Channel::Tx,
    Channel::Ty,
    Channel::Tz,
];
const REST_OFFSETS: [[f32; 3]; 2] = [[0.75, 1.25, -0.5], [1.5, 0.25, -0.25]];
const MODEL_OFFSET: [f32; 3] = [3., -2., 4.];
const BIND_POINTS: [[f32; 3]; 4] = [
    [0.5, 2.75, -0.75],
    [0.5, 2.75, -2.],
    [1., 2.2, -0.4],
    [0.375, 1.5, 0.25],
];
// Child influence. The first pair is rigid. Vertex 2 also follows the hip.
const WEIGHTS: [f32; 4] = [1., 1., 0.625, 0.];
const BLEND_WEIGHTS: [f32; 5] = [0., 0.25, 0.5, 0.75, 1.];
const PROBES: [[f32; 3]; 2] = [[0.; 3], [0.25, -0.625, 0.75]];
type Vertices = [Point; 4];

fn affine(offset: [f32; 3], rotation: Quat) -> Affine {
    Affine::from_trs(offset, rotation.to_array(), [1.; 3]).unwrap()
}

fn pose_distance(a: Vertices, b: Vertices) -> f64 {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| max_error(x, y))
        .fold(0., f64::max)
}

struct Fixture {
    deltas: [[JointDelta; 2]; 2],
    rest: [Affine; 2],
    model: Affine,
    rig: RigInstance,
    skin: PreparedSkin,
    output: [SkinOutput; 1],
}

impl Fixture {
    fn new() -> Self {
        let skeleton = Skeleton::new(&[None, Some(0), Some(1)]).unwrap();
        let deltas = CLIPS.map(|pose| {
            let tracks = [2, 1]
                .into_iter()
                .flat_map(|node| {
                    CHANNELS
                        .into_iter()
                        .zip(pose[node - 1])
                        .map(move |(channel, value)| {
                            let keys =
                                [[0., 0.], [2., value]].map(|[time, key]| ScalarHermiteKey {
                                    time,
                                    value: key,
                                    in_derivative: value / 2.,
                                    out_derivative: value / 2.,
                                });
                            Track {
                                node,
                                channel,
                                curve: ScalarHermiteCurve::try_new(&keys).unwrap(),
                            }
                        })
                })
                .collect();
            let mut clip = BoundClip::bind(skeleton.clone(), 2, Playback::Once, tracks).unwrap();
            assert!(clip.nodes().eq([1, 2]));
            let sample = clip.sample(&skeleton, 2, 1.).unwrap();
            assert_eq!(sample.time_ticks, 2.);
            let joints: [JointDelta; 2] = sample.joints.try_into().unwrap();
            assert_eq!(
                joints.map(|joint| CHANNELS.map(|channel| joint.value(channel))),
                pose
            );
            joints
        });
        let rest = [
            affine(REST_OFFSETS[0], Quat::from_rotation_z(FRAC_PI_2)),
            affine(REST_OFFSETS[1], Quat::from_rotation_x(-FRAC_PI_2)),
        ];
        let inverse_binds = [
            rest[0].inverse().unwrap(),
            rest[0].compose(rest[1]).unwrap().inverse().unwrap(),
        ];
        let binding = SkinBinding::new(skeleton.clone(), 0, &[1, 2], &inverse_binds).unwrap();
        let rig = RigInstance::new(skeleton, std::slice::from_ref(&binding)).unwrap();
        let influences = WEIGHTS.map(|weight| Influences {
            indices: [0, 1, 0, 0],
            weights: [1. - weight, weight, 0., 0.],
        });
        let skin = PreparedSkin::new(binding, &BIND_POINTS, &influences).unwrap();
        let output = [SkinOutput::new(&skin).unwrap()];
        Self {
            deltas,
            rest,
            model: affine(MODEL_OFFSET, Quat::from_rotation_y(FRAC_PI_2)),
            rig,
            skin,
            output,
        }
    }

    fn blend(&mut self, from: usize, to: usize, weight: f32) -> (Vertices, [[Point; 2]; 2]) {
        let [hip, knee] = std::array::from_fn(|j| {
            let a = self.deltas[from][j];
            let b = self.deltas[to][j];
            let rest = self.rest[j];
            let blended = a.blend_local(b, weight, rest, rest, [1.; 3]).unwrap();
            let endpoint = match weight {
                0. => Some(a),
                1. => Some(b),
                _ => None,
            };
            if let Some(endpoint) = endpoint {
                let exact = endpoint.local(rest, rest, [1.; 3]).unwrap();
                assert_eq!(
                    blended.to_cols().map(f32::to_bits),
                    exact.to_cols().map(f32::to_bits)
                );
            }
            blended
        });
        self.rig
            .update_skinned(
                &[Affine::IDENTITY, hip, knee],
                self.model,
                RendererFrames::Nodes(&[0]),
                &[&self.skin],
                &mut self.output,
                None,
            )
            .unwrap();
        let frame = self.rig.frame().unwrap();
        let renderer_world = frame.renderer(0).unwrap().world();
        assert_eq!(renderer_world, self.model);
        let vertices: [[f32; 3]; 4] = self.output[0].positions().unwrap().try_into().unwrap();
        let world_points = vertices.map(|point| {
            renderer_world
                .transform_point(point)
                .unwrap()
                .map(f64::from)
        });
        let joints = [1, 2].map(|node| {
            let world = frame.pose().world(node).unwrap();
            PROBES.map(|point| world.transform_point(point).unwrap().map(f64::from))
        });
        (world_points, joints)
    }
}

#[test]
fn shortest_arc_and_rigid_length_match_the_scalar_reference_in_both_directions() {
    let [hip_dot, knee_dot] = reference::endpoint_dots();
    assert!(hip_dot > 0.4 && knee_dot < -0.003);
    let mut fixture = Fixture::new();
    let mut forward = [[[0.; 3]; 4]; 5];
    for (from, to) in [(0, 1), (1, 0)] {
        for (index, weight) in BLEND_WEIGHTS.into_iter().enumerate() {
            let expected = reference::Pose::new(from, to, f64::from(weight), Blend::Shortest);
            let (vertices, joints) = fixture.blend(from, to, weight);
            let expected_vertices = expected.vertices();
            let delta = pose_distance(vertices, expected_vertices);
            assert!(
                delta <= TOLERANCE,
                "vertex error {delta} at {from}->{to} {weight}"
            );
            let measured_length = length(vertices[0], vertices[1]);
            assert!(
                (measured_length - SEGMENT_LENGTH).abs() <= TOLERANCE,
                "rigid length {measured_length}"
            );
            assert!(
                (length(expected_vertices[0], expected_vertices[1]) - SEGMENT_LENGTH).abs()
                    <= 1e-12
            );
            let mut joint_error: f64 = 0.;
            for (j, actual) in joints.into_iter().enumerate() {
                for (probe, measured) in PROBES.into_iter().zip(actual) {
                    joint_error = joint_error.max(max_error(
                        measured,
                        expected.joint_probe(j, probe.map(f64::from)),
                    ));
                }
            }
            assert!(
                joint_error <= TOLERANCE,
                "joint error {joint_error} at {from}->{to} {weight}"
            );
            let reverse_error = if from == 0 {
                forward[index] = vertices;
                0.
            } else {
                let paired = forward[BLEND_WEIGHTS.len() - 1 - index];
                let error = pose_distance(vertices, paired);
                assert!(error <= TOLERANCE, "reverse error {error} at {weight}");
                if index == 0 || index == BLEND_WEIGHTS.len() - 1 {
                    assert_eq!(vertices, paired);
                }
                error
            };
            println!(
                "GPU026_POSE={}",
                serde_json::json!({
                    "from": from, "to": to, "weight": weight,
                    "vertex_error": delta, "joint_error": joint_error,
                    "rigid_length": measured_length, "reverse_error": reverse_error,
                    "vertices": vertices,
                })
            );
        }
    }
}

#[test]
fn controls_reject_reversed_axes_euler_lerp_long_arc_and_post_skin_lerp() {
    let mut fixture = Fixture::new();
    let (a, _) = fixture.blend(0, 1, 0.);
    let (b, _) = fixture.blend(0, 1, 1.);
    for weight in [0.25, 0.5, 0.75] {
        let w = f64::from(weight);
        let expected = reference::Pose::new(0, 1, w, Blend::Shortest).vertices();
        let (actual, _) = fixture.blend(0, 1, weight);
        assert!(pose_distance(actual, expected) <= TOLERANCE);
        let mutation_error = |blend| {
            let alternative = reference::Pose::new(0, 1, w, blend).vertices();
            pose_distance(alternative, expected)
        };
        let reversed_axes = mutation_error(Blend::ReversedAxes);
        let euler_lerp = mutation_error(Blend::LinearAngles);
        let long_arc = mutation_error(Blend::LongArc);
        let vertex_lerp = reference::lerp_vertices(a, b, w);
        let post_skin_lerp = pose_distance(vertex_lerp, expected);
        let lerped_length = length(vertex_lerp[0], vertex_lerp[1]);
        for error in [reversed_axes, euler_lerp, long_arc, post_skin_lerp] {
            assert!(error > 0.1, "mutation separation {error} at {weight}");
        }
        assert!(lerped_length < SEGMENT_LENGTH - 0.15);
        println!(
            "GPU026_MUTANTS={}",
            serde_json::json!({
                "weight": weight, "reversed_axes": reversed_axes, "euler_lerp": euler_lerp,
                "long_arc": long_arc, "post_skin_lerp": post_skin_lerp,
                "post_skin_rigid_length": lerped_length,
            })
        );
    }
}
