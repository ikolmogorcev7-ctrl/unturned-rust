//! Replay the local CONTENT-065 reference against the actual catalogue.
//! No fixture data, game files or GPU are needed by portable CI.
use super::*;
use serde_json::Value;

fn uid(value: &Value) -> Option<ItemId> {
    value.as_str().map(|name| {
        assert_eq!(name.len(), 1);
        u32::from(name.as_bytes()[0])
    })
}

fn jar(row: &Value) -> Item {
    let (page, x, y, turn) = serde_json::from_value(row["at"].clone()).unwrap();
    Item {
        id: uid(&row["uid"]).unwrap(),
        kind: serde_json::from_value(row["kind"].clone()).unwrap(),
        quality: serde_json::from_value(row["quality"].clone()).unwrap(),
        water:
            native_engine::life::WaterKind::try_from(row["state"][0].as_u64().unwrap_or(0) as u8)
                .unwrap(),
        fill_percent: 100,
        place: Some(Place {
            page,
            cell: [x, y],
            turn,
        }),
    }
}

fn board(input: &Value, mut catalog: Catalog) -> Panel {
    let mut items: Vec<_> = input["board"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|page| page.as_array().unwrap())
        .map(jar)
        .collect();
    // Only the dimensions of additional grids are relevant here. Model
    // storage as an open grid for placement, without a remote container.
    let mut holders: Vec<_> = catalog
        .values_mut()
        .filter(|e| {
            e.definition.storage.is_some() && items.iter().all(|i| i.kind != e.definition.id)
        })
        .collect();
    for (number, dimensions) in input["pages"].as_object().unwrap() {
        let page: u8 = number.parse().unwrap();
        if page < 3 {
            continue;
        }
        let entry = holders.pop().unwrap();
        entry.definition.storage = Some(Grid {
            page,
            size: serde_json::from_value(dimensions.clone()).unwrap(),
        });
        items.push(Item {
            id: 1000 + u32::from(page),
            kind: entry.definition.id,
            place: None,
            quality: 100,
            fill_percent: 100,
            water: Default::default(),
        });
    }
    let state = Inventory::new(
        Grid {
            page: 2,
            size: [5, 3],
        },
        Grid {
            page: 8,
            size: [8, 5],
        },
        catalog.values().map(|e| e.definition),
        items,
    )
    .unwrap();
    let mut p = Panel::new(state, catalog);
    p.layout = Layout::new([3440, 1440], 1., &p.state);
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(2), true);
    p.actor.inventory.fixture_hand(uid(&input["hand"]));
    p.actor.inventory.fixture_select(p.held());
    p.actor.inventory.fixture_mut().equip_complete = true;
    for (key, id) in input["bound"].as_object().unwrap() {
        let index = (key.parse::<usize>().unwrap() + 7) % 10;
        assert!(p.actor.inventory.bind_slot(index, Some(uid(id).unwrap())));
    }
    p
}

fn replay(p: &mut Panel, input: &Value) {
    let id = uid(&input["drag"]).unwrap();
    let r = p
        .layout
        .item(p.state.item(id).unwrap(), &p.catalog)
        .unwrap();
    let [x, y]: [f32; 2] = serde_json::from_value(input["grab"].clone()).unwrap();
    click(p, r.x + x - 1., r.y + y - 1.);
    assert_eq!(p.drag.unwrap().id, id);
    for _ in 0..input["R"].as_u64().unwrap() {
        p.key(KeyR, None, false);
    }
    p.control = input["flags"]["ctrlAfterGrab"] == true;
    let (page, x, y): (u8, f32, f32) = serde_json::from_value(input["drop"].clone()).unwrap();
    let r = if page < 2 {
        p.layout.slots()[page as usize]
    } else {
        p.layout
            .sections
            .iter()
            .find(|s| s.grid.page == page)
            .unwrap()
            .body
    };
    click(p, r.x + x * 50. + 25., r.y + y * 50. + 25.);
}

#[test]
#[ignore = "CONTENT-065 cases and NATIVE_INTERACTION_PROFILE"]
fn local_carried_exchanges() {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let json = std::fs::read(dir.join("inventory/inventory.json")).unwrap();
    let path = std::env::var_os("NATIVE_SWAP_CASES").unwrap();
    let cases: Vec<Value> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut checked = 0;
    let mut errors = Vec::new();
    for row in cases {
        let name = row["case"].as_str().unwrap();
        let input = &row["input"];
        let expected = &row["result"];
        // Separate tests handle Nearby, invalidated commands and the
        // diagonal safety guard. These rows start after a successful grab.
        if input["mode"] != "place"
            || !input["pages"]["8"].is_null()
            || ["busy", "gate", "stale", "gone"]
                .iter()
                .any(|k| !input["flags"][*k].is_null())
            || expected["outcome"] == "integrity-guard"
        {
            continue;
        }
        let (_, catalog) = serde_json::from_slice::<Profile>(&json)
            .unwrap()
            .build()
            .unwrap();
        let mut p = board(input, catalog);
        replay(&mut p, input);
        for (page, jars) in expected["board"].as_object().unwrap() {
            let number: u8 = page.parse().unwrap();
            let found = p
                .state
                .items()
                .iter()
                .filter(|i| i.place.is_some_and(|at| at.page == number))
                .copied()
                .collect::<Vec<_>>();
            let want = jars.as_array().unwrap().iter().map(jar).collect::<Vec<_>>();
            if found != want {
                errors.push(format!("{name} page {number} {found:?} != {want:?}"));
            }
        }
        let status = (
            p.drag.is_some(),
            p.mode == Mode::Closed,
            p.selected(),
            p.sounds.events.len(),
        );
        let want = (
            expected["cursor"] == true,
            expected["panel"] == "hud",
            uid(&expected["hand"]),
            expected["cues"].as_array().unwrap().len(),
        );
        if status != want {
            errors.push(format!(
                "{name} cursor/hud/hand/cues {status:?} != {want:?}"
            ));
        }
        for (key, binding) in expected["bindings"].as_object().unwrap() {
            let found = p
                .quick()
                .bindings()
                .find_map(|(k, id)| (k == key).then_some(id));
            if found != uid(&binding["afterRefresh"]) {
                errors.push(format!("{name} hotkey {key} {found:?}"));
            }
        }
        checked += 1;
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    assert_eq!(checked, 83);
}
