use crate::random::Rng;
pub(super) use native_engine::ground::WorldQuality;
use std::hash::{BuildHasher, RandomState};

pub(super) fn stream(seed: Option<u64>) -> Rng {
    Rng::new(seed.unwrap_or_else(|| RandomState::new().hash_one("world-loot")))
}

pub(super) fn resolve_seed(
    ground: bool,
    rules: Option<u64>,
    requested: Option<u64>,
    smoke: bool,
) -> Result<Option<u64>, &'static str> {
    if !ground && requested.is_some() {
        return Err("--loot-seed requires a ground profile");
    }
    if matches!((rules,requested),(Some(r),Some(q)) if r!=q) {
        return Err("--loot-seed conflicts with gameplay rules");
    }
    Ok(rules.or(requested).or(smoke.then_some(0)))
}

#[test]
fn one_seed_for_loot_and_effects() {
    for smoke in [false, true] {
        for rules in [None, Some(7)] {
            for requested in [None, Some(7), Some(8)] {
                let actual = resolve_seed(true, rules, requested, smoke);
                if rules == Some(7) && requested == Some(8) {
                    assert!(actual.is_err());
                } else {
                    let seed = actual.unwrap();
                    assert_eq!(seed, rules.or(requested).or(smoke.then_some(0)));
                    if let Some(value) = seed {
                        let mut client = stream(seed);
                        let mut engine = native_engine::random::Rng::new(value);
                        let world = WorldQuality::default();
                        for _ in 0..100 {
                            assert_eq!(
                                world.spawn(None, &mut client),
                                world.spawn(None, &mut engine)
                            );
                        }
                    }
                }
            }
        }
        assert!(resolve_seed(false, None, Some(8), smoke).is_err());
    }
}
