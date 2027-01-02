//! Resolve authored animation targets to stable position-cache node ordinals.
//!
//! Each target declares the exact Transform, its owner and both identities
//! of the direct parent. Binding compares those declarations against the
//! supplied cache generation and returns indices in track order.

use crate::cache::character::{NodeInput, PositionOnlyCharacterCache};
use crate::rig_source::ObjectIdentity;
use std::fmt;

// NATIVE_JOINT_CLIP_V1 caps the tracks and uses a u8 cache node index.
const MAX_TRACKS: usize = 64;
const NODE_SLOTS: usize = u8::MAX as usize + 1;

/// The six scalar channels of NATIVE_JOINT_CLIP_V1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackChannel {
    Rx,
    Ry,
    Rz,
    Tx,
    Ty,
    Tz,
}

#[derive(Clone, Copy)]
pub struct NodeIdentity<'a> {
    pub transform: &'a ObjectIdentity,
    pub owner: &'a ObjectIdentity,
}

impl NodeIdentity<'_> {
    fn matches(self, node: &NodeInput) -> bool {
        self.transform == &node.transform && self.owner == &node.owner
    }
}

#[derive(Clone, Copy)]
pub struct TrackTarget<'a> {
    pub node: NodeIdentity<'a>,
    pub parent: Option<NodeIdentity<'a>>,
    pub channel: TrackChannel,
}

/// Stable node indices for one cache generation, in the caller's track order.
#[derive(Debug)]
pub struct BoundTargets<'a> {
    generation: &'a [u8; 32],
    nodes: [u8; MAX_TRACKS],
    count: usize,
}

impl BoundTargets<'_> {
    pub fn generation(&self) -> &[u8; 32] {
        self.generation
    }

    pub fn nodes(&self) -> &[u8] {
        &self.nodes[..self.count]
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum TargetError {
    GenerationMismatch,
    TrackCount {
        received: usize,
    },
    TransformNotFound {
        track: usize,
    },
    OwnerMismatch {
        track: usize,
    },
    RootTarget {
        track: usize,
    },
    ParentMismatch {
        track: usize,
    },
    DuplicateChannel {
        track: usize,
        node: u8,
        channel: TrackChannel,
    },
    NodeIndexOutOfRange {
        track: usize,
        node: usize,
    },
}

impl fmt::Display for TargetError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GenerationMismatch => out.write_str("animation target cache generation mismatch"),
            Self::TrackCount { received } => {
                write!(
                    out,
                    "expected 1..={MAX_TRACKS} animation targets, received {received}"
                )
            }
            Self::TransformNotFound { track } => {
                write!(
                    out,
                    "track {track} Transform identity is absent from the cache"
                )
            }
            Self::OwnerMismatch { track } => {
                write!(
                    out,
                    "track {track} owner does not match the cached Transform"
                )
            }
            Self::RootTarget { track } => {
                write!(out, "track {track} targets a root reserved for placement")
            }
            Self::ParentMismatch { track } => {
                write!(
                    out,
                    "track {track} parent identity does not match the cached hierarchy"
                )
            }
            Self::DuplicateChannel {
                track,
                node,
                channel,
            } => {
                write!(
                    out,
                    "track {track} repeats channel {channel:?} for cache node {node}"
                )
            }
            Self::NodeIndexOutOfRange { track, node } => {
                write!(
                    out,
                    "track {track} cache node {node} does not fit the clip index"
                )
            }
        }
    }
}

impl std::error::Error for TargetError {}

/// Resolve all inputs or report the first failing track. The cache constructor
/// enforces unique Transform and owner identities and valid parent links.
pub fn bind<'a>(
    cache: &'a PositionOnlyCharacterCache,
    expected_generation: [u8; 32],
    tracks: &[TrackTarget<'_>],
) -> Result<BoundTargets<'a>, TargetError> {
    let generation = cache.generation();
    if *generation != expected_generation {
        return Err(TargetError::GenerationMismatch);
    }
    if !(1..=MAX_TRACKS).contains(&tracks.len()) {
        return Err(TargetError::TrackCount {
            received: tracks.len(),
        });
    }

    let nodes = &cache.data().nodes;
    let mut resolved = [0; MAX_TRACKS];
    let mut seen_channels = [0_u8; NODE_SLOTS];
    for (track, target) in tracks.iter().enumerate() {
        let index = nodes
            .iter()
            .position(|node| &node.transform == target.node.transform)
            .ok_or(TargetError::TransformNotFound { track })?;
        let node = &nodes[index];
        if &node.owner != target.node.owner {
            return Err(TargetError::OwnerMismatch { track });
        }
        let parent = node.parent.ok_or(TargetError::RootTarget { track })?;
        let matching_parent = target.parent.is_some_and(|identity| {
            nodes
                .get(parent as usize)
                .is_some_and(|node| identity.matches(node))
        });
        if !matching_parent {
            return Err(TargetError::ParentMismatch { track });
        }

        let index = u8::try_from(index)
            .map_err(|_| TargetError::NodeIndexOutOfRange { track, node: index })?;
        let mask = 1_u8 << target.channel as u8;
        let seen = &mut seen_channels[usize::from(index)];
        if *seen & mask != 0 {
            return Err(TargetError::DuplicateChannel {
                track,
                node: index,
                channel: target.channel,
            });
        }
        *seen |= mask;
        resolved[track] = index;
    }

    Ok(BoundTargets {
        generation,
        nodes: resolved,
        count: tracks.len(),
    })
}

#[cfg(test)]
mod tests;
