//! Survival, no skills. PlayerLife.cs 1266-1279, 1333-1348, 1383-1404,
//! 2058-2070 and 2187-2364. Positions, clothing and shelter are resolved
//! outside Life. Only simulation steps change these clocks.
use super::{Cause, Environment, Hit, Life, due};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Temperature {
    #[default]
    None,
    Warm,
    Cold,
    Freezing,
    Covered,
    Burning,
    Acid,
}

/// A single result of the world's area query, after fire protection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeatSource {
    #[default]
    None,
    Warm,
    Burning,
    Acid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exposure {
    pub source: HeatSource,
    pub swimming: bool,
    pub covered: bool,
    /// Level setting. Hunger in snow is independent of this switch.
    pub snow_affects_temperature: bool,
    pub shirt_or_vest: bool,
    pub pants: bool,
    pub hat: bool,
}

/// A renewal may leave the amount unchanged. Consumers observe the revision
/// so a weaker repeated dose can still change controls and presentation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Vision {
    pub remaining: u8,
    pub revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Timers {
    warmth: u32,
    vision: Vision,
    last_view: u64,
    last_warm: Option<u64>,
    last_cover: Option<u64>,
    last_burn: u64,
    last_freeze: u64,
}

const VISION_PERIOD: u64 = 13;

impl Timers {
    fn dose_vision(&mut self, frame: u64, amount: u8) {
        if amount != 0 {
            self.last_view = frame;
            self.vision.remaining = self.vision.remaining.max(amount);
            self.vision.revision = self.vision.revision.wrapping_add(1);
        }
    }

    fn advance_vision(&mut self, frame: u64) {
        if self.vision.remaining > 0 && due(frame, &mut self.last_view, VISION_PERIOD - 1) {
            self.vision.remaining -= 1;
            if self.vision.remaining == 0 {
                self.vision.revision = self.vision.revision.wrapping_add(1);
            }
        }
    }

    // A resumed life can already be overdue. The first update still
    // consumes at most one unit, just as in advance_vision. The timer
    // stops at the last actual decrement, not the last received frame.
    fn elapsed_vision(&mut self, previous: u64, through: u64) {
        if self.vision.remaining == 0 || through <= previous {
            return;
        }
        let first = (previous + 1).max(self.last_view.saturating_add(VISION_PERIOD));
        if first > through {
            return;
        }
        let steps = (1 + (through - first) / VISION_PERIOD).min(u64::from(self.vision.remaining));
        self.last_view = first + (steps - 1) * VISION_PERIOD;
        self.vision.remaining -= steps as u8;
        if self.vision.remaining == 0 {
            self.vision.revision = self.vision.revision.wrapping_add(1);
        }
    }

    pub(super) fn valid_at(&self, frame: u64) -> bool {
        self.last_warm.is_none_or(|t| t <= frame)
            && self.last_cover.is_none_or(|t| t <= frame)
            && self.last_burn <= frame
            && self.last_freeze <= frame
            && self.last_view <= frame
    }
    fn temperature(&mut self, now: u64, env: Environment) -> (Temperature, Option<Hit>) {
        self.warmth = self.warmth.saturating_sub(1);
        let x = env.exposure;
        let burning = x.source == HeatSource::Burning;
        if burning || x.source == HeatSource::Acid {
            let (status, cause) = if burning {
                self.last_warm = Some(now);
                (Temperature::Burning, Cause::Fire)
            } else {
                (Temperature::Acid, Cause::Acid)
            };
            let hit = due(now, &mut self.last_burn, 10).then(|| Hit::new(cause, 10.));
            return (status, hit);
        }
        if self.warmth > 0 || x.source == HeatSource::Warm {
            self.last_warm = Some(now);
            return (Temperature::Warm, None);
        }
        if !env.in_snow || !x.snow_affects_temperature {
            return (Temperature::None, None);
        }
        let layers = u8::from(x.shirt_or_vest) + u8::from(x.pants) + u8::from(x.hat);
        if !x.swimming {
            if self.last_warm.is_some_and(|t| now - t <= 250) {
                self.last_cover = Some(now);
                return (Temperature::Cold, None);
            }
            if x.covered {
                self.last_cover = Some(now);
                return (Temperature::Covered, None);
            }
            if self
                .last_cover
                .is_some_and(|t| now - t <= 50 * u64::from(layers + 1))
            {
                return (Temperature::Cold, None);
            }
        }
        let (threshold, damage) = if x.swimming {
            (25, 8 - 2 * layers)
        } else {
            (75, 4 - layers)
        };
        let hit = due(now, &mut self.last_freeze, threshold)
            .then(|| Hit::new(Cause::Freezing, f32::from(damage)));
        (Temperature::Freezing, hit)
    }
}

impl Life {
    pub fn warmth(&self) -> u32 {
        self.timers.warmth
    }
    pub fn vision(&self) -> Vision {
        self.timers.vision
    }

    /// Maximum number of connection doses before the last respawn.
    /// Resetting the input clock can only discard a partial sample.
    fn older_doses(before: Option<&Self>, ticks: u64) -> u64 {
        let samples = |phase: u8| {
            let time = u128::from(ticks) * u128::from(super::NATIVE_STEP) + u128::from(phase);
            (time / u128::from(super::INPUT_STEP)) as u64
        };
        match before {
            Some(life) if life.alive() => samples(life.phase),
            // After a death the next life must start another use first.
            Some(_) => samples(0).saturating_sub(1),
            // No installed baseline. Confirm can already count one active
            // dose. Count from world start in case Joined was lost.
            None => 1 + samples(0),
        }
    }

    /// First image, with no known respawn on this connection. The
    /// host can count one already active effect at Confirm, then at
    /// most one completion per input sample. Even an overdue saved
    /// effect needs a whole period since its last update to expire.
    pub fn accepts_initial_vision(&self, activations: u64) -> bool {
        if activations == 0 {
            return self.vision().remaining == 0;
        }
        let period = if self.vision().remaining == 0 {
            VISION_PERIOD
        } else {
            0
        };
        self.timers
            .last_view
            .checked_sub(period)
            .is_some_and(|last| activations - 1 <= last)
    }

    /// The caller has seen a new respawn marker. Exclude its own turn
    /// from prior_ticks. Without a baseline count from world start.
    /// Only an unambiguous single edit supplies
    /// the item strength and duration in ticks.
    pub fn vision_since_spawn(
        &self,
        before: Option<&Self>,
        prior_ticks: u64,
        activations: u64,
        single: Option<(u8, u32)>,
    ) -> bool {
        let required = activations.saturating_sub(Self::older_doses(before, prior_ticks));
        let v = self.vision();
        if v.revision == 0 {
            return required == 0 && v.remaining == 0 && self.timers.last_view == 0;
        }
        let last = self.timers.last_view;
        // This life began without any active timer. Reserve the last
        // expiry, then try the largest possible number of applications.
        // Replacing a dose with an internal expiry costs more time.
        let doses = activations.min(v.revision.saturating_sub(u64::from(v.remaining == 0)));
        if doses < required || !self.matches_doses(Vision::default(), 2, doses) {
            return false;
        }
        // A later click is possible. Only bound how many reductions
        // fit between the first possible completion and the saved timer.
        single.is_none_or(|(strength, ticks)| {
            strength.checked_sub(v.remaining).is_some_and(|steps| {
                last >= 1 + Self::use_frames(ticks) + u64::from(steps) * VISION_PERIOD
            })
        })
    }

    /// Test one specific positive dose count, even when other edits
    /// prevent identifying the individual items that were consumed.
    pub(crate) fn matches_doses(&self, prior: Vision, first: u64, doses: u64) -> bool {
        let now = self.vision();
        let events = now.revision.wrapping_sub(prior.revision);
        // The last dose either remains active or has emitted a separate
        // expiry notification. Other expiries precede a later dose.
        let ended = u64::from(now.remaining == 0);
        let Some(internal) = events.checked_sub(doses).and_then(|n| n.checked_sub(ended)) else {
            return false;
        };
        // A previous active effect can account for one early expiry.
        // Each further one must fit between a distinct pair of doses.
        let between = internal.saturating_sub(u64::from(prior.remaining != 0));
        if between >= doses {
            return false;
        }
        // Each application needs its own sample. An internal expiry
        // requires a period, but can coincide with the following dose.
        // The last expiry has no such overlap.
        let earliest = u128::from(first)
            + u128::from(doses - 1)
            + u128::from(between) * u128::from(VISION_PERIOD - 1)
            + u128::from(ended * VISION_PERIOD);
        u128::from(self.timers.last_view) >= earliest && self.vision_after_dose(first)
    }

    fn may_have_skipped_exposure(&self) -> bool {
        !self.alive() && self.frame != 0 && self.phase < super::NATIVE_STEP
    }

    /// The dose rewrites the timer, even if a stronger one is still active.
    /// Do not impose this age bound on an arbitrary restored checkpoint.
    fn vision_after_dose(&self, earliest: u64) -> bool {
        let last = self.timers.last_view;
        if last < earliest || last > self.frame {
            return false;
        }
        if self.vision().remaining == 0 {
            return last - earliest >= VISION_PERIOD;
        }
        let age = self.frame - last;
        age < VISION_PERIOD || (age == VISION_PERIOD && self.may_have_skipped_exposure())
    }

    /// A single identified item was used at an unknown input frame.
    /// The observed timer need not equal its strength: a weaker dose
    /// resets the countdown while preserving a stronger previous effect.
    pub(crate) fn matches_one_dose(&self, before: &Self, amount: u8, earliest: u64) -> bool {
        if !self.vision_after_dose(earliest) {
            return false;
        }
        let last = self.timers.last_view;
        // Test the latest compatible use. If the old effect was stronger,
        // shifting the renewal forward by a whole period also reduces that
        // old amount by one. This leaves the same timer and revision until
        // the old amount reaches max(amount, remaining).
        let reductions = amount.saturating_sub(self.vision().remaining);
        let Some(at) = last.checked_sub(u64::from(reductions) * VISION_PERIOD) else {
            return false;
        };
        if at < earliest {
            return false;
        }
        let mut timers = before.timers.clone();
        timers.elapsed_vision(before.frame, at);
        timers.dose_vision(at, amount);
        timers.elapsed_vision(at, last);
        self.timers.vision == timers.vision && self.timers.last_view == timers.last_view
    }

    /// One uninterrupted life, no intervening doses. A known dose at
    /// the very end follows the countdown and consumes no random draws here.
    pub(crate) fn matches_vision_after(&self, before: &Self, amount: u8) -> bool {
        let matches = |through| {
            let mut timers = before.timers.clone();
            timers.elapsed_vision(before.frame, through);
            timers.dose_vision(through, amount);
            self.timers.vision == timers.vision && self.timers.last_view == timers.last_view
        };
        // Infection can end the final input frame before advance_exposure.
        // Fall damage comes later. Between input frames the last countdown
        // has already finished, and a new dose also proves it finished.
        matches(self.frame)
            || (amount == 0
                && self.frame > before.frame
                && self.may_have_skipped_exposure()
                && matches(self.frame - 1))
    }

    // Owner-side effects occur before the server-side use request. A dose
    // of zero does not reset last_view or trigger an input remap.
    pub(super) fn dose(&mut self, vision: u8, warmth: u32) {
        let t = &mut self.timers;
        t.dose_vision(self.frame, vision);
        // SDK converts the unsigned definition to a signed 16-bit delta.
        let delta = i32::from(warmth as i16);
        if delta > 0 {
            t.warmth = t.warmth.wrapping_add_signed(delta);
        } else if delta < 0 {
            t.warmth = (t.warmth as i32).wrapping_add(delta).max(0) as u32;
        }
    }

    pub(super) fn advance_exposure(&mut self, env: Environment) {
        let t = &mut self.timers;
        t.advance_vision(self.frame);
        let (temperature, hit) = t.temperature(self.frame, env);
        self.stats.temperature = temperature;
        if let Some(hit) = hit {
            self.hit(hit);
        }
    }
}

#[cfg(test)]
mod tests;
