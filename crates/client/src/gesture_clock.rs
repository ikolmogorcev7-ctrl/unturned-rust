//! One-shot and explicitly stopped gesture time. U3 SDK c8f74c43, PlayerAnimator.cs:769–777 and
//! CharacterAnimator.cs:159–200. See LICENSE.txt, THIRDPARTYNOTICES.txt and
//! docs/agents/agent-3/GPU-035.md. The closed interval is native client policy.
use native_engine::animation_clip::MAX_DURATION;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
struct Playing<Id> {
    id: Id,
    start: u64,
    duration: u32,
    looping: bool,
}

/// The bound clip wraps loop time. Keep elapsed time intact for entry blending.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GestureTime<Id> {
    pub(super) id: Id,
    pub(super) ticks: u64,
    pub(super) alpha: f32,
}

/// Apply commands at simulation boundaries in order. Interpolation can still
/// display the interval immediately before the most recent change.
#[derive(Debug)]
pub(super) struct GestureClock<Id> {
    changed_at: u64,
    previous: Option<Playing<Id>>,
    current: Option<Playing<Id>>,
}

impl<Id: Copy + Eq> GestureClock<Id> {
    pub(super) fn new() -> Self {
        Self {
            changed_at: 0,
            previous: None,
            current: None,
        }
    }

    /// The caller resolves the clip before play. Replaying the same id restarts it.
    pub(super) fn play(&mut self, id: Id, start: u64, duration: u32) -> Result<(), &'static str> {
        self.start(id, start, duration, false)
    }

    pub(super) fn start(
        &mut self,
        id: Id,
        start: u64,
        duration: u32,
        looping: bool,
    ) -> Result<(), &'static str> {
        if !(1..=MAX_DURATION).contains(&duration) {
            return Err("Invalid gesture duration");
        }
        self.change(
            start,
            Some(Playing {
                id,
                start,
                duration,
                looping,
            }),
        )
    }

    pub(super) fn stop(&mut self, id: Id, at: u64) -> Result<(), &'static str> {
        if self.current.is_some_and(|clip| clip.id == id) {
            self.change(at, None)?;
        }
        Ok(())
    }

    pub(super) fn cancel(&mut self, at: u64) -> Result<(), &'static str> {
        if let Some(clip) = self.current {
            self.stop(clip.id, at)?;
        }
        Ok(())
    }

    /// Discard both sides of the interval when restarting the simulation clock.
    pub(super) fn reset(&mut self) {
        *self = Self::new();
    }

    fn change(&mut self, at: u64, next: Option<Playing<Id>>) -> Result<(), &'static str> {
        if at < self.changed_at {
            return Err("Gesture change precedes the last boundary");
        }
        // Several commands on the same boundary have only one visible predecessor.
        if at != self.changed_at {
            self.previous = self.current;
            self.changed_at = at;
        }
        self.current = next;
        Ok(())
    }

    pub(super) fn sample(
        &self,
        completed: u64,
        alpha: f32,
    ) -> Result<Option<GestureTime<Id>>, &'static str> {
        if !(0.0..=1.0).contains(&alpha) {
            return Err("Invalid gesture interpolation fraction");
        }
        // BoundClip presents zero before the first tick, then completed - 1 + alpha.
        // Keep the fraction separate even one representable step past the last key.
        let (whole, fraction) = if completed == 0 || alpha == 1. {
            (completed, 0.)
        } else {
            (completed - 1, alpha)
        };
        let playing = if whole < self.changed_at {
            self.previous
        } else {
            self.current
        };
        let Some(clip) = playing else { return Ok(None) };
        let Some(elapsed) = whole.checked_sub(clip.start) else {
            return Ok(None);
        };
        let duration = u64::from(clip.duration);
        if !clip.looping && (elapsed > duration || (elapsed == duration && fraction > 0.)) {
            return Ok(None);
        }

        // Canonical pairs for integer boundaries, including both aliases of the end.
        let (ticks, alpha) = if fraction == 0. {
            (elapsed, if elapsed == 0 { 0. } else { 1. })
        } else {
            // Once rounds its relative time to f32. Avoid selecting the last key
            // early when the final open interval rounds up to the exact endpoint.
            let end = clip.duration as f32;
            let alpha = if !clip.looping
                && elapsed + 1 == duration
                && (elapsed as f64 + f64::from(fraction)) as f32 == end
            {
                end.next_down() - elapsed as f32
            } else {
                fraction
            };
            (elapsed + 1, alpha)
        };
        Ok(Some(GestureTime {
            id: clip.id,
            ticks,
            alpha,
        }))
    }
}
