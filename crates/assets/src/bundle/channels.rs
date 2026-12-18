//! Authored, decoded channels before the legacy preview's UV/color fallbacks.
//! Raw data remains in mesh-local space. Derived tangents use the same normalized
//! Unity prefab space as imported positions/normals, without scene placement,
//! native Z reflection, UV reflection or color-space conversion.
use std::mem::size_of;

#[derive(Clone, Debug, PartialEq)]
pub struct VertexAttribute {
    /// Number of stored components per vertex. UV/color channels retain 1..=4.
    pub dimension: usize,
    /// Vertex-major decoded values, including every authored component.
    pub values: Vec<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct ImportedVertexChannels {
    /// Authored mesh-local XYZ/W, including the original finite W magnitude.
    pub tangents: Option<VertexAttribute>,
    pub uv0: Option<VertexAttribute>,
    pub uv1: Option<VertexAttribute>,
    pub colors: Option<VertexAttribute>,
    /// Orthonormalized XYZ and authored W times the prefab determinant sign.
    /// None when the tangent or source-normal channel is absent.
    pub prefab_tangents: Option<Vec<[f32; 4]>>,
}

impl ImportedVertexChannels {
    /// Validate every source buffer before indexing or deriving any channel.
    /// Existing derived values are recomputed; they are never trusted as input.
    pub(super) fn validated(
        mut self,
        count: usize,
        source_normals: Option<&[[f32; 3]]>,
        linear: [[f32; 3]; 3],
    ) -> Result<Self, String> {
        for (name, attribute) in [
            ("tangent", self.tangents.as_ref()),
            ("UV0", self.uv0.as_ref()),
            ("UV1", self.uv1.as_ref()),
            ("color", self.colors.as_ref()),
        ] {
            if let Some(attribute) = attribute {
                validate_attribute(name, attribute, count)?;
            }
        }
        if let Some(normals) = source_normals {
            if normals.len() != count {
                return Err("Source normal count differs from vertex count".into());
            }
            if normals.iter().any(|normal| {
                normal.iter().any(|value| !value.is_finite())
                    || normal.iter().all(|value| *value == 0.0)
            }) {
                return Err("Source normals contain a zero or non-finite direction".into());
            }
        }
        if linear.iter().flatten().any(|value| !value.is_finite()) {
            return Err("Non-finite prefab channel transform".into());
        }
        self.prefab_tangents = None;
        let Some(tangents) = self.tangents.as_ref() else {
            return Ok(self);
        };
        if tangents.dimension != 4 {
            return Err("Authored tangent channel requires four XYZ/W components".into());
        }
        for tangent in tangents.values.as_chunks::<4>().0 {
            if tangent[..3].iter().all(|value| *value == 0.0) {
                return Err("Authored tangent XYZ is zero".into());
            }
            if tangent[3] == 0.0 {
                return Err("Authored tangent W is zero; handedness is unavailable".into());
            }
        }
        // Compute and validate the linear transform once, even when missing
        // normals prevent deriving a frame. A singular tangent transform fails.
        let transform = DirectionTransform::from_finite_columns(linear)?;
        let Some(normals) = source_normals else {
            return Ok(self);
        };
        let mut derived = Vec::with_capacity(count);
        for (tangent, normal) in tangents.values.as_chunks::<4>().0.iter().zip(normals) {
            let xyz = transform.tangent([tangent[0], tangent[1], tangent[2]], *normal)?;
            derived.push([xyz[0], xyz[1], xyz[2], tangent[3] * transform.handedness]);
        }
        self.prefab_tangents = Some(derived);
        Ok(self)
    }

    /// Logical vector payload bytes. The importer separately charges struct/Vec
    /// headers, material strings and submesh duplication. Not process RSS.
    pub(super) fn retained_bytes(&self) -> Result<usize, String> {
        let mut bytes = 0_usize;
        for attribute in [
            self.tangents.as_ref(),
            self.uv0.as_ref(),
            self.uv1.as_ref(),
            self.colors.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let payload = attribute
                .values
                .len()
                .checked_mul(size_of::<f32>())
                .ok_or("Authored channel retained byte count overflow")?;
            bytes = bytes
                .checked_add(payload)
                .ok_or("Authored channel retained byte count overflow")?;
        }
        if let Some(tangents) = &self.prefab_tangents {
            let payload = tangents
                .len()
                .checked_mul(size_of::<[f32; 4]>())
                .ok_or("Derived tangent retained byte count overflow")?;
            bytes = bytes
                .checked_add(payload)
                .ok_or("Derived tangent retained byte count overflow")?;
        }
        Ok(bytes)
    }
}

fn validate_attribute(name: &str, attribute: &VertexAttribute, count: usize) -> Result<(), String> {
    if !(1..=4).contains(&attribute.dimension) {
        return Err(format!(
            "Authored {name} dimension must be between one and four"
        ));
    }
    let expected = count
        .checked_mul(attribute.dimension)
        .ok_or_else(|| format!("Authored {name} component count overflow"))?;
    if attribute.values.len() != expected {
        return Err(format!(
            "Authored {name} buffer length differs from vertex count/dimension"
        ));
    }
    if attribute.values.iter().any(|value| !value.is_finite()) {
        return Err(format!("Authored {name} contains a non-finite value"));
    }
    Ok(())
}

struct DirectionTransform {
    linear: [[f64; 3]; 3],
    cofactor: [[f64; 3]; 3],
    handedness: f32,
}

impl DirectionTransform {
    /// The caller has checked finite matrix components. Columns, not rows,
    /// follow the importer's existing Unity matrix convention.
    fn from_finite_columns(columns: [[f32; 3]; 3]) -> Result<Self, String> {
        let linear = columns.map(|column| column.map(f64::from));
        let [a, b, c] = linear;
        let cofactor = [cross(b, c), cross(c, a), cross(a, b)];
        let determinant = dot(a, cofactor[0]);
        if determinant == 0.0 || !determinant.is_finite() {
            return Err("Singular prefab tangent transform".into());
        }
        Ok(Self {
            linear,
            cofactor,
            handedness: if determinant < 0.0 { -1.0 } else { 1.0 },
        })
    }

    fn tangent(&self, tangent: [f32; 3], normal: [f32; 3]) -> Result<[f32; 3], String> {
        // normalize(cofactor(M) N) * sign(det M) is normalize(M^-T N).
        // Removing the positive determinant magnitude before normalization avoids
        // dividing by an unnecessarily tiny number. This is equivalent to the
        // parent's inverse transpose while retaining f64 through projection.
        let normal = unit(
            apply_columns(self.cofactor, normal.map(f64::from)),
            "Transformed normal",
        )?
        .map(|value| value * f64::from(self.handedness));
        let tangent = unit(
            apply_columns(self.linear, tangent.map(f64::from)),
            "Transformed tangent",
        )?;
        // Project a unit tangent so the degeneracy threshold is an angle,
        // independent of world units, uniform scale or authored tangent length.
        let alignment = dot(normal, tangent);
        let projected = std::array::from_fn(|axis| tangent[axis] - normal[axis] * alignment);
        let sine = dot(projected, projected).sqrt();
        if !sine.is_finite() || sine <= 64.0 * f64::EPSILON {
            return Err("Transformed tangent is parallel or too close to the normal".into());
        }
        let tangent = unit(projected, "Orthogonalized tangent")?;
        // A second pass removes cancellation error for an almost parallel input.
        let residual = dot(normal, tangent);
        let tangent = unit(
            std::array::from_fn(|axis| tangent[axis] - normal[axis] * residual),
            "Reorthogonalized tangent",
        )?;
        Ok(tangent.map(|value| value as f32))
    }
}

fn apply_columns(matrix: [[f64; 3]; 3], value: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|row| {
        matrix[0][row] * value[0] + matrix[1][row] * value[1] + matrix[2][row] * value[2]
    })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(value: [f64; 3], label: &str) -> Result<[f64; 3], String> {
    if value.iter().any(|component| !component.is_finite()) {
        return Err(format!("{label} is non-finite"));
    }
    let scale = value
        .iter()
        .map(|component| component.abs())
        .fold(0.0_f64, f64::max);
    if scale == 0.0 {
        return Err(format!("{label} is zero"));
    }
    let scaled = value.map(|component| component / scale);
    let length = dot(scaled, scaled).sqrt();
    Ok(scaled.map(|component| component / length))
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn attribute(dimension: usize, values: &[f32]) -> VertexAttribute {
        VertexAttribute {
            dimension,
            values: values.to_vec(),
        }
    }
    fn with_tangent(value: [f32; 4]) -> ImportedVertexChannels {
        ImportedVertexChannels {
            tangents: Some(attribute(4, &value)),
            ..Default::default()
        }
    }
    fn bits(attribute: &Option<VertexAttribute>) -> Option<(usize, Vec<u32>)> {
        attribute.as_ref().map(|a| {
            (
                a.dimension,
                a.values.iter().map(|value| value.to_bits()).collect(),
            )
        })
    }
    fn close(actual: [f32; 3], expected: [f64; 3]) {
        for axis in 0..3 {
            assert!(
                (f64::from(actual[axis]) - expected[axis]).abs() < 2e-6,
                "actual={actual:?}, expected={expected:?}"
            );
        }
    }

    #[test]
    fn authored_rgb_extended_uv_and_signed_zero_survive_separate_preview_data() {
        let source = ImportedVertexChannels {
            tangents: Some(attribute(4, &[2.0, 0.0, 0.0, 0.25, 0.0, 3.0, 0.0, -0.75])),
            uv0: Some(attribute(3, &[-0.0, 2.0, 9.0, -3.0, 4.0, 7.0])),
            uv1: Some(attribute(4, &[-3.0, 2.0, 7.0, 9.0, 0.5, 1.25, 1e30, -0.0])),
            colors: Some(attribute(3, &[-0.25, 0.5, 2.0, 1.5, -0.0, 0.75])),
            ..Default::default()
        };
        let actual = source
            .clone()
            .validated(2, Some(&[[0.0, 0.0, 2.0]; 2]), IDENTITY)
            .unwrap();
        assert_eq!(bits(&actual.tangents), bits(&source.tangents));
        assert_eq!(bits(&actual.uv0), bits(&source.uv0));
        assert_eq!(bits(&actual.uv1), bits(&source.uv1));
        assert_eq!(bits(&actual.colors), bits(&source.colors));
        assert_eq!(actual.colors.as_ref().unwrap().dimension, 3);
        assert_eq!(
            actual.prefab_tangents.as_ref().unwrap(),
            &[[1.0, 0.0, 0.0, 0.25], [0.0, 1.0, 0.0, -0.75],]
        );
        assert_eq!(actual.retained_bytes().unwrap(), 144);
    }

    #[test]
    fn uv_and_color_dimensions_one_through_four_are_preserved_without_padding() {
        for dimension in 1..=4 {
            let values: Vec<_> = (0..dimension * 2).map(|i| i as f32 - 3.5).collect();
            let source = ImportedVertexChannels {
                uv1: Some(attribute(dimension, &values)),
                colors: Some(attribute(dimension, &values)),
                ..Default::default()
            };
            let actual = source.validated(2, None, IDENTITY).unwrap();
            for value in [&actual.uv1, &actual.colors] {
                assert_eq!(value.as_ref().unwrap().dimension, dimension);
                assert_eq!(value.as_ref().unwrap().values, values);
            }
            assert!(actual.prefab_tangents.is_none());
        }
        let rgba = ImportedVertexChannels {
            colors: Some(attribute(4, &[0.1, 0.2, 0.3, 0.25])),
            ..Default::default()
        }
        .validated(1, None, IDENTITY)
        .unwrap();
        assert_eq!(rgba.colors.unwrap().values[3], 0.25);
    }

    #[test]
    fn missing_channels_stay_missing_and_missing_normals_do_not_generate_a_frame() {
        let empty = ImportedVertexChannels::default()
            .validated(3, None, IDENTITY)
            .unwrap();
        assert!(empty.tangents.is_none());
        assert!(empty.uv0.is_none());
        assert!(empty.uv1.is_none());
        assert!(empty.colors.is_none());
        assert!(empty.prefab_tangents.is_none());
        assert_eq!(empty.retained_bytes().unwrap(), 0);
        let source = with_tangent([2.0, 0.0, 0.0, -0.25]);
        let actual = source.clone().validated(1, None, IDENTITY).unwrap();
        assert_eq!(bits(&actual.tangents), bits(&source.tangents));
        assert!(actual.prefab_tangents.is_none());
        let forged = ImportedVertexChannels {
            prefab_tangents: Some(vec![[f32::NAN; 4]]),
            ..Default::default()
        }
        .validated(1, None, IDENTITY)
        .unwrap();
        assert!(forged.prefab_tangents.is_none());
    }

    // Independent geometry oracle: transform points, recover a plane from its
    // edges, and project the second edge. No inverse/cofactor helper is reused.
    fn geometric_frame(
        columns: [[f32; 3]; 3],
        determinant_sign: f64,
    ) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let translation = if columns.iter().flatten().any(|value| value.abs() > 1e-10) {
            [13.0, -5.0, 7.0]
        } else {
            [0.0; 3]
        };
        let point = |p: [f64; 3]| -> [f64; 3] {
            [
                f64::from(columns[0][0]) * p[0]
                    + f64::from(columns[1][0]) * p[1]
                    + f64::from(columns[2][0]) * p[2]
                    + translation[0],
                f64::from(columns[0][1]) * p[0]
                    + f64::from(columns[1][1]) * p[1]
                    + f64::from(columns[2][1]) * p[2]
                    + translation[1],
                f64::from(columns[0][2]) * p[0]
                    + f64::from(columns[1][2]) * p[1]
                    + f64::from(columns[2][2]) * p[2]
                    + translation[2],
            ]
        };
        let origin = point([0.0; 3]);
        let a = point([1.0, 0.0, 0.0]);
        let b = point([0.0, 1.0, 0.0]);
        let e0: [f64; 3] = std::array::from_fn(|i| a[i] - origin[i]);
        let e1: [f64; 3] = std::array::from_fn(|i| b[i] - origin[i]);
        let normalize = |v: [f64; 3]| {
            let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            v.map(|x| x / length)
        };
        let normal = normalize([
            e0[1] * e1[2] - e0[2] * e1[1],
            e0[2] * e1[0] - e0[0] * e1[2],
            e0[0] * e1[1] - e0[1] * e1[0],
        ])
        .map(|x| x * determinant_sign);
        let tangent = normalize(e0);
        let projection: f64 = e1.iter().zip(tangent).map(|(a, b)| a * b).sum();
        let bitangent = normalize(std::array::from_fn(|i| e1[i] - tangent[i] * projection));
        (normal, tangent, bitangent)
    }

    #[test]
    fn tangent_frame_matches_transformed_plane_edges_under_shear_reflection_and_tiny_scale() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let matrices = [
            (IDENTITY, 1.0),
            ([[0.25, 0.0, 0.0], [0.0, 8.0, 0.0], [0.0, 0.0, 2.0]], 1.0),
            ([[2.0, 0.0, 1.0], [1.0, 3.0, -2.0], [0.5, 1.0, 4.0]], 1.0),
            ([[-2.0, 0.0, -1.0], [1.0, 3.0, -2.0], [0.5, 1.0, 4.0]], -1.0),
            (
                [
                    [2.0 * half, half, 0.0],
                    [-2.0 * half, half, 0.0],
                    [0.0, 0.0, 1.0],
                ],
                1.0,
            ),
            (
                [[1e-20, 0.0, 0.0], [0.0, 1e-20, 0.0], [0.0, 0.0, 1e-20]],
                1.0,
            ),
        ];
        for (linear, determinant_sign) in matrices {
            let (normal, expected_tangent, expected_bitangent) =
                geometric_frame(linear, determinant_sign);
            for w in [1.0_f32, -1.0, 0.25, -0.75] {
                let source = with_tangent([3.0, 0.0, 0.0, w]);
                let actual = source
                    .validated(1, Some(&[[0.0, 0.0, 2.0]]), linear)
                    .unwrap();
                let actual = actual.prefab_tangents.unwrap()[0];
                close([actual[0], actual[1], actual[2]], expected_tangent);
                assert_eq!(actual[3], w * determinant_sign as f32);
                let t = actual[..3]
                    .iter()
                    .map(|v| f64::from(*v))
                    .collect::<Vec<_>>();
                let bitangent = [
                    normal[1] * t[2] - normal[2] * t[1],
                    normal[2] * t[0] - normal[0] * t[2],
                    normal[0] * t[1] - normal[1] * t[0],
                ]
                .map(|v| v * f64::from(actual[3].signum()));
                let expected = expected_bitangent.map(|v| v * f64::from(w.signum()));
                for axis in 0..3 {
                    assert!((bitangent[axis] - expected[axis]).abs() < 2e-6);
                }
                let alignment: f64 = normal.iter().zip(&t).map(|(a, b)| a * b).sum();
                assert!(alignment.abs() < 2e-6);
                assert!((t.iter().map(|v| v * v).sum::<f64>() - 1.0).abs() < 2e-6);
            }
        }
    }

    #[test]
    fn orthogonalization_removes_the_normal_component_without_changing_raw_tangent() {
        let source = with_tangent([1.0, 2.0, 3.0, -0.25]);
        let actual = source
            .clone()
            .validated(1, Some(&[[0.0, 0.0, 4.0]]), IDENTITY)
            .unwrap();
        assert_eq!(bits(&actual.tangents), bits(&source.tangents));
        let value = actual.prefab_tangents.unwrap()[0];
        close(
            [value[0], value[1], value[2]],
            [1.0 / 5.0_f64.sqrt(), 2.0 / 5.0_f64.sqrt(), 0.0],
        );
        assert_eq!(value[3], -0.25);
        for tangent in [[0.0, 0.0, 1.0, 1.0], [1e-20, 0.0, 1.0, 1.0]] {
            assert!(
                with_tangent(tangent)
                    .validated(1, Some(&[[0.0, 0.0, 1.0]]), IDENTITY)
                    .is_err()
            );
        }
    }

    #[test]
    fn malformed_dimensions_counts_and_values_fail_before_channel_indexing() {
        for dimension in [0, 5] {
            let channels = ImportedVertexChannels {
                colors: Some(attribute(dimension, &[])),
                ..Default::default()
            };
            assert!(channels.validated(0, None, IDENTITY).is_err());
        }
        let overflow = ImportedVertexChannels {
            uv1: Some(attribute(2, &[])),
            ..Default::default()
        };
        assert!(
            overflow
                .validated(usize::MAX, None, IDENTITY)
                .unwrap_err()
                .contains("overflow")
        );
        for values in [vec![0.0; 3], vec![0.0; 5]] {
            let channels = ImportedVertexChannels {
                uv1: Some(VertexAttribute {
                    dimension: 4,
                    values,
                }),
                ..Default::default()
            };
            assert!(channels.validated(1, None, IDENTITY).is_err());
        }
        for dimension in 1..4 {
            let channels = ImportedVertexChannels {
                tangents: Some(attribute(dimension, &vec![1.0; dimension])),
                ..Default::default()
            };
            assert!(
                channels
                    .validated(1, None, IDENTITY)
                    .unwrap_err()
                    .contains("four XYZ/W")
            );
        }
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for channel in ["UV0", "UV1", "color", "tangent"] {
                let mut channels = ImportedVertexChannels::default();
                let attr = Some(attribute(1, &[value]));
                match channel {
                    "UV0" => channels.uv0 = attr,
                    "UV1" => channels.uv1 = attr,
                    "color" => channels.colors = attr,
                    _ => channels.tangents = attr,
                }
                assert!(
                    channels
                        .validated(1, None, IDENTITY)
                        .unwrap_err()
                        .contains("non-finite")
                );
            }
        }
    }

    #[test]
    fn bad_normals_zero_tangents_and_invalid_transforms_never_become_ready_frames() {
        for normals in [
            vec![],
            vec![[0.0; 3]],
            vec![[f32::NAN, 0.0, 1.0]],
            vec![[0.0, f32::INFINITY, 1.0]],
        ] {
            assert!(
                with_tangent([1.0, 0.0, 0.0, 1.0])
                    .validated(1, Some(&normals), IDENTITY)
                    .is_err()
            );
            assert!(
                ImportedVertexChannels::default()
                    .validated(1, Some(&normals), IDENTITY)
                    .is_err()
            );
        }
        for tangent in [
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, -0.0],
        ] {
            assert!(with_tangent(tangent).validated(1, None, IDENTITY).is_err());
        }
        let singular = [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        assert!(
            with_tangent([1.0, 0.0, 0.0, 1.0])
                .validated(1, None, singular)
                .is_err()
        );
        assert!(
            ImportedVertexChannels::default()
                .validated(1, None, singular)
                .is_ok()
        );
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut matrix = IDENTITY;
            matrix[1][2] = value;
            assert!(
                ImportedVertexChannels::default()
                    .validated(0, None, matrix)
                    .is_err()
            );
        }
    }
}
