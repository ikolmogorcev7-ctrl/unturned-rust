//! Immediate changes from a successful Use, without skills.
//! UseableConsumeable.cs 399–462 and ItemConsumeableAsset.cs 300.
//! Presentation keeps the unscaled definition. Resolve against the live
//! player at completion, since food and immunity can change while eating.
use super::{Effect, Life};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Consumable {
    pub health: u8,
    pub food: u8,
    pub water: u8,
    pub virus: u8,
    pub disinfectant: u8,
    pub energy: u8,
    pub vision: u8,
    pub warmth: u32,
    pub oxygen: u8,
    pub bleeding: Option<bool>,
    pub broken: Option<bool>,
}

impl Life {
    pub fn consume(&mut self, item: Consumable, quality: u8) {
        if !self.alive() {
            return;
        }
        self.dose(item.vision, item.warmth);
        let q = f32::from(quality.min(100));
        let scale = q / 100.;
        let food = ((f32::from(item.food) * scale) as u8).min(100 - self.stats.food);
        let mut water = (f32::from(item.water) * scale) as u8;
        if item.food >= item.water {
            water = water.min(food);
        }

        // Each separate infection/recovery step saturates before the next.
        let mut immunity = self
            .stats
            .immunity
            .saturating_sub(item.virus)
            .saturating_add(item.disinfectant)
            .min(100);
        if q < 50. {
            let nutrition = f32::from(item.food) + f32::from(item.water);
            let penalty = (nutrition * 0.5 * (1. - q / 50.)) as u8;
            immunity = immunity.saturating_sub(penalty);
        }
        self.apply(Effect {
            health: item.health.into(),
            food: food.into(),
            water: water.into(),
            immunity: i16::from(immunity) - i16::from(self.stats.immunity),
            stamina: item.energy.into(),
            oxygen: item.oxygen.into(),
            bleeding: item.bleeding,
            broken: item.broken,
        });
    }
}

/// Stock ItemRefillAsset uses the contents byte, independently of item quality.
/// A missing drink is distinct from consuming a zero-value drink.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(try_from = "u8", into = "u8")]
#[repr(u8)]
pub enum WaterKind {
    #[default]
    Empty = 0,
    Clean = 1,
    Salty = 2,
    Dirty = 3,
}

impl From<WaterKind> for u8 {
    fn from(w: WaterKind) -> Self {
        w as u8
    }
}
impl TryFrom<u8> for WaterKind {
    type Error = &'static str;
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Empty),
            1 => Ok(Self::Clean),
            2 => Ok(Self::Salty),
            3 => Ok(Self::Dirty),
            _ => Err("Invalid water content byte"),
        }
    }
}

impl WaterKind {
    /// Resolve the SDK defaults for stock flasks without explicit overrides.
    /// Keep the resulting effect until Use completes, clearing contents at start.
    pub fn take_drink(&mut self, clean_water: u8) -> Option<Effect> {
        let factor = match std::mem::take(self) {
            Self::Empty => return None,
            Self::Clean => 1.,
            Self::Salty => 0.25,
            Self::Dirty => 0.6,
        };
        let base = f32::from(clean_water);
        Some(Effect {
            water: (base * factor).round_ties_even() as i16,
            immunity: (base * (factor - 1.)).round_ties_even() as i16,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::life::Vitals;

    #[test]
    fn refill_consumes_only_contents_and_uses_rounded_defaults() {
        for (mut contents, gain, infection) in [
            (WaterKind::Clean, 35, 0),
            (WaterKind::Dirty, 21, 14),
            (WaterKind::Salty, 9, 26),
        ] {
            let effect = contents.take_drink(35).unwrap();
            assert_eq!(contents, WaterKind::Empty);
            assert!(contents.take_drink(35).is_none());
            assert_eq!((effect.water, effect.immunity), (gain, -infection));
        }
    }

    fn start(food: u8, water: u8, immunity: u8) -> Life {
        Life {
            stats: Vitals {
                health: 50,
                food,
                water,
                immunity,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn beans_and_water_use_sdk_order_at_spoilage_boundary() {
        for (q, amount, remaining) in [
            (0, 0, 73),
            (10, 5, 78),
            (25, 13, 87),
            (49, 26, 100),
            (50, 27, 100),
            (100, 55, 100),
        ] {
            let mut life = start(0, 0, 100);
            life.consume(
                Consumable {
                    health: 10,
                    food: 55,
                    ..Default::default()
                },
                q,
            );
            let v = life.vitals();
            assert_eq!(
                (v.health, v.food, v.water, v.immunity),
                (60, amount, 0, remaining)
            );

            let mut life = start(100, 0, 100);
            life.consume(
                Consumable {
                    water: 55,
                    ..Default::default()
                },
                q,
            );
            let v = life.vitals();
            assert_eq!(
                (v.health, v.food, v.water, v.immunity),
                (50, 100, amount, remaining)
            );
        }
    }

    #[test]
    fn hydration_depends_on_actual_saturation_for_food_dominant_definitions() {
        for (food, water, expected) in [(55, 35, 3), (40, 40, 3), (35, 40, 40)] {
            let mut life = start(97, 0, 100);
            life.consume(
                Consumable {
                    food,
                    water,
                    ..Default::default()
                },
                100,
            );
            let v = life.vitals();
            assert_eq!((v.food, v.water), (100, expected));
        }
        // Truncate after multiplying by the single precision quality ratio.
        let mut life = start(0, 0, 100);
        life.consume(
            Consumable {
                food: 100,
                ..Default::default()
            },
            53,
        );
        assert_eq!(life.vitals().food, 52);
    }

    #[test]
    fn infection_disinfection_then_spoilage_are_individually_clamped() {
        let mut life = start(100, 100, 5);
        let item = Consumable {
            virus: 10,
            disinfectant: 35,
            food: 40,
            water: 20,
            ..Default::default()
        };
        life.consume(item, 0);
        assert_eq!(life.vitals().immunity, 5);
        life.stats.immunity = 99;
        life.consume(item, 0);
        assert_eq!(life.vitals().immunity, 70);
    }

    #[test]
    fn only_nutrition_scales_and_no_action_revives() {
        let mut life = start(100, 90, 100);
        life.stats.oxygen = 15;
        life.stats.stamina = 10;
        life.stats.broken = true;
        let item = Consumable {
            health: 75,
            water: 60,
            energy: 75,
            oxygen: 100,
            broken: Some(false),
            ..Default::default()
        };
        life.consume(item, 25);
        let v = life.vitals();
        assert_eq!(
            (v.health, v.water, v.oxygen, v.stamina, v.broken),
            (100, 100, 100, 85, false)
        );
        life.damage(100, false);
        let before = life.vitals();
        life.consume(item, 100);
        assert_eq!(life.vitals(), before);
    }
}
