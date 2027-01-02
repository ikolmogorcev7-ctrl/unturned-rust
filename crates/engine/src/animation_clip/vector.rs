//! One time search and one Hermite basis for the three coordinates.
//! Offsets live in parent space. Scale factors preserve the rest axis signs.
use super::{Channel, ClipError, Playback, Track};
use glam::DVec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VectorKind {
    Translation,
    Scale,
}

#[derive(Clone, Copy, Debug)]
pub struct VectorKey {
    pub time_ticks: f32,
    pub value: [f32; 3],
    pub incoming: [f32; 3],
    pub outgoing: [f32; 3],
}

#[derive(Debug)]
pub struct VectorTrack {
    pub node: usize,
    pub kind: VectorKind,
    pub keys: Vec<VectorKey>,
}

impl VectorTrack {
    fn valid(&self, value: [f32; 3]) -> bool {
        value.into_iter().all(|v| {
            v.is_finite() && v.abs() <= 1_000_000. && (self.kind != VectorKind::Scale || v > 0.)
        })
    }

    pub(super) fn validate(&self, duration: u32, playback: Playback) -> Result<(), ClipError> {
        let invalid = || ClipError::VectorKeys(self.node, self.kind);
        if !(2..=1024).contains(&self.keys.len()) || self.keys.capacity() > 1024 {
            return Err(invalid());
        }
        let first = &self.keys[0];
        let last = &self.keys[self.keys.len() - 1];
        if first.time_ticks != 0. || last.time_ticks != duration as f32 {
            return Err(invalid());
        }
        let mut previous = -1.;
        for k in &self.keys {
            if !k.time_ticks.is_finite()
                || k.time_ticks <= previous
                || !self.valid(k.value)
                || k.incoming
                    .iter()
                    .chain(&k.outgoing)
                    .any(|v| !v.is_finite() || v.abs() > 1_000_000.)
            {
                return Err(invalid());
            }
            previous = k.time_ticks;
        }
        if playback == Playback::Loop && first.value != last.value {
            return Err(ClipError::OpenVector(self.node, self.kind));
        }
        Ok(())
    }

    pub(super) fn conflicts(&self, scalar: &[Track], previous: Option<&Self>) -> bool {
        previous.is_some_and(|t| t.node == self.node && t.kind == self.kind)
            || (self.kind == VectorKind::Translation
                && scalar.iter().any(|t| {
                    t.node == self.node
                        && matches!(t.channel, Channel::Tx | Channel::Ty | Channel::Tz)
                }))
    }

    pub(super) fn sample(&self, time: f32) -> Result<[f32; 3], ClipError> {
        let i = self.keys.partition_point(|k| k.time_ticks < time);
        let b = &self.keys[i];
        if time == b.time_ticks {
            return Ok(b.value);
        }
        let a = &self.keys[i - 1];
        let [start, outgoing, end, incoming] =
            super::hermite_basis(a.time_ticks, b.time_ticks, time);
        let xyz = |v: [f32; 3]| DVec3::from_array(v.map(f64::from));
        let v = xyz(a.value) * start
            + xyz(a.outgoing) * outgoing
            + xyz(b.value) * end
            + xyz(b.incoming) * incoming;
        let result = v.as_vec3().to_array();
        // Check the actual f32 factors as well, including underflow to zero.
        if v.abs().max_element() > 1_000_000. || !self.valid(result) {
            return Err(ClipError::VectorRange(self.node, self.kind));
        }
        Ok(result)
    }
}

/// A visible part may shrink through zero. Keep this curve off the rig:
/// signed factors are sampled for forward vertex transforms only.
#[derive(Debug)]
pub struct AttachmentScale {
    duration: u32,
    track: VectorTrack,
}

impl AttachmentScale {
    pub fn new(node: usize, duration: u32, keys: Vec<VectorKey>) -> Result<Self, ClipError> {
        // Signed vector interpolation has the same bounds as translation.
        let track = VectorTrack {
            node,
            kind: VectorKind::Translation,
            keys,
        };
        track.validate(duration, Playback::Once)?;
        Ok(Self { duration, track })
    }

    /// Heap payload retained by the signed scale curve excluding inline fields.
    pub fn buffer_bytes(&self) -> usize {
        self.track.keys.capacity() * std::mem::size_of::<VectorKey>()
    }

    pub fn node(&self) -> usize {
        self.track.node
    }

    pub fn sample(&self, time: f32) -> Result<[f32; 3], ClipError> {
        if !(0.0..=self.duration as f32).contains(&time) {
            return Err(ClipError::VectorRange(self.node(), VectorKind::Scale));
        }
        self.track.sample(time)
    }
}

#[cfg(test)]
mod tests;
