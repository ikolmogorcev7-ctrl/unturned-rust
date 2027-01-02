use super::*;
use native_engine::{
    inventory::refill::{Reserve, Store},
    life::Effect,
};
use serde_json::{Value, json};

fn setup(kind: u16, clean: u8, state: u8, condition: u8) -> Panel {
    let source = json!({
        "schema":1,"font_sha256":"test",
        "hands":{"page":2,"size":[5,3]}, "nearby":{"page":8,"size":[8,3]},
        "catalog":[{"name":"Flask","icon":"water",
        "definition":{"id":kind,"size":[1,1],"flask":{"clean_water":clean}},
        "details":{"category":"Refill","description":"","usable":true,
          "water":0,"health":0,"food":0,"bones":false,"bleeding":false,
          "refill":{"drink":{"action":"Use","ticks":138},"refill":{"action":"Refill","ticks":78}}
        }}],
        "items":[{"kind":kind,"id":1,"place":{"page":2,"cell":[0,0]},"water":state,"quality":condition}]
    });
    let (inventory, catalog) = serde_json::from_value::<Profile>(source)
        .unwrap()
        .build()
        .unwrap();
    let mut panel = Panel::new(inventory, catalog);
    panel.actor.inventory.fixture_select(Some(1));
    panel.commit_selection(Instant::now());
    assert_eq!(
        panel.message.as_ref().unwrap().text,
        label(WaterKind::try_from(state).unwrap())
    );
    panel.sounds.events.clear();
    panel
}

fn step(p: &mut Panel, life: &mut Life) {
    life.begin_tick(Default::default(), Default::default());
    life.finish_tick(false, false, None);
    p.advance_use(life);
}

#[test]
fn inventory_cursor_never_queues_a_new_flask_press() {
    let mut p = setup(337, 35, 2, 100);
    p.set_mode(Mode::Inventory);
    assert_eq!(p.actor.equipped_target(), Some(1));
    let mut buttons = medical::Input::default();
    let mut life = Life::default();
    assert_eq!(p.use_target(&life), None);
    buttons.input(true, p.use_target(&life), &life);
    buttons.input(false, p.use_target(&life), &life);
    p.set_mode(Mode::Closed);
    for tick in 1..30 {
        life.begin_tick(Default::default(), Default::default());
        life.finish_tick(false, false, None);
        assert!(
            !buttons
                .step(&mut p.actor.inventory, &mut life, tick, true, || None)
                .started
        );
    }
    assert_eq!(p.state.item(1).unwrap().water, WaterKind::Salty);
}

#[test]
fn transfer_commits_once_without_a_pose_or_audio() {
    let mut p = setup(22, 20, 1, 39);
    let life = Life::default();
    let mut tank = Reserve::new(Store::Tank, 4, 0).unwrap();
    let hit = Hit {
        distance: 3.,
        submerged: WaterKind::Empty,
        reserve: Some(&mut tank),
    };
    assert!(p.try_flask(Button::Primary, Some(hit), &life));
    assert_eq!(tank.amount(), 1);
    assert_eq!(p.state.item(1).unwrap().water, WaterKind::Empty);
    assert_eq!(p.use_clip(), Some("Refill"));
    assert!(p.sounds.events.is_empty());
    assert!(!p.try_flask(Button::Primary, None, &life));
}

#[test]
fn drinking_spends_now_and_applies_once_after_the_strict_deadline() {
    let mut p = setup(22, 35, 2, 0);
    let mut life = Life::default();
    life.apply(Effect {
        water: -1,
        ..Default::default()
    });
    assert!(p.try_flask(Button::Primary, None, &life));
    assert_eq!(p.use_clip(), Some("Use"));
    assert_eq!(p.message.as_ref().unwrap().text, "Empty");
    assert_eq!(p.state.item(1).unwrap().water, WaterKind::Empty);
    assert_eq!(p.sounds.events.len(), 1);
    assert!(!p.try_flask(Button::Primary, None, &life));
    for _ in 0..165 {
        step(&mut p, &mut life);
        let done = life.input_frame() >= 29;
        let v = life.vitals();
        assert_eq!(
            (v.water, v.immunity),
            if done { (100, 74) } else { (99, 100) }
        );
        assert_eq!(p.using.is_none(), done);
        assert_eq!(p.selected(), Some(1));
    }
}

fn reserve(t: &Value) -> Option<Reserve> {
    let kind = match t["kind"].as_str()? {
        "object" => Store::Object {
            intact: t["alive"].as_bool().unwrap(),
        },
        "tank" => Store::Tank,
        "barrel" => Store::Barrel,
        _ => return None,
    };
    Some(
        Reserve::new(
            kind,
            t["capacity"].as_u64().unwrap() as u16,
            t["level"].as_u64().unwrap() as u16,
        )
        .unwrap(),
    )
}

fn check(row: &Value, reference: &Value, both: bool) {
    let id = row["id"].as_u64().unwrap() as u16;
    let before = &row["before"];
    let clean = reference["items"][id.to_string()]["states"][1]["water"]
        .as_u64()
        .unwrap() as u8;
    let mut p = setup(
        id,
        clean,
        before["byte"].as_u64().unwrap() as u8,
        before["quality"].as_u64().unwrap() as u8,
    );
    let mut life = Life::default();
    life.apply(Effect {
        water: before["water"].as_i64().unwrap() as i16 - 100,
        immunity: before["immunity"].as_i64().unwrap() as i16 - 100,
        ..Default::default()
    });
    let t = &reference["targets"][row["target"].as_str().unwrap()];
    let mut tank = reserve(t);
    let gate = row["flags"]["gate"].as_str();
    match gate {
        Some("dead") => {
            life.damage(100, false);
        }
        Some("busy") => {
            p.actor.inventory.fixture_mut().using = Some(medical::Use::new(
                p.state.item(1).unwrap(),
                life.input_frame(),
                78,
                medical::Completion::Transfer,
            ));
        }
        Some("climbing") => p.actor.inventory.fixture_mut().climbing = true,
        Some("cursor") => p.set_mode(Mode::Inventory),
        Some(_) => panic!("unsupported equipment gate"),
        None => (),
    }
    let expected = if both { row } else { &row["expected"] };
    let mut animation = Value::Null;
    let buttons = if both {
        vec![Button::Primary, Button::Secondary]
    } else if row["button"] == "primary" {
        vec![Button::Primary]
    } else {
        vec![Button::Secondary]
    };
    for (i, b) in buttons.into_iter().enumerate() {
        let hit = t["distance_m"].as_f64().map(|d| Hit {
            distance: d as f32,
            submerged: WaterKind::try_from(t["volume"].as_u64().unwrap_or(0) as u8).unwrap(),
            reserve: tank.as_mut(),
        });
        let idle = p.using.is_none();
        let accepted = p.use_target(&life).is_some() && p.try_flask(b, hit, &life);
        if idle && p.using.is_some() {
            assert!(animation.is_null());
            animation = json!(p.use_clip().unwrap());
        }
        let wanted = &expected["accepted"];
        assert_eq!(
            accepted,
            if both { &wanted[i] } else { wanted }.as_bool().unwrap(),
            "{row}"
        );
    }
    assert_eq!(animation, expected["action"], "{row}");
    assert_eq!(
        p.sounds.events.len(),
        usize::from(animation == "Use"),
        "{row}"
    );
    let snapshot = |p: &Panel, l: &Life| {
        let item = p.state.item(1).unwrap();
        let v = l.vitals();
        let level = tank
            .as_ref()
            .map_or_else(|| t["level"].clone(), |s| json!(s.amount()));
        json!({"water":v.water,"immunity":v.immunity,"byte":item.water as u8,"quality":item.quality,"level":level})
    };
    assert_eq!(snapshot(&p, &life), expected["start"], "{row}");
    if !animation.is_null() {
        assert_eq!(
            p.message.as_ref().unwrap().text,
            label(p.state.item(1).unwrap().water)
        );
        let interrupted = match row["flags"]["interrupt"].as_str() {
            Some("forced_dequip") => {
                p.actor.inventory.fixture_select(None);
                true
            }
            Some("death") => {
                life.damage(100, false);
                true
            }
            _ => false,
        };
        let periods = reference["animations"][animation.as_str().unwrap()]["simulation_80ms"]
            .as_u64()
            .unwrap();
        for _ in 0..160 {
            step(&mut p, &mut life);
            if interrupted || life.input_frame() >= periods {
                break;
            }
            assert!(p.using.is_some());
            assert_eq!(snapshot(&p, &life), expected["start"], "{row}");
        }
    }
    assert_eq!(p.using.is_some(), gate == Some("busy"), "{row}");
    assert_eq!(snapshot(&p, &life), expected["after"], "{row}");
}

#[test]
#[ignore = "uses the pinned local CONTENT-054 reference"]
fn local_flask_matrix() {
    let data = std::fs::read(std::env::var_os("NATIVE_REFILL_CASES").unwrap()).unwrap();
    assert_eq!(
        native_assets::source::sha256(&data),
        "7f46033f0d23403239414179f93247a9a416fb6d337affbf2f76d520df255830"
    );
    let reference: Value = serde_json::from_slice(&data).unwrap();
    let mut count = 0;
    for row in reference["cases"].as_array().unwrap() {
        // This exercises actions already dispatched by equipment. Conditions
        // such as arrest, vehicles and building are outside the action layer.
        if row["group"] == "gates"
            && !matches!(
                row["flags"]["gate"].as_str(),
                Some("busy" | "climbing" | "dead" | "cursor")
            )
        {
            continue;
        }
        check(row, &reference, false);
        count += 1;
    }
    assert_eq!(count, 1568 + 4 * 32);
    let pairs = reference["additional"]["both"].as_array().unwrap();
    assert_eq!(pairs.len(), 80);
    for row in pairs {
        check(row, &reference, true)
    }
}
#[test]
fn only_open_interior_counts_and_invalid_water_regions_are_rejected() {
    let mut v = WaterVolume {
        center: [0.; 3],
        size: [8., 4., 8.],
        water: WaterKind::Salty,
    };
    assert!(v.valid());
    assert!(!v.contains(Vec3::Y * 2.));
    assert!(v.contains(Vec3::Y * 2f32.next_down()));
    assert!(!v.contains(Vec3::X * -4.));
    v.size[0] = 0.;
    assert!(!v.valid());
    v.size[0] = f32::NAN;
    assert!(!v.valid());
    v.size[0] = 8.;
    v.water = WaterKind::Empty;
    assert!(!v.valid());
}
