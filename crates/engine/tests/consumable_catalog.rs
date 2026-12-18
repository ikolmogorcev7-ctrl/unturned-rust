//! Cross-check immediate no-skill effects against a separate local export.
//! This does not cover secondary rewards, hallucinations, warmth, or explosions.
use native_engine::life::{Consumable, Effect, Life, WaterKind};
use serde_json::Value;

#[test]
#[ignore = "set NATIVE_CONSUMABLES to the directory containing catalog.json and interface.json"]
fn compare_immediate_effects_to_local_catalog() {
    let dir = std::path::PathBuf::from(std::env::var_os("NATIVE_CONSUMABLES").unwrap());
    let load = |name| -> Value {
        serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
    };
    let catalog = load("catalog.json");
    let ui = load("interface.json");
    let mut ids = std::collections::BTreeSet::new();
    let mut count = 0;
    for item in catalog["items"].as_array().unwrap() {
        let id = item["id"].to_string();
        let card = &ui["by_id"][&id];
        let guid = item["guid"].as_str().unwrap();
        assert!(ids.insert(id.clone()));
        assert_eq!(card["guid"], guid);
        assert_eq!(ui["by_guid"][guid], id);
        let fields = &item["fields"];
        let value = |key: &str| fields[key].as_str().unwrap_or("0").parse::<u8>().unwrap();
        let immediate = Consumable {
            health: value("health"),
            food: value("food"),
            water: value("water"),
            virus: value("virus"),
            disinfectant: value("disinfectant"),
            energy: value("energy"),
            warmth: fields["warmth"].as_str().unwrap_or("0").parse().unwrap(),
            vision: value("vision"),
            oxygen: value("oxygen"),
            bleeding: (fields["bleeding_modifier"] == "Heal").then_some(false),
            broken: (fields["bones_modifier"] == "Heal").then_some(false),
        };
        let variants = card["variants"].as_object().unwrap();
        assert_eq!(variants.len(), 4);
        for (variant, example) in variants {
            for (name, initial) in ui["before"].as_object().unwrap() {
                let delta = |k: &str| i16::try_from(initial[k].as_i64().unwrap() - 100).unwrap();
                let mut life = Life::default();
                life.apply(Effect {
                    health: delta("health"),
                    food: delta("food"),
                    water: delta("water"),
                    immunity: delta("immunity"),
                    stamina: delta("stamina"),
                    oxygen: delta("oxygen"),
                    bleeding: initial["bleeding"].as_bool(),
                    broken: initial["broken"].as_bool(),
                });
                if item["type"] == "Refill" {
                    let mut contents = match variant.as_str() {
                        "EMPTY" => WaterKind::Empty,
                        "CLEAN" => WaterKind::Clean,
                        "DIRTY" => WaterKind::Dirty,
                        "SALTY" => WaterKind::Salty,
                        _ => panic!("Unknown water type"),
                    };
                    let drink = contents.take_drink(value("clean_water"));
                    assert_eq!(example["drink_enabled"], drink.is_some());
                    if let Some(drink) = drink {
                        life.apply(drink);
                    }
                } else {
                    life.consume(immediate, variant.parse().unwrap());
                }
                let actual = serde_json::to_value(life.vitals()).unwrap();
                for key in [
                    "health", "food", "water", "immunity", "stamina", "oxygen", "broken",
                    "bleeding",
                ] {
                    assert_eq!(
                        actual[key], example["after"][name][key],
                        "{id} {variant} {name} {key}"
                    );
                }
                count += 1;
            }
        }
    }
    assert_eq!(ids.len(), ui["by_id"].as_object().unwrap().len());
    assert_eq!(ids.len(), ui["by_guid"].as_object().unwrap().len());
    assert_eq!(count, ids.len() * 16);
    println!("{} items, {count} cases", ids.len());
}

#[test]
#[ignore = "set NATIVE_CONSUMABLES to the directory containing catalog.json"]
fn compare_input_periods_to_local_clip_times() {
    let dir = std::path::PathBuf::from(std::env::var_os("NATIVE_CONSUMABLES").unwrap());
    let catalog: Value =
        serde_json::from_slice(&std::fs::read(dir.join("catalog.json")).unwrap()).unwrap();
    let mut count = 0;
    for item in catalog["items"].as_array().unwrap() {
        for (action, clip) in item["animations"].as_object().unwrap() {
            if !clip["enabled"].as_bool().unwrap() {
                continue;
            }
            let seconds = clip["seconds"].as_f64().unwrap() as f32;
            let ticks = u32::try_from(clip["ticks60"].as_u64().unwrap()).unwrap();
            let (expected, actual) = match action.as_str() {
                "Equip" => ((seconds / 0.08).ceil() as u64, Life::equip_frames(ticks)),
                "Use" | "Aid" | "Refill" => {
                    let frames = (1..=1024).find(|n| *n as f32 * 0.08 > seconds).unwrap();
                    (frames, Life::use_frames(ticks))
                }
                _ => panic!("Unknown action {action}"),
            };
            assert_eq!(actual, expected, "{} {action}", item["id"]);
            count += 1;
        }
    }
    assert!(count > 0);
    println!("{count} enabled actions checked against f32 clip durations");
}
