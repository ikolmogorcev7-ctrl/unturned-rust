//! Parse one or two authored RGBA8 surfaces associated with a UVPAIR01 stream.
//!
//! The caller supplies an independent expected digest for the colour file.
//! The caller must compute the UV digest over the same immutable bytes used
//! to construct `DecodedUv`, including the UV stream's checksum trailer.

use crate::character_surface::{
    CharacterSurface, CharacterSurfaceError, SrgbTopLeftRgba8, TextureInput,
};
use crate::uv_stream::DecodedUv;
use sha2::{Digest, Sha256};
use std::fmt;

const MAGIC: &[u8; 8] = b"SURFRG01";
const HEADER_BYTES: usize = MAGIC.len() + 32 + 32 + 4;
const RECORD_HEADER_BYTES: usize = 4 + 4 + 4 + 32;
const MAX_TEXTURES: usize = 2;
const PIXEL_BYTES: usize = 4;
const MAX_PIXEL_BYTES: usize = 32 * 1024 * 1024;

/// Maximum complete SURFRG01 file size, including headers.
pub const MAX_PAYLOAD_BYTES: usize =
    HEADER_BYTES + MAX_TEXTURES * RECORD_HEADER_BYTES + MAX_PIXEL_BYTES;

/// SHA-256 of every byte in the UVPAIR01 file, including its checksum trailer.
/// This hashes the bytes without validating the UV format.
pub fn uv_sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Framed image inputs borrowing their pixel file and the UV owner's identities.
/// Call `validate` before using the images as character surfaces.
pub struct DecodedSurfacePayload<'a> {
    decoded: &'a DecodedUv<'a>,
    count: usize,
    inputs: [TextureInput<'a>; MAX_TEXTURES],
}

impl<'a> DecodedSurfacePayload<'a> {
    /// Parsed inputs for `CharacterSurface::validate`.
    pub fn inputs(&self) -> &[TextureInput<'a>] {
        &self.inputs[..self.count]
    }

    /// Check every image, then return a view borrowing this payload and its
    /// original UV and pixel buffers.
    pub fn validate(&self) -> Result<CharacterSurface<'_>, CharacterSurfaceError> {
        CharacterSurface::validate(self.decoded, *self.decoded.generation(), self.inputs())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SurfacePayloadError {
    TooLarge { bytes: usize },
    Truncated { ordinal: Option<usize> },
    BadMagic,
    ColourDigestMismatch,
    GenerationMismatch,
    UvDigestMismatch,
    TextureCount { expected: usize, received: u32 },
    OrdinalMismatch { expected: usize, received: u32 },
    MissingUv { ordinal: usize },
    SizeOverflow { ordinal: usize },
    TextureBudget { ordinal: usize, bytes: usize },
    TrailingBytes,
}

impl fmt::Display for SurfacePayloadError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes } => {
                write!(
                    out,
                    "surface payload length {bytes} exceeds {MAX_PAYLOAD_BYTES} bytes"
                )
            }
            Self::Truncated {
                ordinal: Some(ordinal),
            } => {
                write!(out, "truncated colour record for skin {ordinal}")
            }
            Self::Truncated { ordinal: None } => out.write_str("truncated surface payload header"),
            Self::BadMagic => out.write_str("expected SURFRG01 surface payload"),
            Self::ColourDigestMismatch => out.write_str("colour file SHA-256 mismatch"),
            Self::GenerationMismatch => {
                out.write_str("surface payload position generation mismatch")
            }
            Self::UvDigestMismatch => out.write_str("surface payload UV file SHA-256 mismatch"),
            Self::TextureCount { expected, received } => {
                write!(
                    out,
                    "expected {expected} surface records, received {received}"
                )
            }
            Self::OrdinalMismatch { expected, received } => {
                write!(
                    out,
                    "expected colour record ordinal {expected}, received {received}"
                )
            }
            Self::MissingUv { ordinal } => write!(out, "missing decoded UV for skin {ordinal}"),
            Self::SizeOverflow { ordinal } => {
                write!(out, "colour image size overflow at skin {ordinal}")
            }
            Self::TextureBudget { ordinal, bytes } => write!(
                out,
                "surface pixel budget exceeded at skin {ordinal}: {bytes} bytes exceeds {MAX_PIXEL_BYTES}"
            ),
            Self::TrailingBytes => out.write_str("trailing bytes in surface payload"),
        }
    }
}

impl std::error::Error for SurfacePayloadError {}

/// Check the file digest, generation and UV digest, then frame all records in
/// ordinal order. `actual_uv_sha256` must describe the full UVPAIR01 input
/// that supplied `decoded`. Per-image key and opacity checks run in
/// `DecodedSurfacePayload::validate`.
pub fn decode<'a>(
    bytes: &'a [u8],
    decoded: &'a DecodedUv<'a>,
    expected_sha256: [u8; 32],
    actual_uv_sha256: [u8; 32],
) -> Result<DecodedSurfacePayload<'a>, SurfacePayloadError> {
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(SurfacePayloadError::TooLarge { bytes: bytes.len() });
    }
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    if digest != expected_sha256 {
        return Err(SurfacePayloadError::ColourDigestMismatch);
    }

    let mut remaining = bytes;
    if take_array::<8>(&mut remaining, None)? != MAGIC {
        return Err(SurfacePayloadError::BadMagic);
    }
    if take_array::<32>(&mut remaining, None)? != decoded.generation() {
        return Err(SurfacePayloadError::GenerationMismatch);
    }
    if take_array::<32>(&mut remaining, None)? != &actual_uv_sha256 {
        return Err(SurfacePayloadError::UvDigestMismatch);
    }
    let received = u32::from_le_bytes(*take_array(&mut remaining, None)?);
    let count = decoded.skin_count();
    if !(1..=MAX_TEXTURES).contains(&count) || usize::try_from(received).ok() != Some(count) {
        return Err(SurfacePayloadError::TextureCount {
            expected: count,
            received,
        });
    }

    let mut total_bytes = 0;
    let first = read_texture(&mut remaining, decoded, 0, &mut total_bytes)?;
    let mut inputs = [first; MAX_TEXTURES];
    if count == 2 {
        inputs[1] = read_texture(&mut remaining, decoded, 1, &mut total_bytes)?;
    }
    if !remaining.is_empty() {
        return Err(SurfacePayloadError::TrailingBytes);
    }

    Ok(DecodedSurfacePayload {
        decoded,
        count,
        inputs,
    })
}

fn read_texture<'a>(
    remaining: &mut &'a [u8],
    decoded: &'a DecodedUv<'a>,
    ordinal: usize,
    total_bytes: &mut usize,
) -> Result<TextureInput<'a>, SurfacePayloadError> {
    let location = Some(ordinal);
    let received = u32::from_le_bytes(*take_array(remaining, location)?);
    if usize::try_from(received).ok() != Some(ordinal) {
        return Err(SurfacePayloadError::OrdinalMismatch {
            expected: ordinal,
            received,
        });
    }
    let width = u32::from_le_bytes(*take_array(remaining, location)?);
    let height = u32::from_le_bytes(*take_array(remaining, location)?);
    let expected_sha256 = *take_array(remaining, location)?;

    // Frame the image before asking CharacterSurface to validate its content.
    let size_overflow = || SurfacePayloadError::SizeOverflow { ordinal };
    let width_usize = usize::try_from(width).map_err(|_| size_overflow())?;
    let height_usize = usize::try_from(height).map_err(|_| size_overflow())?;
    let byte_count = width_usize
        .checked_mul(height_usize)
        .and_then(|pixels| pixels.checked_mul(PIXEL_BYTES))
        .ok_or_else(size_overflow)?;
    *total_bytes = total_bytes
        .checked_add(byte_count)
        .ok_or_else(size_overflow)?;
    if *total_bytes > MAX_PIXEL_BYTES {
        return Err(SurfacePayloadError::TextureBudget {
            ordinal,
            bytes: *total_bytes,
        });
    }

    let (pixels, rest) = remaining
        .split_at_checked(byte_count)
        .ok_or(SurfacePayloadError::Truncated { ordinal: location })?;
    *remaining = rest;
    let skin = decoded
        .skin(ordinal)
        .ok_or(SurfacePayloadError::MissingUv { ordinal })?;
    Ok(TextureInput {
        ordinal,
        renderer: skin.renderer,
        mesh: skin.mesh,
        image: SrgbTopLeftRgba8 {
            width,
            height,
            pixels,
        },
        expected_sha256,
    })
}

fn take_array<'a, const N: usize>(
    remaining: &mut &'a [u8],
    ordinal: Option<usize>,
) -> Result<&'a [u8; N], SurfacePayloadError> {
    let (array, rest) = remaining
        .split_first_chunk::<N>()
        .ok_or(SurfacePayloadError::Truncated { ordinal })?;
    *remaining = rest;
    Ok(array)
}

#[cfg(test)]
mod tests;
