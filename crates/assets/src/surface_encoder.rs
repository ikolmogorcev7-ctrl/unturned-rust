//! Write SURFRG01 for a validated surface and its exact UVPAIR01 input.
//!
//! The returned hashes describe the encoded data. The dataset owner decides
//! which file and image hashes to trust when loading a surface.

use crate::cache::character::PositionOnlyCharacterCache;
use crate::character_surface::CharacterSurface;
use crate::surface_payload::{MAX_PAYLOAD_BYTES, uv_sha256};
use crate::uv_stream::{self, UvStreamError};
use sha2::{Digest, Sha256};
use std::fmt;

const MAGIC: &[u8; 8] = b"SURFRG01";
const HEADER_BYTES: usize = MAGIC.len() + 32 + 32 + 4;
const RECORD_HEADER_BYTES: usize = 3 * 4 + 32;
const MAX_TEXTURES: usize = 2;
const MAX_PIXEL_BYTES: usize = 32 * 1024 * 1024;

/// Complete colour file and its ordered keys, independent of all input buffers.
pub struct EncodedSurface {
    bytes: Vec<u8>,
    sha256: [u8; 32],
    image_sha256: [[u8; 32]; MAX_TEXTURES],
    count: usize,
}

impl EncodedSurface {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// SHA-256 of the entire SURFRG01 file.
    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    /// Validated SHA-256 keys of the dimensions and RGBA8 bytes in skin order.
    pub fn image_sha256(&self) -> &[[u8; 32]] {
        &self.image_sha256[..self.count]
    }

    /// Transfer the file buffer without copying the images.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SurfaceEncodeError {
    Uv(UvStreamError),
    SkinCountMismatch,
    SkinMismatch {
        ordinal: usize,
    },
    VertexCountMismatch {
        ordinal: usize,
    },
    /// Channel 0 is U, channel 1 is V.
    CoordinateMismatch {
        ordinal: usize,
        vertex: usize,
        channel: usize,
    },
    SizeLimit,
    AllocationFailed,
}

impl fmt::Display for SurfaceEncodeError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Uv(error) => write!(out, "invalid surface UV stream: {error}"),
            Self::SkinCountMismatch => out.write_str("surface and UV skin counts differ"),
            Self::SkinMismatch { ordinal } => {
                write!(
                    out,
                    "surface and UV skin identities differ at ordinal {ordinal}"
                )
            }
            Self::VertexCountMismatch { ordinal } => {
                write!(out, "surface and UV vertex counts differ at skin {ordinal}")
            }
            Self::CoordinateMismatch {
                ordinal,
                vertex,
                channel,
            } => write!(
                out,
                "UV bits differ at skin {ordinal}, vertex {vertex}, channel {channel}"
            ),
            Self::SizeLimit => out.write_str("surface payload exceeds its size limit"),
            Self::AllocationFailed => out.write_str("unable to reserve the surface payload"),
        }
    }
}

impl std::error::Error for SurfaceEncodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Uv(error) => Some(error),
            _ => None,
        }
    }
}

/// Check the supplied UV stream against all skins before reserving output.
/// Each image is copied directly from the validated surface into the file.
pub fn encode(
    surface: &CharacterSurface<'_>,
    uv_bytes: &[u8],
    cache: &PositionOnlyCharacterCache,
) -> Result<EncodedSurface, SurfaceEncodeError> {
    let len = preflight(surface, uv_bytes, cache)?;
    let count = surface.skin_count();
    let mut image_sha256 = [[0; 32]; MAX_TEXTURES];
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|_| SurfaceEncodeError::AllocationFailed)?;
    if bytes.capacity() > MAX_PAYLOAD_BYTES {
        return Err(SurfaceEncodeError::SizeLimit);
    }

    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(surface.generation());
    bytes.extend_from_slice(&uv_sha256(uv_bytes));
    // Preflight admits only one or two records, both with zero-based ordinals.
    bytes.extend_from_slice(&(count as u32).to_le_bytes());
    for (ordinal, key) in image_sha256[..count].iter_mut().enumerate() {
        let skin = surface
            .skin(ordinal)
            .ok_or(SurfaceEncodeError::SkinMismatch { ordinal })?;
        *key = *skin.sha256;
        bytes.extend_from_slice(&(ordinal as u32).to_le_bytes());
        bytes.extend_from_slice(&skin.image.width.to_le_bytes());
        bytes.extend_from_slice(&skin.image.height.to_le_bytes());
        bytes.extend_from_slice(key);
        bytes.extend_from_slice(skin.image.pixels);
    }
    debug_assert_eq!(bytes.len(), len);
    Ok(EncodedSurface {
        sha256: Sha256::digest(&bytes).into(),
        bytes,
        image_sha256,
        count,
    })
}

// The temporary UV vectors are released when this function returns.
fn preflight(
    surface: &CharacterSurface<'_>,
    uv_bytes: &[u8],
    cache: &PositionOnlyCharacterCache,
) -> Result<usize, SurfaceEncodeError> {
    let decoded = uv_stream::decode(uv_bytes, cache, *surface.generation())
        .map_err(SurfaceEncodeError::Uv)?;
    let count = surface.skin_count();
    if decoded.skin_count() != count {
        return Err(SurfaceEncodeError::SkinCountMismatch);
    }

    let mut pixel_bytes = 0_usize;
    for ordinal in 0..count {
        let skin = surface
            .skin(ordinal)
            .ok_or(SurfaceEncodeError::SkinMismatch { ordinal })?;
        let source = decoded
            .skin(ordinal)
            .ok_or(SurfaceEncodeError::SkinMismatch { ordinal })?;
        if skin.ordinal != source.ordinal
            || skin.renderer != source.renderer
            || skin.mesh != source.mesh
        {
            return Err(SurfaceEncodeError::SkinMismatch { ordinal });
        }
        if skin.uv.len() != source.uv.len() {
            return Err(SurfaceEncodeError::VertexCountMismatch { ordinal });
        }
        for (vertex, (expected, actual)) in skin.uv.iter().zip(source.uv).enumerate() {
            for channel in 0..2 {
                if expected[channel].to_bits() != actual[channel].to_bits() {
                    return Err(SurfaceEncodeError::CoordinateMismatch {
                        ordinal,
                        vertex,
                        channel,
                    });
                }
            }
        }
        // CharacterSurface has already checked dimensions, length, opacity and key.
        pixel_bytes = pixel_bytes
            .checked_add(skin.image.pixels.len())
            .ok_or(SurfaceEncodeError::SizeLimit)?;
    }
    payload_len(count, pixel_bytes)
}

fn payload_len(count: usize, pixel_bytes: usize) -> Result<usize, SurfaceEncodeError> {
    if !(1..=MAX_TEXTURES).contains(&count) || pixel_bytes > MAX_PIXEL_BYTES {
        return Err(SurfaceEncodeError::SizeLimit);
    }
    // Both terms are bounded above, even with just one image and a full pixel budget.
    let len = HEADER_BYTES + count * RECORD_HEADER_BYTES + pixel_bytes;
    if len > MAX_PAYLOAD_BYTES {
        return Err(SurfaceEncodeError::SizeLimit);
    }
    Ok(len)
}

#[cfg(test)]
mod tests;
