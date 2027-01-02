//! Optional idle, walk and run preview. Advance only when the simulation advances.
//! A render retry or a second view of a tick must not advance the transition.
mod steps;
use super::{BoundClip, Playback, Result};
use native_engine::{
    animation_clip::{JointDelta, Sample},
    rig::Skeleton,
};
use std::sync::Arc;

// Reference transition duration 0.25 s at 60 simulation ticks per second.
// The linear envelope and interruption behavior are native preview choices.
pub(super) const FADE_STEPS: u8 = 15;

#[derive(Debug)]
pub(super) struct Walk {
    pub clip: BoundClip,
    pub run: Option<Box<BoundClip>>,
    previous_run: u8,
    current_run: u8,
    previous: u8,
    current: u8,
    elapsed: u64,
    steps: Option<steps::Steps>,
}

#[derive(Default)]
pub(super) struct MovementSample<'a> {
    pub weight: f32,
    pub run_fraction: f32,
    pub walk: Option<Sample<'a>>,
    pub run: Option<Sample<'a>>,
    pub synced: bool,
}

impl MovementSample<'_> {
    pub fn joint(&self, slots: [Option<usize>; 2]) -> Result<JointDelta> {
        let read = |sample: &Option<Sample<'_>>, slot: Option<usize>| {
            slot.and_then(|i| sample.as_ref().map(|s| s.joints[i]))
                .unwrap_or_default()
        };
        let walk = read(&self.walk, slots[0]);
        if self.run_fraction == 0. {
            return Ok(walk);
        }
        let run = read(&self.run, slots[1]);
        super::native(walk.blend(run, self.run_fraction), "Walk/run transition")
    }
}

fn fraction(previous: u8, current: u8, alpha: f32) -> f32 {
    let start = f32::from(previous);
    (start + (f32::from(current) - start) * alpha) / f32::from(FADE_STEPS)
}

impl Walk {
    pub fn new(idle: &BoundClip, clip: BoundClip, run: Option<BoundClip>) -> Result<Self> {
        if idle.playback() != Playback::Loop || clip.playback() != Playback::Loop {
            return Err("Idle and walk clips must both loop".into());
        }
        if run.as_ref().is_some_and(|c| c.playback() != Playback::Loop) {
            return Err("Run clip must loop".into());
        }
        Ok(Self {
            clip,
            run: run.map(Box::new),
            previous_run: 0,
            current_run: 0,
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
        sprinting: bool,
        timing: native_engine::motion_audio::FootstepTiming,
    ) {
        self.record(moving);
        // From rest, fade directly into the requested gait. While stopping,
        // keep its mix unchanged as the whole movement fades back to idle.
        self.previous_run = self.current_run;
        if moving && self.run.is_some() {
            if self.previous == 0 {
                self.current_run = if sprinting { FADE_STEPS } else { 0 };
                self.previous_run = self.current_run;
            } else if sprinting {
                self.current_run = (self.current_run + 1).min(FADE_STEPS);
            } else {
                self.current_run = self.current_run.saturating_sub(1);
            }
        }
        self.steps
            .get_or_insert_with(Default::default)
            .record(moving, timing);
    }

    pub fn sample(&mut self, skeleton: &Arc<Skeleton>, alpha: f32) -> Result<MovementSample<'_>> {
        let mut sample = MovementSample {
            weight: fraction(self.previous, self.current, alpha),
            synced: self.steps.is_some(),
            ..Default::default()
        };
        if sample.weight == 0. {
            return Ok(sample);
        }
        sample.run_fraction = fraction(self.previous_run, self.current_run, alpha);
        if sample.run_fraction < 1. {
            let (ticks, alpha) = match &self.steps {
                Some(steps) => steps.sample(self.clip.duration_ticks(), alpha),
                None => (self.elapsed, alpha),
            };
            sample.walk = Some(
                self.clip
                    .sample(skeleton, ticks, alpha)
                    .map_err(|e| format!("Walk clip: {e}"))?,
            );
        }
        if sample.run_fraction > 0. {
            let run = self.run.as_mut().ok_or("Missing run clip")?;
            let steps = self.steps.as_ref().ok_or("Missing step timing")?;
            let (ticks, alpha) = steps.sample(run.duration_ticks(), alpha);
            sample.run = Some(
                run.sample(skeleton, ticks, alpha)
                    .map_err(|e| format!("Run clip: {e}"))?,
            );
        }
        Ok(sample)
    }
}
