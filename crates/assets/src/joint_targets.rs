//! Resolve whole rotation, translation and scale groups against a position cache.
//!
//! The scalar target checker is reused for identity, parent and generation
//! admission. Its channel values serve only as distinct duplicate markers here.

use crate::animation_targets::{
    self, BoundTargets, NodeIdentity, TargetError, TrackChannel, TrackTarget,
};
use crate::cache::character::{NodeInput, PositionOnlyCharacterCache};
use std::fmt;

// CONTENT-025 shares the accepted animation target limit.
const MAX_GROUPS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JointGroupKind {
    RotationXyzw,
    TranslationXyz,
    ScaleXyz,
}

#[derive(Clone, Copy)]
pub struct JointGroup<'a> {
    pub node: NodeIdentity<'a>,
    pub parent: Option<NodeIdentity<'a>>,
    pub kind: JointGroupKind,
}

impl<'a> JointGroup<'a> {
    fn marked_target(self) -> TrackTarget<'a> {
        // Injective markers for (node, group kind). They are never exposed
        // as curve channels or interpreted as individual X, Y or Z values.
        let channel = match self.kind {
            JointGroupKind::RotationXyzw => TrackChannel::Rx,
            JointGroupKind::TranslationXyz => TrackChannel::Ry,
            JointGroupKind::ScaleXyz => TrackChannel::Rz,
        };
        TrackTarget {
            node: self.node,
            parent: self.parent,
            channel,
        }
    }
}

/// One resolved group, with the original local TRS bits borrowed from the cache.
pub struct BoundJoint<'a> {
    pub node: u8,
    /// Read translation_bits, rotation_bits and scale_bits in cache source space.
    pub local: &'a NodeInput,
}

pub struct BoundJointTargets<'a> {
    cache: &'a PositionOnlyCharacterCache,
    targets: BoundTargets<'a>,
}

impl<'a> BoundJointTargets<'a> {
    pub fn group_count(&self) -> usize {
        self.targets.nodes().len()
    }

    pub fn generation(&self) -> &[u8; 32] {
        self.targets.generation()
    }

    /// Access one group in the original input order.
    pub fn get(&self, group: usize) -> Option<BoundJoint<'a>> {
        let &node = self.targets.nodes().get(group)?;
        let local = self.cache.data().nodes.get(usize::from(node))?;
        Some(BoundJoint { node, local })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum JointTargetError {
    GroupCount {
        received: usize,
    },
    DuplicateGroup {
        group: usize,
        node: u8,
        kind: JointGroupKind,
    },
    Target(TargetError),
}

impl fmt::Display for JointTargetError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GroupCount { received } => {
                write!(
                    out,
                    "expected 1..={MAX_GROUPS} joint groups, received {received}"
                )
            }
            Self::DuplicateGroup { group, node, kind } => {
                write!(out, "group {group} repeats {kind:?} for cache node {node}")
            }
            Self::Target(error) => write!(out, "joint group target rejected: {error}"),
        }
    }
}

impl std::error::Error for JointTargetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Target(error) => Some(error),
            _ => None,
        }
    }
}

/// Validate the complete batch and retain only cache node ordinals.
pub fn bind<'a>(
    cache: &'a PositionOnlyCharacterCache,
    expected_generation: [u8; 32],
    groups: &[JointGroup<'_>],
) -> Result<BoundJointTargets<'a>, JointTargetError> {
    if !(1..=MAX_GROUPS).contains(&groups.len()) {
        return Err(JointTargetError::GroupCount {
            received: groups.len(),
        });
    }

    let mut marked = [groups[0].marked_target(); MAX_GROUPS];
    for (target, group) in marked.iter_mut().zip(groups).skip(1) {
        *target = group.marked_target();
    }
    let targets = animation_targets::bind(cache, expected_generation, &marked[..groups.len()])
        .map_err(|error| match error {
            TargetError::DuplicateChannel { track, node, .. } => JointTargetError::DuplicateGroup {
                group: track,
                node,
                kind: groups[track].kind,
            },
            other => JointTargetError::Target(other),
        })?;

    Ok(BoundJointTargets { cache, targets })
}

#[cfg(test)]
mod tests;
