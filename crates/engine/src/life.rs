//! PlayerLife.cs 955–985, 1750–2055, 2390–2460 and PlayersConfigData
//! (U3 SDK c8f74c43). Normal survival, no skills or equipment modifiers.
//! All timers belong to the simulation. UI and equipment consume snapshots.
use crate::PlayerInput;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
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
        }
    }
}

/// A change is applied once at the owning gameplay event. An item definition
/// supplies its own values. Negative health here never starts a new wound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    pub submerged: bool,
    pub in_snow: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Life {
    stats: Vitals,
    phase: u8,
    frame: u64,
    last: Times,
    sprinting: bool,
}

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

    pub fn alive(&self) -> bool {
        self.stats.health != 0
    }

    pub fn apply(&mut self, effect: Effect) {
        if !self.alive() {
            return;
        }
        let s = &mut self.stats;
        adjust(&mut s.health, effect.health);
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
        self.stats.health = self.stats.health.saturating_sub(amount);
        if can_bleed && amount >= 20 && self.alive() {
            self.apply(Effect {
                bleeding: Some(true),
                ..Default::default()
            });
        }
    }

    /// Run once before resolving native movement. 1/60 s is exactly 5/24
    /// of PlayerInput.RATE. Frame zero starts at spawn. Never round to 5 ticks.
    pub fn begin_tick(&mut self, mut input: PlayerInput, environment: Environment) -> PlayerInput {
        if self.alive() {
            self.phase += 5;
            if self.phase >= 24 {
                self.phase -= 24;
                self.frame += 1;
                self.simulate(environment);
            }
        }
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
        if let Some(velocity) = landing
            && velocity.is_finite()
            && velocity < -22.
        {
            let new_break = !self.stats.broken;
            self.damage((-velocity).min(101.).round_ties_even() as u8, true);
            // The SDK breaks legs independently, even when damage is lethal.
            self.stats.broken = true;
            self.last.fracture = self.frame;
            return new_break;
        }
        false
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
        s.asphyxiating = env.submerged;
        if env.submerged {
            if s.oxygen > 0 {
                if due(now, &mut t.suffocate, 1) {
                    s.oxygen -= 1;
                }
            } else if due(now, &mut t.suffocate, 10) {
                s.health = s.health.saturating_sub(10);
            }
        } else if s.oxygen < 100 && due(now, &mut t.breath, 1) {
            s.oxygen += 1;
        }
    }
}

#[cfg(test)]
mod tests;
