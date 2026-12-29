//! Independent deterministic streams for local systems. The seed belongs to
//! the caller. Spawning loot must not change the order of sounds.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Advance by raw draws, not by arbitrary bounded samples: rejection
    /// in index() can use more than one draw for a non-power-of-two bound.
    pub(crate) fn advance(&mut self, draws: u64) {
        self.state = self
            .state
            .wrapping_add(draws.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    }

    pub fn next_u64(&mut self) -> u64 {
        self.advance(1);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    pub fn index(&mut self, exclusive: usize) -> usize {
        assert!(exclusive > 0);
        let exclusive = exclusive as u64;
        // Rejection removes modulo bias.
        let threshold = exclusive.wrapping_neg() % exclusive;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return (value % exclusive) as usize;
            }
        }
    }

    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        // Unity float Random.Range admits both endpoints. Native sampling uses
        // a closed 24-bit grid rather than claiming Unity RNG/output parity.
        let numerator = (self.next_u64() >> 40) as u32;
        let unit = numerator as f32 / 16_777_215.0;
        (min + (max - min) * unit).clamp(min, max)
    }
}
