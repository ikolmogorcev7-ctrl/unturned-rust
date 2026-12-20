use crate::random::Rng;
pub(super) use native_engine::ground::WorldQuality;
use std::hash::{BuildHasher, RandomState};

pub(super) fn stream(seed: Option<u64>) -> Rng {
    Rng::new(seed.unwrap_or_else(|| RandomState::new().hash_one("world-loot")))
}
