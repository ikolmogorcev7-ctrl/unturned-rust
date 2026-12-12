use super::RigError;
use glam::{Affine3A, Mat4, Quat, Vec3};

/// Validated, finite, invertible native f32 affine matrix; column-vector convention.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine(pub(super) Mat4);
impl Affine {
    pub const IDENTITY: Self = Self(Mat4::IDENTITY);

    pub fn from_cols(values: [f32; 16]) -> Result<Self, RigError> {
        Self::checked(Mat4::from_cols_array(&values))
    }
    /// Explicit conversion of named row-major values; never inferred from raw bytes.
    pub fn from_rows(values: [f32; 16]) -> Result<Self, RigError> {
        Self::checked(Mat4::from_cols_array(&values).transpose())
    }
    pub fn to_cols(self) -> [f32; 16] {
        self.0.to_cols_array()
    }
    pub fn from_trs(
        translation: [f32; 3],
        rotation_xyzw: [f32; 4],
        scale: [f32; 3],
    ) -> Result<Self, RigError> {
        if !translation
            .iter()
            .chain(&rotation_xyzw)
            .chain(&scale)
            .all(|v| v.is_finite())
        {
            return Err(RigError::NonFinite("TRS"));
        }
        let norm: f64 = rotation_xyzw.iter().map(|&v| f64::from(v).powi(2)).sum();
        if (norm - 1.0).abs() > 1e-4 {
            return Err(RigError::Invalid("nonunit quaternion"));
        }
        if scale.contains(&0.0) {
            return Err(RigError::Singular);
        }
        Self::checked(Mat4::from_scale_rotation_translation(
            Vec3::from_array(scale),
            Quat::from_array(rotation_xyzw),
            Vec3::from_array(translation),
        ))
    }
    pub fn compose(self, local: Self) -> Result<Self, RigError> {
        Self::checked(self.0 * local.0)
    }
    pub fn inverse(self) -> Result<Self, RigError> {
        // The inverse of an affine transform has the exact affine last row.
        // Use the affine kernel rather than a generic 4x4 determinant product
        // which can round its bottom-right element away from one.
        Self::checked(Mat4::from(Affine3A::from_mat4(self.0).inverse()))
    }
    pub fn reflect_z(self) -> Result<Self, RigError> {
        let mut values = self.to_cols();
        for (index, value) in values.iter_mut().enumerate() {
            if (index % 4 == 2) != (index / 4 == 2) {
                *value = -*value;
            }
        }
        Self::from_cols(values)
    }
    pub fn transform_point(self, point: [f32; 3]) -> Result<[f32; 3], RigError> {
        if !point.iter().all(|v| v.is_finite()) {
            return Err(RigError::NonFinite("input point"));
        }
        let result = self.0.transform_point3(Vec3::from_array(point));
        if !result.is_finite() {
            return Err(RigError::NonFinite("transformed point"));
        }
        Ok(result.to_array())
    }
    fn checked(matrix: Mat4) -> Result<Self, RigError> {
        let values = matrix.to_cols_array();
        if !matrix.is_finite() {
            return Err(RigError::NonFinite("affine matrix"));
        }
        if values[3] != 0.0 || values[7] != 0.0 || values[11] != 0.0 || values[15] != 1.0 {
            return Err(RigError::Invalid("affine last row"));
        }
        let det = matrix.determinant();
        if det == 0.0 || !det.is_finite() || !Affine3A::from_mat4(matrix).inverse().is_finite() {
            return Err(RigError::Singular);
        }
        Ok(Self(matrix))
    }
}
