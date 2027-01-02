//! Compose one opaque texture during appearance preparation for authored materials.
//!
//! These are native rules: layers are ordered bottom to top, RGB is sRGB,
//! and straight alpha is linear. Call once per appearance change.

use crate::character_surface::SrgbTopLeftRgba8;
use sha2::{Digest, Sha256};
use std::fmt;

const MAX_LAYERS: usize = 4;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const RGBA_BYTES: usize = 4;

/// Tightly packed sRGB RGBA8 rows, top row first, with unassociated alpha.
#[derive(Clone, Copy)]
pub struct ClothingLayer<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u8],
}

/// Owned opaque pixels and their matching CharacterSurface image key.
pub struct ComposedTexture {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    sha256: [u8; 32],
}

impl ComposedTexture {
    pub fn image(&self) -> SrgbTopLeftRgba8<'_> {
        SrgbTopLeftRgba8 {
            width: self.width,
            height: self.height,
            pixels: &self.pixels,
        }
    }

    /// SHA-256 of width and height as little-endian u32, then all RGBA8 bytes.
    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LayerError {
    TooManyLayers {
        received: usize,
    },
    ZeroDimension,
    SizeOverflow,
    SourceBudget {
        bytes: usize,
    },
    DimensionMismatch {
        layer: usize,
    },
    /// None denotes the base. Clothing layers use zero-based indices.
    LengthMismatch {
        layer: Option<usize>,
        expected: usize,
        received: usize,
    },
    BaseNotOpaque {
        pixel: usize,
        alpha: u8,
    },
    AllocationFailed,
    CapacityExceeded {
        bytes: usize,
    },
}

impl fmt::Display for LayerError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyLayers { received } => {
                write!(
                    out,
                    "expected at most {MAX_LAYERS} clothing layers, received {received}"
                )
            }
            Self::ZeroDimension => out.write_str("surface dimensions must be positive"),
            Self::SizeOverflow => out.write_str("surface pixel size overflow"),
            Self::SourceBudget { bytes } => {
                write!(
                    out,
                    "surface inputs total {bytes} bytes, exceeding {MAX_BYTES}"
                )
            }
            Self::DimensionMismatch { layer } => {
                write!(
                    out,
                    "clothing layer {layer} dimensions differ from the base"
                )
            }
            Self::LengthMismatch {
                layer,
                expected,
                received,
            } => {
                match layer {
                    None => out.write_str("base")?,
                    Some(index) => write!(out, "clothing layer {index}")?,
                }
                write!(out, " requires {expected} RGBA8 bytes, received {received}")
            }
            Self::BaseNotOpaque { pixel, alpha } => {
                write!(out, "base pixel {pixel} has alpha {alpha}, expected 255")
            }
            Self::AllocationFailed => out.write_str("unable to reserve composed texture"),
            Self::CapacityExceeded { bytes } => {
                write!(out, "composed texture capacity {bytes} exceeds {MAX_BYTES}")
            }
        }
    }
}

impl std::error::Error for LayerError {}

/// Composite up to four same-size layers over an opaque base. The last layer
/// is on top. The 32 MiB input budget includes the base and every layer.
pub fn compose(
    base: SrgbTopLeftRgba8<'_>,
    layers: &[ClothingLayer<'_>],
) -> Result<ComposedTexture, LayerError> {
    let len = checked_size(base.width, base.height, layers.len())?;
    check_length(None, len, base.pixels.len())?;
    for (index, layer) in layers.iter().enumerate() {
        if (layer.width, layer.height) != (base.width, base.height) {
            return Err(LayerError::DimensionMismatch { layer: index });
        }
        check_length(Some(index), len, layer.pixels.len())?;
    }
    let base_pixels = base.pixels.as_chunks::<RGBA_BYTES>().0;
    for (pixel, &[_, _, _, alpha]) in base_pixels.iter().enumerate() {
        if alpha != u8::MAX {
            return Err(LayerError::BaseNotOpaque { pixel, alpha });
        }
    }

    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(len)
        .map_err(|_| LayerError::AllocationFailed)?;
    if pixels.capacity() > MAX_BYTES {
        return Err(LayerError::CapacityExceeded {
            bytes: pixels.capacity(),
        });
    }

    if layers.is_empty() {
        pixels.extend_from_slice(base.pixels);
    } else {
        // Match the native renderer's sRGB transfer functions, in f64.
        let decoded = std::array::from_fn(|byte| {
            let encoded = byte as f64 / 255.0;
            if encoded <= 0.040_45 {
                encoded / 12.92
            } else {
                ((encoded + 0.055) / 1.055).powf(2.4)
            }
        });
        for (index, &base_pixel) in base_pixels.iter().enumerate() {
            pixels.extend_from_slice(&compose_pixel(base_pixel, layers, index, &decoded));
        }
    }

    let sha256 = Sha256::new()
        .chain_update(base.width.to_le_bytes())
        .chain_update(base.height.to_le_bytes())
        .chain_update(&pixels)
        .finalize()
        .into();
    Ok(ComposedTexture {
        width: base.width,
        height: base.height,
        pixels,
        sha256,
    })
}

fn checked_size(width: u32, height: u32, layers: usize) -> Result<usize, LayerError> {
    if layers > MAX_LAYERS {
        return Err(LayerError::TooManyLayers { received: layers });
    }
    if width == 0 || height == 0 {
        return Err(LayerError::ZeroDimension);
    }
    let width = usize::try_from(width).map_err(|_| LayerError::SizeOverflow)?;
    let height = usize::try_from(height).map_err(|_| LayerError::SizeOverflow)?;
    let len = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(RGBA_BYTES))
        .ok_or(LayerError::SizeOverflow)?;
    let bytes = len
        .checked_mul(layers + 1)
        .ok_or(LayerError::SizeOverflow)?;
    if bytes > MAX_BYTES {
        return Err(LayerError::SourceBudget { bytes });
    }
    Ok(len)
}

fn check_length(layer: Option<usize>, expected: usize, received: usize) -> Result<(), LayerError> {
    if received != expected {
        return Err(LayerError::LengthMismatch {
            layer,
            expected,
            received,
        });
    }
    Ok(())
}

fn compose_pixel(
    mut opaque: [u8; RGBA_BYTES],
    layers: &[ClothingLayer<'_>],
    index: usize,
    decoded: &[f64; 256],
) -> [u8; RGBA_BYTES] {
    // Keep an exact opaque pixel until a partial blend is required. An opaque
    // replacement hides all preceding blends, including their rounding error.
    let mut mixed = None;
    for layer in layers {
        let pixel = layer.pixels.as_chunks::<RGBA_BYTES>().0[index];
        match pixel[3] {
            0 => continue,
            255 => {
                opaque = pixel;
                mixed = None;
            }
            alpha => {
                let rgb = mixed.get_or_insert_with(|| {
                    [opaque[0], opaque[1], opaque[2]].map(|byte| decoded[usize::from(byte)])
                });
                let coverage = f64::from(alpha) / 255.0;
                for (channel, value) in rgb.iter_mut().enumerate() {
                    let source = decoded[usize::from(pixel[channel])];
                    *value = source * coverage + *value * (1.0 - coverage);
                }
            }
        }
    }
    if let Some(rgb) = mixed {
        let [red, green, blue] = rgb.map(srgb_byte);
        [red, green, blue, 255]
    } else {
        opaque
    }
}

fn srgb_byte(linear: f64) -> u8 {
    let linear = linear.clamp(0.0, 1.0);
    let encoded = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

#[cfg(test)]
mod tests;
