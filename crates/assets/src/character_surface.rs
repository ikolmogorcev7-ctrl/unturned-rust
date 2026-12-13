//! Borrowed diagnostic surfaces for decoded character UV.
//!
//! The caller declares the image interpretation and supplies an expected
//! texture digest independently. The checks bind each image to its declared
//! key and cache entry. Source provenance and runtime material selection
//! belong to the caller.

use crate::rig_source::ObjectIdentity;
use crate::uv_stream::DecodedUv;
use sha2::{Digest, Sha256};
use std::fmt;

const RGBA_BYTES: usize = 4;
/// CONTENT-022 caps the sum of decoded image bytes across the ordinals.
const MAX_TEXTURE_BYTES: usize = 32 * 1024 * 1024;

/// Tightly packed sRGB RGBA8 rows, with the top row first and UV (0, 0) at
/// the top left. Alpha must be 255 for every pixel.
#[derive(Clone, Copy)]
pub struct SrgbTopLeftRgba8<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u8],
}

/// The caller's image and identity declarations for one cache mesh.
#[derive(Clone, Copy)]
pub struct TextureInput<'a> {
    pub ordinal: usize,
    pub renderer: &'a ObjectIdentity,
    pub mesh: &'a ObjectIdentity,
    pub image: SrgbTopLeftRgba8<'a>,
    /// SHA-256 of width (u32 LE), height (u32 LE), then every RGBA8 byte
    /// in row order, starting at the top left. The caller supplies the key.
    pub expected_sha256: [u8; 32],
}

/// A checked pair of UV and image slices for one ordinal.
pub struct SurfaceSkin<'a> {
    pub ordinal: usize,
    pub renderer: &'a ObjectIdentity,
    pub mesh: &'a ObjectIdentity,
    pub uv: &'a [[f32; 2]],
    pub image: SrgbTopLeftRgba8<'a>,
    pub sha256: &'a [u8; 32],
}

/// A checked view tied to both the UV owner and the image inputs.
pub struct CharacterSurface<'a> {
    decoded: &'a DecodedUv<'a>,
    inputs: &'a [TextureInput<'a>],
}

#[derive(Debug, PartialEq, Eq)]
pub enum CharacterSurfaceError {
    GenerationMismatch,
    MeshCountMismatch {
        expected: usize,
        received: usize,
    },
    OrdinalMismatch {
        expected: usize,
        received: usize,
    },
    MissingUv {
        ordinal: usize,
    },
    RendererMismatch {
        ordinal: usize,
    },
    MeshMismatch {
        ordinal: usize,
    },
    ZeroDimension {
        ordinal: usize,
    },
    SizeOverflow {
        ordinal: usize,
    },
    PixelLengthMismatch {
        ordinal: usize,
        expected: usize,
        received: usize,
    },
    TextureBudgetExceeded {
        ordinal: usize,
        bytes: usize,
    },
    NonOpaque {
        ordinal: usize,
        pixel: usize,
        alpha: u8,
    },
    DigestMismatch {
        ordinal: usize,
    },
}

impl fmt::Display for CharacterSurfaceError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GenerationMismatch => out.write_str("surface position generation mismatch"),
            Self::MeshCountMismatch { expected, received } => {
                write!(
                    out,
                    "expected {expected} surface images, received {received}"
                )
            }
            Self::OrdinalMismatch { expected, received } => {
                write!(
                    out,
                    "expected surface ordinal {expected}, received {received}"
                )
            }
            Self::MissingUv { ordinal } => write!(out, "missing decoded UV for skin {ordinal}"),
            Self::RendererMismatch { ordinal } => {
                write!(out, "surface renderer identity mismatch for skin {ordinal}")
            }
            Self::MeshMismatch { ordinal } => {
                write!(out, "surface mesh identity mismatch for skin {ordinal}")
            }
            Self::ZeroDimension { ordinal } => {
                write!(out, "surface image for skin {ordinal} has a zero dimension")
            }
            Self::SizeOverflow { ordinal } => {
                write!(out, "surface image size overflow at skin {ordinal}")
            }
            Self::PixelLengthMismatch {
                ordinal,
                expected,
                received,
            } => write!(
                out,
                "surface skin {ordinal} requires {expected} pixel bytes, received {received}"
            ),
            Self::TextureBudgetExceeded { ordinal, bytes } => write!(
                out,
                "surface image budget exceeded at skin {ordinal}: {bytes} bytes exceeds {MAX_TEXTURE_BYTES}"
            ),
            Self::NonOpaque {
                ordinal,
                pixel,
                alpha,
            } => write!(
                out,
                "non-opaque surface pixel {pixel} at skin {ordinal}, alpha {alpha}"
            ),
            Self::DigestMismatch { ordinal } => {
                write!(out, "surface image SHA-256 mismatch for skin {ordinal}")
            }
        }
    }
}

impl std::error::Error for CharacterSurfaceError {}

impl<'a> CharacterSurface<'a> {
    /// Check every image and cache association before returning a view.
    pub fn validate(
        decoded: &'a DecodedUv<'a>,
        expected_generation: [u8; 32],
        inputs: &'a [TextureInput<'a>],
    ) -> Result<Self, CharacterSurfaceError> {
        validate_metadata(decoded, expected_generation, inputs)?;
        for input in inputs {
            validate_pixels(input)?;
        }
        Ok(Self { decoded, inputs })
    }

    pub fn generation(&self) -> &[u8; 32] {
        self.decoded.generation()
    }

    pub fn skin_count(&self) -> usize {
        self.inputs.len()
    }

    /// Return the original UV and pixel slices, with identities from the cache.
    pub fn skin(&self, ordinal: usize) -> Option<SurfaceSkin<'_>> {
        let input = self.inputs.get(ordinal)?;
        let decoded = self.decoded.skin(ordinal)?;
        Some(SurfaceSkin {
            ordinal,
            renderer: decoded.renderer,
            mesh: decoded.mesh,
            uv: decoded.uv,
            image: input.image,
            sha256: &input.expected_sha256,
        })
    }
}

fn validate_metadata(
    decoded: &DecodedUv<'_>,
    expected_generation: [u8; 32],
    inputs: &[TextureInput<'_>],
) -> Result<(), CharacterSurfaceError> {
    if *decoded.generation() != expected_generation {
        return Err(CharacterSurfaceError::GenerationMismatch);
    }
    if decoded.skin_count() != inputs.len() {
        return Err(CharacterSurfaceError::MeshCountMismatch {
            expected: decoded.skin_count(),
            received: inputs.len(),
        });
    }

    let mut total_bytes = 0_usize;
    for (ordinal, input) in inputs.iter().enumerate() {
        if input.ordinal != ordinal {
            return Err(CharacterSurfaceError::OrdinalMismatch {
                expected: ordinal,
                received: input.ordinal,
            });
        }
        let skin = decoded
            .skin(ordinal)
            .ok_or(CharacterSurfaceError::MissingUv { ordinal })?;
        if input.renderer != skin.renderer {
            return Err(CharacterSurfaceError::RendererMismatch { ordinal });
        }
        if input.mesh != skin.mesh {
            return Err(CharacterSurfaceError::MeshMismatch { ordinal });
        }
        let image = input.image;
        let bytes = checked_image_bytes(image.width, image.height, ordinal)?;
        total_bytes = total_bytes
            .checked_add(bytes)
            .ok_or(CharacterSurfaceError::SizeOverflow { ordinal })?;
        if total_bytes > MAX_TEXTURE_BYTES {
            return Err(CharacterSurfaceError::TextureBudgetExceeded {
                ordinal,
                bytes: total_bytes,
            });
        }
        if image.pixels.len() != bytes {
            return Err(CharacterSurfaceError::PixelLengthMismatch {
                ordinal,
                expected: bytes,
                received: image.pixels.len(),
            });
        }
    }
    Ok(())
}

fn checked_image_bytes(
    width: u32,
    height: u32,
    ordinal: usize,
) -> Result<usize, CharacterSurfaceError> {
    if width == 0 || height == 0 {
        return Err(CharacterSurfaceError::ZeroDimension { ordinal });
    }
    let width =
        usize::try_from(width).map_err(|_| CharacterSurfaceError::SizeOverflow { ordinal })?;
    let height =
        usize::try_from(height).map_err(|_| CharacterSurfaceError::SizeOverflow { ordinal })?;
    width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(RGBA_BYTES))
        .ok_or(CharacterSurfaceError::SizeOverflow { ordinal })
}

fn validate_pixels(input: &TextureInput<'_>) -> Result<(), CharacterSurfaceError> {
    let image = input.image;
    for (pixel, &[_, _, _, alpha]) in image.pixels.as_chunks::<RGBA_BYTES>().0.iter().enumerate() {
        if alpha != u8::MAX {
            return Err(CharacterSurfaceError::NonOpaque {
                ordinal: input.ordinal,
                pixel,
                alpha,
            });
        }
    }

    let mut digest = Sha256::new();
    digest.update(image.width.to_le_bytes());
    digest.update(image.height.to_le_bytes());
    digest.update(image.pixels);
    let actual: [u8; 32] = digest.finalize().into();
    if actual != input.expected_sha256 {
        return Err(CharacterSurfaceError::DigestMismatch {
            ordinal: input.ordinal,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
