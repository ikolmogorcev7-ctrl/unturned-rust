//! Producer-side vertex order checks for UVPAIR01.
//!
//! Keep each UV pair with its authored vertex index and position until
//! admission. The caller supplies that association. Changing only a finite
//! UV value while retaining the correct index and position is allowed.

use crate::cache::character::PositionOnlyCharacterCache;
use crate::character_uv::{CharacterUvError, CharacterUvView, SkinUvInput};
use crate::rig_source::ObjectIdentity;
use crate::uv_stream::{self, UvStreamError};
use std::fmt;

/// One vertex in the cache's source coordinate system.
#[derive(Clone, Copy)]
pub struct ProducerVertex {
    pub source_index: usize,
    pub position_bits: [u32; 3],
    pub uv: [f32; 2],
}

/// One caller-owned mesh entry, presented in cache order.
#[derive(Clone, Copy)]
pub struct ProducerMesh<'a> {
    pub ordinal: usize,
    pub renderer: &'a ObjectIdentity,
    pub mesh: &'a ObjectIdentity,
    pub triangle_indices: &'a [u32],
    pub vertices: &'a [ProducerVertex],
}

#[derive(Debug, PartialEq, Eq)]
pub enum UvProducerError {
    GenerationMismatch,
    MeshCountMismatch {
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
    IndexCountMismatch {
        ordinal: usize,
        expected: usize,
        received: usize,
    },
    IndexMismatch {
        ordinal: usize,
        index: usize,
        expected: u32,
        received: u32,
    },
    SourceIndexMismatch {
        ordinal: usize,
        vertex: usize,
        received: usize,
    },
    /// The zero-based axis is X, Y or Z in cache space.
    PositionMismatch {
        ordinal: usize,
        vertex: usize,
        axis: usize,
    },
    /// The zero-based channel is 0 for U or 1 for V.
    NonFiniteUv {
        ordinal: usize,
        vertex: usize,
        channel: usize,
    },
    AllocationFailed {
        ordinal: usize,
    },
    View(CharacterUvError),
    Stream(UvStreamError),
}

impl fmt::Display for UvProducerError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GenerationMismatch => out.write_str("producer position generation mismatch"),
            Self::MeshCountMismatch { expected, received } => {
                write!(
                    out,
                    "expected {expected} producer meshes, received {received}"
                )
            }
            Self::OrdinalMismatch { expected, received } => {
                write!(
                    out,
                    "expected producer mesh ordinal {expected}, received {received}"
                )
            }
            Self::RendererMismatch { ordinal } => {
                write!(
                    out,
                    "producer renderer identity mismatch for mesh {ordinal}"
                )
            }
            Self::MeshMismatch { ordinal } => {
                write!(out, "producer Mesh identity mismatch for mesh {ordinal}")
            }
            Self::VertexCountMismatch {
                ordinal,
                expected,
                received,
            } => write!(
                out,
                "producer mesh {ordinal} needs {expected} vertices, received {received}"
            ),
            Self::IndexCountMismatch {
                ordinal,
                expected,
                received,
            } => write!(
                out,
                "producer mesh {ordinal} needs {expected} indices, received {received}"
            ),
            Self::IndexMismatch {
                ordinal,
                index,
                expected,
                received,
            } => write!(
                out,
                "producer mesh {ordinal} index {index} expected {expected}, received {received}"
            ),
            Self::SourceIndexMismatch {
                ordinal,
                vertex,
                received,
            } => write!(
                out,
                "producer mesh {ordinal} vertex {vertex} declares source index {received}"
            ),
            Self::PositionMismatch {
                ordinal,
                vertex,
                axis,
            } => write!(
                out,
                "position bits differ at producer mesh {ordinal}, vertex {vertex}, axis {axis}"
            ),
            Self::NonFiniteUv {
                ordinal,
                vertex,
                channel,
            } => write!(
                out,
                "non-finite UV at producer mesh {ordinal}, vertex {vertex}, channel {channel}"
            ),
            Self::AllocationFailed { ordinal } => {
                write!(
                    out,
                    "unable to reserve UV pairs for producer mesh {ordinal}"
                )
            }
            Self::View(error) => write!(out, "producer UV view rejected: {error}"),
            Self::Stream(error) => write!(out, "producer UV stream encoding failed: {error}"),
        }
    }
}

impl std::error::Error for UvProducerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::View(error) => Some(error),
            Self::Stream(error) => Some(error),
            _ => None,
        }
    }
}

/// Check the entire input before collecting pairs and encoding UVPAIR01.
pub fn encode(
    cache: &PositionOnlyCharacterCache,
    expected_generation: [u8; 32],
    meshes: &[ProducerMesh<'_>],
) -> Result<Vec<u8>, UvProducerError> {
    preflight(cache, expected_generation, meshes)?;
    // The position cache admits one or two meshes. Keep the descriptors on the stack.
    match meshes {
        [first] => {
            let first_pairs = collect_uv(first)?;
            encode_uv(cache, expected_generation, &[uv_input(first, &first_pairs)])
        }
        [first, second] => {
            let first_pairs = collect_uv(first)?;
            let second_pairs = collect_uv(second)?;
            let inputs = [
                uv_input(first, &first_pairs),
                uv_input(second, &second_pairs),
            ];
            encode_uv(cache, expected_generation, &inputs)
        }
        _ => Err(UvProducerError::MeshCountMismatch {
            expected: cache.data().skins.len(),
            received: meshes.len(),
        }),
    }
}

fn preflight(
    cache: &PositionOnlyCharacterCache,
    expected_generation: [u8; 32],
    meshes: &[ProducerMesh<'_>],
) -> Result<(), UvProducerError> {
    if *cache.generation() != expected_generation {
        return Err(UvProducerError::GenerationMismatch);
    }
    let skins = &cache.data().skins;
    if skins.len() != meshes.len() {
        return Err(UvProducerError::MeshCountMismatch {
            expected: skins.len(),
            received: meshes.len(),
        });
    }
    for (ordinal, (skin, input)) in skins.iter().zip(meshes).enumerate() {
        if input.ordinal != ordinal {
            return Err(UvProducerError::OrdinalMismatch {
                expected: ordinal,
                received: input.ordinal,
            });
        }
        if input.renderer != &skin.renderer {
            return Err(UvProducerError::RendererMismatch { ordinal });
        }
        if input.mesh != &skin.mesh {
            return Err(UvProducerError::MeshMismatch { ordinal });
        }
        if input.vertices.len() != skin.positions_bits.len() {
            return Err(UvProducerError::VertexCountMismatch {
                ordinal,
                expected: skin.positions_bits.len(),
                received: input.vertices.len(),
            });
        }
        if input.triangle_indices.len() != skin.triangle_indices.len() {
            return Err(UvProducerError::IndexCountMismatch {
                ordinal,
                expected: skin.triangle_indices.len(),
                received: input.triangle_indices.len(),
            });
        }
        for (index, (&expected, &received)) in skin
            .triangle_indices
            .iter()
            .zip(input.triangle_indices)
            .enumerate()
        {
            if expected != received {
                return Err(UvProducerError::IndexMismatch {
                    ordinal,
                    index,
                    expected,
                    received,
                });
            }
        }
        for (vertex, (expected_position, received)) in
            skin.positions_bits.iter().zip(input.vertices).enumerate()
        {
            if received.source_index != vertex {
                return Err(UvProducerError::SourceIndexMismatch {
                    ordinal,
                    vertex,
                    received: received.source_index,
                });
            }
            if let Some(axis) = expected_position
                .iter()
                .zip(received.position_bits.iter())
                .position(|(expected, actual)| expected != actual)
            {
                return Err(UvProducerError::PositionMismatch {
                    ordinal,
                    vertex,
                    axis,
                });
            }
            for (channel, component) in received.uv.iter().enumerate() {
                if !component.is_finite() {
                    return Err(UvProducerError::NonFiniteUv {
                        ordinal,
                        vertex,
                        channel,
                    });
                }
            }
        }
    }
    Ok(())
}

fn collect_uv(mesh: &ProducerMesh<'_>) -> Result<Vec<[f32; 2]>, UvProducerError> {
    let mut uv = Vec::new();
    uv.try_reserve_exact(mesh.vertices.len())
        .map_err(|_| UvProducerError::AllocationFailed {
            ordinal: mesh.ordinal,
        })?;
    uv.extend(mesh.vertices.iter().map(|vertex| vertex.uv));
    Ok(uv)
}

fn uv_input<'a>(mesh: &ProducerMesh<'a>, uv: &'a [[f32; 2]]) -> SkinUvInput<'a> {
    SkinUvInput {
        ordinal: mesh.ordinal,
        renderer: mesh.renderer,
        mesh: mesh.mesh,
        uv,
    }
}

fn encode_uv(
    cache: &PositionOnlyCharacterCache,
    expected_generation: [u8; 32],
    inputs: &[SkinUvInput<'_>],
) -> Result<Vec<u8>, UvProducerError> {
    let view = CharacterUvView::validate(cache, expected_generation, inputs)
        .map_err(UvProducerError::View)?;
    uv_stream::encode(&view).map_err(UvProducerError::Stream)
}

#[cfg(test)]
mod tests;
