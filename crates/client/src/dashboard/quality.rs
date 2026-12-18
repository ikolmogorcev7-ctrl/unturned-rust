//! Inventory/Item.cs:88-111,180-211, Bundles/ItemAsset.cs:410-422,928-944,
//! Settings/PlayConfigData.cs:594-682 (SDK c8f74c43).
use crate::random::Rng;
use serde::Deserialize;
use std::hash::{BuildHasher, RandomState};

pub(super) fn stream(seed: Option<u64>) -> Rng {
    Rng::new(seed.unwrap_or_else(|| RandomState::new().hash_one("world-loot")))
}

/// Values resolved from the definition and the rules of the current world.
/// A forced pristine category uses full_chance = 1. Normal is the default.
#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct WorldQuality {
    min: u8,
    max: u8,
    full_chance: f32,
    multiplier: f32,
}

impl Default for WorldQuality {
    fn default() -> Self {
        Self {
            min: 10,
            max: 90,
            full_chance: 0.1,
            multiplier: 1.,
        }
    }
}

impl WorldQuality {
    pub(super) fn valid(self) -> bool {
        self.min <= self.max
            && self.max <= 100
            && (0.0..=1.0).contains(&self.full_chance)
            && self.multiplier.is_finite()
            && self.multiplier >= 0.
    }

    /// Roll only when creating a new world instance. In particular there
    /// is no re-roll on a draw, a failed pickup, or a return to Nearby.
    pub(super) fn spawn(self, fixed: Option<u8>, rng: &mut Rng) -> u8 {
        if let Some(value) = fixed {
            return value;
        }
        if self.full_chance == 1. || rng.range(0., 1.) < self.full_chance {
            return 100;
        }
        let width = usize::from(self.max - self.min) + 1;
        let roll = self.min + rng.index(width) as u8;
        (f32::from(roll) * self.multiplier).ceil().min(100.) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_uses_both_inclusive_endpoints_and_the_full_quality_branch() {
        let rule = WorldQuality::default();
        let mut a = stream(Some(222));
        let mut b = stream(Some(222));
        let mut counts = [0; 101];
        for _ in 0..10_000 {
            let value = rule.spawn(None, &mut a);
            assert_eq!(value, rule.spawn(None, &mut b));
            assert!(value == 100 || (10..=90).contains(&value));
            counts[usize::from(value)] += 1;
        }
        assert!(counts[10..=90].iter().all(|n| *n > 0));
        assert!((850..1150).contains(&counts[100]));
    }

    #[test]
    fn saved_condition_takes_precedence_and_consumes_no_draw() {
        let rule = WorldQuality {
            full_chance: 1.,
            ..Default::default()
        };
        let mut rng = stream(Some(5));
        let initial = rng.clone();
        assert_eq!(rule.spawn(Some(0), &mut rng), 0);
        assert_eq!(rule.spawn(Some(41), &mut rng), 41);
        assert_eq!(rng, initial);
        assert_eq!(rule.spawn(None, &mut rng), 100);
    }

    #[test]
    fn partial_overrides_use_defaults_and_scale_before_rounding_and_clamping() {
        let rule: WorldQuality = serde_json::from_str(r#"{"max":50,"full_chance":0}"#).unwrap();
        let mut rng = stream(Some(78));
        assert!(rule.valid());
        assert_eq!(rule.min, 10);
        let draws: std::collections::BTreeSet<_> =
            (0..2000).map(|_| rule.spawn(None, &mut rng)).collect();
        assert_eq!(draws, (10..=50).collect());
        for (multiplier, expected) in [(0., 0), (0.5, 26), (2., 100)] {
            let exact = WorldQuality {
                min: 51,
                max: 51,
                multiplier,
                ..rule
            };
            assert_eq!(exact.spawn(None, &mut rng), expected);
        }
    }

    #[test]
    fn invalid_ranges_and_chances_are_rejected_before_sampling() {
        for text in [
            r#"{"min":51,"max":50}"#,
            r#"{"max":101}"#,
            r#"{"full_chance":1.1}"#,
            r#"{"full_chance":-0.01}"#,
            r#"{"multiplier":-1}"#,
        ] {
            assert!(!serde_json::from_str::<WorldQuality>(text).unwrap().valid());
        }
    }
}
