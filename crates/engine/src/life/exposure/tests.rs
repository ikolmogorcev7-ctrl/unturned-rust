use super::*;
use crate::life::Consumable;
use serde_json::Value;

fn step(life: &mut Life, env: Environment) {
    for _ in 0..5 {
        life.begin_tick(Default::default(), env);
        life.finish_tick(false, false, None);
        if life.equipment_frame() || !life.alive() {
            return;
        }
    }
    panic!("expected an input boundary");
}

fn snow() -> Environment {
    Environment {
        in_snow: true,
        exposure: Exposure {
            snow_affects_temperature: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn repeated_vision_refreshes_even_at_same_strength_and_zero_is_inert() {
    let mut l = Life::default();
    let dose = |n| Consumable {
        vision: n,
        ..Default::default()
    };
    l.consume(dose(3), 0);
    for _ in 0..12 {
        step(&mut l, Environment::default());
    }
    assert_eq!(
        l.vision(),
        Vision {
            remaining: 3,
            revision: 1
        }
    );
    l.consume(dose(1), 100);
    for _ in 0..12 {
        step(&mut l, Environment::default());
    }
    assert_eq!(
        l.vision(),
        Vision {
            remaining: 3,
            revision: 2
        }
    );
    l.consume(dose(0), 100);
    step(&mut l, Environment::default());
    assert_eq!(
        l.vision(),
        Vision {
            remaining: 2,
            revision: 2
        }
    );
    for _ in 0..26 {
        step(&mut l, Environment::default());
    }
    assert_eq!(
        l.vision(),
        Vision {
            remaining: 0,
            revision: 3
        }
    );
    l.consume(dose(10), 50);
    l.damage(100, false);
    let at_death = l.clone();
    step(&mut l, snow());
    l.consume(dose(40), 100);
    assert_eq!(l, at_death);
}

#[test]
fn heat_stacks_and_is_spent_before_the_temperature_query() {
    let mut l = Life::default();
    let pack = Consumable {
        warmth: 2,
        ..Default::default()
    };
    l.consume(pack, 0);
    assert_eq!(l.vitals().temperature, Temperature::None);
    step(&mut l, snow());
    assert_eq!(l.vitals().temperature, Temperature::Warm);
    l.consume(pack, 5);
    assert_eq!(l.warmth(), 3);
    for _ in 0..2 {
        step(&mut l, snow());
    }
    for _ in 0..300 {
        step(&mut l, snow());
        assert_eq!(l.vitals().temperature, Temperature::Cold);
    }
    step(&mut l, snow());
    assert_eq!(l.vitals().temperature, Temperature::Freezing);
    assert_eq!(l.vitals().health, 96);
}

#[test]
fn freeze_damage_has_its_own_clock_and_counts_each_body_region_once() {
    for swimming in [false, true] {
        for mask in 0..8u8 {
            let mut env = snow();
            env.exposure = Exposure {
                swimming,
                shirt_or_vest: mask & 1 != 0,
                pants: mask & 2 != 0,
                hat: mask & 4 != 0,
                ..env.exposure
            };
            let mut l = Life::default();
            for _ in 0..if swimming { 25 } else { 75 } {
                step(&mut l, env);
            }
            assert_eq!(l.vitals().health, 100);
            step(&mut l, env);
            let damage = (4 - mask.count_ones() as u8) * if swimming { 2 } else { 1 };
            assert_eq!(l.vitals().health, 100 - damage);
            assert!(!l.vitals().bleeding);
        }
    }
    let mut env = snow();
    env.exposure.snow_affects_temperature = false;
    let mut l = Life::default();
    for _ in 0..151 {
        step(&mut l, env);
    }
    assert_eq!(
        (l.vitals().temperature, l.vitals().food),
        (Temperature::None, 99)
    );
}

#[test]
fn acid_and_fire_share_damage_clock_but_only_fire_leaves_warmth() {
    let mut l = Life::default();
    let mut env = snow();
    env.exposure.source = HeatSource::Acid;
    for _ in 0..11 {
        step(&mut l, env);
    }
    assert_eq!(l.vitals().health, 90);
    assert_eq!(l.timers.last_warm, None);
    env.exposure.source = HeatSource::Burning;
    for _ in 0..10 {
        step(&mut l, env);
    }
    assert_eq!(l.vitals().health, 90);
    step(&mut l, env);
    assert_eq!(l.vitals().health, 80);
    step(&mut l, snow());
    assert_eq!(l.vitals().temperature, Temperature::Cold);
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}
fn amount(v: &Value) -> u64 {
    v.as_u64().unwrap()
}
fn check_temperature(t: Temperature, p: &Value) {
    assert_eq!(
        serde_json::to_value(t).unwrap(),
        p["temperature"].as_str().unwrap().to_ascii_lowercase()
    );
}

// The offline table isolates each timer from deaths by environmental damage.
// Simulate temperature alone here and test actual HP separately above.
fn heat_cases(cases: &[Value], items: &Value) -> usize {
    let mut count = 0;
    for case in cases {
        let kind = case["id"].to_string();
        let duration = amount(&items[&kind]["stats"]["warmth"]);
        let mode = case["variant"].as_str().unwrap();
        let mut life = Life::default();
        let mut current = Temperature::None;
        if mode == "stack" {
            life.timers.last_warm = Some(0);
            life.timers.warmth = amount(&case["initial"]) as u32;
            current = Temperature::Warm;
        }
        life.dose(0, duration as u32);
        let mut env = snow();
        env.in_snow = mode.starts_with("snow");
        let gear = mode == "snow_gear";
        env.exposure = Exposure {
            swimming: mode == "snow_swim",
            covered: mode == "snow_roof",
            shirt_or_vest: gear,
            pants: gear,
            hat: gear,
            ..env.exposure
        };
        let mut now = 0;
        for p in rows(&case["checkpoints"]) {
            let mut changed = false;
            while now < amount(&p["tick"]) {
                now += 1;
                env.exposure.source = match mode {
                    "fire" if now <= 2 => HeatSource::Burning,
                    "acid" if now <= 2 => HeatSource::Acid,
                    "bubble" if now <= duration + 1 => HeatSource::Warm,
                    _ => HeatSource::None,
                };
                let (next, _) = life.timers.temperature(now, env);
                changed = next != current;
                current = next;
            }
            check_temperature(current, p);
            assert_eq!(p["notify"], changed);
            assert_eq!(p["heat"], life.warmth());
            assert_eq!(p["last_cover"].as_u64(), life.timers.last_cover);
            assert_eq!(p["last_warm"].as_u64(), life.timers.last_warm);
            count += 1;
        }
    }
    count
}

fn vision_cases(cases: &[Value], items: &Value) -> usize {
    let mut count = 0;
    for case in cases {
        let kind = case["id"].to_string();
        let mut l = Life::default();
        l.dose(amount(&case["previous"]) as u8, 0);
        l.dose(amount(&items[&kind]["stats"]["vision"]) as u8, 0);
        for p in rows(&case["checkpoints"]) {
            let mut notify = Some(true);
            while l.frame < amount(&p["tick"]) {
                let prior = l.vision();
                step(&mut l, Environment::default());
                notify =
                    (l.vision().revision != prior.revision).then_some(l.vision().remaining > 0);
            }
            assert_eq!(p["vision"], l.vision().remaining);
            assert_eq!(p["last_view"], l.timers.last_view);
            assert_eq!(p["notify"].as_bool(), notify);
            count += 1;
        }
    }
    count
}

fn combined_cases(cases: &[Value], items: &Value) -> usize {
    let mut count = 0;
    for case in cases {
        let mut l = Life::default();
        let mut tick = 0;
        for p in rows(&case["checkpoints"]) {
            while tick < amount(&p["tick"]) {
                step(&mut l, Environment::default());
                tick += 1;
            }
            for event in rows(&p["events"]) {
                let name = event.as_str().unwrap();
                if let Some(id) = name.strip_prefix("Use") {
                    let stats = &items[id]["stats"];
                    l.dose(
                        amount(&stats["vision"]) as u8,
                        amount(&stats["warmth"]) as u32,
                    );
                } else if name == "death" {
                    l.damage(100, false);
                } else if name == "life_stats" {
                    l = Life::default();
                }
            }
            assert_eq!(p["heat"], l.warmth());
            assert_eq!(p["vision"], l.vision().remaining);
            assert_eq!(p["alive"], l.alive());
            check_temperature(l.vitals().temperature, p);
            count += 1;
        }
    }
    count
}

#[test]
#[ignore = "local CONTENT-055 timed reference"]
fn local_effect_clocks() {
    let raw = std::fs::read(std::env::var_os("NATIVE_EFFECT_CASES").unwrap()).unwrap();
    assert_eq!(raw.len(), 3_587_402);
    let data: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(data["task"], "CONTENT-055");
    let clocks = &data["clocks"];
    let items = &data["by_id"];
    assert_eq!(heat_cases(rows(&clocks["warmth"]), items), 472);
    assert_eq!(vision_cases(rows(&clocks["vision"]), items), 1440);
    assert_eq!(combined_cases(rows(&clocks["combined"]), items), 122);
}

#[test]
fn skipped_vision_frames_match_single_steps_even_for_a_resumed_overdue_timer() {
    for age in [0, 1, 11, 12, 13, 35, 100] {
        for amount in [0, 1, 2, 12, u8::MAX] {
            let at = 100;
            let source = Timers {
                vision: Vision {
                    remaining: amount,
                    revision: u64::MAX,
                },
                last_view: at - age,
                ..Timers::default()
            };
            let mut reference = source.clone();
            for frame in at..=at + 3400 {
                if frame != at {
                    reference.advance_vision(frame);
                }
                let mut skipped = source.clone();
                skipped.elapsed_vision(at, frame);
                assert_eq!(
                    skipped, reference,
                    "amount {amount}, age {age}, frame {frame}"
                );
            }
            let mut long = source;
            long.elapsed_vision(at, u64::MAX);
            assert_eq!(long, reference);
        }
    }
}
