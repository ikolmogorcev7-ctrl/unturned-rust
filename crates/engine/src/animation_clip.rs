//! Native scalar and quaternion curves resolved once to a particular skeleton. No file I/O.
//! Sampling uses fixed simulation ticks and never mutates a rig or skin.
mod rotation;
use crate::{
    animation_curve::{CurveError, ScalarHermiteCurve},
    rig::{Affine, RigError, Skeleton},
};
use glam::Quat;
pub use rotation::{RotationKey, RotationTrack};
use serde::{Deserialize, Serialize};
use std::{fmt, sync::Arc};

pub const MAX_TRACKS: usize = 64;
pub const MAX_KEYS: usize = 2048;
pub const MAX_DURATION: u32 = 60_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Playback {
    Once,
    Loop,
}

/// Rotation deltas in native degrees, translation deltas in the parent's basis.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Rx,
    Ry,
    Rz,
    Tx,
    Ty,
    Tz,
}

#[derive(Debug)]
pub struct Track {
    pub node: usize,
    pub channel: Channel,
    pub curve: ScalarHermiteCurve,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ClipError {
    Duration,
    TrackCount,
    KeyBudget,
    Node(usize),
    Duplicate { node: usize, channel: Channel },
    KeyRange { track: usize },
    OpenLoop { track: usize },
    RotationKeys(usize),
    RotationConflict(usize),
    OpenRotation(usize),
    DegenerateRotation(usize),
    DifferentSkeleton,
    Fraction,
    Curve(CurveError),
    SampleRange { node: usize, channel: Channel },
    Allocation,
}

impl fmt::Display for ClipError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "Native clip error: {self:?}")
    }
}
impl std::error::Error for ClipError {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct JointDelta {
    values: [f32; 6],
    xyzw: Option<[f32; 4]>,
}

impl JointDelta {
    pub fn value(self, channel: Channel) -> f32 {
        self.values[channel as usize]
    }

    /// Only present for a native XYZW channel. Scalar rotations still use
    /// value(Rx/Ry/Rz), with no implicit conversion between representations.
    pub fn xyzw(self) -> Option<[f32; 4]> {
        self.xyzw
    }

    fn has_rotation(self) -> bool {
        self.xyzw.is_some_and(|q| q[..3] != [0.; 3]) || self.values[..3] != [0.; 3]
    }

    /// The caller supplies the same native rest TRS with and without its scale.
    /// Keep the original matrix bits at rest, including signed zeros.
    pub fn local(
        self,
        rest: Affine,
        unscaled: Affine,
        scale: [f32; 3],
    ) -> Result<Affine, RigError> {
        if self == Self::default() {
            return Ok(rest);
        }
        let [_, _, _, tx, ty, tz] = self.values;
        let local = if !self.has_rotation() {
            rest
        } else {
            // Column vectors: local X, then Y, then Z, before the rest rotation.
            let rotation = self.rotation();
            unscaled.compose(Affine::from_trs([0.; 3], rotation.to_array(), scale)?)?
        };
        Self::translate(local, [tx, ty, tz])
    }

    fn rotation(self) -> Quat {
        if let Some(q) = self.xyzw {
            return Quat::from_array(q);
        }
        let [x, y, z, ..] = self.values;
        Quat::from_rotation_z(z.to_radians())
            * Quat::from_rotation_y(y.to_radians())
            * Quat::from_rotation_x(x.to_radians())
    }

    /// Interpolate offsets in parent space and rotate along the shortest arc.
    /// Always apply signed rest scale last. Mixing full matrices can collapse
    /// the axes of a joint halfway through a half turn.
    pub fn blend_local(
        self,
        other: Self,
        weight: f32,
        rest: Affine,
        unscaled: Affine,
        scale: [f32; 3],
    ) -> Result<Affine, RigError> {
        if !(0.0..=1.0).contains(&weight) {
            return Err(RigError::Invalid("clip blend weight"));
        }
        if weight == 0. || self == other {
            return self.local(rest, unscaled, scale);
        }
        if weight == 1. {
            return other.local(rest, unscaled, scale);
        }
        let offset = std::array::from_fn(|i| {
            let (a, b) = (self.values[i + 3], other.values[i + 3]);
            a + (b - a) * weight
        });
        let local = if !self.has_rotation() && !other.has_rotation() {
            rest
        } else {
            let rotation = self
                .rotation()
                .normalize()
                .slerp(other.rotation().normalize(), weight)
                .normalize();
            unscaled.compose(Affine::from_trs([0.; 3], rotation.to_array(), scale)?)?
        };
        Self::translate(local, offset)
    }

    fn translate(local: Affine, [tx, ty, tz]: [f32; 3]) -> Result<Affine, RigError> {
        if [tx, ty, tz] == [0.; 3] {
            return Ok(local);
        }
        let mut cols = local.to_cols();
        for (component, offset) in cols[12..15].iter_mut().zip([tx, ty, tz]) {
            if offset != 0. {
                *component += offset;
            }
        }
        Affine::from_cols(cols)
    }
}

#[derive(Debug)]
pub struct BoundClip {
    skeleton: Arc<Skeleton>,
    duration_ticks: u32,
    playback: Playback,
    tracks: Vec<Track>,
    rotations: Vec<RotationTrack>,
    nodes: Vec<usize>,
    // Scalar slots followed by rotation slots. No graph lookup per sample.
    slots: [u8; MAX_TRACKS],
    joints: Vec<JointDelta>,
}

#[derive(Debug)]
pub struct Sample<'a> {
    pub time_ticks: f32,
    /// In the same order as BoundClip::nodes.
    pub joints: &'a [JointDelta],
}

impl BoundClip {
    /// Each target is unique. All curves cover [0, duration] in simulation ticks.
    /// Key times within a curve must already be in strictly increasing order.
    pub fn bind(
        skeleton: Arc<Skeleton>,
        duration_ticks: u32,
        playback: Playback,
        tracks: Vec<Track>,
    ) -> Result<Self, ClipError> {
        Self::bind_with_rotations(skeleton, duration_ticks, playback, tracks, Vec::new())
    }

    /// Each rotation counts once against both the track and key budgets.
    pub fn bind_with_rotations(
        skeleton: Arc<Skeleton>,
        duration_ticks: u32,
        playback: Playback,
        mut tracks: Vec<Track>,
        mut rotations: Vec<RotationTrack>,
    ) -> Result<Self, ClipError> {
        if !(1..=MAX_DURATION).contains(&duration_ticks) {
            return Err(ClipError::Duration);
        }
        if !(1..=MAX_TRACKS).contains(&(tracks.len() + rotations.len()))
            || tracks.capacity() > MAX_TRACKS
            || rotations.capacity() > MAX_TRACKS
        {
            return Err(ClipError::TrackCount);
        }
        let mut total = 0;
        for (track, input) in tracks.iter().enumerate() {
            if input.node >= skeleton.node_count() {
                return Err(ClipError::Node(input.node));
            }
            let keys = input.curve.keys();
            total += keys.len();
            if total > MAX_KEYS {
                return Err(ClipError::KeyBudget);
            }
            if keys.len() < 2
                || keys[0].time != 0.
                || keys[keys.len() - 1].time != duration_ticks as f32
            {
                return Err(ClipError::KeyRange { track });
            }
            if playback == Playback::Loop && keys[0].value != keys[keys.len() - 1].value {
                return Err(ClipError::OpenLoop { track });
            }
        }
        tracks.sort_unstable_by_key(|t| (t.node, t.channel));
        for pair in tracks.windows(2) {
            if pair[0].node == pair[1].node && pair[0].channel == pair[1].channel {
                return Err(ClipError::Duplicate {
                    node: pair[1].node,
                    channel: pair[1].channel,
                });
            }
        }
        rotations.sort_unstable_by_key(|r| r.node);
        for (i, rotation) in rotations.iter().enumerate() {
            if rotation.node >= skeleton.node_count() {
                return Err(ClipError::Node(rotation.node));
            }
            if (i > 0 && rotation.node == rotations[i - 1].node)
                || tracks.iter().any(|t| {
                    t.node == rotation.node
                        && matches!(t.channel, Channel::Rx | Channel::Ry | Channel::Rz)
                })
            {
                return Err(ClipError::RotationConflict(rotation.node));
            }
            rotation.validate(duration_ticks, playback)?;
            // The caller supplies owned buffers. Account for retained spare
            // capacity too, even for short tracks from non-JSON producers.
            total += rotation.keys.capacity();
            if total > MAX_KEYS {
                return Err(ClipError::KeyBudget);
            }
        }
        let mut nodes = Vec::new();
        nodes
            .try_reserve_exact(tracks.len() + rotations.len())
            .map_err(|_| ClipError::Allocation)?;
        if nodes.capacity() > MAX_TRACKS {
            return Err(ClipError::Allocation);
        }
        let ordered = tracks
            .iter()
            .map(|t| t.node)
            .chain(rotations.iter().map(|r| r.node));
        nodes.extend(ordered.clone());
        nodes.sort_unstable();
        nodes.dedup();
        let count = nodes.len();
        let mut slots = [0; MAX_TRACKS];
        for (slot, node) in slots.iter_mut().zip(ordered) {
            *slot = nodes.partition_point(|&n| n < node) as u8;
        }
        let mut joints = Vec::new();
        joints
            .try_reserve_exact(count)
            .map_err(|_| ClipError::Allocation)?;
        if joints.capacity() > MAX_TRACKS {
            return Err(ClipError::Allocation);
        }
        joints.resize(count, JointDelta::default());
        Ok(Self {
            skeleton,
            duration_ticks,
            playback,
            tracks,
            rotations,
            nodes,
            slots,
            joints,
        })
    }

    pub fn nodes(&self) -> impl Iterator<Item = usize> + '_ {
        self.nodes.iter().copied()
    }

    pub fn rotations(&self) -> impl Iterator<Item = (usize, &RotationTrack)> {
        self.rotations
            .iter()
            .enumerate()
            .map(|(i, r)| (usize::from(self.slots[self.tracks.len() + i]), r))
    }

    /// The slot associates this channel with a joint in the sampled output.
    pub fn bindings(&self) -> impl Iterator<Item = (usize, &Track)> {
        self.tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (usize::from(self.slots[i]), t))
    }

    pub fn joint_count(&self) -> usize {
        self.joints.len()
    }

    pub fn duration_ticks(&self) -> u32 {
        self.duration_ticks
    }

    pub fn playback(&self) -> Playback {
        self.playback
    }

    /// Metadata and joint scratch retained by this binding, excluding keys,
    /// the skeleton, inline fields and allocator overhead.
    pub fn buffer_bytes(&self) -> usize {
        self.joints.capacity() * std::mem::size_of::<JointDelta>()
            + self.tracks.capacity() * std::mem::size_of::<Track>()
            + self.rotations.capacity() * std::mem::size_of::<RotationTrack>()
            + self.nodes.capacity() * std::mem::size_of::<usize>()
    }

    /// The scratch values are borrowed only after every channel succeeds.
    /// Every bound component is overwritten on every attempt. Unbound components
    /// start at zero and are never touched.
    pub fn sample(
        &mut self,
        skeleton: &Arc<Skeleton>,
        ticks: u64,
        alpha: f32,
    ) -> Result<Sample<'_>, ClipError> {
        if !Arc::ptr_eq(&self.skeleton, skeleton) {
            return Err(ClipError::DifferentSkeleton);
        }
        if !(0.0..=1.0).contains(&alpha) {
            return Err(ClipError::Fraction);
        }
        let duration = u64::from(self.duration_ticks);
        let time_ticks = if ticks == 0 {
            0.
        } else {
            let previous = ticks - 1;
            match self.playback {
                Playback::Once if previous >= duration => self.duration_ticks as f32,
                Playback::Once => (previous as f64 + f64::from(alpha)) as f32,
                Playback::Loop => {
                    let whole = previous % duration;
                    if whole + 1 == duration && alpha == 1. {
                        0.
                    } else {
                        // Only the exact seam wraps. A fractional final step
                        // can round to duration in f32, especially on long clips.
                        let phase = (whole as f64 + f64::from(alpha)) as f32;
                        let end = self.duration_ticks as f32;
                        if phase == end {
                            f32::from_bits(end.to_bits() - 1)
                        } else {
                            phase
                        }
                    }
                }
            }
        };
        for (i, t) in self.tracks.iter().enumerate() {
            let value = t.curve.sample(time_ticks).map_err(ClipError::Curve)?;
            if value.abs() > 1_000_000. {
                return Err(ClipError::SampleRange {
                    node: t.node,
                    channel: t.channel,
                });
            }
            self.joints[usize::from(self.slots[i])].values[t.channel as usize] = value;
        }
        for (i, rotation) in self.rotations.iter().enumerate() {
            let slot = usize::from(self.slots[self.tracks.len() + i]);
            self.joints[slot].xyzw = Some(rotation.sample(time_ticks)?);
        }
        Ok(Sample {
            time_ticks,
            joints: &self.joints,
        })
    }
}

#[cfg(test)]
mod tests;
