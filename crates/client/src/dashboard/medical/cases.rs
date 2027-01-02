//! Compare the actual dashboard bindings, spent instance and simulation
//! against an independent table. No image, GPU or audio device is required.
use super::*;
use native_engine::life::{Effect, Vitals};
use std::path::PathBuf;

#[derive(Deserialize)]
struct Snapshot {
    health: u8,
    food: u8,
    water: u8,
    immunity: u8,
    stamina: u8,
    oxygen: u8,
    bleeding: bool,
    broken: bool,
    vision: u8,
    warmth: u32,
}
impl Snapshot {
    fn vitals(&self) -> Vitals {
        Vitals {
            health: self.health,
            food: self.food,
            water: self.water,
            immunity: self.immunity,
            stamina: self.stamina,
            oxygen: self.oxygen,
            bleeding: self.bleeding,
            broken: self.broken,
            asphyxiating: false,
            temperature: Default::default(),
        }
    }
    fn apply(&self, life: &mut Life) {
        assert_eq!((self.vision, self.warmth), (0, 0));
        let v = life.vitals();
        let delta = |a, b| i16::from(a) - i16::from(b);
        life.apply(Effect {
            health: delta(self.health, v.health),
            food: delta(self.food, v.food),
            water: delta(self.water, v.water),
            immunity: delta(self.immunity, v.immunity),
            stamina: delta(self.stamina, v.stamina),
            oxygen: delta(self.oxygen, v.oxygen),
            bleeding: Some(self.bleeding),
            broken: Some(self.broken),
        });
        assert_eq!(life.vitals(), self.vitals());
    }
}

#[derive(Deserialize)]
struct Expected {
    after: Snapshot,
    used: u8,
    threshold_s: Option<f64>,
    reward: Option<ExpectedReward>,
}

#[derive(Deserialize)]
struct ExpectedReward {
    id: Option<DefinitionId>,
    flag: Option<u16>,
    value: Option<i16>,
}
#[derive(Deserialize)]
struct Case {
    id: DefinitionId,
    variant: String,
    quality: u8,
    before: Snapshot,
    expected: Expected,
}
#[derive(Deserialize)]
struct Cases {
    #[serde(rename = "use")]
    rows: Vec<Case>,
}

#[test]
#[ignore = "extended baseline catalogue and CONTENT-055 effects table"]
fn local_baseline_use_outcomes() {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let bytes = read_input(
        &dir.join("extended-inventory/inventory.json"),
        "catalogue",
        MAX_INVENTORY_BYTES,
        None,
    )
    .unwrap();
    let profile: Profile = serde_json::from_slice(&bytes).unwrap();
    let (state, catalog) = profile.build().unwrap();
    let reference = std::fs::read(std::env::var_os("NATIVE_EFFECT_CASES").unwrap()).unwrap();
    assert_eq!(
        native_assets::source::sha256(&reference),
        "713b314a60e4da0e29de1f350cb3dc07c0161ae038ad8cf2650ff2e8270f6a8b"
    );
    let cases: Cases = serde_json::from_slice(&reference).unwrap();
    let template = state.items()[0];
    let mut panel = Panel::new(state, catalog);
    let mut seen = std::collections::BTreeSet::new();
    let mut count = 0;
    for c in cases.rows {
        if c.variant != "ok" || panel.catalog[&c.id].details.treatment.is_none() {
            continue;
        }
        let item = Item {
            id: 1,
            kind: c.id,
            quality: c.quality,
            place: Some(Place {
                page: 2,
                cell: [0, 0],
                turn: 0,
            }),
            ..template
        };
        panel.actor.inventory.fixture_mut().state = Inventory::new(
            panel.state.hands(),
            Grid {
                page: 8,
                size: [8, 3],
            },
            std::iter::once(panel.catalog[&c.id].definition).chain(
                c.expected
                    .reward
                    .as_ref()
                    .and_then(|r| r.id)
                    .map(|id| panel.catalog[&id].definition),
            ),
            vec![item],
        )
        .unwrap();
        panel.actor.inventory.fixture_select(Some(item.id));
        panel.actor.inventory.fixture_hand(Some(item.id));
        panel.sounds = Default::default();
        let updates = panel.flags.revision();
        let mut life = Life::default();
        let action = panel.treatment(0).unwrap();
        let expected_frame = (c.expected.threshold_s.unwrap() / 0.08).floor() as u64 + 1;
        assert_eq!(action.finish_frame(), expected_frame);
        panel.start_use(action);
        assert_eq!(panel.sounds.events.len(), 1);
        while life.input_frame() < expected_frame {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            if life.input_frame() == expected_frame {
                break;
            }
            panel.advance_use(&mut life);
            assert!(panel.using.is_some());
            assert_eq!(panel.state.item(item.id), Some(item));
            assert_eq!(panel.state.revision(), 0);
            assert_eq!(panel.flags.revision(), updates);
        }
        // The reference specifies vitals just before the equipment call.
        // Set them after the last passive tick, without skipping any clocks.
        c.before.apply(&mut life);
        panel.advance_use(&mut life);
        panel.advance_use(&mut life);
        assert_eq!(
            life.vitals(),
            c.expected.after.vitals(),
            "id={} quality={}",
            c.id,
            c.quality
        );
        assert_eq!(
            (life.vision().remaining, life.warmth()),
            (c.expected.after.vision, c.expected.after.warmth),
            "id={} quality={}",
            c.id,
            c.quality
        );
        // This fixture checks the kind, quality and number of grants in
        // an empty pack. Exact layouts come from the separate returns suite.
        let reward = c.expected.reward;
        let returned = reward.as_ref().and_then(|r| r.id);
        let flag = reward.as_ref().and_then(|r| r.flag);
        assert_eq!(panel.state.items().len(), usize::from(returned.is_some()));
        assert_eq!(
            panel.state.item(2).map(|i| (i.kind, i.quality)),
            returned.map(|id| (id, 100))
        );
        assert_eq!(panel.flags.revision(), updates + u64::from(flag.is_some()));
        if let Some(id) = flag {
            assert_eq!(panel.flags.get(id), reward.unwrap().value);
        }
        assert_eq!(panel.state.revision(), 1);
        assert_eq!(c.expected.used, 1);
        assert!(panel.using.is_none() && panel.state.item(item.id).is_none());
        assert_eq!(panel.sounds.events.len(), 1);
        seen.insert((item.kind, item.quality));
        count += 1;
    }
    let timed = panel.catalog[&1129].details.treatment.is_some();
    let expected = if panel.catalog.contains_key(&1928) {
        (1920, 164 * 4)
    } else if timed {
        (1612, 155 * 4)
    } else {
        (1352, 142 * 4)
    };
    assert_eq!((count, seen.len()), expected);
}
