//! Authored vertex channels for the material scene contract. This module never
//! transforms geometry or supplies missing channels. Transform metadata is a
//! caller assertion, not verification against the original mesh bytes.

use super::{MaterialError, MaterialResult, SourceObjectId, require};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::{fmt, marker::PhantomData, mem::size_of};

pub const MAX_VERTICES: usize = 220_000;
pub const MAX_INDICES: usize = 660_000;
pub const MAX_RETAINED_BYTES: usize = 64 * 1024 * 1024;
const MAX_COMPONENTS: usize = MAX_VERTICES * 4;

/// Row-major affine matrix: translation is in column 3. Native-world metadata
/// records the complete source-local to native-world transform, including the
/// SDK-to-native reflection when applicable. It is not applied on construction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum VertexSpace {
    SourceLocal {},
    NativeWorld {
        source_to_native: [[f32; 4]; 4],
        direction_normalization: DirectionNormalization,
        winding_reversed: bool,
        tangent_sign_adjusted: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectionNormalization {
    Preserved,
    UnitLength,
}

/// Flat values preserve RGB versus RGBA and every declared component. No alpha
/// or UV components are inserted by the material contract.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VertexChannel {
    pub dimension: u8,
    #[serde(deserialize_with = "components")]
    pub values: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UvChannel {
    pub channel: u8,
    pub dimension: u8,
    #[serde(deserialize_with = "components")]
    pub values: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VertexInput {
    #[serde(deserialize_with = "positions")]
    pub positions: Vec<[f32; 3]>,
    #[serde(default, deserialize_with = "optional_normals")]
    pub normals: Option<Vec<[f32; 3]>>,
    #[serde(default, deserialize_with = "optional_tangents")]
    pub tangents: Option<Vec<[f32; 4]>>,
    pub colors: Option<VertexChannel>,
    #[serde(deserialize_with = "uv_channels")]
    pub uv_channels: Vec<UvChannel>,
    pub space: VertexSpace,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrimitiveInput {
    pub primitive_id: String,
    pub mesh: SourceObjectId,
    pub material: SourceObjectId,
    pub source_slot: u32,
    pub vertices: VertexInput,
    #[serde(deserialize_with = "indices")]
    pub indices: Vec<u32>,
}

/// Only this immutable, validated wrapper is suitable for MaterialScene. Raw
/// PrimitiveInput is an input DTO and must pass through new after deserializing.
/// Registry membership and aggregate scene budgets are checked by MaterialScene.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MaterialPrimitive {
    input: PrimitiveInput,
}

impl MaterialPrimitive {
    pub fn new(mut input: PrimitiveInput) -> MaterialResult<Self> {
        require(
            !input.primitive_id.trim().is_empty()
                && input.primitive_id.len() <= 256
                && !input.primitive_id.chars().any(char::is_control),
            "primitive_id must be nonblank, at most 256 bytes and without controls",
        )?;
        require(
            input.source_slot <= 65_535,
            "submesh source_slot exceeds 65535",
        )?;
        let vertices = &mut input.vertices;
        let count = vertices.positions.len();
        require((3..=MAX_VERTICES).contains(&count), "invalid vertex count")?;
        finite(vertices.positions.iter_mut().flatten())?;
        if let Some(normals) = &mut vertices.normals {
            require(
                normals.len() == count,
                "normal count differs from vertex count",
            )?;
            finite(normals.iter_mut().flatten())?;
            for normal in normals.iter() {
                direction(normal, false)?;
            }
        }
        if let Some(tangents) = &mut vertices.tangents {
            require(
                tangents.len() == count,
                "tangent count differs from vertex count",
            )?;
            finite(tangents.iter_mut().flatten())?;
            for tangent in tangents.iter() {
                direction(&tangent[..3], false)?;
                require(
                    tangent[3] == -1.0 || tangent[3] == 1.0,
                    "tangent sign must be -1 or 1",
                )?;
            }
        }
        if let Some(colors) = &mut vertices.colors {
            channel(colors.dimension, &mut colors.values, count, 3)?;
        }
        require(vertices.uv_channels.len() <= 8, "more than 8 UV channels")?;
        let mut used = [false; 8];
        for uv in &mut vertices.uv_channels {
            let slot = usize::from(uv.channel);
            require(slot < 8, "UV channel index exceeds 7")?;
            require(!used[slot], "duplicate UV channel")?;
            used[slot] = true;
            channel(uv.dimension, &mut uv.values, count, 1)?;
        }
        // Channel number is the identity; sort channels without reordering any
        // per-vertex values or the primitive's draw/index order.
        vertices.uv_channels.sort_unstable_by_key(|uv| uv.channel);
        validate_space(vertices)?;
        require(
            !input.indices.is_empty()
                && input.indices.len() <= MAX_INDICES
                && input.indices.len().is_multiple_of(3),
            "indices must be a nonempty bounded triangle list",
        )?;
        require(
            input.indices.iter().all(|&index| (index as usize) < count),
            "triangle index out of bounds",
        )?;
        // Source meshes can deliberately contain degenerate triangles. Retain
        // them rather than silently deleting or reshaping authored topology.
        // Decoders may grow Vecs geometrically. Compact every geometry buffer
        // so equivalent authored data has the same retained shape before the
        // aggregate scene budget is checked, including after JSON roundtrip.
        let vertices = &mut input.vertices;
        compact(&mut vertices.positions);
        if let Some(normals) = &mut vertices.normals {
            compact(normals);
        }
        if let Some(tangents) = &mut vertices.tangents {
            compact(tangents);
        }
        if let Some(colors) = &mut vertices.colors {
            compact(&mut colors.values);
        }
        for uv in &mut vertices.uv_channels {
            compact(&mut uv.values);
        }
        compact(&mut vertices.uv_channels);
        compact(&mut input.indices);
        let primitive = Self { input };
        require(
            primitive.retained_bytes()? <= MAX_RETAINED_BYTES,
            "primitive retained bytes exceed 64 MiB",
        )?;
        Ok(primitive)
    }

    pub fn input(&self) -> &PrimitiveInput {
        &self.input
    }
    pub fn primitive_id(&self) -> &str {
        &self.input.primitive_id
    }
    pub fn mesh(&self) -> &SourceObjectId {
        &self.input.mesh
    }
    pub fn material(&self) -> &SourceObjectId {
        &self.input.material
    }
    pub fn source_slot(&self) -> u32 {
        self.input.source_slot
    }
    pub fn vertex_count(&self) -> usize {
        self.input.vertices.positions.len()
    }
    pub fn index_count(&self) -> usize {
        self.input.indices.len()
    }

    /// Heap allocations retained by compacted geometry. Vec capacities equal
    /// lengths after construction and do not depend on decoder growth policy.
    /// Source identities/primitive ID strings are bounded separately. Container
    /// object overhead is not included in this geometry-payload budget.
    pub fn retained_bytes(&self) -> MaterialResult<usize> {
        let vertices = &self.input.vertices;
        let mut bytes = 0;
        add_bytes::<[f32; 3]>(&mut bytes, vertices.positions.capacity())?;
        if let Some(normals) = &vertices.normals {
            add_bytes::<[f32; 3]>(&mut bytes, normals.capacity())?;
        }
        if let Some(tangents) = &vertices.tangents {
            add_bytes::<[f32; 4]>(&mut bytes, tangents.capacity())?;
        }
        if let Some(colors) = &vertices.colors {
            add_bytes::<f32>(&mut bytes, colors.values.capacity())?;
        }
        add_bytes::<UvChannel>(&mut bytes, vertices.uv_channels.capacity())?;
        for uv in &vertices.uv_channels {
            add_bytes::<f32>(&mut bytes, uv.values.capacity())?;
        }
        add_bytes::<u32>(&mut bytes, self.input.indices.capacity())?;
        Ok(bytes)
    }
}

fn compact<T>(values: &mut Vec<T>) {
    *values = std::mem::take(values).into_boxed_slice().into_vec();
}

fn add_bytes<T>(bytes: &mut usize, count: usize) -> MaterialResult<()> {
    *bytes = count
        .checked_mul(size_of::<T>())
        .and_then(|next| bytes.checked_add(next))
        .ok_or_else(|| MaterialError("vertex payload byte size overflow".into()))?;
    Ok(())
}

fn finite<'a>(values: impl Iterator<Item = &'a mut f32>) -> MaterialResult<()> {
    for value in values {
        require(value.is_finite(), "vertex channel contains nonfinite value")?;
        if *value == 0.0 {
            *value = 0.0;
        }
    }
    Ok(())
}

fn direction(value: &[f32], unit: bool) -> MaterialResult<()> {
    let length2: f64 = value.iter().map(|&v| f64::from(v).powi(2)).sum();
    require(length2 > 0.0, "zero vertex direction")?;
    require(
        !unit || (length2 - 1.0).abs() <= 0.002,
        "direction claimed unit length is not normalized",
    )
}

fn channel(dimension: u8, values: &mut [f32], count: usize, minimum: u8) -> MaterialResult<()> {
    require(
        (minimum..=4).contains(&dimension),
        "invalid vertex channel dimension",
    )?;
    require(
        count.checked_mul(usize::from(dimension)) == Some(values.len()),
        "channel component count differs from vertex count times dimension",
    )?;
    finite(values.iter_mut())
}

fn validate_space(vertices: &mut VertexInput) -> MaterialResult<()> {
    let VertexSpace::NativeWorld {
        source_to_native,
        direction_normalization,
        winding_reversed,
        tangent_sign_adjusted,
    } = &mut vertices.space
    else {
        return Ok(());
    };
    finite(source_to_native.iter_mut().flatten())?;
    require(
        source_to_native[3] == [0.0, 0.0, 0.0, 1.0],
        "source_to_native must be row-major affine",
    )?;
    let a = source_to_native;
    let determinant = f64::from(a[0][0])
        * (f64::from(a[1][1]) * f64::from(a[2][2]) - f64::from(a[1][2]) * f64::from(a[2][1]))
        - f64::from(a[0][1])
            * (f64::from(a[1][0]) * f64::from(a[2][2]) - f64::from(a[1][2]) * f64::from(a[2][0]))
        + f64::from(a[0][2])
            * (f64::from(a[1][0]) * f64::from(a[2][1]) - f64::from(a[1][1]) * f64::from(a[2][0]));
    require(determinant != 0.0, "singular source_to_native transform")?;
    require(
        *winding_reversed == (determinant < 0.0),
        "winding reflection metadata disagrees with transform",
    )?;
    require(
        *tangent_sign_adjusted == (determinant < 0.0),
        "tangent reflection metadata disagrees with transform",
    )?;
    if *direction_normalization == DirectionNormalization::UnitLength {
        if let Some(normals) = &vertices.normals {
            for normal in normals {
                direction(normal, true)?;
            }
        }
        if let Some(tangents) = &vertices.tangents {
            for tangent in tangents {
                direction(&tangent[..3], true)?;
            }
        }
    }
    Ok(())
}

// Collection bounds apply during decoding, before growing past the declared
// count. Ignore the first excess value to detect it without allocating its DTO.
fn bounded<'de, D, T, const LIMIT: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Bounded<T, const LIMIT: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const LIMIT: usize> de::Visitor<'de> for Bounded<T, LIMIT> {
        type Value = Vec<T>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "an array with at most {LIMIT} entries")
        }
        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut values = Vec::new();
            while values.len() < LIMIT {
                let Some(value) = seq.next_element()? else {
                    return Ok(values);
                };
                if values.len() == values.capacity() {
                    let extra = values.capacity().max(4).min(LIMIT - values.len());
                    values.try_reserve_exact(extra).map_err(de::Error::custom)?;
                }
                values.push(value);
            }
            if seq.next_element::<de::IgnoredAny>()?.is_some() {
                return Err(de::Error::custom(format!("array exceeds {LIMIT} entries")));
            }
            Ok(values)
        }
    }
    deserializer.deserialize_seq(Bounded::<T, LIMIT>(PhantomData))
}

fn optional_bounded<'de, D, T, const LIMIT: usize>(
    deserializer: D,
) -> Result<Option<Vec<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Optional<T, const LIMIT: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const LIMIT: usize> de::Visitor<'de> for Optional<T, LIMIT> {
        type Value = Option<Vec<T>>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("null or a bounded array")
        }
        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_some<D: Deserializer<'de>>(
            self,
            deserializer: D,
        ) -> Result<Self::Value, D::Error> {
            bounded::<D, T, LIMIT>(deserializer).map(Some)
        }
    }
    deserializer.deserialize_option(Optional::<T, LIMIT>(PhantomData))
}

fn positions<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<[f32; 3]>, D::Error> {
    bounded::<D, _, MAX_VERTICES>(d)
}
fn optional_normals<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<[f32; 3]>>, D::Error> {
    optional_bounded::<D, _, MAX_VERTICES>(d)
}
fn optional_tangents<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<[f32; 4]>>, D::Error> {
    optional_bounded::<D, _, MAX_VERTICES>(d)
}
fn indices<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u32>, D::Error> {
    bounded::<D, _, MAX_INDICES>(d)
}
fn components<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f32>, D::Error> {
    bounded::<D, _, MAX_COMPONENTS>(d)
}
fn uv_channels<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<UvChannel>, D::Error> {
    bounded::<D, _, 8>(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::materials::SourceOrigin;

    fn identity(id: i64) -> SourceObjectId {
        SourceObjectId::new(
            SourceOrigin::Original,
            "ab".repeat(32),
            "test.assets".into(),
            id,
        )
        .unwrap()
    }
    fn input() -> PrimitiveInput {
        PrimitiveInput {
            primitive_id: "instance-1/mesh-1/submesh-0".into(),
            mesh: identity(1),
            material: identity(2),
            source_slot: 0,
            vertices: VertexInput {
                positions: vec![[0.0, 0.0, -0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: None,
                tangents: None,
                colors: None,
                uv_channels: vec![],
                space: VertexSpace::SourceLocal {},
            },
            indices: vec![0, 1, 2],
        }
    }
    fn world(reflected: bool) -> VertexSpace {
        VertexSpace::NativeWorld {
            source_to_native: [
                [2.0, 0.5, 0.0, 3.0],
                [0.0, 3.0, 0.0, 1.0],
                [0.0, 0.0, if reflected { -4.0 } else { 4.0 }, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            direction_normalization: DirectionNormalization::UnitLength,
            winding_reversed: reflected,
            tangent_sign_adjusted: reflected,
        }
    }

    #[test]
    fn missing_channels_remain_absent_and_roundtrip_is_validated() {
        let primitive = MaterialPrimitive::new(input()).unwrap();
        assert_eq!(primitive.vertex_count(), 3);
        assert_eq!(primitive.index_count(), 3);
        assert!(primitive.input().vertices.normals.is_none());
        assert!(primitive.input().vertices.tangents.is_none());
        assert!(primitive.input().vertices.colors.is_none());
        assert!(primitive.input().vertices.uv_channels.is_empty());
        assert!(!primitive.input().vertices.positions[0][2].is_sign_negative());
        let bytes = serde_json::to_vec(&primitive).unwrap();
        let decoded: PrimitiveInput = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(MaterialPrimitive::new(decoded).unwrap(), primitive);
    }

    #[test]
    fn rgb_rgba_extended_uv_and_channel_identity_preserve_components() {
        for dimension in [3, 4] {
            let mut raw = input();
            raw.vertices.colors = Some(VertexChannel {
                dimension,
                values: vec![2.0; 3 * usize::from(dimension)],
            });
            raw.vertices.uv_channels = vec![
                UvChannel {
                    channel: 7,
                    dimension: 4,
                    values: vec![-3.0; 12],
                },
                UvChannel {
                    channel: 1,
                    dimension: 3,
                    values: vec![8.0; 9],
                },
                UvChannel {
                    channel: 0,
                    dimension: 1,
                    values: vec![0.25; 3],
                },
            ];
            let primitive = MaterialPrimitive::new(raw).unwrap();
            let vertices = &primitive.input().vertices;
            assert_eq!(vertices.colors.as_ref().unwrap().dimension, dimension);
            assert_eq!(
                vertices
                    .uv_channels
                    .iter()
                    .map(|v| v.channel)
                    .collect::<Vec<_>>(),
                vec![0, 1, 7]
            );
            assert_eq!(vertices.uv_channels[2].values, vec![-3.0; 12]);
        }
    }

    #[test]
    fn authored_directions_are_not_normalized_or_fabricated() {
        let mut raw = input();
        raw.vertices.normals = Some(vec![[0.0, 2.0, 0.0]; 3]);
        raw.vertices.tangents = Some(vec![[3.0, 0.0, 0.0, -1.0]; 3]);
        let primitive = MaterialPrimitive::new(raw).unwrap();
        assert_eq!(
            primitive.input().vertices.normals.as_ref().unwrap()[0],
            [0.0, 2.0, 0.0]
        );
        assert_eq!(
            primitive.input().vertices.tangents.as_ref().unwrap()[0],
            [3.0, 0.0, 0.0, -1.0]
        );
    }

    #[test]
    fn native_nonuniform_shear_reflection_metadata_is_explicit() {
        for reflected in [false, true] {
            let mut raw = input();
            raw.vertices.space = world(reflected);
            raw.vertices.normals = Some(vec![[0.0, 1.0, 0.0]; 3]);
            raw.vertices.tangents =
                Some(vec![[1.0, 0.0, 0.0, if reflected { -1.0 } else { 1.0 }]; 3]);
            let original_positions = raw.vertices.positions.clone();
            let primitive = MaterialPrimitive::new(raw).unwrap();
            assert_eq!(primitive.input().vertices.positions, original_positions);
        }
        let mut raw = input();
        raw.vertices.space = world(true);
        if let VertexSpace::NativeWorld {
            winding_reversed, ..
        } = &mut raw.vertices.space
        {
            *winding_reversed = false;
        }
        assert!(MaterialPrimitive::new(raw).is_err());
    }

    #[test]
    fn invalid_counts_dimensions_indices_and_channel_duplicates_are_rejected() {
        let mut cases = Vec::new();
        let mut raw = input();
        raw.vertices.normals = Some(vec![[0.0, 1.0, 0.0]; 2]);
        cases.push(raw);
        let mut raw = input();
        raw.vertices.tangents = Some(vec![[1.0, 0.0, 0.0, 0.0]; 3]);
        cases.push(raw);
        let mut raw = input();
        raw.vertices.colors = Some(VertexChannel {
            dimension: 2,
            values: vec![1.0; 6],
        });
        cases.push(raw);
        let mut raw = input();
        raw.vertices.colors = Some(VertexChannel {
            dimension: 4,
            values: vec![1.0; 9],
        });
        cases.push(raw);
        let mut raw = input();
        raw.indices = vec![0, 1];
        cases.push(raw);
        let mut raw = input();
        raw.indices = vec![0, 1, 3];
        cases.push(raw);
        let mut raw = input();
        raw.vertices.uv_channels = vec![
            UvChannel {
                channel: 1,
                dimension: 2,
                values: vec![0.0; 6]
            };
            2
        ];
        cases.push(raw);
        let mut raw = input();
        raw.vertices.uv_channels = vec![UvChannel {
            channel: 8,
            dimension: 2,
            values: vec![0.0; 6],
        }];
        cases.push(raw);
        let mut raw = input();
        raw.primitive_id = "bad\nname".into();
        cases.push(raw);
        let mut raw = input();
        raw.source_slot = 65_536;
        cases.push(raw);
        for raw in cases {
            assert!(MaterialPrimitive::new(raw).is_err());
        }
    }

    #[test]
    fn nonfinite_zero_directions_singular_and_projective_matrices_are_rejected() {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut raw = input();
            raw.vertices.positions[0][0] = value;
            assert!(MaterialPrimitive::new(raw).is_err());
            let mut raw = input();
            raw.vertices.uv_channels = vec![UvChannel {
                channel: 0,
                dimension: 1,
                values: vec![value; 3],
            }];
            assert!(MaterialPrimitive::new(raw).is_err());
        }
        let mut raw = input();
        raw.vertices.normals = Some(vec![[0.0; 3]; 3]);
        assert!(MaterialPrimitive::new(raw).is_err());
        let mut raw = input();
        raw.vertices.space = world(false);
        raw.vertices.normals = Some(vec![[0.0, 2.0, 0.0]; 3]);
        assert!(MaterialPrimitive::new(raw).is_err());
        for row in [[0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 1.0]] {
            let mut raw = input();
            raw.vertices.space = world(false);
            if let VertexSpace::NativeWorld {
                source_to_native, ..
            } = &mut raw.vertices.space
            {
                source_to_native[3] = row;
            }
            assert!(MaterialPrimitive::new(raw).is_err());
        }
        let mut raw = input();
        raw.vertices.space = world(false);
        if let VertexSpace::NativeWorld {
            source_to_native, ..
        } = &mut raw.vertices.space
        {
            source_to_native[0] = [0.0; 4];
        }
        assert!(MaterialPrimitive::new(raw).is_err());
    }

    #[test]
    fn vertex_index_budgets_are_checked_and_unused_capacity_is_released() {
        let mut raw = input();
        raw.vertices.positions = vec![[0.0; 3]; MAX_VERTICES + 1];
        assert!(MaterialPrimitive::new(raw).is_err());
        let mut raw = input();
        raw.indices = vec![0; MAX_INDICES + 3];
        assert!(MaterialPrimitive::new(raw).is_err());
        let mut raw = input();
        raw.indices
            .reserve_exact(MAX_RETAINED_BYTES / size_of::<u32>());
        let compacted = MaterialPrimitive::new(raw).unwrap();
        assert_eq!(compacted.input().indices.capacity(), 3);
        let primitive = MaterialPrimitive::new(input()).unwrap();
        assert_eq!(
            compacted.retained_bytes().unwrap(),
            primitive.retained_bytes().unwrap()
        );
        assert_eq!(
            primitive.retained_bytes().unwrap(),
            3 * size_of::<[f32; 3]>() + 3 * size_of::<u32>()
        );
    }

    #[test]
    fn retained_geometry_shape_is_identical_after_json_roundtrip() {
        let count = 257;
        let mut raw = input();
        raw.vertices.positions = vec![[0.0, 0.0, 0.0]; count];
        raw.vertices.normals = Some(vec![[0.0, 1.0, 0.0]; count]);
        raw.vertices.tangents = Some(vec![[1.0, 0.0, 0.0, 1.0]; count]);
        raw.vertices.colors = Some(VertexChannel {
            dimension: 4,
            values: vec![1.0; count * 4],
        });
        raw.vertices.uv_channels = (0..8)
            .map(|channel| UvChannel {
                channel,
                dimension: 4,
                values: vec![0.0; count * 4],
            })
            .collect();
        raw.vertices.positions.reserve_exact(1024);
        raw.vertices.normals.as_mut().unwrap().reserve_exact(1024);
        raw.vertices.tangents.as_mut().unwrap().reserve_exact(1024);
        raw.vertices
            .colors
            .as_mut()
            .unwrap()
            .values
            .reserve_exact(1024);
        for uv in &mut raw.vertices.uv_channels {
            uv.values.reserve_exact(1024);
        }
        raw.vertices.uv_channels.reserve_exact(16);
        raw.indices.reserve_exact(1024);
        let before = MaterialPrimitive::new(raw).unwrap();
        let bytes = serde_json::to_vec(&before).unwrap();
        let after = MaterialPrimitive::new(serde_json::from_slice(&bytes).unwrap()).unwrap();
        assert_eq!(before, after);
        assert_eq!(
            before.retained_bytes().unwrap(),
            after.retained_bytes().unwrap()
        );
        let vertices = &after.input().vertices;
        assert_eq!(vertices.positions.capacity(), count);
        assert_eq!(vertices.normals.as_ref().unwrap().capacity(), count);
        assert_eq!(vertices.tangents.as_ref().unwrap().capacity(), count);
        assert_eq!(
            vertices.colors.as_ref().unwrap().values.capacity(),
            count * 4
        );
        assert_eq!(vertices.uv_channels.capacity(), 8);
        for uv in &vertices.uv_channels {
            assert_eq!(uv.values.capacity(), count * 4);
        }
        assert_eq!(after.input().indices.capacity(), after.index_count());
    }

    #[test]
    fn decoder_bounds_each_array_and_denies_unknown_fields() {
        #[derive(Deserialize)]
        struct Tiny {
            #[serde(deserialize_with = "tiny")]
            values: Vec<u32>,
        }
        fn tiny<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u32>, D::Error> {
            bounded::<D, _, 2>(d)
        }
        let tiny: Tiny = serde_json::from_str("{\"values\":[1,2]}").unwrap();
        assert_eq!(tiny.values, vec![1, 2]);
        assert!(serde_json::from_str::<Tiny>("{\"values\":[1,2,3]}").is_err());
        let mut value = serde_json::to_value(input()).unwrap();
        value["vertices"]["space"]["extra"] = 1.into();
        assert!(serde_json::from_value::<PrimitiveInput>(value).is_err());
        let mut value = serde_json::to_value(input()).unwrap();
        value["extra"] = 1.into();
        assert!(serde_json::from_value::<PrimitiveInput>(value).is_err());
    }
}
