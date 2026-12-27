//! PlayerMovement.cs 930–941 and 1605, PlayerLook.cs 854–865,
//! PlayerEquipment.cs 2902–2912 and 3086–3115. Five independent rolls per
//! Vision notification. This stream never consumes audio or loot randomness.
use crate::random::Rng;
use native_engine::life::Vision;
use std::hash::{BuildHasher, RandomState};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controls {
    pub right: f32,
    pub forward: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub swap: bool,
}

impl Controls {
    fn sample(mut roll: impl FnMut() -> bool) -> Self {
        let mut sign = || if roll() { -1. } else { 1. };
        Self {
            right: sign(),
            forward: sign(),
            yaw: sign(),
            pitch: sign(),
            swap: roll(),
        }
    }
}

pub struct VisionInput {
    pub controls: Controls,
    revision: u64,
    rng: Rng,
}

impl VisionInput {
    pub fn new(seed: Option<u64>) -> Self {
        let seed = seed.map_or_else(
            || RandomState::new().hash_one("vision"),
            |s| s ^ 0x5649_5349_4f4e,
        );
        Self {
            controls: Controls::sample(|| false),
            revision: 0,
            rng: Rng::new(seed),
        }
    }

    /// Expiry and another dose may both change the mapping in one tick.
    /// Always consume both notifications, but apply only the net swap.
    pub fn finish_tick(&mut self, before_dose: Vision, after_dose: Vision) -> bool {
        let expired = self.update(before_dose);
        let applied = self.update(after_dose);
        expired != applied
    }

    /// Returns whether physical buttons changed roles. Countdown alone
    /// leaves the mapping intact. A weaker repeated dose still rerolls it.
    pub fn update(&mut self, vision: Vision) -> bool {
        if self.revision == vision.revision {
            return false;
        }
        let old = self.controls.swap;
        self.revision = vision.revision;
        self.controls = Controls::sample(|| vision.remaining != 0 && self.rng.index(4) == 0);
        old != self.controls.swap
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_five_decisions_are_independent() {
        for mask in 0..32_u8 {
            let mut bits = (0..5).map(|i| mask & (1 << i) != 0);
            let c = Controls::sample(|| bits.next().unwrap());
            assert!(bits.next().is_none());
            for (i, v) in [c.right, c.forward, c.yaw, c.pitch].into_iter().enumerate() {
                assert_eq!(v, if mask & (1 << i) == 0 { 1. } else { -1. });
            }
            assert_eq!(c.swap, mask & 16 != 0);
        }
    }

    #[test]
    fn rerolls_only_on_doses_and_restores_without_randomness() {
        let mut v = VisionInput::new(Some(81));
        let base = v.controls;
        let mut before = v.rng.clone();
        let mut vision = Vision {
            revision: 1,
            remaining: 40,
        };
        let swap = v.update(vision);
        assert_eq!(swap, v.controls.swap);
        assert_ne!(before, v.rng);
        before = v.rng.clone();
        let current = v.controls;
        vision.remaining = 39;
        assert!(!v.update(vision));
        assert_eq!(v.controls, current);
        assert_eq!(v.rng, before);
        vision.revision += 1;
        v.update(vision);
        assert_ne!(v.rng, before);
        before = v.rng.clone();
        let was_swapped = v.controls.swap;
        assert_eq!(
            v.update(Vision {
                revision: 3,
                remaining: 0
            }),
            was_swapped
        );
        assert_eq!(v.controls, base);
        assert_eq!(v.rng, before);
        v.update(vision);
        v.update(Vision::default());
        assert_eq!(v.controls, base);
    }
}
