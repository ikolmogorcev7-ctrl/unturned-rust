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
                input.input(t == 90, actor.ready_target(&life), &life);
            }
            let was = actor.using.is_some();
            input.step(&mut actor, &mut life, t, true, || None);
            if was != actor.using.is_some() {
                transitions.push(t);
            }
        }
    }
    (actor.view.state, life.vitals(), transitions)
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
    assert_eq!(scenario.rules().entries().len(), 183);
    assert!(scenario.rules().entries().all(|r| r.ground.is_some()));
    assert_eq!(scenario.rules().get(13).unwrap().equip_ticks, Some(30));
    assert!(matches!(
        scenario.rules().get(337).unwrap().action,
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
        a.view.state.spawn_ground(0, 1930, 100, 0).unwrap();
        a.quick.selected = Some(1);
        assert_eq!(a.step_equipment(&mut b, &life, 0), Change::Apply);
        a.quick.selected = Some(2);
        for t in 1..=RELEASE_TICKS {
            if open && t == 2 {
                assert!(a.view.state.refresh_nearby(|_| true).unwrap());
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

#[test]
fn bad_ground_shape_duplicate_and_late_error_are_atomic() {
    use crate::ground::{Dynamics, LooseSpawn, Origin, Shape};
    use glam::{Quat, Vec3};
    let mut state = load(source()).unwrap().spawn().unwrap().into_state();
    let shape = Shape {
        half: Vec3::splat(0.1),
        center: Vec3::ZERO,
        pivot: Vec3::ZERO,
        height: 0.,
        orientation: Quat::IDENTITY,
    };
    let spawn = LooseSpawn {
        kind: 1931,
        position: [0.; 3],
        quality: 100,
        fill_percent: 0,
        yaw: 0.,
    };
    let mut d = Dynamics::default();
    let rev = state.revision();
    assert!(
        d.place(
            &mut state,
            spawn,
            Shape {
                half: Vec3::ZERO,
                ..shape
            }
        )
        .is_err()
    );
    assert_eq!(
        (state.revision(), state.ground_items().count(), d.len()),
        (rev, 0, 0)
    );
    d.insert(3, shape, shape.spawn(3, Vec3::ZERO, 0., 0), Origin::Map)
        .unwrap();
    assert!(d.place(&mut state, spawn, shape).is_err());
    assert_eq!(state.revision(), rev);
    d.remove(3);
    assert_eq!(d.place(&mut state, spawn, shape).unwrap().id, 3);
    state.spawn_ground(state.revision(), 337, 100, 0).unwrap();
    let mut other = Dynamics::default();
    other
        .insert(9, shape, shape.spawn(9, Vec3::ZERO, 0., 0), Origin::Map)
        .unwrap();
    let err = other.reconcile_sources(
        &state,
        |_| Some((Vec3::ZERO, 0., true, 0)),
        |k| (k == 1931).then_some(shape),
        |a, _, _| a,
        None,
        |_, _, _| panic!("premature publication"),
    );
    assert!(err.is_err());
    assert_eq!(other.values().map(|b| b.id).collect::<Vec<_>>(), [9]);
}

#[test]
fn schema_one_pages_and_errors_are_explicit() {
    for page in [0, 1, 7, 8] {
        let mut v = source();
        v["hands"]["page"] = json!(page);
        assert!(load(v).is_err());
    }
    let mut v = source();
    v["items"][0]["kind"] = json!(999);
    let msg = Scenario::load_detailed(&serde_json::to_vec(&v).unwrap())
        .err()
        .unwrap()
        .to_string();
    assert!(msg.contains("items[0].kind id=999"));
    let err = |b: &[u8]| Scenario::load_detailed(b).err().unwrap().to_string();
    assert_ne!(err(b"{"), err(br#"{"schema":1,"hands":{}}"#));
}

#[test]
fn vanished_selection_cannot_commit_and_binding_replies_are_explicit() {
    use crate::inventory::actor::Control;
    let mut a = load(source()).unwrap().spawn().unwrap();
    a.quick.selected = Some(999);
    a.step_equipment(&mut Buttons::default(), &Life::default(), 1);
    assert_eq!(a.held(), None);
    assert!(!a.hands_busy());
    let bind = |id| Control::Bind {
        index: 3,
        item: Some(id),
    };
    assert_eq!(a.control_at(0, bind(1)).binding, Some(Ok((3, Some(1)))));
    assert_eq!(
        a.control_at(0, bind(999)).binding,
        Some(Err(Reject::UnknownItem))
    );
    assert_eq!(a.control_at(1, bind(1)).binding, Some(Err(Reject::Stale)));
    assert_eq!(a.quick.iter().nth(5), Some(Some(1)));
}

#[test]
fn invalid_rule_and_reward_point_to_their_definition() {
    for key in ["ticks", "reward"] {
        let mut v = source();
        v["catalog"][0]["action"]["consume"][key] = if key == "ticks" {
            json!(0)
        } else {
            json!({"item":65534})
        };
        let msg = Scenario::load_detailed(&serde_json::to_vec(&v).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(msg.contains("catalog[0]") && msg.contains("1931"), "{msg}");
    }
}

#[test]
fn diagnostics_retain_the_input_order_for_catalog_instances_and_shortcuts() {
    for (pointer, value, context) in [
        (
            "/catalog/1/definition/size",
            json!([0, 1]),
            "catalog[1] id=1930",
        ),
        ("/items/1/place/cell", json!([0, 0]), "items[1] id=2"),
        ("/shortcuts/2", json!(1), "shortcuts[2] id=1"),
    ] {
        let mut v = source();
        *v.pointer_mut(pointer).unwrap() = value;
        let err = Scenario::load_detailed(&serde_json::to_vec(&v).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains(context), "{err}");
    }
}
#[test]
fn cannot_mix_rules_with_other_inventory_definitions() {
    let state = load(source()).unwrap().spawn().unwrap().into_state();
    let mut other = source();
    other["catalog"][1]["definition"]["size"] = json!([1, 1]);
    assert!(matches!(
        Actor::new(state, load(other).unwrap().rules),
        Err(Reject::InvalidData)
    ));
}

#[test]
fn restored_flask_uses_its_own_deadline_and_requires_the_selected_instance() {
    use crate::inventory::use_action::{Completion, Use};
    let scenario = load(source()).unwrap();
    let mut actor = scenario.spawn().unwrap();
    let mut life = Life::default();
    let item = actor.state.item(2).unwrap();
    let mut buttons = Buttons::default();
    assert!(actor.quick.toggle(3));
    for t in 1..=34 {
        life.begin_tick(Default::default(), Default::default());
        life.finish_tick(false, false, None);
        actor.step_equipment(&mut buttons, &life, t);
    }
    assert!(life.equipment_frame());
    let start = life.input_frame();
    // A transfer can end with contents. Drinking already committed the
    // empty state and is exercised through the real action in session_save.
    {
        let ticks = 78;
        actor.view.using = Some(Use::new(item, start, ticks, Completion::Transfer));
        let data = serde_json::to_value(actor.freeze()).unwrap();
        let resume = |v: Value| {
            let mut restored = scenario.spawn().unwrap();
            restored.clock = actor.clock.clone();
            restored.restore(serde_json::from_value(v).unwrap(), 34, &life)
        };
        assert!(resume(data.clone()).is_ok());
        for (field, val) in [
            ("/using/finish_frame", json!(0)),
            (
                "/using/finish_frame",
                json!(Life::use_frames(ticks) + start + 1),
            ),
            ("/quick/selected", json!(1)),
            ("/in_hand", json!(1)),
        ] {
            let mut bad = data.clone();
            *bad.pointer_mut(field).unwrap() = val;
            assert_eq!(resume(bad), Err(Reject::InvalidData), "{field}");
        }
    }
}

#[test]
fn drink_cannot_commit_during_equip() {
    let mut actor = load(source()).unwrap().spawn().unwrap();
    let mut life = Life::default();
    let mut buttons = Buttons::default();
    let before = actor.state.clone();
    assert!(actor.quick.toggle(3));
    let mut starts = Vec::new();
    for t in 1..=50 {
        life.begin_tick(Default::default(), Default::default());
        life.finish_tick(false, false, None);
        if t == 10 {
            buttons = Buttons::default();
        }
        actor.step_equipment(&mut buttons, &life, t);
        assert_eq!(actor.equipped_target(), Some(2));
        if t == 10 || t == 15 || t == 20 || t == 24 {
            // Even another input source supplying an ID cannot bypass
            // the actor's own equip clock on a valid equipment frame.
            buttons.input(true, actor.equipped_target(), &life);
            buttons.input(false, actor.equipped_target(), &life);
        }
        if t == 30 {
            buttons.input(true, actor.ready_target(&life), &life);
            buttons.input(false, actor.ready_target(&life), &life);
        }
        if buttons
            .step(&mut actor, &mut life, t, true, || None)
            .started
        {
            starts.push(t);
        }
        assert_eq!(actor.equip_complete, t >= 29);
        if t <= 29 {
            assert!(actor.using.is_none());
            assert_eq!(actor.state.revision(), before.revision());
            assert_eq!(actor.state.item(2), before.item(2));
        }
    }
    assert_eq!(starts, [34]);
    assert_eq!(actor.state.item(2).unwrap().water, WaterKind::Empty);
    assert_eq!(actor.state.revision(), before.revision() + 1);
}

#[test]
fn recipe_and_water_failures_keep_the_input_path_and_cause() {
    let check = |v: &Value, detail: &str| {
        let why = Scenario::load_detailed(&serde_json::to_vec(v).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert_eq!(why, format!("schema 1 {detail}"));
    };
    let mut p = source();
    p["recipes"] = json!([{"product":1930,"material":65535,"count":2,"operation":"combine"}]);
    check(&p, "recipes[0].material id=65535: UnknownDefinition");
    p["recipes"][0]["material"] = json!(1930);
    p["recipes"][0]["product"] = json!(65534);
    check(&p, "recipes[0].product id=65534: UnknownDefinition");
    let mut p = source();
    p["waters"] = json!([{"center":[0,0,0],"size":[1,1,1],"water":1},{"center":[0,0,0],"size":[0,1,1],"water":1}]);
    check(&p, "waters[1]: InvalidData");
}
