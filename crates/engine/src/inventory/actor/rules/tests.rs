use super::*;
use crate::{
    inventory::{Inventory, actor::Buttons},
    life::{Effect, Life, WaterKind},
};
use serde_json::{Value, json};

fn source() -> Value {
    json!({
        "schema":1, "hands":{"page":2, "size":[5,3]}, "nearby":{"page":8,"size":[8,16]},
        "catalog":[
            {"definition":{"id":1931,"size":[2,2]}, "usable":true, "equip_ticks":52,
             "action":{"consume":{"ticks":668,"effect":{"food":55,"water":55,"warmth":75},"reward":{"item":1930}}}},
            {"definition":{"id":1930,"size":[2,1]}, "usable":false},
            {"definition":{"id":337,"size":[2,2],"flask":{"clean_water":35}}, "usable":true, "equip_ticks":28,
             "action":{"flask":{"drink":138,"transfer":78}}}
        ],
        "items":[
            {"id":1,"kind":1931,"place":{"page":2,"cell":[0,0]}},
            {"id":2,"kind":337,"water":2,"place":{"page":2,"cell":[2,0]}}
        ],
        "shortcuts":[1,2,null,null,null,null,null,null]
    })
}

fn load(v: Value) -> Result<Scenario, Reject> {
    Scenario::load(&serde_json::to_vec(&v).unwrap())
}

#[test]
fn rejects_broken_links_clocks_duplicates_shortcuts_and_foreign_fields() {
    for (pointer, value) in [
        ("/schema", json!(2)),
        ("/catalog/0/action/consume/ticks", json!(0)),
        ("/catalog/0/action/consume/reward/item", json!(1931)),
        ("/catalog/0/action/consume/reward/item", json!(37)),
        ("/catalog/0/equip_ticks", Value::Null),
        ("/catalog/2/action", Value::Null),
        ("/catalog/2/action/flask/drink", json!(u32::MAX)),
        ("/catalog/1/definition/id", json!(337)),
        ("/shortcuts/2", json!(1)),
        ("/shortcuts/2", json!(42)),
        ("/items/1/water", json!(4)),
    ] {
        let mut v = source();
        *v.pointer_mut(pointer).unwrap() = value;
        assert!(load(v).is_err(), "{pointer}");
    }
    let mut v = source();
    v["catalog"][0]["mesh"] = json!("invalid");
    assert!(load(v).is_err());
    let mut v = source();
    v["catalog"][0]["ground"] = json!({"half":[0,0,0],"height":0,"center":[0,0,0],"pivot":[0,0,0]});
    assert!(load(v).is_err());
}

fn replay(
    scenario: &Scenario,
    batch: u64,
    slot: usize,
    climb: bool,
) -> (Inventory, crate::life::Vitals, Vec<u64>) {
    let mut actor = scenario.spawn().unwrap();
    let mut life = Life::default();
    life.apply(Effect {
        food: -80,
        water: -90,
        ..Default::default()
    });
    let mut input = Buttons::default();
    assert!(actor.quick.toggle(slot));
    let mut transitions = Vec::new();
    for frame in (0..800).step_by(batch as usize) {
        for t in frame..(frame + batch).min(800) {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            actor.set_climbing(climb && (110..170).contains(&t));
            actor.step_equipment(&mut input, &life, t);
            if t == 90 || t == 100 {
                input.input(t == 90, actor.equipped_target(), &life);
            }
            let was = actor.using.is_some();
            input.step(&mut actor, &mut life, t, true, || None);
            if was != actor.using.is_some() {
                transitions.push(t);
            }
        }
    }
    (actor.state, life.vitals(), transitions)
}

#[test]
fn headless_rewards_and_drinking_match_across_frame_batches_and_isolated_actors() {
    let scenario = load(source()).unwrap();
    let original = scenario.spawn().unwrap();
    for slot in [2, 3] {
        let expected = replay(&scenario, 1, slot, false);
        for batch in [2, 4, 8, 19, 800] {
            assert_eq!(expected, replay(&scenario, batch, slot, false));
        }
        let (state, vitals, times) = expected;
        assert_eq!(times.len(), 2);
        if slot == 2 {
            assert!(state.item(1).is_none());
            assert_eq!(state.items().iter().filter(|i| i.kind == 1930).count(), 1);
            assert!(vitals.food > 70 && vitals.water > 60);
        } else {
            assert_eq!(state.item(2).unwrap().water, WaterKind::Empty);
            assert!(vitals.immunity < 100);
        }
    }
    assert_eq!(original.state, scenario.spawn().unwrap().state);
    let (state, _, times) = replay(&scenario, 8, 2, true);
    assert_eq!(times[1], 110);
    assert_eq!(original.state, state);
}

#[test]
#[ignore = "Takes only a numeric rules file. No asset folder or graphics driver required."]
fn standalone_profile() {
    let bytes = std::fs::read(std::env::var_os("NATIVE_GAMEPLAY_RULES").unwrap()).unwrap();
    let scenario = Scenario::load(&bytes).unwrap();
    let a = scenario.spawn().unwrap();
    let b = scenario.spawn().unwrap();
    assert_eq!(a.state, b.state);
    assert!(Arc::ptr_eq(&a.rules.items, &b.rules.items));
    assert_eq!(scenario.rules.entries().len(), 183);
    assert!(scenario.rules.entries().all(|r| r.ground.is_some()));
    assert_eq!(scenario.rules.get(13).unwrap().equip_ticks, Some(30));
    assert!(matches!(
        scenario.rules.get(337).unwrap().action,
        Some(ItemAction::Flask {
            drink: 138,
            transfer: 78
        })
    ));
}

#[test]
fn gestures_preserve_shared_rules_and_reject_duplicate_ids() {
    let mut raw = source();
    raw["gestures"] = serde_json::json!([{"id":"wave"}, {"id":"rest","hold":{"stance":"crouch"}}]);
    let valid = load(raw.clone()).unwrap();
    let a = valid.spawn().unwrap();
    let b = valid.spawn().unwrap();
    assert!(std::ptr::eq(
        a.rules.gestures().unwrap(),
        b.rules.gestures().unwrap()
    ));
    for id in ["wave", "", "../outside", "bad name"] {
        raw["gestures"][1]["id"] = serde_json::json!(id);
        assert!(load(raw.clone()).is_err());
    }
    raw["gestures"] = serde_json::json!([{"id":"wave","hold":{"fade_ticks":15}}]);
    assert!(load(raw).is_err());
}

#[test]
fn rejects_consumables_that_can_be_selected_in_weapon_pages() {
    for slot in ["primary", "secondary", "any"] {
        let mut v = source();
        v["catalog"][0]["definition"]["slot"] = json!(slot);
        v["items"] = json!([]);
        v["shortcuts"] = json!([null, null, null, null, null, null, null, null]);
        assert!(matches!(load(v), Err(Reject::InvalidData)));
    }
}

#[test]
fn nearby_does_not_skip_the_holster_deadline() {
    use crate::inventory::equipment::{Change, RELEASE_TICKS};
    let scenario = load(source()).unwrap();
    let life = Life::default();
    for open in [true, false] {
        let mut a = scenario.spawn().unwrap();
        let mut b = Buttons::default();
        a.state.spawn_ground(0, 1930, 100, 0).unwrap();
        a.quick.selected = Some(1);
        assert_eq!(a.step_equipment(&mut b, &life, 0), Change::Apply);
        a.quick.selected = Some(2);
        for t in 1..=RELEASE_TICKS {
            if open && t == 2 {
                assert!(a.state.refresh_nearby(|_| true).unwrap());
            }
            assert_eq!(a.step_equipment(&mut b, &life, t), Change::Releasing);
            assert_eq!(a.in_hand, Some(1));
        }
        assert_eq!(
            a.step_equipment(&mut b, &life, RELEASE_TICKS + 1),
            Change::Apply
        );
        assert_eq!(a.in_hand, Some(2));
    }
}

#[test]
fn weapon_slots_require_a_usable_item_and_an_equipment_clock() {
    let mut v = source();
    v["catalog"] = json!([{"definition":{"id":900,"size":[1,1],"slot":"primary"},"usable":false}]);
    v["items"] = json!([{"id":1,"kind":900,"place":{"page":0,"cell":[0,0]}}]);
    v["shortcuts"] = json!([null, null, null, null, null, null, null, null]);
    assert!(matches!(load(v.clone()), Err(Reject::InvalidData)));
    v["catalog"][0]["usable"] = true.into();
    v["catalog"][0]["equip_ticks"] = 5.into();
    assert!(load(v).is_ok());
}

#[test]
fn explicit_weapon_move_requests_draw_only_after_success() {
    use crate::inventory::{Action, Place, actor::Edit};
    let mut v = source();
    v["catalog"] = json!([{"definition":{"id":900,"size":[1,1],"slot":"primary"},"usable":true,"equip_ticks":5}]);
    v["items"] = json!([{"id":1,"kind":900,"place":{"page":2,"cell":[0,0]}}]);
    v["shortcuts"] = json!([null, null, null, null, null, null, null, null]);
    let rule = load(v).unwrap();
    let mut host = rule.spawn().unwrap();
    let mut local = rule.spawn().unwrap();
    let action = Action::Move(
        1,
        Place {
            page: 0,
            cell: [0, 0],
            turn: 0,
        },
    );
    assert!(matches!(
        host.edit_carried(Edit {
            revision: 1,
            action
        }),
        Some(Err(Reject::Stale))
    ));
    assert_eq!(host.quick.selected, None);
    assert!(
        host.edit_carried(Edit {
            revision: 0,
            action
        })
        .unwrap()
        .unwrap()
        .draw_requested
    );
    assert!(local.drag(0, action, true).unwrap().unwrap().draw_requested);
    assert_eq!(host.quick.selected, Some(1));
    assert_eq!(host.quick.selected, local.quick.selected);
    assert_eq!(host.state, local.state);
}
