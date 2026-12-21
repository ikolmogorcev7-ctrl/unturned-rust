//! CPU-only check of replacing one level of detail at a shared clip pose.
mod reference;

use crate::renderer::{CharacterFrame, CharacterHandle, CharacterMeshInput, CharacterPlan};
use glam::{Mat4, Quat};
use native_engine::{
    animation_clip::{BoundClip, Channel, Playback, Track},
    animation_curve::{ScalarHermiteCurve, ScalarHermiteKey},
    rig::{
        Affine, Influences, PreparedSkin, RendererFrames, RigInstance, Skeleton, SkinBinding,
        SkinOutput,
    },
};
use reference::{COMMON, GROUND_Y, Marker, TOLERANCE, error};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

const GENERATION: [u8; 32] = [0x25; 32];
const TINT: [f32; 4] = [0.25, 0.5, 0.75, 1.];

struct Level {
    order: &'static [Marker],
    palette: [usize; 3],
    indices: &'static [u32],
}

const LEVELS: [Level; 2] = [
    Level {
        order: &[
            Marker::Support,
            Marker::Hip,
            Marker::Knee,
            Marker::Toe,
            Marker::Heel,
            Marker::Brace,
        ],
        palette: [0, 1, 2],
        indices: &[0, 1, 5, 0, 5, 2, 1, 2, 5, 2, 3, 4, 2, 4, 5],
    },
    Level {
        order: &[Marker::Toe, Marker::Hip, Marker::Support, Marker::Knee],
        palette: [2, 0, 1],
        indices: &[2, 1, 0, 1, 3, 0],
    },
];

#[derive(Clone, Copy)]
struct Phase {
    name: &'static str,
    ticks: u64,
    alpha: f32,
    time: f32,
    clearance: [f64; 2],
}

const PHASES: [Phase; 3] = [
    Phase {
        name: "stance",
        ticks: 0,
        alpha: 0.,
        time: 0.,
        clearance: [0., 0.],
    },
    Phase {
        name: "midstep",
        ticks: 1,
        alpha: 0.5,
        time: 0.5,
        clearance: [0.16, 0.18],
    },
    Phase {
        name: "raised",
        ticks: 1,
        alpha: 1.,
        time: 1.,
        clearance: [0.62, 0.65],
    },
];

fn bind_vertex(marker: Marker) -> ([f32; 3], usize) {
    match marker {
        Marker::Support => ([-1., 0., 0.25], 0),
        Marker::Hip => ([1., 2., 0.], 1),
        Marker::Knee => ([1., 1., 0.], 2),
        Marker::Toe => ([1., 0., 0.5], 2),
        Marker::Heel => ([1., 0., 0.75], 2),
        Marker::Brace => ([1., 2., 0.5], 1),
    }
}

impl Level {
    fn plan(&self) -> CharacterPlan {
        CharacterPlan::new(
            GENERATION,
            &[CharacterMeshInput {
                vertex_count: self.order.len(),
                indices: self.indices,
                tint: TINT,
            }],
        )
        .unwrap()
    }

    fn marker(&self, positions: &[[f32; 3]], marker: Marker) -> [f32; 3] {
        positions[self
            .order
            .iter()
            .position(|&point| point == marker)
            .unwrap()]
    }
}

struct Fixture {
    skeleton: Arc<Skeleton>,
    clip: BoundClip,
    rest: [Affine; 3],
    instance_world: Affine,
    rig: RigInstance,
    skins: [PreparedSkin; 2],
    outputs: [SkinOutput; 2],
}

fn transform(translation: [f32; 3], rotation: Quat) -> Affine {
    Affine::from_trs(translation, rotation.to_array(), [1.; 3]).unwrap()
}

fn turn_track(node: usize) -> Track {
    let curve = ScalarHermiteCurve::try_new(&[0., 1.].map(|time| ScalarHermiteKey {
        time,
        value: 30. * time,
        in_derivative: 30.,
        out_derivative: 30.,
    }))
    .unwrap();
    Track {
        node,
        channel: Channel::Rz,
        curve,
    }
}

impl Fixture {
    fn new(second_palette: [usize; 3]) -> Self {
        let skeleton = Skeleton::new(&[None, Some(0), Some(1)]).unwrap();
        let clip = BoundClip::bind(
            skeleton.clone(),
            1,
            Playback::Once,
            vec![turn_track(2), turn_track(1)],
        )
        .unwrap();
        assert!(clip.nodes().eq([1, 2]));
        let rest = [
            Affine::IDENTITY,
            transform([1., 2., 0.], Quat::from_rotation_z(FRAC_PI_2)),
            transform([-1., 0., 0.], Quat::IDENTITY),
        ];
        let inverse_binds = [
            Affine::IDENTITY,
            rest[1].inverse().unwrap(),
            rest[1].compose(rest[2]).unwrap().inverse().unwrap(),
        ];
        let bindings = [LEVELS[0].palette, second_palette].map(|palette| {
            SkinBinding::new(
                skeleton.clone(),
                0,
                &palette,
                &palette.map(|node| inverse_binds[node]),
            )
            .unwrap()
        });
        let rig = RigInstance::new(skeleton.clone(), &bindings).unwrap();
        let skins = std::array::from_fn(|level| {
            let layout = &LEVELS[level];
            let (positions, influences): (Vec<_>, Vec<_>) = layout
                .order
                .iter()
                .map(|&marker| {
                    let (position, bone) = bind_vertex(marker);
                    // Keep the vertex slot numbers when deliberately swapping B's palette.
                    let slot = layout
                        .palette
                        .iter()
                        .position(|&node| node == bone)
                        .unwrap();
                    (
                        position,
                        Influences {
                            indices: [slot as u16, 0, 0, 0],
                            weights: [1., 0., 0., 0.],
                        },
                    )
                })
                .unzip();
            PreparedSkin::new(bindings[level].clone(), &positions, &influences).unwrap()
        });
        let outputs = skins.each_ref().map(|skin| SkinOutput::new(skin).unwrap());
        Self {
            skeleton,
            clip,
            rest,
            instance_world: transform([4., 1.25, -3.], Quat::from_rotation_y(FRAC_PI_2)),
            rig,
            skins,
            outputs,
        }
    }

    fn sample(&mut self, phase: Phase) -> f32 {
        let sample = self
            .clip
            .sample(&self.skeleton, phase.ticks, phase.alpha)
            .unwrap();
        assert_eq!(sample.time_ticks.to_bits(), phase.time.to_bits());
        let mut local = self.rest;
        for (node, delta) in [1, 2].into_iter().zip(sample.joints) {
            assert_eq!(delta.value(Channel::Rz), 30. * phase.time);
            local[node] = delta
                .local(self.rest[node], self.rest[node], [1.; 3])
                .unwrap();
        }
        self.rig
            .update_skinned(
                &local,
                self.instance_world,
                RendererFrames::Nodes(&[0, 0]),
                &self.skins.each_ref(),
                &mut self.outputs,
                None,
            )
            .unwrap();
        sample.time_ticks
    }
}

fn verify_level(frame: &CharacterFrame<'_>, level: &Level, phase: Phase) -> [f64; 3] {
    let [positions] = frame.positions() else {
        panic!("expected exactly one selected mesh")
    };
    let [model] = frame.renderer_worlds() else {
        panic!("expected exactly one selected model")
    };
    let time = f64::from(phase.time);
    assert_eq!(positions.len(), level.order.len());
    let mut max_error: f64 = 0.;
    let mut min_y = f64::INFINITY;
    for (&marker, &position) in level.order.iter().zip(*positions) {
        let world = model.transform_point(position).unwrap();
        let local_error = error(position, reference::local(marker, time));
        let world_error = error(world, reference::world(marker, time));
        assert!(
            local_error <= TOLERANCE && world_error <= TOLERANCE,
            "{} {marker:?}: local error {local_error}, world error {world_error}",
            phase.name
        );
        max_error = max_error.max(local_error).max(world_error);
        min_y = min_y.min(f64::from(world[1]));
    }
    let clearance = |marker| {
        let point = model
            .transform_point(level.marker(positions, marker))
            .unwrap();
        f64::from(point[1]) - GROUND_Y
    };
    let support = clearance(Marker::Support);
    let toe = clearance(Marker::Toe);
    assert!(min_y >= GROUND_Y - TOLERANCE);
    assert!(
        support.abs() <= TOLERANCE,
        "{} support {support}",
        phase.name
    );
    assert!(
        (phase.clearance[0] - TOLERANCE..=phase.clearance[1] + TOLERANCE).contains(&toe),
        "{} toe clearance {toe}",
        phase.name
    );
    [max_error, support, toe]
}

#[test]
fn switching_levels_keeps_pose_and_support() {
    let mut fixture = Fixture::new(LEVELS[1].palette);
    for (phase_index, phase) in PHASES.into_iter().enumerate() {
        let sampled_time = fixture.sample(phase);
        let published = fixture.rig.frame().unwrap();
        let revision = published.revision();
        assert_eq!(revision, phase_index as u64 + 1);
        assert_eq!(published.renderer_count(), 2);

        let joints = [1, 2].map(|node| published.pose().world(node).unwrap());
        for (world, marker) in joints.into_iter().zip([Marker::Hip, Marker::Knee]) {
            assert!(
                error(
                    world.transform_point([0.; 3]).unwrap(),
                    reference::world(marker, f64::from(sampled_time))
                ) <= TOLERANCE
            );
        }
        let detailed = fixture.outputs[0].positions().unwrap();
        let expected_common =
            COMMON.map(|marker| LEVELS[0].marker(detailed, marker).map(f32::to_bits));
        let mut measures = Vec::new();
        for selected in [0, 1, 0] {
            let layout = &LEVELS[selected];
            // Only CPU plan/layout validation. This handle owns no GPU resources.
            let handle = CharacterHandle::installed(Arc::new(layout.plan()));
            let positions = [fixture.outputs[selected].positions().unwrap()];
            let models = [published.renderer(selected).unwrap().world()];
            let frame = handle.frame(revision, &positions, &models).unwrap();
            frame.validate_for(&handle, &Mat4::IDENTITY).unwrap();
            assert_eq!(frame.instance_revision(), revision);

            let plan = handle.plan();
            let [mesh] = plan.meshes() else {
                panic!("expected one planned level")
            };
            assert_eq!(plan.content_generation(), &GENERATION);
            assert_eq!(plan.bytes().mesh_count, 1);
            assert_eq!(mesh.vertex_count(), layout.order.len());
            assert_eq!(mesh.indices(), layout.indices);
            let measure = verify_level(&frame, layout, phase);
            measures.push(measure);
            assert_eq!(models, [fixture.instance_world]);

            let common = COMMON.map(|marker| {
                layout
                    .marker(frame.positions()[0], marker)
                    .map(f32::to_bits)
            });
            assert_eq!(common, expected_common);
            if selected == 0 {
                assert!(
                    detailed
                        .iter()
                        .map(|point| point.map(f32::to_bits))
                        .eq(frame.positions()[0]
                            .iter()
                            .map(|point| point.map(f32::to_bits)))
                );
            }
        }
        assert_eq!(published.revision(), revision);
        assert_eq!(sampled_time.to_bits(), phase.time.to_bits());
        println!(
            "GPU025_PHASE={}",
            serde_json::json!({
                "name": phase.name, "time": sampled_time, "revision": revision,
                "measures_a_b_a": measures,
            })
        );
    }
}

#[test]
fn swapped_palette_and_stale_vertices_fail_the_same_world_control() {
    let mut correct = Fixture::new(LEVELS[1].palette);
    // Keep bind transforms paired with their bones. Only B's slot mapping is wrong.
    let mut wrong = Fixture::new([1, 0, 2]);
    for phase in PHASES {
        let previous_b =
            (phase.ticks != 0).then(|| correct.outputs[1].positions().unwrap().to_vec());
        correct.sample(phase);
        wrong.sample(phase);
        let published = correct.rig.frame().unwrap();
        let model = published.renderer(1).unwrap().world();
        let expected = reference::world(Marker::Toe, f64::from(phase.time));
        let handle = CharacterHandle::installed(Arc::new(LEVELS[1].plan()));
        let toe_error = |points| {
            let vertices = [points];
            let models = [model];
            let frame = handle
                .frame(published.revision(), &vertices, &models)
                .unwrap();
            let toe = LEVELS[1].marker(frame.positions()[0], Marker::Toe);
            error(
                frame.renderer_worlds()[0].transform_point(toe).unwrap(),
                expected,
            )
        };
        let correct_error = toe_error(correct.outputs[1].positions().unwrap());
        assert!(correct_error <= TOLERANCE);
        let palette_error = toe_error(wrong.outputs[1].positions().unwrap());
        if let Some(previous_b) = previous_b.as_deref() {
            let stale_error = toe_error(previous_b);
            assert!(
                palette_error > 0.09,
                "{} palette error {palette_error}",
                phase.name
            );
            assert!(
                stale_error > 0.16,
                "{} stale error {stale_error}",
                phase.name
            );
            println!(
                "GPU025_MUTANTS={}",
                serde_json::json!({
                    "name": phase.name, "palette_error": palette_error, "stale_error": stale_error,
                })
            );
        } else {
            // The incorrect bind is structurally valid and can pass at rest.
            assert!(palette_error <= TOLERANCE);
        }
    }
}

#[test]
fn a_single_level_plan_rejects_other_topology_or_both_meshes() {
    let mut fixture = Fixture::new(LEVELS[1].palette);
    fixture.sample(PHASES[0]);
    let published = fixture.rig.frame().unwrap();
    let model = published.renderer(0).unwrap().world();
    let [detailed, simplified] = fixture
        .outputs
        .each_ref()
        .map(|output| output.positions().unwrap());
    assert!(
        CharacterPlan::new(
            GENERATION,
            &[CharacterMeshInput {
                vertex_count: simplified.len(),
                indices: LEVELS[0].indices,
                tint: TINT,
            }]
        )
        .is_err()
    );
    let handle = CharacterHandle::installed(Arc::new(LEVELS[0].plan()));
    assert!(
        handle
            .frame(published.revision(), &[simplified], &[model])
            .is_err()
    );
    assert!(
        handle
            .frame(
                published.revision(),
                &[detailed, simplified],
                &[model, model]
            )
            .is_err()
    );
}
