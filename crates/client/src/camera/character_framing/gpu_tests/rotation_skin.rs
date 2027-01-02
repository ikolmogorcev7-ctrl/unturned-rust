//! CPU-only XYZW clip playback through a common rig and two skin palettes.
mod reference;

use glam::Quat;
use native_engine::{
    animation_clip::{BoundClip, Channel, ClipError, Playback, RotationKey, RotationTrack, Track},
    animation_curve::{ScalarHermiteCurve, ScalarHermiteKey},
    rig::{
        Affine, Influences, PreparedSkin, RendererFrames, RigInstance, Skeleton, SkinBinding,
        SkinOutput,
    },
};
use reference::{Positions, Quaternion, TOLERANCE, Variant, max_error};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

const DURATION: u32 = 7;
const PARENT_OFFSET: [f32; 3] = [0.5, 1.25, -0.75];
const CHILD_OFFSET: [f32; 3] = [0.5, -0.75, 0.25];
const MODEL_OFFSET: [f32; 3] = [3., -2., 4.];
const SCALE: [f32; 3] = [1.5, 0.75, -1.25];

const BIND_POINTS: [[f32; 3]; 5] = [
    [1., 0.25, -0.5],
    [-0.75, 1.75, 0.25],
    [0.5, -0.5, 1.],
    [1.5, 1.5, -1.25],
    [0., 2.25, -0.5],
];
const CHILD_WEIGHTS: [f32; 5] = [0., 0.75, 1., 0.375, 0.5];
const ORDERS: [&[usize]; 2] = [&[0, 1, 2, 3, 4], &[2, 0, 1]];
const PALETTES: [[usize; 2]; 2] = [[1, 2], [2, 1]];
const I: [f32; 4] = [0., 0., 0., 1.];
const NEG_I: [f32; 4] = [0., 0., 0., -1.];
const ZERO: [f32; 4] = [0.; 4];

const TURN: [RotationKey; 3] = [
    RotationKey {
        time_ticks: 0.,
        value: I,
        incoming: ZERO,
        outgoing: [0.09375, 0.125, 0., 0.],
    },
    RotationKey {
        time_ticks: 3.,
        value: [0.6, 0.8, 0., 0.],
        incoming: [0., 0., 0., -0.25],
        outgoing: [0., 0., 0., -0.375],
    },
    RotationKey {
        time_ticks: 7.,
        value: NEG_I,
        incoming: [-0.1875, -0.25, 0., 0.],
        outgoing: ZERO,
    },
];
const CANCELLATION: [RotationKey; 2] = [
    RotationKey {
        time_ticks: 0.,
        value: I,
        incoming: ZERO,
        outgoing: [0.125, 0., 0., 0.],
    },
    RotationKey {
        time_ticks: 7.,
        value: NEG_I,
        incoming: [0.125, 0., 0., 0.],
        outgoing: ZERO,
    },
];

fn raw(keys: &[RotationKey], time: f64) -> Quaternion {
    let span = keys
        .windows(2)
        .find(|span| time <= f64::from(span[1].time_ticks))
        .unwrap();
    let [a, b] = span else {
        unreachable!("two keys per span")
    };
    let start = f64::from(a.time_ticks);
    let elapsed = f64::from(b.time_ticks) - start;
    reference::raw_quaternion(
        a.value.map(f64::from),
        a.outgoing.map(f64::from),
        b.value.map(f64::from),
        b.incoming.map(f64::from),
        elapsed,
        (time - start) / elapsed,
    )
}

fn affine(offset: [f32; 3], rotation: Quat, scale: [f32; 3]) -> Affine {
    Affine::from_trs(offset, rotation.to_array(), scale).unwrap()
}

struct Fixture {
    skeleton: Arc<Skeleton>,
    clip: BoundClip,
    rest: [Affine; 2],
    parent_unscaled: Affine,
    model: Affine,
    rig: RigInstance,
    skins: [PreparedSkin; 2],
    outputs: [SkinOutput; 2],
}

#[derive(Debug)]
struct Sample {
    time: f32,
    rotation: [f32; 4],
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    revision: u64,
    worlds: [[u32; 16]; 2],
    positions: [Vec<[u32; 3]>; 2],
}

impl Fixture {
    fn new(keys: &[RotationKey], playback: Playback) -> Self {
        let skeleton = Skeleton::new(&[None, Some(0), Some(1)]).unwrap();
        let curve =
            ScalarHermiteCurve::try_new(&[[0., 7. / 16.], [7., -7. / 16.]].map(|[time, slope]| {
                ScalarHermiteKey {
                    time,
                    value: 0.,
                    in_derivative: slope,
                    out_derivative: slope,
                }
            }))
            .unwrap();
        let clip = BoundClip::bind_with_rotations(
            skeleton.clone(),
            DURATION,
            playback,
            vec![Track {
                node: 2,
                channel: Channel::Ty,
                curve,
            }],
            vec![RotationTrack {
                node: 1,
                keys: keys.to_vec(),
            }],
        )
        .unwrap();
        assert!(clip.nodes().eq([1, 2]));
        let rest_rotation = Quat::from_rotation_z(FRAC_PI_2);
        let rest = [
            affine(PARENT_OFFSET, rest_rotation, SCALE),
            affine(CHILD_OFFSET, Quat::IDENTITY, [1.; 3]),
        ];
        let inverse_binds = [
            rest[0].inverse().unwrap(),
            rest[0].compose(rest[1]).unwrap().inverse().unwrap(),
        ];
        let bindings = PALETTES.map(|nodes| {
            SkinBinding::new(
                skeleton.clone(),
                0,
                &nodes,
                &nodes.map(|node| inverse_binds[node - 1]),
            )
            .unwrap()
        });
        let rig = RigInstance::new(skeleton.clone(), &bindings).unwrap();
        let skins = std::array::from_fn(|level| {
            let parent_slot = u16::from(PALETTES[level][0] != 1);
            let (positions, influences): (Vec<_>, Vec<_>) = ORDERS[level]
                .iter()
                .map(|&id| {
                    let child = CHILD_WEIGHTS[id];
                    let influence = Influences {
                        indices: [parent_slot, 1 - parent_slot, 0, 0],
                        weights: [1. - child, child, 0., 0.],
                    };
                    (BIND_POINTS[id], influence)
                })
                .unzip();
            PreparedSkin::new(bindings[level].clone(), &positions, &influences).unwrap()
        });
        let outputs = skins.each_ref().map(|skin| SkinOutput::new(skin).unwrap());
        Self {
            skeleton,
            clip,
            rest,
            parent_unscaled: affine(PARENT_OFFSET, rest_rotation, [1.; 3]),
            model: affine(MODEL_OFFSET, Quat::from_rotation_y(FRAC_PI_2), [1.; 3]),
            rig,
            skins,
            outputs,
        }
    }

    fn publish(&mut self, ticks: u64, alpha: f32) -> Result<Sample, ClipError> {
        let sample = self.clip.sample(&self.skeleton, ticks, alpha)?;
        let [parent, child] = sample.joints else {
            panic!("expected two target nodes")
        };
        assert!(child.xyzw().is_none());
        let meta = Sample {
            time: sample.time_ticks,
            rotation: parent.xyzw().unwrap(),
        };
        let local = [
            Affine::IDENTITY,
            parent
                .local(self.rest[0], self.parent_unscaled, SCALE)
                .unwrap(),
            child.local(self.rest[1], self.rest[1], [1.; 3]).unwrap(),
        ];
        self.rig
            .update_skinned(
                &local,
                self.model,
                RendererFrames::Nodes(&[0, 0]),
                &self.skins.each_ref(),
                &mut self.outputs,
                None,
            )
            .unwrap();
        Ok(meta)
    }

    fn positions(&self) -> Positions {
        let frame = self.rig.frame().unwrap();
        std::array::from_fn(|level| {
            let world = frame.renderer(level).unwrap().world();
            self.outputs[level]
                .positions()
                .unwrap()
                .iter()
                .map(|&point| world.transform_point(point).unwrap().map(f64::from))
                .collect()
        })
    }

    fn snapshot(&self) -> Snapshot {
        let frame = self.rig.frame().unwrap();
        Snapshot {
            revision: frame.revision(),
            worlds: std::array::from_fn(|i| {
                frame
                    .renderer(i)
                    .unwrap()
                    .world()
                    .to_cols()
                    .map(f32::to_bits)
            }),
            positions: self.outputs.each_ref().map(|output| {
                output
                    .positions()
                    .unwrap()
                    .iter()
                    .map(|vertex| vertex.map(f32::to_bits))
                    .collect()
            }),
        }
    }
}

fn compare(actual: &Positions, expected: &Positions) -> [f64; 2] {
    let deltas = std::array::from_fn(|level| max_error(&actual[level], &expected[level]));
    assert!(
        deltas.into_iter().all(|err| err <= TOLERANCE),
        "level errors: {deltas:?}"
    );
    deltas
}

#[test]
fn full_turn_moves_both_levels_and_returns_to_identical_vertices() {
    // Includes both span midpoints, an off-midpoint fraction, and the final incoming arc.
    let samples = [
        (0, 0., 0.),
        (2, 0.5, 1.5),
        (3, 0.25, 2.25),
        (3, 1., 3.),
        (5, 1., 5.),
        (7, 0.75, 6.75),
        (7, 1., 0.),
    ];
    let mut fixture = Fixture::new(&TURN, Playback::Loop);
    let mut first = None;
    for (index, (ticks, alpha, time)) in samples.into_iter().enumerate() {
        let sample = fixture.publish(ticks, alpha).unwrap();
        assert_eq!(sample.time, time);
        let t = f64::from(time);
        let raw = raw(&TURN, t);
        let expected = reference::vertices(raw, t, Variant::Correct);
        let actual = fixture.positions();
        let errors = compare(&actual, &expected);
        for (&bind_id, point) in ORDERS[1].iter().zip(&actual[1]) {
            assert_eq!(actual[0][bind_id], *point);
        }
        let snapshot = fixture.snapshot();
        assert_eq!(snapshot.revision, index as u64 + 1);
        if index == 0 {
            first = Some(snapshot);
        } else if time == 0. {
            let initial = first.as_ref().unwrap();
            assert_eq!(snapshot.positions, initial.positions);
            assert_eq!(snapshot.worlds, initial.worlds);
            assert_eq!(sample.rotation, I);
        } else if t == 6.75 {
            assert!(sample.rotation[0] > 0. && sample.rotation[3] < 0.);
        }
        println!(
            "GPU027_PHASE={}",
            serde_json::json!({
                "ticks": ticks, "alpha": alpha, "time": t, "revision": index + 1,
                "raw_norm": reference::norm(raw), "rotation": sample.rotation,
                "child_y": reference::child_y(t), "errors": errors, "vertices": actual,
            })
        );
    }

    // Once evaluates the authored -q key itself. Loop mode tests the reset separately.
    let mut once = Fixture::new(&TURN, Playback::Once);
    once.publish(0, 0.).unwrap();
    let start = once.snapshot();
    let end = once.publish(u64::from(DURATION), 1.).unwrap();
    assert_eq!(end.time, DURATION as f32);
    assert_eq!(end.rotation, NEG_I);
    let actual = once.positions();
    let expected = reference::vertices(
        raw(&TURN, f64::from(end.time)),
        f64::from(end.time),
        Variant::Correct,
    );
    let errors = compare(&actual, &expected);
    assert_eq!(once.snapshot().positions, start.positions);
    println!(
        "GPU027_ENDPOINT={}",
        serde_json::json!({
            "time": end.time, "rotation": end.rotation, "errors": errors, "same_vertices_as_start": true,
        })
    );
}

#[test]
fn controls_reject_raw_rotation_wrong_scale_order_and_only_stale_low_detail() {
    let mut fixture = Fixture::new(&TURN, Playback::Loop);
    let from = fixture.publish(2, 0.5).unwrap();
    let old = fixture.positions();
    compare(
        &old,
        &reference::vertices(
            raw(&TURN, f64::from(from.time)),
            f64::from(from.time),
            Variant::Correct,
        ),
    );

    for (ticks, alpha) in [(3, 0.25), (5, 1.)] {
        let sample = fixture.publish(ticks, alpha).unwrap();
        let time = f64::from(sample.time);
        let raw = raw(&TURN, time);
        let expected = reference::vertices(raw, time, Variant::Correct);
        let actual = fixture.positions();
        let errors = compare(&actual, &expected);
        let unnormalized = reference::vertices(raw, time, Variant::RawQuaternion);
        let wrong_scale = reference::vertices(raw, time, Variant::RotationBeforeScale);
        let raw_error =
            std::array::from_fn::<_, 2, _>(|i| max_error(&unnormalized[i], &expected[i]));
        let scale_error =
            std::array::from_fn::<_, 2, _>(|i| max_error(&wrong_scale[i], &expected[i]));
        let stale_b = max_error(&old[1], &expected[1]);
        assert!(Affine::from_trs([0.; 3], raw.map(|value| value as f32), SCALE).is_err());
        assert!(
            raw_error
                .into_iter()
                .chain(scale_error)
                .all(|err| err > 0.1)
        );
        assert!(stale_b > 0.1 && errors[0] <= TOLERANCE);
        println!(
            "GPU027_MUTANTS={}",
            serde_json::json!({
                "time": time, "raw_quaternion": raw_error, "rotation_before_scale": scale_error,
                "fresh_high_detail": errors[0], "only_stale_low_detail": stale_b,
            })
        );
    }
}

#[test]
fn degenerate_sample_preserves_both_meshes_and_the_same_clip_recovers() {
    let mut fixture = Fixture::new(&CANCELLATION, Playback::Loop);
    let before = fixture.publish(2, 0.25).unwrap();
    assert_eq!(before.time, 1.25);
    let t = f64::from(before.time);
    let before_errors = compare(
        &fixture.positions(),
        &reference::vertices(raw(&CANCELLATION, t), t, Variant::Correct),
    );
    let snapshot = fixture.snapshot();
    assert_eq!(reference::norm(raw(&CANCELLATION, 3.5)), 0.);
    assert_eq!(
        fixture.publish(4, 0.5).unwrap_err(),
        ClipError::DegenerateRotation(1)
    );
    assert_eq!(fixture.snapshot(), snapshot);

    let retry = fixture.publish(5, 0.75).unwrap();
    assert_eq!(retry.time, 4.75);
    let t = f64::from(retry.time);
    let retry_errors = compare(
        &fixture.positions(),
        &reference::vertices(raw(&CANCELLATION, t), t, Variant::Correct),
    );
    let recovered = fixture.snapshot();
    assert_eq!(recovered.revision, snapshot.revision + 1);
    assert!(
        recovered
            .positions
            .iter()
            .zip(&snapshot.positions)
            .all(|(a, b)| a != b)
    );
    println!(
        "GPU027_RECOVERY={}",
        serde_json::json!({
            "before_time": before.time, "before_errors": before_errors,
            "failure_time": 3.5, "failure": "DegenerateRotation(1)",
            "revisions": [snapshot.revision, snapshot.revision, recovered.revision],
            "retry_time": retry.time, "retry_errors": retry_errors,
        })
    );
}
