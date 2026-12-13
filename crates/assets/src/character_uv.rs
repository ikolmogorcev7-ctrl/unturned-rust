//! Borrowed texture coordinates for a checked position-only cache.
//!
//! The caller declares the expected generation, each mesh's ordinal and object
//! identities, and the order of its UV pairs. Admission checks generation,
//! identities, counts and finiteness. Pair i must come from the provider's
//! vertex i. This module cannot establish that order from UV values, authenticate
//! their source or bind the UV bytes to the position cache's digest.

use crate::cache::character::PositionOnlyCharacterCache;
use crate::rig_source::ObjectIdentity;
use std::fmt;
use std::mem::size_of;

/// Caller-supplied UV in the same vertex order as one skin in the cache.
pub struct SkinUvInput<'a> {
    pub ordinal: usize,
    pub renderer: &'a ObjectIdentity,
    pub mesh: &'a ObjectIdentity,
    pub uv: &'a [[f32; 2]],
}

/// Immutable view tied to both the checked cache and the caller's UV.
pub struct CharacterUvView<'a> {
    generation: &'a [u8; 32],
    skins: &'a [SkinUvInput<'a>],
    logical_uv_bytes: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CharacterUvError {
    GenerationMismatch,
    SkinCountMismatch {
        expected: usize,
        received: usize,
    },
    OrdinalMismatch {
        expected: usize,
        received: usize,
    },
    RendererMismatch {
        ordinal: usize,
    },
    MeshMismatch {
        ordinal: usize,
    },
    VertexCountMismatch {
        ordinal: usize,
        expected: usize,
        received: usize,
    },
    /// The zero-based channel is 0 for U or 1 for V.
    NonFiniteUv {
        ordinal: usize,
        vertex: usize,
        channel: usize,
    },
    ByteCountOverflow,
}

impl fmt::Display for CharacterUvError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GenerationMismatch => out.write_str("UV cache generation mismatch"),
            Self::SkinCountMismatch { expected, received } => {
                write!(out, "expected UV for {expected} skins, received {received}")
            }
            Self::OrdinalMismatch { expected, received } => {
                write!(
                    out,
                    "expected UV skin ordinal {expected}, received {received}"
                )
            }
            Self::RendererMismatch { ordinal } => {
                write!(out, "UV renderer identity mismatch for skin {ordinal}")
            }
            Self::MeshMismatch { ordinal } => {
                write!(out, "UV mesh identity mismatch for skin {ordinal}")
            }
            Self::VertexCountMismatch {
                ordinal,
                expected,
                received,
            } => write!(
                out,
                "skin {ordinal} needs {expected} UV pairs, received {received}"
            ),
            Self::NonFiniteUv {
                ordinal,
                vertex,
                channel,
            } => write!(
                out,
                "non-finite UV at skin {ordinal}, vertex {vertex}, channel {channel}"
            ),
            Self::ByteCountOverflow => out.write_str("UV byte count overflow"),
        }
    }
}

impl std::error::Error for CharacterUvError {}

impl<'a> CharacterUvView<'a> {
    /// Validate every skin in cache order before creating the view.
    pub fn validate(
        cache: &'a PositionOnlyCharacterCache,
        expected_generation: [u8; 32],
        inputs: &'a [SkinUvInput<'a>],
    ) -> Result<Self, CharacterUvError> {
        let generation = cache.generation();
        if *generation != expected_generation {
            return Err(CharacterUvError::GenerationMismatch);
        }
        let cached_skins = &cache.data().skins;
        if cached_skins.len() != inputs.len() {
            return Err(CharacterUvError::SkinCountMismatch {
                expected: cached_skins.len(),
                received: inputs.len(),
            });
        }

        let mut logical_uv_bytes = 0_usize;
        for (ordinal, (skin, input)) in cached_skins.iter().zip(inputs).enumerate() {
            if input.ordinal != ordinal {
                return Err(CharacterUvError::OrdinalMismatch {
                    expected: ordinal,
                    received: input.ordinal,
                });
            }
            if input.renderer != &skin.renderer {
                return Err(CharacterUvError::RendererMismatch { ordinal });
            }
            if input.mesh != &skin.mesh {
                return Err(CharacterUvError::MeshMismatch { ordinal });
            }
            if input.uv.len() != skin.positions_bits.len() {
                return Err(CharacterUvError::VertexCountMismatch {
                    ordinal,
                    expected: skin.positions_bits.len(),
                    received: input.uv.len(),
                });
            }
            let skin_bytes = input
                .uv
                .len()
                .checked_mul(size_of::<[f32; 2]>())
                .ok_or(CharacterUvError::ByteCountOverflow)?;
            logical_uv_bytes = logical_uv_bytes
                .checked_add(skin_bytes)
                .ok_or(CharacterUvError::ByteCountOverflow)?;
            for (vertex, pair) in input.uv.iter().enumerate() {
                for (channel, value) in pair.iter().enumerate() {
                    if !value.is_finite() {
                        return Err(CharacterUvError::NonFiniteUv {
                            ordinal,
                            vertex,
                            channel,
                        });
                    }
                }
            }
        }

        Ok(Self {
            generation,
            skins: inputs,
            logical_uv_bytes,
        })
    }

    /// The generation read from the cache and matched against the caller's key.
    pub fn generation(&self) -> &[u8; 32] {
        self.generation
    }

    pub fn skin_count(&self) -> usize {
        self.skins.len()
    }

    /// Return the original UV slice for an existing cache ordinal.
    pub fn skin_uv(&self, ordinal: usize) -> Option<&'a [[f32; 2]]> {
        self.skins.get(ordinal).map(|input| input.uv)
    }

    /// Total bytes of the admitted pairs, counted per skin.
    pub fn logical_uv_bytes(&self) -> usize {
        self.logical_uv_bytes
    }
}

#[cfg(test)]
mod tests;
