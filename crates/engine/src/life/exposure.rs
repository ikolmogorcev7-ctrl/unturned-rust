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

    /// One uninterrupted life, no intervening doses. A known dose at
    /// the very end follows the countdown and consumes no random draws here.
    pub(crate) fn matches_vision_after(&self, before: &Self, amount: u8) -> bool {
        let mut timers = before.timers.clone();
        timers.elapsed_vision(before.frame, self.frame);
        timers.dose_vision(self.frame, amount);
        self.timers.vision == timers.vision && self.timers.last_view == timers.last_view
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
