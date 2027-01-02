use crate::{
    animation_clip::{
        BoundClip, Channel, JointDelta, Playback, RotationKey, RotationTrack, Track, VectorKey,
        VectorKind::{self, Scale, Translation},
        VectorTrack,
    },
    animation_curve::{ScalarHermiteCurve, ScalarHermiteKey},
    rig::{Affine, Skeleton},
};

fn line(node: usize, kind: VectorKind, from: [f32; 3], to: [f32; 3]) -> VectorTrack {
    let key = |time_ticks, value| VectorKey {
        time_ticks,
        value,
        incoming: [0.; 3],
        outgoing: [0.; 3],
    };
    VectorTrack {
        node,
        kind,
        keys: vec![key(0., from), key(2., to)],
    }
}

#[test]
fn fractional_translation_uses_both_per_tick_slopes_in_one_slot() {
    let rig = Skeleton::new(&[None, Some(0), Some(1)]).unwrap();
    let mut t = line(2, Translation, [0.; 3], [-4., 2., 6.]);
    t.keys[0].outgoing = [2., 0., -1.];
    t.keys[1].incoming = [-2., 1., -1.];
    let s = line(1, Scale, [1.; 3], [3.; 3]);
    let mut clip =
        BoundClip::bind_trs(rig.clone(), 2, Playback::Once, vec![], vec![], vec![t, s]).unwrap();
    assert_eq!(clip.nodes().collect::<Vec<_>>(), [1, 2]);
    for (slot, track) in clip.vectors() {
        assert_eq!(slot + 1, track.node);
    }
    let sample = clip.sample(&rig, 1, 0.5).unwrap();
    // At u = 1/4 the end value, outgoing and incoming weights are 5/32, 9/32, -3/32.
    let [scaled, moved] = sample.joints else {
        panic!("expected two joints")
    };
    assert_eq!(scaled.scale_factor(), [1.3125; 3]);
    assert_eq!(moved.scale_factor(), [1.; 3]);
    assert_eq!(
        [Channel::Tx, Channel::Ty, Channel::Tz].map(|c| moved.value(c)),
        [0.125, 0.21875, 0.75]
    );
}

#[test]
fn blend_scales_signed_axes_before_local_and_rest_rotations_then_adds_parent_offset() {
    let rig = Skeleton::new(&[None, Some(0)]).unwrap();
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let rotation = RotationTrack {
        node: 1,
        keys: [0., 2.]
            .map(|time_ticks| RotationKey {
                time_ticks,
                value: [0., 0., h, h],
                incoming: [0.; 4],
                outgoing: [0.; 4],
            })
            .into(),
    };
    let t = line(1, Translation, [0.; 3], [4., 2., -1.]);
    let s = line(1, Scale, [1.; 3], [3., 2., 0.5]);
    let mut clip = BoundClip::bind_trs(
        rig.clone(),
        2,
        Playback::Once,
        vec![],
        vec![rotation],
        vec![s, t],
    )
    .unwrap();
    assert_eq!(clip.joint_count(), 1);
    let delta = clip.sample(&rig, 2, 1.).unwrap().joints[0];
    let basis = |scale| Affine::from_trs([5., 4., 3.], [0., 1., 0., 0.], scale).unwrap();
    let axes = [-2., 3., 1.];
    let point = |w| {
        JointDelta::default()
            .blend_local(delta, w, basis(axes), basis([1.; 3]), axes)
            .unwrap()
            .transform_point([1., 1., 2.])
            .unwrap()
    };
    // Halfway: (-4, 4.5, 1.5), 45 degrees around Z, rest half turn around Y, then (7, 5, 2.5).
    for (w, expected) in [(0.5, [7. + 8.5 * h, 5. + 0.5 * h, 1.]), (1., [15., 0., 1.])] {
        for (got, want) in point(w).into_iter().zip(expected) {
            assert!((got - want).abs() < 1e-5);
        }
    }
}

#[test]
fn scale_only_loop_reuses_exact_rest_at_seam() {
    let rig = Skeleton::new(&[None, Some(0)]).unwrap();
    let mut s = line(1, Scale, [1.; 3], [1.; 3]);
    s.keys[0].outgoing[0] = 4.;
    let mut clip =
        BoundClip::bind_trs(rig.clone(), 2, Playback::Loop, vec![], vec![], vec![s]).unwrap();
    let mut cols = Affine::IDENTITY.to_cols();
    cols[0] = -2.;
    cols[1] = -0.;
    let rest = Affine::from_cols(cols).unwrap();
    let mut local = |tick| {
        clip.sample(&rig, tick, 1.).unwrap().joints[0]
            .local(rest, Affine::IDENTITY, [-2., 1., 1.])
            .unwrap()
            .to_cols()
    };
    assert_eq!(local(1)[0], -4.);
    assert_eq!(local(2).map(f32::to_bits), cols.map(f32::to_bits));
}

#[test]
fn nonpositive_intermediate_factor_rejects_sample_and_retry_rewrites_every_joint() {
    let rig = Skeleton::new(&[None, Some(0), Some(1)]).unwrap();
    for slope in [4., 8.] {
        let t = line(1, Translation, [1.; 3], [-1.; 3]);
        let mut s = line(2, Scale, [1.; 3], [1.; 3]);
        s.keys[0].outgoing[2] = -slope;
        let mut clip =
            BoundClip::bind_trs(rig.clone(), 2, Playback::Once, vec![], vec![], vec![t, s])
                .unwrap();
        let start = clip.sample(&rig, 0, 0.).unwrap().joints.to_vec();
        assert!(clip.sample(&rig, 1, 1.).is_err());
        assert_eq!(clip.sample(&rig, 0, 0.).unwrap().joints, start);
        assert_eq!(
            clip.sample(&rig, 2, 1.).unwrap().joints[0].value(Channel::Tx),
            -1.
        );
    }
}

#[test]
fn duplicate_channels_and_invalid_vector_keys_fail_at_bind() {
    let rig = Skeleton::new(&[None, Some(0)]).unwrap();
    let bind = |tracks, vectors| {
        BoundClip::bind_trs(rig.clone(), 2, Playback::Loop, tracks, vec![], vectors)
    };
    let t = || line(1, Translation, [0.; 3], [0.; 3]);
    let tx = Track {
        node: 1,
        channel: Channel::Tx,
        curve: ScalarHermiteCurve::try_new(&[0., 2.].map(|time| ScalarHermiteKey {
            time,
            value: 0.,
            in_derivative: 0.,
            out_derivative: 0.,
        }))
        .unwrap(),
    };
    assert!(bind(vec![tx], vec![t()]).is_err());
    assert!(bind(vec![], vec![t(), t()]).is_err());
    for z in [0., -1., f32::NAN] {
        let v = [1., 1., z];
        assert!(bind(vec![], vec![line(1, Scale, v, v)]).is_err());
    }
    assert!(bind(vec![], vec![line(1, Translation, [0.; 3], [1.; 3])]).is_err());
}

#[test]
fn shared_limits_include_reserved_keys_and_track_slots() {
    let rig = Skeleton::new(&[None; 66]).unwrap();
    let bind =
        |vectors| BoundClip::bind_trs(rig.clone(), 2, Playback::Once, vec![], vec![], vectors);
    let tracks = |count, capacity| {
        (1..=count)
            .map(|node| {
                let mut t = line(node, Translation, [0.; 3], [0.; 3]);
                let mut keys = Vec::with_capacity(capacity);
                keys.extend(t.keys);
                t.keys = keys;
                t
            })
            .collect()
    };
    assert!(bind(tracks(2, 1024)).is_ok());
    assert!(bind(tracks(3, 1024)).is_err());
    assert!(bind(tracks(64, 2)).is_ok());
    assert!(bind(tracks(65, 2)).is_err());
}
