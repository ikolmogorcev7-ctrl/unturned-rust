//! PlayerLife.cs 955–985, 1750–2055, 2390–2460 and PlayersConfigData
//! (U3 SDK c8f74c43). Normal survival, no skills or equipment modifiers.
//! All timers belong to the simulation. UI and equipment consume snapshots.
mod clothing;
mod consumable;
mod damage;
mod exposure;
use crate::PlayerInput;
pub use clothing::{Clothing, Protection, Region, Swipe};
pub use consumable::{Consumable, WaterKind};
pub use damage::{Bleeding, Cause, Hit, Impact};
pub use exposure::{Exposure, HeatSource, Temperature, Vision};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, serde::Deserialize)]
pub struct Vitals {
    pub health: u8,
    pub food: u8,
    pub water: u8,
    pub immunity: u8,
    pub stamina: u8,
    pub oxygen: u8,
    pub bleeding: bool,
    pub broken: bool,
    pub asphyxiating: bool,
    pub temperature: Temperature,
}

impl Default for Vitals {
    fn default() -> Self {
        Self {
            health: 100,
            food: 100,
            water: 100,
            immunity: 100,
            stamina: 100,
            oxygen: 100,
            bleeding: false,
            broken: false,
            asphyxiating: false,
            temperature: Temperature::None,
        }
    }
}

/// A change is applied once at the owning gameplay event. An item definition
/// supplies its own values. Negative health here never starts a new wound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Effect {
    pub health: i16,
    pub food: i16,
    pub water: i16,
    pub immunity: i16,
    pub stamina: i16,
    pub oxygen: i16,
    pub bleeding: Option<bool>,
    pub broken: Option<bool>,
}

/// Resolved by the world before each step. Water and oxygen volumes
/// can override the height rule. Zero breathability preserves the old flag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Environment {
    pub breathability: f32,
    pub in_snow: bool,
    pub exposure: Exposure,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            breathability: 1.,
            in_snow: false,
            exposure: Exposure::default(),
        }
    }
}

impl Environment {
    /// PlayerLife.SimulateOxygenFrame on Survival maps using legacy height.
    pub fn from_height(y: f32, water: f32) -> Self {
        const LEVEL_HEIGHT: f32 = 1024.;
        let height = ((y - water) / (LEVEL_HEIGHT - water)).clamp(0., 1.);
        Self {
            breathability: 1. - 2. * height,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Times {
    food: u64,
    water: u64,
    infection: u64,
    immunity: u64,
    bleed: u64,
    wound: u64,
    fracture: u64,
    heal: u64,
    tire: u64,
    rest: u64,
    breath: u64,
    suffocate: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Life {
    stats: Vitals,
    pain: Pain,
    phase: u8,
    frame: u64,
    last: Times,
    timers: exposure::Timers,
    sprinting: bool,
}

/// Latest single loss that triggers PlayerLifeUI.onDamaged. A second hit
/// replaces it. Consumers observe the sequence without mutating simulation.
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pain {
    pub revision: u64,
    pub loss: u8,
}

impl Pain {
    fn record(&mut self, before: u8, after: u8) {
        let loss = before.saturating_sub(after);
        if loss > 5 {
            self.revision = self.revision.wrapping_add(1);
            self.loss = loss;
        }
    }
}

// Exact ratio between 60 Hz native steps and 80 ms PlayerInput frames.
const NATIVE_STEP: u8 = 5;
const INPUT_STEP: u8 = 24;

fn adjust(value: &mut u8, delta: i16) {
    *value = i16::from(*value).saturating_add(delta).clamp(0, 100) as u8;
}

// SDK uses strict >, including when switching from depletion to damage.
fn due(now: u64, last: &mut u64, threshold: u64) -> bool {
    if now - *last <= threshold {
        return false;
    }
    *last = now;
    true
}

impl Life {
    pub fn vitals(&self) -> Vitals {
        self.stats
    }

    pub fn pain(&self) -> Pain {
        self.pain
    }

    pub fn alive(&self) -> bool {
        self.stats.health != 0
    }

    pub fn apply(&mut self, effect: Effect) {
        if !self.alive() {
            return;
        }
        let s = &mut self.stats;
        let before = s.health;
        adjust(&mut s.health, effect.health);
        self.pain.record(before, s.health);
        adjust(&mut s.food, effect.food);
        adjust(&mut s.water, effect.water);
        adjust(&mut s.immunity, effect.immunity);
        adjust(&mut s.stamina, effect.stamina);
        adjust(&mut s.oxygen, effect.oxygen);
        if effect.stamina < 0 {
            self.last.tire = self.frame;
        }
        if effect.oxygen < 0 {
            self.last.suffocate = self.frame;
        }
        if let Some(b) = effect.bleeding {
            s.bleeding = b;
            if b {
                self.last.wound = self.frame;
                self.last.bleed = self.frame;
            }
        }
        if let Some(b) = effect.broken {
            s.broken = b;
            if b {
                self.last.fracture = self.frame;
            }
        }
    }

    /// One accepted, unmodified hit, after protection and skill modifiers.
    /// PlayerLife.doDamage starts bleeding on a single non-lethal hit of 20+.
    pub fn damage(&mut self, amount: u8, can_bleed: bool) {
        if !self.alive() || amount == 0 {
            return;
        }
        let before = self.stats.health;
        self.stats.health = before.saturating_sub(amount);
        self.pain.record(before, self.stats.health);
        if can_bleed && amount >= 20 && self.alive() {
            self.apply(Effect {
                bleeding: Some(true),
                ..Default::default()
            });
        }
    }

    /// Run once before resolving native movement. 1/60 s is exactly 5/24
    /// of PlayerInput.RATE. Frame zero starts at spawn. Never round to 5 ticks.
    pub fn begin_tick(&mut self, input: PlayerInput, environment: Environment) -> PlayerInput {
        if self.alive() {
            self.phase += NATIVE_STEP;
            if self.phase >= INPUT_STEP {
                self.phase -= INPUT_STEP;
                self.frame += 1;
                self.simulate(environment);
            }
        }
        self.allowed_input(input)
    }

    pub(crate) fn allowed_input(&self, mut input: PlayerInput) -> PlayerInput {
        if !self.alive() {
            return PlayerInput::default();
        }
        input.jump &= !self.stats.broken && self.stats.stamina >= 10;
        input.sprint &= !self.stats.broken && self.stats.stamina > 0;
        input
    }

    /// Only actual launches cost stamina. The previous resolved sprint stance
    /// is sampled by Life before Stance and Movement in PlayerInput.cs.
    /// Returns true only for a newly fractured leg from this landing.
    pub fn finish_tick(&mut self, sprinting: bool, jumped: bool, landing: Option<f32>) -> bool {
        if !self.alive() {
            return false;
        }
        self.sprinting = sprinting;
        if jumped {
            self.apply(Effect {
                stamina: -10,
                ..Effect::default()
            });
        }
        landing
            .and_then(Hit::landing)
            .and_then(|hit| self.hit(hit))
            .is_some_and(|impact| impact.new_fracture)
    }

    /// Reject future timestamps before any subtraction in a resumed tick.
    pub fn valid_at(&self, tick: u64) -> bool {
        let last = &self.last;
        let s = &self.stats;
        self.phase < INPUT_STEP
            && self.input_units() <= u128::from(tick) * u128::from(NATIVE_STEP)
            && [
                s.health,
                s.food,
                s.water,
                s.immunity,
                s.stamina,
                s.oxygen,
                self.pain.loss,
            ]
            .into_iter()
            .all(|n| n <= 100)
            && [
                last.food,
                last.water,
                last.infection,
                last.immunity,
                last.bleed,
                last.wound,
                last.fracture,
                last.heal,
                last.tire,
                last.rest,
                last.breath,
                last.suffocate,
            ]
            .into_iter()
            .all(|t| t <= self.frame)
            && self.timers.valid_at(self.frame)
    }

    fn input_units(&self) -> u128 {
        u128::from(self.frame) * u128::from(INPUT_STEP) + u128::from(self.phase)
    }

    // begin_tick advances the clock even on the turn that kills the
    // player. A later image can skip any number of frozen turns.
    fn advanced_from(&self, origin: u128, ticks: u64) -> bool {
        let step = u128::from(NATIVE_STEP);
        let limit = u128::from(ticks) * step;
        let Some(delta) = self.input_units().checked_sub(origin) else {
            return false;
        };
        if self.alive() {
            delta == limit
        } else {
            (step..=limit).contains(&delta) && delta.is_multiple_of(step)
        }
    }

    /// Without a respawn, a currently live player was alive for the
    /// entire connection. Their clock at join can include a saved phase.
    /// A dead player could already have been dead at join.
    pub fn clock_covers_connection(&self, ticks: u64) -> bool {
        !self.alive() || self.input_units() >= u128::from(NATIVE_STEP) * u128::from(ticks)
    }

    /// A known spawn gives an exact origin, including its first step.
    pub fn valid_since_spawn(&self, ticks: u64) -> bool {
        self.valid_at(ticks) && self.advanced_from(0, ticks)
    }

    /// Check two observations from one life. A checkpoint may predate
    /// this connection, so count only steps between the two pictures.
    pub fn continues_clock(&self, before: &Self, ticks: u64) -> bool {
        if before.alive() {
            self.advanced_from(before.input_units(), ticks)
        } else {
            self == before
        }
    }

    /// Number of completed input periods. Use relative deadlines so that the
    /// uneven spacing of input boundaries on the 60 Hz grid cannot add a step.
    pub fn input_frame(&self) -> u64 {
        self.frame
    }

    /// The equip clock resets on death. Only ticks in this life may
    /// contribute to the draw deadline in a checkpoint.
    pub(crate) fn frames_ago(&self, elapsed_ticks: u64) -> Option<u64> {
        let phase = self.input_units();
        let at_draw = phase.checked_sub(u128::from(elapsed_ticks) * u128::from(NATIVE_STEP))?;
        u64::try_from(at_draw / u128::from(INPUT_STEP)).ok()
    }

    /// Return the tick that crossed this input boundary in the current
    /// life. The remainder matters because input periods alternate 4/5 ticks.
    pub(crate) fn input_tick(&self, tick: u64, frame: u64) -> Option<u64> {
        if frame == 0 || !self.alive() {
            return None;
        }
        let elapsed = u128::from(self.frame.checked_sub(frame)?) * u128::from(INPUT_STEP)
            + u128::from(self.phase);
        tick.checked_sub(u64::try_from(elapsed / u128::from(NATIVE_STEP)).ok()?)
    }

    /// PlayerEquipment.cs 269–275, 1647–1649. The next input may start a
    /// use once at least this many input periods have elapsed since Equip.
    pub fn equip_frames(ticks: u32) -> u64 {
        (u64::from(ticks) * u64::from(NATIVE_STEP)).div_ceil(u64::from(INPUT_STEP))
    }

    /// UseableConsumeable.cs 71–82, 495–501 uses elapsed > duration.
    /// On the fixed simulation clock equality therefore waits one more step.
    pub fn use_frames(ticks: u32) -> u64 {
        u64::from(ticks) * u64::from(NATIVE_STEP) / u64::from(INPUT_STEP) + 1
    }

    /// Whether this live player's next 60 Hz step will sample equipment.
    /// Input reads readiness before advancing the equipment clock.
    pub(crate) fn equipment_due(&self) -> bool {
        self.alive() && self.phase >= INPUT_STEP - NATIVE_STEP
    }

    /// True on the native step where Life and then equipment are simulated.
    pub fn equipment_frame(&self) -> bool {
        self.frame > 0 && self.phase < NATIVE_STEP && self.alive()
    }

    fn simulate(&mut self, env: Environment) {
        let s = &mut self.stats;
        let t = &mut self.last;
        let now = self.frame;
        if s.food > 0 {
            if due(now, &mut t.food, if env.in_snow { 150 } else { 300 }) {
                s.food -= 1;
            }
        } else if due(now, &mut t.food, 15) {
            s.health = s.health.saturating_sub(1);
        }
        if s.water > 0 {
            if due(now, &mut t.water, 270) {
                s.water -= 1;
            }
        } else if due(now, &mut t.water, 20) {
            s.health = s.health.saturating_sub(1);
        }
        if s.immunity == 0 {
            if due(now, &mut t.infection, 25) {
                s.health = s.health.saturating_sub(1);
            }
        } else if s.immunity < 50 && due(now, &mut t.immunity, 125) {
            s.immunity -= 1;
        }
        if s.health == 0 {
            return;
        }
        if s.bleeding {
            if due(now, &mut t.bleed, 10) {
                s.health -= 1;
            }
            if now - t.wound > 750 {
                s.bleeding = false;
            }
        } else if s.health < 100 && s.food > 90 && s.water > 90 && due(now, &mut t.heal, 60) {
            s.health += 1;
        }
        if s.health == 0 {
            return;
        }
        if s.broken && now - t.fracture > 750 {
            s.broken = false;
        }
        if self.sprinting && due(now, &mut t.tire, 1) {
            s.stamina = s.stamina.saturating_sub(1);
        }
        if s.stamina < 100 && now - t.tire > 32 && due(now, &mut t.rest, 1) {
            s.stamina += 1;
        }
        let air = env.breathability.clamp(-1., 1.);
        if air < 0. {
            s.asphyxiating = true;
            if s.oxygen > 0 {
                let interval = 1 + ((1. + air) * 10.).ceil() as u64;
                if due(now, &mut t.suffocate, interval) {
                    s.oxygen -= 1;
                }
            } else if due(now, &mut t.suffocate, 10) {
                let before = s.health;
                s.health = before.saturating_sub(10);
                self.pain.record(before, s.health);
            }
        } else if air > 0. {
            s.asphyxiating = false;
            if s.oxygen < 100 {
                let interval = 1 + ((1. - air) * 10.).ceil() as u64;
                if due(now, &mut t.breath, interval) {
                    s.oxygen += 1;
                }
            }
        }
        if self.alive() {
            self.advance_exposure(env);
        }
    }
}

#[cfg(test)]
mod tests;
