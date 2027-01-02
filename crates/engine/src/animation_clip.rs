//! Native scalar, XYZ and quaternion curves resolved once to a particular skeleton. No file I/O.
//! Sampling uses fixed simulation ticks and never mutates a rig or skin.
mod delta;
mod rotation;
mod vector;
use crate::{
    animation_curve::{CurveError, ScalarHermiteCurve},
    rig::Skeleton,
};
pub use delta::JointDelta;
pub use rotation::{RotationKey, RotationTrack};
use serde::{Deserialize, Serialize};
use std::{fmt, sync::Arc};
pub use vector::{AttachmentScale, VectorKey, VectorKind, VectorTrack};

pub const MAX_TRACKS: usize = 64;
pub const MAX_KEYS: usize = 2048;
// A single long hand action has 8,040 authored TRS keys. Only explicit
// packed one-shots may use this budget. Ordinary clips keep their old cap.
pub const MAX_ACTION_KEYS: usize = 8192;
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
    VectorKeys(usize, VectorKind),
    OpenVector(usize, VectorKind),
    VectorConflict(usize, VectorKind),
    VectorRange(usize, VectorKind),
    DifferentSkeleton,
    JointCount,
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

// The same cubic basis is used for grouped XYZ and XYZW tracks.
// Slopes are per tick, so their weights include the interval duration.
fn hermite_basis(a: f32, b: f32, time: f32) -> [f64; 4] {
    let dt = f64::from(b) - f64::from(a);
    let u = (f64::from(time) - f64::from(a)) / dt;
    let v = 1. - u;
    [
        (1. + 2. * u) * v * v,
        dt * u * v * v,
        (1. + 2. * v) * u * u,
        -dt * u * u * v,
    ]
}

#[derive(Debug)]
pub struct BoundClip {
    skeleton: Arc<Skeleton>,
    data: Channels,
    joints: Vec<JointDelta>,
}

// No per-character cursor or scratch. Sharing a binding never shares a pose.
#[derive(Debug)]
struct Channels {
    duration_ticks: u32,
    playback: Playback,
    tracks: Vec<Track>,
    rotations: Vec<RotationTrack>,
    vectors: Vec<VectorTrack>,
    nodes: Vec<usize>,
    // Slot order matches scalars, rotations, then vectors. No graph lookup per sample.
    slots: [u8; MAX_TRACKS],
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
        tracks: Vec<Track>,
        rotations: Vec<RotationTrack>,
    ) -> Result<Self, ClipError> {
        Self::bind_trs(
            skeleton,
            duration_ticks,
            playback,
            tracks,
            rotations,
            Vec::new(),
        )
    }

    /// Bind all translation, rotation and scale channels as a single transaction.
    pub fn bind_trs(
        skeleton: Arc<Skeleton>,
        duration_ticks: u32,
        playback: Playback,
        tracks: Vec<Track>,
        rotations: Vec<RotationTrack>,
        vectors: Vec<VectorTrack>,
    ) -> Result<Self, ClipError> {
        Self::bind_limited::<MAX_KEYS>(
            skeleton,
            duration_ticks,
            playback,
            tracks,
            rotations,
            vectors,
        )
    }

    /// Dense, non-looping authored actions carry grouped TRS keys only.
    pub fn bind_action(
        skeleton: Arc<Skeleton>,
        duration_ticks: u32,
        rotations: Vec<RotationTrack>,
        vectors: Vec<VectorTrack>,
    ) -> Result<Self, ClipError> {
        Self::bind_limited::<MAX_ACTION_KEYS>(
            skeleton,
            duration_ticks,
            Playback::Once,
            Vec::new(),
            rotations,
            vectors,
        )
    }

    fn bind_limited<const LIMIT: usize>(
        skeleton: Arc<Skeleton>,
        duration_ticks: u32,
        playback: Playback,
        mut tracks: Vec<Track>,
        mut rotations: Vec<RotationTrack>,
        mut vectors: Vec<VectorTrack>,
    ) -> Result<Self, ClipError> {
        if !(1..=MAX_DURATION).contains(&duration_ticks) {
            return Err(ClipError::Duration);
        }
        let track_count = tracks.len() + rotations.len() + vectors.len();
        if !(1..=MAX_TRACKS).contains(&track_count)
            || tracks.capacity() > MAX_TRACKS
            || rotations.capacity() > MAX_TRACKS
            || vectors.capacity() > MAX_TRACKS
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
            if total > LIMIT {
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
            if total > LIMIT {
                return Err(ClipError::KeyBudget);
            }
        }
        vectors.sort_unstable_by_key(|t| (t.node, t.kind));
        for (i, vector) in vectors.iter().enumerate() {
            if vector.node >= skeleton.node_count() {
                return Err(ClipError::Node(vector.node));
            }
            if vector.conflicts(&tracks, vectors[..i].last()) {
                return Err(ClipError::VectorConflict(vector.node, vector.kind));
            }
            vector.validate(duration_ticks, playback)?;
            total += vector.keys.capacity();
            if total > LIMIT {
                return Err(ClipError::KeyBudget);
            }
        }
        let mut nodes = Vec::new();
        nodes
            .try_reserve_exact(track_count)
            .map_err(|_| ClipError::Allocation)?;
        if nodes.capacity() > MAX_TRACKS {
            return Err(ClipError::Allocation);
        }
        let ordered = tracks
            .iter()
            .map(|t| t.node)
            .chain(rotations.iter().map(|r| r.node))
            .chain(vectors.iter().map(|v| v.node));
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
            data: Channels {
                duration_ticks,
                playback,
                tracks,
                rotations,
                vectors,
                nodes,
                slots,
            },
            joints,
        })
    }

    pub fn nodes(&self) -> impl Iterator<Item = usize> + '_ {
        self.data.nodes.iter().copied()
    }

    pub fn vectors(&self) -> impl Iterator<Item = (usize, &VectorTrack)> {
        let start = self.data.tracks.len() + self.data.rotations.len();
        self.data
            .vectors
            .iter()
            .enumerate()
            .map(move |(i, v)| (usize::from(self.data.slots[start + i]), v))
    }

    pub fn rotations(&self) -> impl Iterator<Item = (usize, &RotationTrack)> {
        self.data
            .rotations
            .iter()
            .enumerate()
            .map(|(i, r)| (usize::from(self.data.slots[self.data.tracks.len() + i]), r))
    }

    /// The slot associates this channel with a joint in the sampled output.
    pub fn bindings(&self) -> impl Iterator<Item = (usize, &Track)> {
        self.data
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (usize::from(self.data.slots[i]), t))
    }

    pub fn joint_count(&self) -> usize {
        self.joints.len()
    }

    pub fn duration_ticks(&self) -> u32 {
        self.data.duration_ticks
    }

    pub fn playback(&self) -> Playback {
        self.data.playback
    }

    /// Metadata and joint scratch retained by this binding, excluding keys,
    /// the skeleton, inline fields and allocator overhead.
    pub fn buffer_bytes(&self) -> usize {
        self.joints.capacity() * std::mem::size_of::<JointDelta>()
            + self.data.tracks.capacity() * std::mem::size_of::<Track>()
            + self.data.rotations.capacity() * std::mem::size_of::<RotationTrack>()
            + self.data.vectors.capacity() * std::mem::size_of::<VectorTrack>()
            + self.data.nodes.capacity() * std::mem::size_of::<usize>()
    }

    /// The scratch values are borrowed only after every channel succeeds.
    /// Every bound component is overwritten on every attempt. Unbound components
    /// start at their neutral value and are never touched.
    pub fn sample(
        &mut self,
        skeleton: &Arc<Skeleton>,
        ticks: u64,
        alpha: f32,
    ) -> Result<Sample<'_>, ClipError> {
        if !Arc::ptr_eq(&self.skeleton, skeleton) {
            return Err(ClipError::DifferentSkeleton);
        }
        self.data.sample(ticks, alpha, &mut self.joints)
    }

    /// Sample immutable channels into a caller-owned pose in nodes() order.
    /// No rig is accessed. A consumer must validate the destination rig and
    /// node mapping when installing the binding. Unbound components are reset
    /// on each call. After a channel error the scratch contents are unspecified.
    pub fn sample_into<'a>(
        &self,
        ticks: u64,
        alpha: f32,
        joints: &'a mut [JointDelta],
    ) -> Result<Sample<'a>, ClipError> {
        if joints.len() != self.joint_count() {
            return Err(ClipError::JointCount);
        }
        joints.fill(JointDelta::default());
        self.data.sample(ticks, alpha, joints)
    }
}

impl Channels {
    fn sample<'a>(
        &self,
        ticks: u64,
        alpha: f32,
        joints: &'a mut [JointDelta],
    ) -> Result<Sample<'a>, ClipError> {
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
            joints[usize::from(self.slots[i])].values[t.channel as usize] = value;
        }
        for (i, rotation) in self.rotations.iter().enumerate() {
            let slot = usize::from(self.slots[self.tracks.len() + i]);
            joints[slot].xyzw = Some(rotation.sample(time_ticks)?);
        }
        let start = self.tracks.len() + self.rotations.len();
        for (i, vector) in self.vectors.iter().enumerate() {
            let joint = &mut joints[usize::from(self.slots[start + i])];
            let value = vector.sample(time_ticks)?;
            match vector.kind {
                VectorKind::Translation => joint.values[3..].copy_from_slice(&value),
                VectorKind::Scale => joint.factor = value,
            }
        }
        Ok(Sample { time_ticks, joints })
    }
}

#[cfg(test)]
mod tests;
