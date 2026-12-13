//! A single four-component rotation curve. Sign selection is done by the
//! producer, before binding. Never change just one component at a seam.
use super::{ClipError, Playback};
use glam::DVec4;

#[derive(Clone, Copy, Debug)]
pub struct RotationKey {
    pub time_ticks: f32,
    pub value: [f32; 4],
    pub incoming: [f32; 4],
    pub outgoing: [f32; 4],
}

#[derive(Debug)]
pub struct RotationTrack {
    pub node: usize,
    pub keys: Vec<RotationKey>,
}

impl RotationTrack {
    pub(super) fn validate(&self, duration: u32, playback: Playback) -> Result<(), ClipError> {
        let invalid = || ClipError::RotationKeys(self.node);
        if !(2..=1024).contains(&self.keys.len()) || self.keys.capacity() > 1024 {
            return Err(invalid());
        }
        let first = &self.keys[0];
        let last = &self.keys[self.keys.len() - 1];
        if first.time_ticks != 0. || last.time_ticks != duration as f32 {
            return Err(invalid());
        }
        let mut previous = -1.;
        for key in &self.keys {
            let q = vector(key.value);
            if !key.time_ticks.is_finite()
                || key.time_ticks <= previous
                || !q.is_finite()
                || (q.length_squared() - 1.).abs() > 1e-4
                || key
                    .incoming
                    .iter()
                    .chain(&key.outgoing)
                    .any(|v| !v.is_finite() || v.abs() > 1_000_000.)
            {
                return Err(invalid());
            }
            previous = key.time_ticks;
        }
        // Opposite signs describe the same orientation. Keep the final key
        // intact to preserve the incoming arc of an authored complete turn.
        if playback == Playback::Loop {
            let a = vector(first.value);
            let b = vector(last.value);
            let cosine = a.dot(b).abs() / (a.length_squared() * b.length_squared()).sqrt();
            if cosine < 1. - 1e-8 {
                return Err(ClipError::OpenRotation(self.node));
            }
        }
        Ok(())
    }

    pub(super) fn sample(&self, time: f32) -> Result<[f32; 4], ClipError> {
        // The clip supplies a finite time inside a validated closed interval.
        // Look up one segment for all components and normalize only after
        // Hermite evaluation. Never interpolate four independent angles.
        let i = self.keys.partition_point(|k| k.time_ticks < time);
        let b = &self.keys[i];
        let q = if time == b.time_ticks {
            vector(b.value)
        } else {
            let a = &self.keys[i - 1];
            let dt = f64::from(b.time_ticks) - f64::from(a.time_ticks);
            let u = (f64::from(time) - f64::from(a.time_ticks)) / dt;
            let v = 1. - u;
            vector(a.value) * ((1. + 2. * u) * v * v)
                + vector(a.outgoing) * (dt * u * v * v)
                + vector(b.value) * ((1. + 2. * v) * u * u)
                - vector(b.incoming) * (dt * u * u * v)
        };
        // A near-zero vector has no reliable orientation. In particular,
        // opposite keys with zero slopes cancel halfway in preserve mode.
        if !q.is_finite() || q.length_squared() < 1e-16 || q.abs().max_element() > 1_000_000. {
            return Err(ClipError::DegenerateRotation(self.node));
        }
        Ok(q.normalize().as_vec4().to_array())
    }
}

fn vector(value: [f32; 4]) -> DVec4 {
    DVec4::from_array(value.map(f64::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{animation_clip::BoundClip, rig::Skeleton};

    fn key(time_ticks: f32, value: [f32; 4]) -> RotationKey {
        RotationKey {
            time_ticks,
            value,
            incoming: [0.; 4],
            outgoing: [0.; 4],
        }
    }

    const I: [f32; 4] = [0., 0., 0., 1.];

    #[test]
    fn one_slot_per_joint_and_normalized_hermite_with_per_tick_tangents() {
        let skeleton = Skeleton::new(&[None, Some(0), Some(1)]).unwrap();
        let mut a = key(0., I);
        a.outgoing[2] = 0.5;
        let mut b = key(4., I);
        b.incoming[2] = -1.5;
        let turn = RotationTrack {
            node: 2,
            keys: vec![a, b],
        };
        let fixed = RotationTrack {
            node: 1,
            keys: vec![key(0., I), key(4., I)],
        };
        let mut clip = BoundClip::bind_with_rotations(
            skeleton.clone(),
            4,
            Playback::Loop,
            vec![],
            vec![turn, fixed],
        )
        .unwrap();
        assert_eq!(clip.nodes().collect::<Vec<_>>(), [1, 2]);
        // At u=1/2 the derivative contributions add 4*(0.5+1.5)/8 to Z.
        let mid = clip.sample(&skeleton, 2, 1.).unwrap();
        let ptr = mid.joints.as_ptr();
        assert_eq!(mid.joints[0].xyzw(), Some(I));
        let s = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(mid.joints[1].xyzw(), Some([0., 0., s, s]));
        let seam = clip.sample(&skeleton, 4, 1.).unwrap();
        assert_eq!(seam.joints.as_ptr(), ptr);
        assert_eq!(seam.joints[1].xyzw(), Some(I));
        let partial = clip.sample(&skeleton, 1, 0.5).unwrap();
        let q = partial.joints[1].xyzw().unwrap();
        let z = 4. * (0.5 * 0.125 * 0.875 * 0.875 + 1.5 * 0.125 * 0.125 * 0.875);
        assert!((q[2] / q[3] - z).abs() < 2e-6);
    }

    #[test]
    fn admission_rejects_nonunit_and_repeated_times_and_open_loops() {
        let track = |keys| RotationTrack { node: 1, keys };
        for keys in [
            vec![key(0., I), key(4., [0.; 4])],
            vec![key(0., I), key(0., I), key(4., I)],
            vec![key(0., I), key(f32::NAN, I), key(4., I)],
            vec![key(0., I), key(4., [1., 0., 0., 0.])],
        ] {
            assert!(track(keys).validate(4, Playback::Loop).is_err());
        }
        let antipodal = track(vec![key(0., I), key(4., I.map(|v| -v))]);
        antipodal.validate(4, Playback::Loop).unwrap();
        assert_eq!(antipodal.sample(2.), Err(ClipError::DegenerateRotation(1)));
    }

    #[test]
    fn total_budget_counts_whole_quaternion_keys_once() {
        let skeleton = Skeleton::new(&[None, Some(0), Some(1)]).unwrap();
        let line = |node| RotationTrack {
            node,
            keys: (0..1024).map(|i| key(i as f32, I)).collect(),
        };
        let build =
            |r| BoundClip::bind_with_rotations(skeleton.clone(), 1023, Playback::Loop, vec![], r);
        assert!(build(vec![line(1), line(2)]).is_ok());
        assert_eq!(
            build(vec![line(0), line(1), line(2)]).unwrap_err(),
            ClipError::KeyBudget
        );
    }
}

#[cfg(test)]
mod retention {
    use super::*;
    use crate::{
        animation_clip::{BoundClip, JointDelta},
        rig::{Affine, Skeleton},
    };

    #[test]
    fn short_tracks_cannot_hide_oversized_storage() {
        let rig = Skeleton::new(&[None, Some(0), Some(1)]).unwrap();
        let tracks = (0..3)
            .map(|node| {
                let mut keys = Vec::with_capacity(1024);
                for time_ticks in [0., 1.] {
                    keys.push(RotationKey {
                        time_ticks,
                        value: [0., 0., 0., 1.],
                        incoming: [0.; 4],
                        outgoing: [0.; 4],
                    });
                }
                RotationTrack { node, keys }
            })
            .collect();
        assert_eq!(
            BoundClip::bind_with_rotations(rig, 1, Playback::Loop, vec![], tracks).unwrap_err(),
            ClipError::KeyBudget
        );
    }

    #[test]
    fn either_identity_sign_retains_authored_rest_bits() {
        let mut cols = Affine::IDENTITY.to_cols();
        cols[1] = -0.;
        let rest = Affine::from_cols(cols).unwrap();
        for sign in [-1., 1.] {
            let delta = JointDelta {
                xyzw: Some([0., 0., 0., sign]),
                ..JointDelta::default()
            };
            let local = delta.local(rest, Affine::IDENTITY, [1.; 3]).unwrap();
            assert_eq!(local.to_cols().map(f32::to_bits), cols.map(f32::to_bits));
        }
    }
}
