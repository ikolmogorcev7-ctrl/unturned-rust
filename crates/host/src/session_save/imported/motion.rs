//! Optional, fixed-size window data. No input device, clip assets, renderer
//! resources, wall clock or gameplay state is held in this part of the slot.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionPhase {
    pub preview: Option<[u8; 32]>,
    pub body: BlendPhase,
    pub hands: Option<BlendPhase>,
    pub sway: Option<SwayPhase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<HeldPhase>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlendPhase {
    pub slots: u8,
    pub start: [u32; BlendPhase::CAPACITY],
    pub target: u8,
    pub duration: u8,
    pub remaining: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwayPhase {
    pub step: f32,
    pub roll: f32,
    pub lateral_tilt: f32,
    pub previous: [f32; 4],
    pub current: [f32; 4],
    pub velocity: [f32; 4],
}

/// Only visual transitions. No clip name/index or movement command in the file.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldPhase {
    pub id: u32,
    pub sprint: Option<SprintPhase>,
    pub stride: Option<Stride>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SprintPhase {
    pub running: bool,
    pub duration: u32,
    pub age: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stride {
    pub age: u8,
    pub direction: [f32; 2],
}

impl Stride {
    /// Repeat only the visual stride for this many ticks after movement.
    pub const HOLD_TICKS: u8 = 3;
}

impl HeldPhase {
    fn valid(&self, tick: u64, held: Option<u32>) -> bool {
        held == Some(self.id)
            && (self.sprint.is_some() || self.stride.is_some())
            && self
                .sprint
                .is_none_or(|s| s.duration > 0 && s.age <= s.duration)
            && self.stride.is_none_or(|s| {
                // Rotating a two-key diagonal into world space may put
                // sqrt(2) on one axis. Keep the unrounded vector for sway.
                let [x, z] = s.direction;
                let norm2 = x * x + z * z;
                s.age < Stride::HOLD_TICKS
                    && u64::from(s.age) <= tick
                    && norm2 > 0.
                    && norm2 <= 2.00001
            })
    }
}

impl BlendPhase {
    /// Fixed length of the v4 array. A wider set needs an explicit migration.
    pub const CAPACITY: usize = 32;
    pub const UNIT: u32 = 1 << 24;

    pub fn valid(&self) -> bool {
        let n = usize::from(self.slots);
        let sum: u64 = self.start.iter().map(|&x| u64::from(x)).sum();
        self.target < self.slots
            && n <= self.start.len()
            && self.start[n..].iter().all(|&x| x == 0)
            && self.remaining <= self.duration
            && (sum == u64::from(Self::UNIT) || (self.remaining == 0 && sum == 0))
    }
}

impl SwayPhase {
    fn valid(&self) -> bool {
        let angle = 0.0..std::f32::consts::TAU;
        let inside = |v: [f32; 4], bounds: [f32; 4]| {
            v.into_iter().zip(bounds).all(|(x, bound)| x.abs() <= bound)
        };
        // The largest gait is 7.5 cm, 2.5 degrees of tilt and 5 degrees
        // of roll. Include the airborne offset and room for spring motion.
        let pose = [0.09, 0.09, 14., 14.];
        angle.contains(&self.step)
            && angle.contains(&self.roll)
            && self.lateral_tilt.abs() <= 2.51
            && inside(self.previous, pose)
            && inside(self.current, pose)
            && inside(self.velocity, [2., 2., 160., 160.])
    }
}

impl MotionPhase {
    pub(super) fn valid(&self, tick: u64, held: Option<u32>) -> bool {
        self.body.valid()
            && self
                .hands
                .as_ref()
                .is_none_or(|h| h.valid() && h.slots == self.body.slots)
            && self.sway.as_ref().is_none_or(SwayPhase::valid)
            && self.held.as_ref().is_none_or(|s| s.valid(tick, held))
    }
}
