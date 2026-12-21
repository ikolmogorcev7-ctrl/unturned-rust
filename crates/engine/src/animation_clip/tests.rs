use super::{
    BoundClip,
    Channel::{self, Rx, Ty, Tz},
    ClipError, MAX_DURATION,
    Playback::{Loop, Once},
    Track,
};
use crate::{
    animation_curve::{ScalarHermiteCurve, ScalarHermiteKey},
    rig::Skeleton,
};
use std::sync::Arc;

fn rig() -> Arc<Skeleton> {
    Skeleton::new(&[None, Some(0), Some(1)]).unwrap()
}

fn key(time: f32, value: f32, slope: f32) -> ScalarHermiteKey {
    ScalarHermiteKey {
        time,
        value,
        in_derivative: slope,
        out_derivative: slope,
    }
}

fn track(node: usize, channel: Channel, keys: &[ScalarHermiteKey]) -> Track {
    Track {
        node,
        channel,
        curve: ScalarHermiteCurve::try_new(keys).unwrap(),
    }
}

fn flat(node: usize, channel: Channel, value: f32) -> Track {
    track(node, channel, &[key(0., value, 0.), key(6., value, 0.)])
}

#[test]
fn bind_checks_targets_and_full_key_range_before_playback() {
    let first = || flat(2, Rx, 1.);
    for duration in [0, MAX_DURATION + 1] {
        assert_eq!(
            BoundClip::bind(rig(), duration, Once, vec![first()]).unwrap_err(),
            ClipError::Duration
        );
    }
    for duration in [1, MAX_DURATION] {
        let keys = [key(0., 0., 0.), key(duration as f32, 1., 0.)];
        let clip = BoundClip::bind(rig(), duration, Once, vec![track(1, Ty, &keys)]).unwrap();
        assert_eq!(clip.duration_ticks(), duration);
        assert_eq!(clip.playback(), Once);
    }
    let reject = |tracks| BoundClip::bind(rig(), 6, Loop, tracks).unwrap_err();
    assert_eq!(reject(vec![]), ClipError::TrackCount);
    assert_eq!(reject(vec![flat(3, Ty, 0.)]), ClipError::Node(3));
    assert_eq!(
        reject(vec![first(), flat(1, Rx, 1.), first()]),
        ClipError::Duplicate {
            node: 2,
            channel: Rx
        }
    );
    for (start, end) in [(1., 6.), (0., 5.), (0., 7.)] {
        let mismatched = track(1, Ty, &[key(start, 0., 0.), key(end, 0., 0.)]);
        assert_eq!(
            reject(vec![first(), mismatched]),
            ClipError::KeyRange { track: 1 }
        );
    }
    let open = track(1, Ty, &[key(0., 1., 0.), key(6., 2., 0.)]);
    assert_eq!(
        reject(vec![first(), open]),
        ClipError::OpenLoop { track: 1 }
    );
}

#[test]
fn once_groups_channels_by_joint_and_reuses_the_buffer_for_the_same_rig_only() {
    let skeleton = rig();
    // The exact quadratic y=t² on unequal spans with a fractional interior key.
    let parabola = [0., 1.5, 6.].map(|t| key(t, t * t, 2. * t));
    let tracks = vec![track(2, Ty, &parabola), flat(1, Ty, -4.), flat(2, Rx, 12.)];
    let mut clip = BoundClip::bind(Arc::clone(&skeleton), 6, Once, tracks).unwrap();
    assert_eq!(clip.nodes().collect::<Vec<_>>(), [1, 2]);
    assert_eq!(clip.joint_count(), 2);
    let slots: Vec<_> = clip
        .bindings()
        .map(|(slot, t)| (slot, t.node, t.channel))
        .collect();
    assert_eq!(slots, [(0, 1, Ty), (1, 2, Rx), (1, 2, Ty)]);
    assert_eq!(
        clip.sample(&rig(), 1, 1.).unwrap_err(),
        ClipError::DifferentSkeleton
    );
    for alpha in [f32::NAN, -0.5, 1.5] {
        assert_eq!(
            clip.sample(&skeleton, 0, alpha).unwrap_err(),
            ClipError::Fraction
        );
    }
    let buffer = clip.sample(&skeleton, 0, 0.).unwrap().joints.as_ptr();
    for (ticks, alpha, t) in [
        (0, 0.75, 0.),
        (2, 0.5, 1.5),
        (4, 0.25, 3.25),
        (6, 1., 6.),
        (u64::MAX, 0., 6.),
    ] {
        let sample = clip.sample(&skeleton, ticks, alpha).unwrap();
        assert_eq!(sample.time_ticks, t);
        assert_eq!(sample.joints.as_ptr(), buffer);
        assert_eq!(sample.joints[0].value(Ty), -4.);
        assert_eq!(sample.joints[0].value(Rx), 0.);
        assert_eq!(sample.joints[1].value(Rx), 12.);
        assert_eq!(sample.joints[1].value(Ty), t * t);
    }
}

#[test]
fn loop_wraps_at_the_seam_and_reduces_large_ticks_before_interpolation() {
    let skeleton = rig();
    let keys = [key(0., 5., 0.), key(2., 13., 0.), key(6., 5., 0.)];
    let mut clip = BoundClip::bind(skeleton.clone(), 6, Loop, vec![track(1, Ty, &keys)]).unwrap();
    for (ticks, alpha, time, value) in [
        (0, 1., 0., 5.),
        (6, 0., 5., 6.25),
        (6, 1., 0., 5.),
        (7, 0., 0., 5.),
        (7, 1., 1., 9.),
        // (2^64 - 2) % 6 = 2. At 2.5 the second span is 1/8 complete.
        (u64::MAX, 0.5, 2.5, 12.65625),
    ] {
        let sample = clip.sample(&skeleton, ticks, alpha).unwrap();
        assert_eq!(sample.time_ticks, time);
        assert_eq!(sample.joints[0].value(Ty), value);
    }
}

#[test]
fn overshoot_on_the_last_channel_does_not_poison_a_retry() {
    let skeleton = rig();
    let linear = track(1, Ty, &[key(0., 0., 1.), key(6., 6., 1.)]);
    // Both endpoints are legal. The midpoint exceeds the limit by three.
    let bump = track(2, Tz, &[key(0., 1_000_000., 2.), key(6., 1_000_000., -2.)]);
    let mut clip = BoundClip::bind(skeleton.clone(), 6, Once, vec![linear, bump]).unwrap();
    let start = clip.sample(&skeleton, 0, 0.).unwrap().joints.to_vec();
    for _ in 0..2 {
        assert_eq!(
            clip.sample(&skeleton, 3, 1.).unwrap_err(),
            ClipError::SampleRange {
                node: 2,
                channel: Tz
            }
        );
    }
    assert_eq!(clip.sample(&skeleton, 0, 0.).unwrap().joints, start);
    let end = clip.sample(&skeleton, 6, 1.).unwrap();
    assert_eq!(end.joints[0].value(Ty), 6.);
    assert_eq!(end.joints[1].value(Tz), 1_000_000.);
}

#[test]
fn track_and_total_key_limits_are_independent_and_inclusive() {
    let skeleton = Skeleton::new(&[None; 66]).unwrap();
    let bind = |tracks| BoundClip::bind(skeleton.clone(), 6, Once, tracks);
    // 64 x 32 keys consume the full 2048-key budget. Vary only the last curve.
    let dense = |last: usize| {
        (1..=64)
            .map(|node| {
                let count = if node == 64 { last } else { 32 };
                let keys: Vec<_> = (0..count)
                    .map(|i| key(6. * i as f32 / (count - 1) as f32, node as f32, 0.))
                    .collect();
                track(node, Ty, &keys)
            })
            .collect::<Vec<_>>()
    };
    let mut clip = bind(dense(32)).unwrap();
    assert_eq!(clip.joint_count(), 64);
    assert_eq!(
        clip.sample(&skeleton, 6, 1.).unwrap().joints[63].value(Ty),
        64.
    );
    assert_eq!(bind(dense(33)).unwrap_err(), ClipError::KeyBudget);
    assert_eq!(
        bind((1..=65).map(|i| flat(i, Ty, 0.)).collect()).unwrap_err(),
        ClipError::TrackCount
    );
}

#[test]
fn rounding_does_not_wrap_the_last_fractional_step_early() {
    let skeleton = rig();
    let end = MAX_DURATION as f32;
    let keys = [key(0., 0., 0.), key(end - 1., 1., -1.), key(end, 0., -1.)];
    let mut clip = BoundClip::bind(
        skeleton.clone(),
        MAX_DURATION,
        Loop,
        vec![track(1, Ty, &keys)],
    )
    .unwrap();
    let tick = u64::from(MAX_DURATION);
    let sample = clip.sample(&skeleton, tick, 0.999).unwrap();
    assert!(sample.time_ticks > end - 1. && sample.time_ticks < end);
    assert!(sample.joints[0].value(Ty) > 0.);
    assert_eq!(clip.sample(&skeleton, tick, 1.).unwrap().time_ticks, 0.);
}

#[test]
fn blend_short_arc_preserves_parent_offsets_signed_scales_and_exact_endpoints() {
    use super::JointDelta;
    use crate::rig::Affine;
    let translation = [4., 1., 0.];
    let orientation = [0., 0., 1., 0.];
    let scale = [-2., 3., 1.];
    let rest = Affine::from_trs(translation, orientation, scale).unwrap();
    let unit = Affine::from_trs(translation, orientation, [1.; 3]).unwrap();
    let make = |angle, y| JointDelta {
        values: [0., 0., angle, 0., y, 0.],
        ..JointDelta::default()
    };
    let (a, b) = (make(170., 1.), make(-170., 5.));
    let mix = |weight| a.blend_local(b, weight, rest, unit, scale);
    // The short arc goes through 180 degrees. The rest half turn cancels it.
    let cols = mix(0.5).unwrap().to_cols();
    for (got, expected) in cols.into_iter().zip([
        -2., 0., 0., 0., 0., 3., 0., 0., 0., 0., 1., 0., 4., 4., 0., 1.,
    ]) {
        assert!((got - expected).abs() < 1e-5);
    }
    for (weight, endpoint) in [(0., a), (1., b)] {
        assert_eq!(a.blend(b, weight).unwrap(), endpoint);
        assert_eq!(
            mix(weight).unwrap().to_cols().map(f32::to_bits),
            endpoint
                .local(rest, unit, scale)
                .unwrap()
                .to_cols()
                .map(f32::to_bits)
        );
    }
    for bad in [f32::NAN, -0.01, 1.1, f32::INFINITY] {
        assert!(mix(bad).is_err());
        assert!(a.blend(a, bad).is_err());
    }
}

#[test]
fn nested_gait_blend_applies_rest_scale_once_and_keeps_parent_space_offsets() {
    use super::JointDelta;
    use crate::rig::Affine;
    let walk = JointDelta {
        values: [0., 0., 170., 2., 4., -1.],
        factor: [1., 1., 2.],
        ..JointDelta::default()
    };
    let run = JointDelta {
        values: [0., 0., 0., 6., 0., 3.],
        xyzw: Some(glam::Quat::from_rotation_z((-170_f32).to_radians()).to_array()),
        factor: [3., 1., 2.],
    };
    let gait = walk.blend(run, 0.5).unwrap();
    assert_eq!(gait.translation(), [4., 2., 1.]);
    assert_eq!(gait.scale_factor(), [2., 1., 2.]);
    assert!(gait.xyzw().unwrap()[2].abs() > 0.99999);
    let scale = [-2., 3., 1.];
    let basis = |s| Affine::from_trs([5., 1., 2.], [0., 0., 0., 1.], s).unwrap();
    let idle = JointDelta {
        values: [0., 0., 90., 0., 0., 0.],
        ..JointDelta::default()
    };
    let local = idle
        .blend_local(gait, 0.5, basis(scale), basis([1.; 3]), scale)
        .unwrap();
    // The local point scales to (-3, 0, 1.5), then rotates 135 degrees around Z.
    let p = local.transform_point([1., 0., 1.]).unwrap();
    let h = 3. * std::f32::consts::FRAC_1_SQRT_2;
    for (actual, expected) in p.into_iter().zip([7. + h, 2. - h, 4.]) {
        assert!((actual - expected).abs() < 1e-5);
    }
}

#[test]
fn blend_keeps_translation_only_rest_bits_and_tiny_scale_endpoints() {
    use super::JointDelta;
    use crate::rig::Affine;
    let a = JointDelta::default();
    let mut b = JointDelta {
        values: [0., 0., 0., 0., 8., 0.],
        ..a
    };
    let mut cols = Affine::IDENTITY.to_cols();
    cols[1] = -0.;
    let rest = Affine::from_cols(cols).unwrap();
    let moved = a
        .blend_local(b, 0.25, rest, Affine::IDENTITY, [1.; 3])
        .unwrap();
    cols[13] = 2.;
    assert_eq!(moved.to_cols().map(f32::to_bits), cols.map(f32::to_bits));
    assert_eq!(a.blend(b, 0.25).unwrap().xyzw(), None);
    b.factor = [f32::MIN_POSITIVE; 3];
    assert_eq!(a.blend(b, 1.).unwrap().scale_factor(), b.factor);
    assert!(a.blend(b, 1_f32.next_down()).unwrap().scale_factor()[0] > 0.);
}

#[test]
fn shared_sampling_is_independent_and_resets_reused_channels() {
    let skeleton = rig();
    let mut clip = BoundClip::bind(
        skeleton.clone(),
        6,
        Loop,
        vec![track(
            1,
            Ty,
            &[key(0., 0., 0.), key(3., 1., 0.), key(6., 0., 0.)],
        )],
    )
    .unwrap();
    let mut a = [super::JointDelta::default()];
    let mut b = a;
    let other = BoundClip::bind(skeleton.clone(), 6, Once, vec![flat(1, Tz, 19.)]).unwrap();
    other.sample_into(2, 0.5, &mut a).unwrap();
    assert_eq!(a[0].translation()[2], 19.);
    for (tick, alpha) in [(0, 0.), (4, 0.), (6, 1.), (u64::MAX, 0.3)] {
        let expected = clip.sample(&skeleton, tick, alpha).unwrap().joints[0];
        let first = clip.sample_into(tick, alpha, &mut a).unwrap();
        let second = clip.sample_into(1, 0., &mut b).unwrap();
        assert_eq!(first.joints, [expected]);
        assert_eq!(second.joints[0].translation(), [0.; 3]);
    }
    assert_eq!(
        clip.sample_into(1, 0., &mut []).unwrap_err(),
        ClipError::JointCount
    );
    assert_eq!(
        clip.sample_into(1, 0., &mut [super::JointDelta::default(); 2])
            .unwrap_err(),
        ClipError::JointCount
    );
    assert_eq!(
        clip.sample_into(1, f32::NAN, &mut a).unwrap_err(),
        ClipError::Fraction
    );
    assert_eq!(
        clip.sample(&rig(), 1, 0.).unwrap_err(),
        ClipError::DifferentSkeleton
    );
}
