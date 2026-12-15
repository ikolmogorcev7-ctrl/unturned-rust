//! Optional two-loop preview. Advance only when the simulation advances.
//! A render retry or a second view of a tick must not advance the transition.
mod steps;
use super::{BoundClip, Playback, Result};
use native_engine::{animation_clip::Sample, rig::Skeleton};
use std::sync::Arc;

// Reference transition duration 0.25 s at 60 simulation ticks per second.
// The linear envelope and interruption behavior are native preview choices.
pub(super) const FADE_STEPS: u8 = 15;

#[derive(Debug)]
pub(super) struct Walk {
    pub clip: BoundClip,
    previous: u8,
    current: u8,
    elapsed: u64,
    steps: Option<steps::Steps>,
}

impl Walk {
    pub fn new(idle: &BoundClip, clip: BoundClip) -> Result<Self> {
        if idle.playback() != Playback::Loop || clip.playback() != Playback::Loop {
            return Err("Idle and walk clips must both loop".into());
        }
        Ok(Self {
            clip,
            previous: 0,
            current: 0,
            elapsed: 0,
            steps: None,
        })
    }

    pub fn record(&mut self, moving: bool) {
        self.previous = self.current;
        self.current = if moving {
            (self.current + 1).min(FADE_STEPS)
        } else {
            self.current.saturating_sub(1)
        };
        // Include the last fading tick for fractional samples of that interval.
        self.elapsed = if self.previous == 0 {
            u64::from(moving)
        } else {
            self.elapsed.saturating_add(1)
        };
    }

    pub fn record_step(
        &mut self,
        moving: bool,
        timing: native_engine::motion_audio::FootstepTiming,
    ) {
        self.record(moving);
        self.steps
            .get_or_insert_with(Default::default)
            .record(moving, timing);
    }

    pub fn step_sync(&self) -> bool {
        self.steps.is_some()
    }

    pub fn sample(
        &mut self,
        skeleton: &Arc<Skeleton>,
        alpha: f32,
    ) -> Result<(f32, Option<Sample<'_>>)> {
        let start = f32::from(self.previous);
        let weight = (start + (f32::from(self.current) - start) * alpha) / f32::from(FADE_STEPS);
        if weight == 0. {
            return Ok((weight, None));
        }
        let (ticks, fraction) = match &self.steps {
            Some(steps) => steps.sample(self.clip.duration_ticks(), alpha),
            None => (self.elapsed, alpha),
        };
        let sample = self
            .clip
            .sample(skeleton, ticks, fraction)
            .map_err(|e| format!("Walk clip: {e}"))?;
        Ok((weight, Some(sample)))
    }
}
