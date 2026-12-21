use super::*;
use crate::{
    inventory::{
        actor::{Control, Scenario},
        use_action::{Completion, Use},
    },
    life::WaterKind::*,
};
use serde_json::{Value, json};

fn input() -> Value {
    json!({"schema":1,"hands":{"page":2,"size":[16,16]},"nearby":{"page":8,"size":[8,16]},
    "shortcuts":[null,null,null,null,null,null,null,null],
    "catalog":[
        {"definition":{"id":10,"size":[1,1]},"usable":false},
        {"definition":{"id":11,"size":[1,1]},"usable":true,"equip_ticks":18},
        {"definition":{"id":12,"size":[1,1]},"usable":true,"equip_ticks":18},
        {"definition":{"id":15,"size":[1,1],"flask":{"clean_water":35}},"usable":true,"equip_ticks":18,"action":{"flask":{"drink":90,"transfer":60}}}
    ],
    "recipes":[{"product":11,"material":10,"count":2,"operation":"combine"},{"product":12,"material":11,"count":2,"operation":"combine"},{"product":15,"material":11,"count":1,"operation":"purify"}],
    "items":[]})
}
fn spawn(v: &Value) -> Result<Actor, Reject> {
    Scenario::load(&serde_json::to_vec(v).unwrap())?.spawn()
}
fn item(id: u32, kind: u16, quality: u8) -> Value {
    json!({"id":id,"kind":kind,"quality":quality,"place":{"page":2,"cell":[(id-1)%16,(id-1)/16]}})
}
fn command(actor: &mut Actor, product: DefinitionId, all: bool) -> Result<ItemId, Reject> {
    let c = Control::Craft { product, all };
    let wire = serde_json::to_vec(&c).unwrap();
    let request = serde_json::from_slice(&wire).unwrap();
    actor
        .control_at(actor.state.gameplay_revision(), request)
        .edit
        .unwrap()
        .map(|r| r.id)
}

#[test]
fn priority_full_grid_id_and_bounded_batch() {
    let mut v = input();
    v["items"] = Value::Array((1..=256).map(|id| item(id, 10, (id % 101) as u8)).collect());
    let mut a = spawn(&v).unwrap();
    assert_eq!(a.offers()[0].available, 256);
    let id = command(&mut a, 11, true).unwrap();
    assert_eq!(id, 257);
    assert_eq!(a.state.revision(), 1);
    assert_eq!(a.quick.selected, Some(id));
    let out: Vec<_> = a.state.items().iter().filter(|i| i.kind == 11).collect();
    assert_eq!(out.len(), 64);
    assert!(
        out.iter()
            .all(|i| i.quality == 100 && i.place.unwrap().page == 2)
    );
    assert_eq!(out[0].place.unwrap().cell, [0, 0]);
    assert!(
        a.state
            .items()
            .iter()
            .filter(|i| i.kind == 10)
            .all(|i| i.quality >= 42)
    );
    // A second recipe is never chained automatically.
    assert!(a.state.item(321).is_none());
    assert_eq!(command(&mut a, 12, false), Ok(321));
    assert!(a.state.item(257).is_none());
    assert!(a.state.item(258).is_none());
    assert!(a.state.item(259).is_some());
}

#[test]
fn purify_chooses_lowest_of_both_kinds_and_preserves_every_other_field() {
    for water in [Clean, Dirty, Salty, Empty] {
        let mut v = input();
        v["items"] = json!([
            item(1, 11, 45),
            item(2, 15, 51),
            item(3, 11, 2),
            item(4, 15, 0),
            item(5, 11, 0)
        ]);
        v["items"][3]["water"] = json!(water as u8);
        v["items"][4]["place"]["page"] = json!(8);
        v["shortcuts"][0] = json!(3);
        v["shortcuts"][1] = json!(4);
        let mut a = spawn(&v).unwrap();
        a.request_draw(3);
        assert!(a.card_recipe(2).is_some());
        assert!(a.card_recipe(5).is_none());
        let mut expect = a.state.item(4).unwrap();
        expect.quality = 100;
        if water == Dirty {
            expect.water = Clean;
        }
        assert_eq!(command(&mut a, 15, true), Ok(4));
        assert_eq!(a.state.item(4), Some(expect));
        assert_eq!(a.state.item(2).unwrap().quality, 51);
        assert!(
            a.state.item(1).is_some() && a.state.item(3).is_none() && a.state.item(5).is_some()
        );
        assert!(a.quick.selected.is_none());
        assert_eq!(a.quick.iter().nth(2), Some(None));
        assert_eq!(a.quick.iter().nth(3), Some(Some(4)));
        assert!(a.card_recipe(4).is_none());
    }
}

#[test]
fn stale_busy_missing_or_exhausted_does_not_spend() {
    let mut v = input();
    v["items"] = json!([item(1, 10, 5), item(2, 10, 80), item(3, 15, 100)]);
    let mut a = spawn(&v).unwrap();
    let unchanged = a.state.clone();
    assert!(matches!(
        a.control_at(
            1,
            Control::Craft {
                product: 11,
                all: true
            }
        )
        .edit,
        Some(Err(Reject::Stale))
    ));
    assert_eq!(command(&mut a, 77, false), Err(Reject::UnknownDefinition));
    assert_eq!(command(&mut a, 12, false), Err(Reject::UnknownItem));
    a.view.using = Some(Use::new(
        a.state.item(3).unwrap(),
        1,
        60,
        Completion::Transfer,
    ));
    assert!(command(&mut a, 11, false).is_err());
    assert_eq!(unchanged, a.state);
    a.view.using = None;
    a.view.state.next_id = u32::MAX;
    let before = a.state.clone();
    assert_eq!(command(&mut a, 11, false), Err(Reject::Full));
    assert_eq!(before, a.state);
}

#[test]
fn rejected_ambiguous_malformed_or_unbound_recipes() {
    for (field, val) in [
        ("count", json!(0)),
        ("operation", json!("unknown")),
        ("product", json!(10)),
        ("material", json!(72)),
        ("extra", json!(1)),
    ] {
        let mut v = input();
        v["recipes"][0][field] = val;
        assert!(spawn(&v).is_err());
    }
    let mut v = input();
    v["recipes"][1]["material"] = json!(10);
    assert!(spawn(&v).is_err());
    assert!(
        !Control::Craft {
            product: 0,
            all: true
        }
        .valid()
    );
}

#[test]
fn a_search_match_with_tablets_alone_has_no_eligible_target() {
    for full in [false, true] {
        let mut v = input();
        let mut items = vec![item(1, 11, 100)];
        if full {
            items.push(item(2, 15, 100));
        }
        v["items"] = Value::Array(items);
        let mut a = spawn(&v).unwrap();
        let rows = a.offers();
        assert_eq!(rows.len(), 3);
        assert!(!rows[0].relevant());
        assert!(rows[1].relevant());
        assert_eq!(rows[2].available, 1);
        assert!(!rows[2].relevant());
        assert!(!rows[2].ready());
        let before = a.state.clone();
        assert!(command(&mut a, 15, true).is_err());
        assert_eq!(a.state, before);
    }
}
