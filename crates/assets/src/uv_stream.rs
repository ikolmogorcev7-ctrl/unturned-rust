//! Standalone UV0 stream paired with a validated position cache.
//!
//! The SHA-256 trailer detects corruption. The caller supplies the expected
//! position generation independently and establishes provenance and vertex
//! order. A producer able to rewrite the trailer can change UV values or their
//! order while retaining a valid stream.

use crate::cache::character::PositionOnlyCharacterCache;
use crate::character_uv::{CharacterUvView, SkinUvInput};
use sha2::{Digest, Sha256};
use std::fmt;

const MAGIC: &[u8; 8] = b"UVPAIR01";
const GENERATION_BYTES: usize = 32;
const DIGEST_BYTES: usize = 32;
const HEADER_BYTES: usize = MAGIC.len() + GENERATION_BYTES + 4;
const RECORD_HEADER_BYTES: usize = 8;
const PAIR_BYTES: usize = 8;
const MAX_MESHES: usize = 2;
const MAX_VERTICES: usize = 50_000;
const MAX_TOTAL_VERTICES: usize = 100_000;
const MAX_STREAM_BYTES: usize = HEADER_BYTES
    + MAX_MESHES * RECORD_HEADER_BYTES
    + MAX_TOTAL_VERTICES * PAIR_BYTES
    + DIGEST_BYTES;

#[derive(Debug, PartialEq, Eq)]
pub enum UvStreamError {
    TooLarge {
        bytes: usize,
    },
    Truncated {
        ordinal: Option<usize>,
    },
    BadMagic,
    GenerationMismatch,
    MeshCountMismatch {
        expected: usize,
        received: u32,
    },
    OrdinalMismatch {
        expected: usize,
        received: u32,
    },
    VertexCountMismatch {
        ordinal: usize,
        expected: usize,
        received: usize,
    },
    VertexLimit {
        ordinal: usize,
        count: usize,
    },
    TotalVertexLimit {
        count: usize,
    },
    LengthOverflow {
        ordinal: Option<usize>,
    },
    TrailingBytes,
    DigestMismatch,
    /// The zero-based channel is 0 for U or 1 for V.
    NonFiniteUv {
        ordinal: usize,
        vertex: usize,
        channel: usize,
    },
    AllocationFailed {
        ordinal: Option<usize>,
    },
}

impl fmt::Display for UvStreamError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes } => {
                write!(
                    out,
                    "UV stream length {bytes} exceeds {MAX_STREAM_BYTES} bytes"
                )
            }
            Self::Truncated {
                ordinal: Some(ordinal),
            } => {
                write!(out, "truncated UV record for skin {ordinal}")
            }
            Self::Truncated { ordinal: None } => {
                out.write_str("truncated UV stream header or digest")
            }
            Self::BadMagic => out.write_str("expected UVPAIR01 stream"),
            Self::GenerationMismatch => out.write_str("UV stream position generation mismatch"),
            Self::MeshCountMismatch { expected, received } => {
                write!(out, "expected {expected} UV records, received {received}")
            }
            Self::OrdinalMismatch { expected, received } => {
                write!(
                    out,
                    "expected UV record ordinal {expected}, received {received}"
                )
            }
            Self::VertexCountMismatch {
                ordinal,
                expected,
                received,
            } => write!(
                out,
                "skin {ordinal} needs {expected} UV pairs, received {received}"
            ),
            Self::VertexLimit { ordinal, count } => {
                write!(
                    out,
                    "skin {ordinal} pair count {count} exceeds {MAX_VERTICES}"
                )
            }
            Self::TotalVertexLimit { count } => {
                write!(out, "UV pair count {count} exceeds {MAX_TOTAL_VERTICES}")
            }
            Self::LengthOverflow {
                ordinal: Some(ordinal),
            } => {
                write!(out, "UV length overflow for skin {ordinal}")
            }
            Self::LengthOverflow { ordinal: None } => out.write_str("UV stream length overflow"),
            Self::TrailingBytes => out.write_str("trailing bytes in UV stream payload"),
            Self::DigestMismatch => out.write_str("UV stream SHA-256 mismatch"),
            Self::NonFiniteUv {
                ordinal,
                vertex,
                channel,
            } => write!(
                out,
                "non-finite UV at skin {ordinal}, vertex {vertex}, channel {channel}"
            ),
            Self::AllocationFailed {
                ordinal: Some(ordinal),
            } => {
                write!(out, "unable to reserve UV pairs for skin {ordinal}")
            }
            Self::AllocationFailed { ordinal: None } => {
                out.write_str("unable to reserve UV stream")
            }
        }
    }
}

impl std::error::Error for UvStreamError {}

/// Immutable decoded pairs and a borrow of the cache that supplied their identities.
pub struct DecodedUv<'a> {
    cache: &'a PositionOnlyCharacterCache,
    meshes: [Vec<[f32; 2]>; MAX_MESHES],
}

impl DecodedUv<'_> {
    pub fn generation(&self) -> &[u8; GENERATION_BYTES] {
        self.cache.generation()
    }

    pub fn skin_count(&self) -> usize {
        self.cache.data().skins.len()
    }

    /// The identities are borrowed from the validated cache, not the stream.
    pub fn skin(&self, ordinal: usize) -> Option<SkinUvInput<'_>> {
        let skin = self.cache.data().skins.get(ordinal)?;
        Some(SkinUvInput {
            ordinal,
            renderer: &skin.renderer,
            mesh: &skin.mesh,
            uv: self.meshes.get(ordinal)?.as_slice(),
        })
    }
}

/// Produce the complete canonical stream in memory.
pub fn encode(view: &CharacterUvView<'_>) -> Result<Vec<u8>, UvStreamError> {
    // CharacterUvView admits one or two records with the cache's vertex bounds.
    let count = view.skin_count();
    let bytes = count
        .checked_mul(RECORD_HEADER_BYTES)
        .and_then(|records| records.checked_add(HEADER_BYTES + DIGEST_BYTES))
        .and_then(|overhead| overhead.checked_add(view.logical_uv_bytes()))
        .ok_or(UvStreamError::LengthOverflow { ordinal: None })?;
    check_stream_size(bytes)?;
    let wire_count =
        u32::try_from(count).map_err(|_| UvStreamError::LengthOverflow { ordinal: None })?;
    let mut output = Vec::new();
    output
        .try_reserve_exact(bytes)
        .map_err(|_| UvStreamError::AllocationFailed { ordinal: None })?;
    output.extend_from_slice(MAGIC);
    output.extend_from_slice(view.generation());
    output.extend_from_slice(&wire_count.to_le_bytes());
    for ordinal in 0..count {
        let location = Some(ordinal);
        let pairs = view
            .skin_uv(ordinal)
            .ok_or(UvStreamError::Truncated { ordinal: location })?;
        let wire_ordinal = u32::try_from(ordinal)
            .map_err(|_| UvStreamError::LengthOverflow { ordinal: location })?;
        let wire_vertices = u32::try_from(pairs.len())
            .map_err(|_| UvStreamError::LengthOverflow { ordinal: location })?;
        output.extend_from_slice(&wire_ordinal.to_le_bytes());
        output.extend_from_slice(&wire_vertices.to_le_bytes());
        for &[u, v] in pairs {
            output.extend_from_slice(&u.to_bits().to_le_bytes());
            output.extend_from_slice(&v.to_bits().to_le_bytes());
        }
    }
    let digest = Sha256::digest(&output);
    output.extend_from_slice(&digest);
    Ok(output)
}

/// Check the entire slice before reserving any output pairs.
pub fn decode<'a>(
    input: &[u8],
    cache: &'a PositionOnlyCharacterCache,
    expected_generation: [u8; GENERATION_BYTES],
) -> Result<DecodedUv<'a>, UvStreamError> {
    let records = preflight(input, cache, expected_generation)?;
    let mut meshes: [Vec<[f32; 2]>; MAX_MESHES] = Default::default();
    for (ordinal, (mesh, record)) in meshes.iter_mut().zip(records).enumerate() {
        mesh.try_reserve_exact(record.len())
            .map_err(|_| UvStreamError::AllocationFailed {
                ordinal: Some(ordinal),
            })?;
        mesh.extend(record.iter().map(read_pair));
    }
    Ok(DecodedUv { cache, meshes })
}

fn check_stream_size(bytes: usize) -> Result<(), UvStreamError> {
    if bytes > MAX_STREAM_BYTES {
        return Err(UvStreamError::TooLarge { bytes });
    }
    Ok(())
}

fn pair_bytes(count: usize, ordinal: usize) -> Result<usize, UvStreamError> {
    count
        .checked_mul(PAIR_BYTES)
        .ok_or(UvStreamError::LengthOverflow {
            ordinal: Some(ordinal),
        })
}

fn take<'a, const WIDTH: usize>(
    rest: &mut &'a [u8],
    ordinal: Option<usize>,
) -> Result<&'a [u8; WIDTH], UvStreamError> {
    let (field, tail) = rest
        .split_first_chunk::<WIDTH>()
        .ok_or(UvStreamError::Truncated { ordinal })?;
    *rest = tail;
    Ok(field)
}

fn read_pair(&[u0, u1, u2, u3, v0, v1, v2, v3]: &[u8; PAIR_BYTES]) -> [f32; 2] {
    [
        f32::from_bits(u32::from_le_bytes([u0, u1, u2, u3])),
        f32::from_bits(u32::from_le_bytes([v0, v1, v2, v3])),
    ]
}

fn preflight<'a>(
    input: &'a [u8],
    cache: &PositionOnlyCharacterCache,
    expected_generation: [u8; GENERATION_BYTES],
) -> Result<[&'a [[u8; PAIR_BYTES]]; MAX_MESHES], UvStreamError> {
    check_stream_size(input.len())?;
    let (payload, digest) = input
        .split_last_chunk::<DIGEST_BYTES>()
        .ok_or(UvStreamError::Truncated { ordinal: None })?;
    let mut rest = payload;
    if take(&mut rest, None)? != MAGIC {
        return Err(UvStreamError::BadMagic);
    }
    let generation = take(&mut rest, None)?;
    if generation != &expected_generation || cache.generation() != &expected_generation {
        return Err(UvStreamError::GenerationMismatch);
    }
    let mesh_count = u32::from_le_bytes(*take(&mut rest, None)?);
    let skins = &cache.data().skins;
    if !matches!(mesh_count, 1 | 2) || usize::try_from(mesh_count).ok() != Some(skins.len()) {
        return Err(UvStreamError::MeshCountMismatch {
            expected: skins.len(),
            received: mesh_count,
        });
    }

    let mut records: [&[[u8; PAIR_BYTES]]; MAX_MESHES] = [&[]; MAX_MESHES];
    let mut vertex_total = 0_usize;
    for (ordinal, (record, skin)) in records.iter_mut().zip(skins).enumerate() {
        let location = Some(ordinal);
        let wire_ordinal = u32::from_le_bytes(*take(&mut rest, location)?);
        if usize::try_from(wire_ordinal).ok() != Some(ordinal) {
            return Err(UvStreamError::OrdinalMismatch {
                expected: ordinal,
                received: wire_ordinal,
            });
        }
        let count = usize::try_from(u32::from_le_bytes(*take(&mut rest, location)?))
            .map_err(|_| UvStreamError::LengthOverflow { ordinal: location })?;
        if count > MAX_VERTICES {
            return Err(UvStreamError::VertexLimit { ordinal, count });
        }
        let expected = skin.positions_bits.len();
        if count != expected {
            return Err(UvStreamError::VertexCountMismatch {
                ordinal,
                expected,
                received: count,
            });
        }
        vertex_total = vertex_total
            .checked_add(count)
            .ok_or(UvStreamError::LengthOverflow { ordinal: location })?;
        if vertex_total > MAX_TOTAL_VERTICES {
            return Err(UvStreamError::TotalVertexLimit {
                count: vertex_total,
            });
        }
        let (body, tail) = rest
            .split_at_checked(pair_bytes(count, ordinal)?)
            .ok_or(UvStreamError::Truncated { ordinal: location })?;
        rest = tail;
        let (pairs, _) = body.as_chunks::<PAIR_BYTES>();
        for (vertex, pair) in pairs.iter().map(read_pair).enumerate() {
            for (channel, component) in pair.into_iter().enumerate() {
                if !component.is_finite() {
                    return Err(UvStreamError::NonFiniteUv {
                        ordinal,
                        vertex,
                        channel,
                    });
                }
            }
        }
        *record = pairs;
    }
    if !rest.is_empty() {
        return Err(UvStreamError::TrailingBytes);
    }
    let calculated: [u8; DIGEST_BYTES] = Sha256::digest(payload).into();
    if &calculated != digest {
        return Err(UvStreamError::DigestMismatch);
    }
    Ok(records)
}

#[cfg(test)]
mod tests;
