//! Inventory-only projection of the separately prepared CONTENT-057 cases.
//! The client owns timing, quest flags, sounds and world placement.
use super::*;

#[derive(Deserialize)]
struct Case {
    name: String,
    id: DefinitionId,
    before: Start,
    expected: Vec<Step>,
}
#[derive(Deserialize)]
struct Start {
    pages: BTreeMap<Page, Size>,
    blockers: BTreeMap<Page, Vec<String>>,
    items: Vec<Jar>,
    held: String,
}
#[derive(Deserialize)]
struct Jar {
    key: String,
    kind: DefinitionId,
    page: Page,
    x: u32,
    y: u32,
    rot: u8,
    quality: u8,
    amount: u8,
}
#[derive(Deserialize)]
struct Step {
    step: String,
    held: Option<String>,
    reward: Option<Expected>,
}
#[derive(Deserialize)]
struct Expected {
    outcome: String,
    #[serde(rename = "where")]
    position: Option<[u32; 4]>,
}

fn setup_case<'a>(
    start: &'a Start,
    catalog: &[Definition],
) -> (Inventory, BTreeMap<&'a str, ItemId>) {
    // Use synthetic worn containers for the active grids, including open storage.
    let mut defs = catalog.to_vec();
    let mut items = Vec::new();
    let mut ids = BTreeMap::new();
    let marker = u16::MAX;
    defs.push(def(marker, [1, 1]));
    for (&page, &size) in &start.pages {
        if (3..=7).contains(&page) && !size.contains(&0) {
            let code = marker - u16::from(page);
            defs.push(Definition {
                storage: Some(grid(page, size)),
                ..def(code, [1, 1])
            });
            items.push(entry(u32::from(page), code, None));
        }
    }
    let mut id = 10;
    for jar in &start.items {
        let place = at(jar.page, jar.x, jar.y, jar.rot);
        items.push(Item {
            quality: jar.quality,
            ..entry(id, jar.kind, Some(place))
        });
        assert!(ids.insert(jar.key.as_str(), id).is_none());
        id += 1;
    }
    for (&page, rows) in &start.blockers {
        for (y, row) in rows.iter().enumerate() {
            for (x, b) in row.bytes().enumerate() {
                if b == b'#' {
                    items.push(entry(id, marker, Some(at(page, x as u32, y as u32, 0))));
                    id += 1;
                }
            }
        }
    }
    (
        Inventory::new(
            grid(2, start.pages[&2]),
            grid(8, start.pages[&8]),
            defs,
            items,
        )
        .unwrap(),
        ids,
    )
}

#[test]
#[ignore = "local CONTENT-057 directory with cases.json and ready"]
fn local_return_positions_and_replacements() {
    let dir = std::path::PathBuf::from(std::env::var_os("NATIVE_REWARD_CASES").unwrap());
    let json = |name: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
    };
    let catalog: Vec<Definition> = json("ready/inventory.json")["catalog"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| serde_json::from_value(r["definition"].clone()).unwrap())
        .collect();
    let links = json("ready/rewards.json");
    let cases: Vec<Case> = serde_json::from_value(json("cases.json")["cases"].take()).unwrap();
    let mut admitted = 0;
    let mut steps = 0;
    for c in cases {
        // Zero quantities and oversized test pages are outside the inventory schema.
        if c.before.items.iter().any(|i| i.amount != 1)
            || c.before.pages.values().flatten().any(|&v| v > MAX_SIDE)
            || !c.expected.iter().any(|s| s.step == "finish")
        {
            continue;
        }
        let (mut inv, ids) = setup_case(&c.before, &catalog);
        let mut held = Some(ids[c.before.held.as_str()]);
        let rule = &links["by_id"][c.id.to_string()];
        assert_eq!(rule["id"], c.id);
        let return_kind = rule["grant"]["kind"]
            .as_u64()
            .map(|n| u16::try_from(n).unwrap());
        admitted += 1;
        for step in c.expected.into_iter().filter(|s| s.step == "finish") {
            let original = inv.item(held.unwrap()).unwrap();
            let result = inv
                .consume_with_return(original.id, c.id, return_kind)
                .unwrap();
            assert_eq!(original, result.item);
            assert!(inv.item(original.id).is_none());
            held = step.held.map(|k| ids[k.as_str()]);
            assert_eq!(result.replacement, held, "{}", c.name);
            if let Some(id) = held {
                assert_eq!(inv.item(id).unwrap().place, original.place);
            }
            assert_eq!(result.reward.is_some(), step.reward.is_some(), "{}", c.name);
            if let Some(expected) = step.reward {
                let item = result.reward.unwrap();
                assert_eq!((Some(item.kind), item.quality), (return_kind, 100));
                let place = expected
                    .position
                    .map(|[p, x, y, t]| at(p as u8, x, y, t as u8));
                assert_eq!(inv.item(item.id).and_then(|i| i.place), place, "{}", c.name);
                assert_eq!(
                    inv.ground_item(item.id).is_some(),
                    expected.outcome == "dropped",
                    "{}",
                    c.name
                );
            }
            steps += 1;
        }
    }
    assert_eq!((admitted, steps), (251, 269));
}
