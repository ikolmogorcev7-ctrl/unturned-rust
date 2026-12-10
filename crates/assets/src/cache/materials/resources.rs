//! Raw source metadata is deliberately separate from effective sampling inputs.

use super::semantics::{Evidence, Resolution};
use super::{MaterialResult, SourceObjectId, no_controls, require};
use serde::{Deserialize, Serialize};

pub const MAX_DECODED_TEXTURE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawSampler {
    pub filter_mode: Option<i32>,
    pub wrap_u: Option<i32>,
    pub wrap_v: Option<i32>,
    pub wrap_w: Option<i32>,
    pub anisotropy: Option<i32>,
    pub mip_bias: Option<f32>,
}

/// Saved numbers retain their original domain, including unknown enum values.
/// In particular raw_color_space is NOT the project's active color space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureMetadata {
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub mip_count: Option<i64>,
    pub raw_format: Option<i64>,
    pub raw_color_space: Option<i64>,
    pub sampler: RawSampler,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DecodedTexture {
    Unavailable {
        reason: String,
    },
    /// RGBA8, top row first, with no color-space conversion implied by storage.
    Rgba8 {
        width: u32,
        height: u32,
        #[serde(deserialize_with = "super::codec::bounded::<_, _, MAX_DECODED_TEXTURE_BYTES>")]
        rgba: Vec<u8>,
        evidence: Evidence,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureInput {
    pub source_texture: SourceObjectId,
    pub metadata: TextureMetadata,
    pub decoded: DecodedTexture,
}
impl TextureInput {
    pub(super) fn normalize(&mut self) {
        if let Some(bias) = &mut self.metadata.sampler.mip_bias {
            zero(bias);
        }
        // Persisted length must not become a larger retained capacity on reload.
        if let DecodedTexture::Rgba8 { rgba, .. } = &mut self.decoded {
            *rgba = std::mem::take(rgba).into_boxed_slice().into_vec();
        }
    }
    pub fn validate(&self) -> MaterialResult<()> {
        require(
            self.metadata.sampler.mip_bias.is_none_or(f32::is_finite),
            "nonfinite raw mip bias",
        )?;
        match &self.decoded {
            DecodedTexture::Unavailable { reason } => text(reason, 1024),
            DecodedTexture::Rgba8 {
                width,
                height,
                rgba,
                evidence,
            } => {
                require(
                    (1..=8192).contains(width) && (1..=8192).contains(height),
                    "invalid decoded dimensions",
                )?;
                let expected = (*width as usize)
                    .checked_mul(*height as usize)
                    .and_then(|n| n.checked_mul(4));
                require(
                    expected == Some(rgba.len()) && rgba.capacity() <= MAX_DECODED_TEXTURE_BYTES,
                    "decoded RGBA length or capacity budget exceeded",
                )?;
                evidence.validate()
            }
        }
    }
    pub fn retained_bytes(&self) -> usize {
        match &self.decoded {
            DecodedTexture::Rgba8 { rgba, .. } => rgba.capacity(),
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PixelEncoding {
    SrgbColor,
    LinearRgba8Data,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    Nearest,
    Linear,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MipFilter {
    None,
    Nearest,
    Linear,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wrap {
    Repeat,
    ClampToEdge,
    MirroredRepeat,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    R,
    G,
    B,
    A,
    Zero,
    One,
}

/// Decoded rows are top-first. Apply authored binding scale/offset first, then
/// this explicitly evidenced orientation; never modify authored UVs in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UvOrientation {
    KeepAfterSlotTransform,
    ReflectVAfterSlotTransform,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sampler {
    pub min: Filter,
    pub mag: Filter,
    pub mip: MipFilter,
    pub wrap_u: Wrap,
    pub wrap_v: Wrap,
    /// Requested maximum. Device support/clamping belongs to the backend.
    pub anisotropy: u8,
    pub mip_bias: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SamplingDescription {
    /// A template-defined name, not a packing formula inferred from a property.
    pub semantic: String,
    pub encoding: PixelEncoding,
    pub sampler: Sampler,
    pub uv_channel: u8,
    pub uv_orientation: UvOrientation,
    pub swizzle: [Channel; 4],
}
impl SamplingDescription {
    pub fn validate(&self) -> MaterialResult<()> {
        text(&self.semantic, 256)?;
        require(self.uv_channel < 8, "UV channel exceeds 7")?;
        require(
            (1..=16).contains(&self.sampler.anisotropy) && self.sampler.mip_bias.is_finite(),
            "invalid effective sampler",
        )
    }
}
/// Keys the authored slot by ordinal, preserving duplicate property names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureUse {
    pub material: SourceObjectId,
    pub source_slot: u32,
    pub interpretation: Resolution<SamplingDescription>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectionalLight {
    /// Native world direction toward the light, unit length.
    pub direction: [f32; 3],
    pub linear_rgb: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LightingInput {
    Pending {
        reason: String,
    },
    SyntheticUnlit {
        evidence: Evidence,
    },
    /// Explicit linear inputs; does not establish a particular source BRDF.
    LinearAmbientDirectional {
        ambient_linear_rgb: [f32; 3],
        #[serde(deserialize_with = "super::codec::bounded::<_, _, 8>")]
        directionals: Vec<DirectionalLight>,
        evidence: Evidence,
    },
}
impl LightingInput {
    pub(super) fn normalize(&mut self) {
        if let Self::LinearAmbientDirectional {
            ambient_linear_rgb,
            directionals,
            ..
        } = self
        {
            for value in ambient_linear_rgb {
                zero(value);
            }
            for light in directionals {
                for value in light.direction.iter_mut().chain(&mut light.linear_rgb) {
                    zero(value);
                }
            }
        }
    }
    pub fn validate(&self) -> MaterialResult<()> {
        match self {
            Self::Pending { reason } => text(reason, 1024),
            Self::SyntheticUnlit { evidence } => evidence.validate(),
            Self::LinearAmbientDirectional {
                ambient_linear_rgb,
                directionals,
                evidence,
            } => {
                require(
                    directionals.len() <= 8 && rgb(ambient_linear_rgb),
                    "invalid ambient/light budget",
                )?;
                for light in directionals {
                    let length2: f64 = light.direction.iter().map(|&v| f64::from(v).powi(2)).sum();
                    require(
                        light.direction.iter().all(|v| v.is_finite())
                            && (length2 - 1.0).abs() <= 0.001
                            && rgb(&light.linear_rgb),
                        "invalid directional light",
                    )?;
                }
                evidence.validate()
            }
        }
    }
}
fn rgb(values: &[f32; 3]) -> bool {
    values.iter().all(|v| v.is_finite() && *v >= 0.0)
}
pub(super) fn zero(value: &mut f32) {
    if *value == 0.0 {
        *value = 0.0;
    }
}
pub(super) fn text(value: &str, max: usize) -> MaterialResult<()> {
    require(
        !value.trim().is_empty() && value.len() <= max && no_controls(value),
        "invalid material text field",
    )
}
