//! Presentation consumes a read-only Life snapshot. SDK PlayerUI.pain,
//! UpdateOverlayColor and installed PlayerLifeUI.UpdateGrayscaleEffectPartial.
use crate::{
    gesture_menu::paint::packet,
    renderer::{Renderer, linear_channel},
};
use native_engine::life::Life;

#[derive(Default)]
pub(super) struct Feedback {
    revision: u64,
    pain: f32,
}

pub(super) struct Frame {
    pain: f32,
    gray: f32,
}

fn grayscale(health: u8, toughness: f32) -> f32 {
    if health >= 50 {
        return 0.;
    }
    (1. - f32::from(health) / 50.) * (1. - toughness * 0.75)
}

impl Feedback {
    pub fn update(&mut self, life: &Life, scaled_dt: f32) -> Frame {
        let event = life.pain();
        if self.revision != event.revision {
            self.revision = event.revision;
            self.pain = (f32::from(event.loss) / 40.).min(1.) * 0.75;
        }
        // The tint is submitted before decay. The current survival rules
        // have no skills, so mastery(1,3) is zero.
        let frame = Frame {
            pain: self.pain,
            gray: grayscale(life.vitals().health, 0.),
        };
        self.pain = (self.pain - scaled_dt).max(0.);
        frame
    }
}

impl Frame {
    pub(super) fn probe(frame: u64) -> Self {
        Self {
            gray: if frame % 160 < 120 { 0.65 } else { 0. },
            pain: if frame % 80 < 35 { 0.28 } else { 0. },
        }
    }
    fn tint(&self, size: [u32; 2]) -> Option<[u32; 32]> {
        (self.pain > 0.).then(|| {
            let [w, h] = size.map(|n| n as f32);
            let [r, g, b] = [191, 31, 31].map(linear_channel);
            packet([w, h], [0., 0., w, h], [r, g, b, self.pain], 0., 0.)
        })
    }

    pub fn submit(&self, renderer: &mut Renderer) -> Result<(), Box<dyn std::error::Error>> {
        renderer.set_health_effects(self.gray, self.tint(renderer.dimensions()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::life::Effect;

    #[test]
    fn threshold_is_per_hit_and_a_second_hit_replaces_the_fading_tint() {
        let mut life = Life::default();
        let mut feedback = Feedback::default();
        for _ in 0..3 {
            life.damage(5, false);
        }
        assert!(feedback.update(&life, 0.).tint([1, 1]).is_none());
        life.damage(40, false);
        let frame = feedback.update(&life, 0.25);
        let packet = frame.tint([3440, 1440]).unwrap().map(f32::from_bits);
        assert_eq!(&packet[..4], &[0., 0., 3440., 1440.]);
        assert_eq!(
            &packet[4..8],
            &[
                linear_channel(191),
                linear_channel(31),
                linear_channel(31),
                0.75
            ]
        );
        assert_eq!(feedback.update(&life, 0.).pain, 0.5);
        life.damage(6, false);
        life.damage(1, false);
        life.apply(Effect {
            health: 15,
            ..Default::default()
        });
        assert_eq!(feedback.update(&life, 0.2).pain, 6. / 40. * 0.75);
        assert_eq!(feedback.update(&life, 0.).pain, 0.);
    }

    #[test]
    fn healing_removes_grayscale_and_lethal_damage_uses_actual_loss() {
        let mut life = Life::default();
        let mut feedback = Feedback::default();
        life.damage(50, false);
        let frame = feedback.update(&life, 1.);
        assert_eq!((frame.gray, frame.pain), (0., 0.75));
        life.damage(1, false);
        assert!((feedback.update(&life, 0.).gray - 0.02).abs() < 1e-6);
        life.damage(24, false);
        assert_eq!(feedback.update(&life, 1.).gray, 0.5);
        assert_eq!(grayscale(25, 1.), 0.125);
        life.apply(Effect {
            health: 25,
            ..Default::default()
        });
        assert_eq!(feedback.update(&life, 0.).gray, 0.);
        life.damage(40, false);
        life.damage(100, false);
        let frame = feedback.update(&life, 0.);
        assert_eq!((frame.gray, frame.pain), (1., 0.1875));
    }
}
