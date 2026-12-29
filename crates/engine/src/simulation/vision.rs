//! PlayerMovement.cs 930–941 and 1605, PlayerLook.cs 854–865,
//! PlayerEquipment.cs 2902–2912 and 3086–3115. Five independent rolls per
//! Vision notification. This stream never consumes audio or loot randomness.
use crate::life::Vision;
use crate::random::Rng;
use std::hash::{BuildHasher, RandomState};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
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

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisionInput {
    pub controls: Controls,
    revision: u64,
    rng: Rng,
}

/// One independent mapping sequence for a local connection. The host
/// counts doses, while the seed and physical input stay in the window.
/// The most recent controls do not depend on which images were displayed.
pub struct VisionSequence {
    initial: Rng,
}

impl VisionSequence {
    pub fn new(seed: Option<u64>) -> Self {
        Self {
            initial: VisionInput::new(seed).rng,
        }
    }

    /// The five index(4) draws never reject. Seek directly to the last
    /// active mapping, even if a large transfer skipped several doses.
    /// Expiry and a return to a fresh life do not advance this sequence.
    pub fn at(&self, doses: u64, vision: Vision) -> Option<VisionInput> {
        let active = vision.remaining != 0;
        let skipped = doses.checked_sub(u64::from(active))?;
        let mut rng = self.initial.clone();
        rng.advance(skipped.wrapping_mul(5));
        let controls = Controls::sample(|| active && rng.index(4) == 0);
        Some(VisionInput {
            controls,
            revision: vision.revision,
            rng,
        })
    }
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

    /// A resumed mapping belongs to the last notification of this life.
    /// No reroll is performed on open, even during an active dose.
    pub fn valid_for(&self, vision: Vision) -> bool {
        let c = self.controls;
        self.revision == vision.revision
            && [c.right, c.forward, c.yaw, c.pitch]
                .into_iter()
                .all(|n| n.abs() == 1.)
            && (vision.remaining != 0 || c == Controls::sample(|| false))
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
    fn skip_expiry_repeated_revision_and_a_new_life_without_resampling() {
        for seed in [0, 2, 71, u64::MAX] {
            let stream = VisionSequence::new(Some(seed));
            let mut reference = VisionInput::new(Some(seed));
            let mut doses = 0;
            assert!(
                stream
                    .at(
                        0,
                        Vision {
                            remaining: 1,
                            revision: 1
                        }
                    )
                    .is_none()
            );
            for (revision, remaining, is_dose) in [
                (0, 0, false),
                (1, 3, true),
                (1, 2, false),
                (2, 0, false),
                (3, 7, true),
                (4, 7, true),
                (0, 0, false),
                (1, 4, true),
                (2, 0, false),
                (3, 1, true),
            ] {
                let v = Vision {
                    revision,
                    remaining,
                };
                reference.update(v);
                doses += u64::from(is_dose);
                for _ in 0..2 {
                    let arrived = stream.at(doses, v).unwrap();
                    assert!(arrived.valid_for(v));
                    assert_eq!(arrived, reference);
                }
            }
            // The controls and the future stream match after skipping many
            // deliveries. A delayed image cannot require a linear replay.
            for revision in 4..=1027 {
                reference.update(Vision {
                    remaining: 2,
                    revision,
                });
            }
            assert_eq!(
                stream
                    .at(
                        doses + 1024,
                        Vision {
                            remaining: 2,
                            revision: 1027
                        }
                    )
                    .unwrap(),
                reference
            );
        }
    }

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
    fn restored_controls_keep_the_next_five_rolls_and_reject_stale_mappings() {
        let mut live = VisionInput::new(Some(81));
        let active = Vision {
            revision: 1,
            remaining: 40,
        };
        live.update(active);
        let mut resumed: VisionInput =
            serde_json::from_slice(&serde_json::to_vec(&live).unwrap()).unwrap();
        assert!(resumed.valid_for(active));
        assert!(!resumed.valid_for(Vision::default()));
        for (revision, remaining) in [(1, 39), (2, 0), (3, 32), (4, 25), (5, 0)] {
            let v = Vision {
                revision,
                remaining,
            };
            assert_eq!(live.update(v), resumed.update(v));
            assert_eq!(live, resumed);
            assert!(resumed.valid_for(v));
        }
        let idle = Vision {
            revision: 5,
            remaining: 0,
        };
        resumed.controls.swap = true;
        assert!(!resumed.valid_for(idle));
        resumed.controls.right = 0.5;
        assert!(!resumed.valid_for(Vision {
            remaining: 1,
            ..idle
        }));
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
