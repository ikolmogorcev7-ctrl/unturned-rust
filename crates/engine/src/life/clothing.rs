//! Normal difficulty, without skills. Input is a snapshot of the worn pieces.
//! Write the resulting qualities back to their owners when committing a hit.
//! DamageTool.cs:463–580, Player.cs:1989–1999, Zombie.cs:2504–2673.
use super::{Cause, Hit};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Protection {
    pub quality: u8,
    pub armor: f32,
    pub explosion: f32,
}

impl Protection {
    fn wear(&mut self) -> f32 {
        self.quality = self.quality.saturating_sub(1);
        self.armor + (1. - self.armor) * (1. - f32::from(self.quality) / 100.)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clothing {
    pub hat: Option<Protection>,
    pub shirt: Option<Protection>,
    pub vest: Option<Protection>,
    pub pants: Option<Protection>,
}

#[derive(Clone, Copy, Debug)]
pub enum Region {
    Head,
    Torso,
    Arm,
    Leg,
}

#[derive(Clone, Copy, Debug)]
pub enum Swipe {
    Normal,
    Mega,
    Crawler,
    Sprinter,
}

impl Clothing {
    /// Damage already includes the weapon's multiplier for this region.
    pub fn bullet(&mut self, damage: f32, region: Region) -> Option<Hit> {
        if !damage.is_finite() || damage <= 0. {
            return None;
        }
        let wear = |piece: &mut Option<Protection>| piece.as_mut().map_or(1., Protection::wear);
        let multiplier = match region {
            Region::Head => wear(&mut self.hat),
            Region::Torso => wear(&mut self.vest) * wear(&mut self.shirt),
            Region::Arm => wear(&mut self.shirt),
            Region::Leg => wear(&mut self.pants),
        };
        Some(Hit {
            multiplier,
            ..Hit::new(Cause::Bullet, damage)
        })
    }

    /// The caller performs visibility and range queries. No direct-hit wear.
    pub fn explosion(&self, damage: f32, distance: f32, radius: f32) -> Option<Hit> {
        if !distance.is_finite()
            || !radius.is_finite()
            || distance < 0.
            || distance >= radius
            || !damage.is_finite()
            || damage <= 0.
        {
            return None;
        }
        let armor = [self.pants, self.shirt, self.vest, self.hat]
            .into_iter()
            .map(|p| p.map_or(1., |v| v.explosion))
            .sum::<f32>()
            / 4.;
        let fraction = distance / radius;
        Some(Hit {
            multiplier: (1. - fraction * fraction) * armor,
            ..Hit::new(Cause::Explosion, damage)
        })
    }

    pub fn swipe(&mut self, damage: u8, attack: Swipe) -> Hit {
        let first = match attack {
            Swipe::Normal => self.vest.as_mut().or(self.shirt.as_mut()),
            Swipe::Mega => self
                .hat
                .as_mut()
                .or(self.vest.as_mut())
                .or(self.shirt.as_mut()),
            Swipe::Crawler => self.pants.as_mut(),
            Swipe::Sprinter => self
                .vest
                .as_mut()
                .or(self.shirt.as_mut())
                .or(self.pants.as_mut()),
        };
        Hit::zombie((f32::from(damage) * first.map_or(1., Protection::wear)) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::life::Life;

    fn gear() -> Clothing {
        let piece = |armor| {
            Some(Protection {
                quality: 100,
                armor,
                explosion: armor,
            })
        };
        Clothing {
            vest: piece(0.65),
            shirt: piece(0.95),
            ..Default::default()
        }
    }

    #[test]
    fn torso_wears_two_pieces_before_the_bleed_threshold() {
        for (incoming, lost, bleeding) in [(32., 19, false), (33., 20, true)] {
            let mut worn = gear();
            let mut life = Life::default();
            let hit = worn.bullet(incoming, Region::Torso).unwrap();
            assert_eq!(life.hit(hit).unwrap().lost, lost);
            assert_eq!(life.vitals().bleeding, bleeding);
            assert_eq!(worn.vest.unwrap().quality, 99);
            assert_eq!(worn.shirt.unwrap().quality, 99);
        }
    }

    #[test]
    fn blast_and_swipe_have_different_protection_rules() {
        let mut worn = gear();
        let mut life = Life::default();
        assert!(worn.explosion(80., 8., 8.).is_none());
        let blast = worn.explosion(80., 4., 8.).unwrap();
        // SDK uses float at every step. 0.75f * 0.9f * 80f is
        // 53.999996 before FloorToInt, even though the decimal result is 54.
        assert_eq!(life.hit(blast).unwrap().lost, 53);
        assert_eq!(worn, gear());
        let hit = worn.swipe(20, Swipe::Normal);
        assert_eq!(life.hit(hit).unwrap().lost, 13);
        assert_eq!(life.vitals().immunity, 96);
        assert_eq!(worn.vest.unwrap().quality, 99);
        assert_eq!(worn.shirt.unwrap().quality, 100);
        assert_eq!(worn.swipe(20, Swipe::Crawler), Hit::zombie(20));
    }
}
