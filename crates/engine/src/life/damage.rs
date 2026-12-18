//! Accepted hits use the order in DamageTool.damagePlayer and PlayerLife.
//! Attackers resolve range, limb, armour and world permissions before submitting.
use super::{Effect, Life};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cause {
    Fall,
    Zombie,
    Bullet,
    Explosion,
    Melee,
    Trap,
    Animal,
    Vehicle,
    Fire,
    Acid,
    Freezing,
    Other,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Bleeding {
    #[default]
    Normal,
    Never,
    Always,
    Heal,
}

/// DamageTool floors attack damage after modifiers. Fall velocity is rounded
/// separately. No assumptions about the weapon, enemy type or blast radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub cause: Cause,
    pub damage: f32,
    pub multiplier: f32,
    pub bleeding: Bleeding,
    pub broken: Option<bool>,
    pub infection: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Impact {
    pub cause: Cause,
    pub lost: u8,
    pub killed: bool,
    pub new_fracture: bool,
}

impl Hit {
    pub fn new(cause: Cause, damage: f32) -> Self {
        Self {
            cause,
            damage,
            multiplier: 1.,
            bleeding: Bleeding::Normal,
            broken: None,
            infection: 0,
        }
    }

    /// Zombie.cs:2671–2673 uses the already scaled swipe damage and integer division.
    pub fn zombie(swipe: u8) -> Self {
        Self {
            infection: swipe / 3,
            ..Self::new(Cause::Zombie, f32::from(swipe))
        }
    }

    pub fn landing(vy: f32) -> Option<Self> {
        (vy.is_finite() && vy < -22.).then(|| Self {
            broken: Some(true),
            ..Self::new(Cause::Fall, (-vy).min(101.).round_ties_even())
        })
    }
}

impl Life {
    pub fn hit(&mut self, hit: Hit) -> Option<Impact> {
        let amount = hit.damage * hit.multiplier;
        if !self.alive() || hit.damage <= 0. || !amount.is_finite() || amount < 1. {
            return None;
        }
        let amount = amount.floor().min(255.) as u8;
        let before = self.stats;
        match hit.bleeding {
            Bleeding::Always | Bleeding::Heal => self.apply(Effect {
                bleeding: Some(hit.bleeding == Bleeding::Always),
                ..Default::default()
            }),
            _ => {}
        }
        self.damage(amount, hit.bleeding == Bleeding::Normal);
        if let Some(broken) = hit.broken {
            self.stats.broken = broken;
            if broken {
                self.last.fracture = self.frame;
            }
        }
        if self.alive() {
            self.stats.immunity = self.stats.immunity.saturating_sub(hit.infection);
        }
        Some(Impact {
            cause: hit.cause,
            lost: before.health - self.stats.health,
            killed: !self.alive(),
            new_fracture: !before.broken && self.stats.broken,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attacks_share_one_threshold_after_scaling_and_do_not_stack_for_it() {
        let mut life = Life::default();
        let mut bullet = Hit::new(Cause::Bullet, 39.9);
        bullet.multiplier = 0.5;
        assert_eq!(life.hit(bullet).unwrap().lost, 19);
        assert_eq!(life.hit(Hit::zombie(15)).unwrap().lost, 15);
        assert_eq!(life.vitals().immunity, 95);
        assert!(!life.vitals().bleeding);
        bullet.damage = 40.;
        assert_eq!(life.hit(bullet).unwrap().lost, 20);
        assert!(life.vitals().bleeding && !life.vitals().broken);
        let kill = life.hit(Hit::new(Cause::Explosion, 300.)).unwrap();
        assert_eq!(kill.lost, 46);
        assert!(kill.killed);
        assert!(life.hit(bullet).is_none());
    }

    #[test]
    fn source_modifiers_are_independent_and_rejected_hits_have_no_effect() {
        let mut life = Life::default();
        let mut trap = Hit::new(Cause::Trap, 10.);
        trap.broken = Some(true);
        assert!(life.hit(trap).unwrap().new_fracture);
        assert!(!life.vitals().bleeding);
        let mut blast = Hit::new(Cause::Explosion, 30.);
        blast.bleeding = Bleeding::Never;
        life.hit(blast).unwrap();
        assert!(!life.vitals().bleeding);
        let mut cut = Hit::new(Cause::Melee, 1.);
        cut.bleeding = Bleeding::Always;
        life.hit(cut).unwrap();
        assert!(life.vitals().bleeding);
        cut.bleeding = Bleeding::Heal;
        cut.broken = Some(false);
        for amount in [0., -5., 0.99, f32::NAN, f32::INFINITY] {
            assert!(
                life.hit(Hit {
                    damage: amount,
                    ..cut
                })
                .is_none()
            );
        }
        assert!(life.vitals().bleeding && life.vitals().broken);
        life.hit(cut).unwrap();
        assert!(!life.vitals().bleeding && !life.vitals().broken);
    }
}
