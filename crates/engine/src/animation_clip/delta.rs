//! Build one local transform from sampled channels before updating the skeleton.
use super::Channel;
use crate::rig::{Affine, RigError};
use glam::Quat;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointDelta {
    pub(super) values: [f32; 6],
    pub(super) xyzw: Option<[f32; 4]>,
    pub(super) factor: [f32; 3],
}

impl Default for JointDelta {
    fn default() -> Self {
        Self {
            values: [0.; 6],
            xyzw: None,
            factor: [1.; 3],
        }
    }
}

impl JointDelta {
    pub fn scale_factor(self) -> [f32; 3] {
        self.factor
    }

    pub fn translation(self) -> [f32; 3] {
        let [_, _, _, x, y, z] = self.values;
        [x, y, z]
    }

    pub fn value(self, channel: Channel) -> f32 {
        self.values[channel as usize]
    }

    /// Raw samples use this only for an XYZW track. Interpolated rotations
    /// also use XYZW, even when one or both inputs were scalar angles.
    pub fn xyzw(self) -> Option<[f32; 4]> {
        self.xyzw
    }

    fn has_rotation(self) -> bool {
        self.xyzw.is_some_and(|q| q[..3] != [0.; 3]) || self.values[..3] != [0.; 3]
    }

    /// The caller supplies the same native rest TRS with and without its scale.
    /// Keep the original matrix bits at rest, including signed zeros.
    pub fn local(
        self,
        rest: Affine,
        unscaled: Affine,
        scale: [f32; 3],
    ) -> Result<Affine, RigError> {
        if self == Self::default() {
            return Ok(rest);
        }
        self.apply(rest, unscaled, scale, self.has_rotation())
    }

    fn apply(
        self,
        rest: Affine,
        unscaled: Affine,
        scale: [f32; 3],
        rotate: bool,
    ) -> Result<Affine, RigError> {
        let local = if !rotate && self.factor == [1.; 3] {
            rest
        } else {
            // Column vectors: local X, then Y, then Z, before the rest rotation.
            let rotation = self.rotation();
            let scale = std::array::from_fn(|i| scale[i] * self.factor[i]);
            unscaled.compose(Affine::from_trs([0.; 3], rotation.to_array(), scale)?)?
        };
        Self::translate(local, self.translation())
    }

    /// Unified rotation for consumers that need to compose sampled local
    /// axes without decomposing signed scale from the final matrix.
    pub fn rotation_xyzw(self) -> [f32; 4] {
        self.rotation().to_array()
    }

    fn rotation(self) -> Quat {
        if let Some(q) = self.xyzw {
            return Quat::from_array(q);
        }
        let [x, y, z, ..] = self.values;
        Quat::from_rotation_z(z.to_radians())
            * Quat::from_rotation_y(y.to_radians())
            * Quat::from_rotation_x(x.to_radians())
    }

    /// Append a local rotation before signed scale, preserving translation
    /// and scale channels. The composed rotation uses quaternion encoding.
    pub fn rotate_local(mut self, xyzw: [f32; 4]) -> Result<Self, RigError> {
        let rotation = Quat::from_array(xyzw);
        if !rotation.is_normalized() {
            return Err(RigError::Invalid("local rotation"));
        }
        self.xyzw = Some((self.rotation() * rotation).normalize().to_array());
        self.values[..3].fill(0.);
        Ok(self)
    }

    /// Blend two deltas before applying the rest pose, so another blend
    /// can use the result. Endpoints retain their original channel encoding.
    pub fn blend(self, other: Self, weight: f32) -> Result<Self, RigError> {
        self.interpolate(other, weight).map(|(delta, _)| delta)
    }

    /// Interpolate offsets in parent space and rotate along the shortest arc.
    /// Always apply signed rest scale last. Mixing full matrices can collapse
    /// the axes of a joint halfway through a half turn.
    pub fn blend_local(
        self,
        other: Self,
        weight: f32,
        rest: Affine,
        unscaled: Affine,
        scale: [f32; 3],
    ) -> Result<Affine, RigError> {
        let (delta, rotate) = self.interpolate(other, weight)?;
        delta.apply(rest, unscaled, scale, rotate)
    }

    // Keep the original composition path when two nonzero rotations cancel
    // exactly, but retain the rest matrix bits for a pure translation.
    fn interpolate(self, other: Self, weight: f32) -> Result<(Self, bool), RigError> {
        if !(0.0..=1.0).contains(&weight) {
            return Err(RigError::Invalid("clip blend weight"));
        }
        if weight == 0. || self == other {
            return Ok((self, self.has_rotation()));
        }
        if weight == 1. {
            return Ok((other, other.has_rotation()));
        }
        let [x, y, z] = std::array::from_fn(|i| {
            let (a, b) = (self.values[i + 3], other.values[i + 3]);
            a + (b - a) * weight
        });
        let factor = if self.factor == other.factor {
            self.factor
        } else {
            // Convex weights avoid cancellation near a tiny positive endpoint.
            let w = f64::from(weight);
            std::array::from_fn(|i| {
                ((1. - w) * f64::from(self.factor[i]) + w * f64::from(other.factor[i])) as f32
            })
        };
        let rotate = self.has_rotation() || other.has_rotation();
        let xyzw = (rotate || factor != [1.; 3]).then(|| {
            self.rotation()
                .normalize()
                .slerp(other.rotation().normalize(), weight)
                .normalize()
                .to_array()
        });
        let delta = Self {
            values: [0., 0., 0., x, y, z],
            xyzw,
            factor,
        };
        Ok((delta, rotate))
    }

    fn translate(local: Affine, [tx, ty, tz]: [f32; 3]) -> Result<Affine, RigError> {
        if [tx, ty, tz] == [0.; 3] {
            return Ok(local);
        }
        let mut cols = local.to_cols();
        for (component, offset) in cols[12..15].iter_mut().zip([tx, ty, tz]) {
            if offset != 0. {
                *component += offset;
            }
        }
        Affine::from_cols(cols)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_follows_sampled_axes_and_preserves_other_channels() {
        let delta = JointDelta {
            values: [0., 90., 0., 3., 2., 1.],
            factor: [1., 2., 0.5],
            xyzw: None,
        };
        for bad in [[0.; 4], [f32::NAN; 4], [0., 0., 0., 2.]] {
            assert!(delta.rotate_local(bad).is_err());
        }
        let q = Quat::from_rotation_z(0.3);
        let result = delta.rotate_local(q.to_array()).unwrap();
        assert!(result.rotation().abs_diff_eq(delta.rotation() * q, 1e-6));
        assert_eq!(result.translation(), delta.translation());
        assert_eq!(result.scale_factor(), delta.scale_factor());
        let reset = result.rotate_local(q.conjugate().to_array()).unwrap();
        assert!(reset.rotation().abs_diff_eq(delta.rotation(), 1e-6));
    }
}
