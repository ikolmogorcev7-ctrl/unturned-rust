//! Definition-owned clip selection from pinned U3 SDK
//! c8f74c43e229e0510f246b17c0650c050ae0d203, paths under
//! Assets/Runtime/Assembly-CSharp/Unturned/:
//! - ModHooks/OneShotAudioDefinition.cs:18-65,79-99 (blob SHA-256
//!   3a66e5ca120345899663f6d1a5b1c5681424baafc31b4f67c7594c36ee6cfef6).
//! - Player/PlayerMovement.cs:783-804,817-839 (nonnull selection precedes
//!   volume multiplication and pitch randomization).
//!
//! See repository LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! The source reshuffle excludes the *previous final slot*, not all references
//! equal to its AudioClip. Duplicate IDs and null slots must remain distinct
//! slots; they can still produce identical adjacent clip identities. One mutable
//! Definition must be shared by every binding to the same source definition.
//! Selecting performs no I/O, DSP, allocation, or queue operation. A nonnull
//! result establishes logical handling independently of native queue acceptance.
//!
//! Native SplitMix64 and its sampling are deterministic for tests/replays, not
//! bit-identical to UnityEngine.Random. A caller may share one RNG across all
//! definitions, matching the source's shared random-stream ownership.

use super::mixer::ClipId;

const MAX_SLOTS: usize = 128;

#[derive(Debug)]
pub(crate) struct Definition {
    /// Runtime source mutates its own clips list when shuffling; this is the
    /// corresponding owned, compact list, including duplicate/null slots.
    slots: Box<[Option<ClipId>]>,
    /// None means the source's initial shuffledClipIndex=-1.
    next: Option<usize>,
    volume: f32,
    min_pitch: f32,
    max_pitch: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Selected {
    pub clip: ClipId,
    /// Authored multiplier; the motion event gain is applied by the caller.
    pub volume: f32,
    pub pitch: f32,
}

impl Definition {
    /// These are explicit native playback limits, not limits inferred from
    /// Unity's serialized representation. Unsupported values return an error.
    pub(crate) fn new(
        slots: Vec<Option<ClipId>>,
        volume: f32,
        min_pitch: f32,
        max_pitch: f32,
    ) -> Result<Self, String> {
        if slots.len() > MAX_SLOTS {
            return Err("Audio definition exceeds 128 authored clip slots".into());
        }
        if !volume.is_finite() || !(0.0..=16.0).contains(&volume) {
            return Err("Audio definition volume must be finite and in 0..=16".into());
        }
        if !min_pitch.is_finite()
            || !max_pitch.is_finite()
            || !(0.25..=4.0).contains(&min_pitch)
            || !(0.25..=4.0).contains(&max_pitch)
            || min_pitch > max_pitch
        {
            return Err("Audio definition pitch must be ordered, finite and in 0.25..=4".into());
        }
        Ok(Self {
            slots: slots.into_boxed_slice(),
            next: None,
            volume,
            min_pitch,
            max_pitch,
        })
    }

    pub(crate) fn select(&mut self, rng: &mut Rng) -> Option<Selected> {
        let clip = match self.slots.len() {
            0 => None,
            1 => self.slots[0],
            // Source deliberately permits repeats for a two-slot definition.
            2 => self.slots[rng.index(2)],
            count => {
                let index = match self.next {
                    None => {
                        // Durstenfeld/Fisher-Yates, inclusive destination.
                        for destination in (1..count).rev() {
                            self.slots.swap(rng.index(destination + 1), destination);
                        }
                        0
                    }
                    Some(index) if index >= count => {
                        // Preserve the exact source positional policy. Do not
                        // replace this with an identity comparison/dedup loop.
                        self.slots.swap(0, rng.index(count - 1));
                        for destination in (2..count).rev() {
                            self.slots.swap(1 + rng.index(destination), destination);
                        }
                        0
                    }
                    Some(index) => index,
                };
                self.next = Some(index + 1);
                self.slots[index]
            }
        }?;
        // PlayerMovement returns before RandomizePitch when the slot is null.
        // The consumed null slot still advances the definition's cycle.
        Some(Selected {
            clip,
            volume: self.volume,
            pitch: rng.pitch(self.min_pitch, self.max_pitch),
        })
    }
}

/// A separate stream owned by the caller; never used from the audio callback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rng {
    state: u64,
}

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    fn index(&mut self, exclusive: usize) -> usize {
        debug_assert!((1..=MAX_SLOTS).contains(&exclusive));
        let exclusive = exclusive as u64;
        // Rejection removes modulo bias. All actual bounds are at most128,
        // so rejection probability is less than128/2^64 per sample.
        let threshold = exclusive.wrapping_neg() % exclusive;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return (value % exclusive) as usize;
            }
        }
    }

    fn pitch(&mut self, min: f32, max: f32) -> f32 {
        // Unity float Random.Range admits both endpoints. Native sampling uses
        // a closed24-bit grid rather than claiming Unity RNG/output parity.
        let numerator = (self.next_u64() >> 40) as u32;
        let unit = numerator as f32 / 16_777_215.0;
        (min + (max - min) * unit).clamp(min, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(slots: &[Option<u16>]) -> Definition {
        Definition::new(
            slots.iter().map(|slot| slot.map(ClipId)).collect(),
            0.75,
            0.95,
            1.05,
        )
        .unwrap()
    }

    #[test]
    fn rejects_unsupported_slots_gain_and_pitch_before_selection() {
        assert!(Definition::new(vec![None; 128], 0.0, 0.25, 4.0).is_ok());
        assert!(Definition::new(vec![None; 129], 1.0, 1.0, 1.0).is_err());
        for volume in [f32::NAN, f32::INFINITY, -0.01, 16.01] {
            assert!(Definition::new(vec![], volume, 1.0, 1.0).is_err());
        }
        for (min, max) in [
            (f32::NAN, 1.0),
            (1.0, f32::INFINITY),
            (0.24, 1.0),
            (1.0, 4.01),
            (1.01, 1.0),
        ] {
            assert!(Definition::new(vec![], 1.0, min, max).is_err());
        }
    }

    #[test]
    fn empty_and_single_null_slots_do_not_consume_randomness() {
        let mut rng = Rng::new(1);
        let unchanged = rng.clone();
        for mut definition in [definition(&[]), definition(&[None])] {
            for _ in 0..8 {
                assert_eq!(definition.select(&mut rng), None);
            }
        }
        assert_eq!(rng, unchanged);
    }

    #[test]
    fn single_clip_preserves_multiplier_and_uses_authored_pitch_range() {
        let mut definition = definition(&[Some(41)]);
        let mut rng = Rng::new(2);
        let initial_rng = rng.clone();
        let mut different_pitches = false;
        let mut previous = None;
        for _ in 0..128 {
            let selected = definition.select(&mut rng).unwrap();
            assert_eq!(selected.clip, ClipId(41));
            assert_eq!(selected.volume, 0.75);
            assert!((0.95..=1.05).contains(&selected.pitch));
            if previous.is_some_and(|pitch| selected.pitch != pitch) {
                different_pitches = true;
            }
            previous = Some(selected.pitch);
        }
        assert_ne!(rng, initial_rng);
        assert!(different_pitches);
    }

    #[test]
    fn two_clips_can_repeat_and_null_choice_does_not_retry() {
        let mut rng = Rng::new(3);
        let mut pair = definition(&[Some(0), Some(1)]);
        let mut previous = None;
        let mut repeat = false;
        let mut seen = [false; 2];
        for _ in 0..128 {
            let clip = pair.select(&mut rng).unwrap().clip;
            repeat |= previous == Some(clip);
            seen[usize::from(clip.0)] = true;
            previous = Some(clip);
        }
        assert!(repeat);
        assert_eq!(seen, [true; 2]);

        let mut nullable = definition(&[None, Some(7)]);
        let mut nulls = 0;
        let mut audible = 0;
        for _ in 0..128 {
            match nullable.select(&mut rng) {
                None => nulls += 1,
                Some(selected) => {
                    assert_eq!(selected.clip, ClipId(7));
                    audible += 1;
                }
            }
        }
        assert!(nulls > 0 && audible > 0);
    }

    #[test]
    fn unique_large_definitions_visit_every_slot_and_avoid_boundary_repeat() {
        for count in [3, 4, 17, 128] {
            let slots: Vec<_> = (0..count).map(Some).collect();
            let mut definition = definition(&slots);
            let mut rng = Rng::new(4);
            let mut last = None;
            for _ in 0..16 {
                let mut cycle = Vec::new();
                for position in 0..count {
                    let clip = definition.select(&mut rng).unwrap().clip;
                    if position == 0 {
                        assert_ne!(Some(clip), last);
                    }
                    cycle.push(clip.0);
                    last = Some(clip);
                }
                cycle.sort_unstable();
                assert_eq!(cycle, (0..count).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn null_slot_advances_cycle_and_does_not_consume_pitch_sample() {
        let mut definition = definition(&[Some(1), None, Some(2), Some(3)]);
        let mut rng = Rng::new(5);
        // Initialize/shuffle, then use an interior cycle position to isolate
        // selection from the RNG work required to start or reshuffle a cycle.
        let _ = definition.select(&mut rng);
        definition.slots[1] = None;
        let before = rng.clone();
        assert_eq!(definition.select(&mut rng), None);
        assert_eq!(definition.next, Some(2));
        assert_eq!(rng, before);
    }

    #[test]
    fn duplicate_clip_slots_keep_multiplicity_and_can_repeat_across_cycles() {
        let mut definition = definition(&[Some(8), Some(8), Some(9)]);
        let mut rng = Rng::new(6);
        let mut prior = None;
        let mut identity_repeat_at_boundary = false;
        for _ in 0..128 {
            let mut cycle = [0; 3];
            for (position, slot) in cycle.iter_mut().enumerate() {
                let clip = definition.select(&mut rng).unwrap().clip;
                if position == 0 {
                    identity_repeat_at_boundary |= prior == Some(clip);
                }
                *slot = clip.0;
                prior = Some(clip);
            }
            cycle.sort_unstable();
            assert_eq!(cycle, [8, 8, 9]);
        }
        assert!(identity_repeat_at_boundary);
    }

    #[test]
    fn nullable_shuffled_definition_preserves_one_null_in_each_cycle() {
        let mut definition = definition(&[None, Some(4), Some(5)]);
        let mut rng = Rng::new(7);
        for _ in 0..32 {
            let mut cycle: Vec<_> = (0..3)
                .map(|_| definition.select(&mut rng).map(|selected| selected.clip.0))
                .collect();
            cycle.sort_unstable();
            assert_eq!(cycle, [None, Some(4), Some(5)]);
        }
    }

    #[test]
    fn definition_cycle_state_is_not_shared_between_different_definitions() {
        let mut first = definition(&[Some(0), Some(1), Some(2)]);
        let mut second = definition(&[Some(3), Some(4), Some(5)]);
        let mut rng = Rng::new(8);
        let _ = first.select(&mut rng);
        assert_eq!(first.next, Some(1));
        assert_eq!(second.next, None);
        let _ = second.select(&mut rng);
        assert_eq!(first.next, Some(1));
        assert_eq!(second.next, Some(1));
    }

    #[test]
    fn native_rng_and_selection_are_repeatable_without_unity_sequence_claim() {
        let mut rng = Rng::new(0);
        assert_eq!(rng.next_u64(), 0xe220_a839_7b1d_cdaf);
        let mut first = definition(&[Some(1), None, Some(2), Some(1)]);
        let mut second = definition(&[Some(1), None, Some(2), Some(1)]);
        let mut first_rng = Rng::new(9);
        let mut second_rng = Rng::new(9);
        for _ in 0..256 {
            assert_eq!(first.select(&mut first_rng), second.select(&mut second_rng));
        }
        assert_eq!(first_rng, second_rng);
    }
}
