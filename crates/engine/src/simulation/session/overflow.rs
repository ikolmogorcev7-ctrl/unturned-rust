//! Overflow must never grant a destination that the session cannot reach.
use super::*;
use crate::{
    ground::{GroundAction, GroundRequest},
    inventory::{Action, actor::Edit},
};
use serde_json::{Value, json};

fn scenario(mut rules: Value, physical: bool) -> Scenario {
    if physical {
        for entry in rules["catalog"].as_array_mut().unwrap() {
            entry["ground"] =
                json!({"half":[0.18,0.18,0.18],"center":[0,0.18,0],"height":0.18,"pivot":[0,0,0]});
        }
    }
    Scenario::load(&serde_json::to_vec(&rules).unwrap()).unwrap()
}

fn garment(swap: bool, full: bool, empty: bool) -> Value {
    let mut profile = json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":42,"size":[1,1]},"usable":true,"equip_ticks":6,
            "action":{"consume":{"ticks":12,"effect":{"food":3}}}},
            {"definition":{"id":43,"size":[1,1],"storage":{"page":3,"size":[2,2]}},"usable":false},
            {"definition":{"id":44,"size":[1,1],"storage":{"page":3,"size":[1,1]}},"usable":false}],
        "items":[{"id":2,"kind":43,"place":null}],
        "shortcuts":[null,null,null,null,null,null,null,null]
    });
    if !empty {
        let cell = if swap { [1, 1] } else { [0, 0] };
        profile["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":1,"kind":42,"place":{"page":3,"cell":cell}}));
        profile["shortcuts"][0] = json!(1);
    }
    if swap {
        profile["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":3,"kind":44,"place":{"page":2,"cell":[0,0]}}));
    }
    if full {
        profile["hands"]["size"] = json!([1, 1]);
        if swap {
            profile["items"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":4,"kind":42,"place":{"page":3,"cell":[0,0]}}));
        }
    }
    profile
}

fn resume(s: &Session, scenario: &Scenario) -> Session {
    let saved = serde_json::to_vec(&s.freeze()).unwrap();
    let game = serde_json::from_slice::<SessionSave>(&saved)
        .unwrap()
        .restore(scenario)
        .unwrap();
    assert_eq!(game.actor().state, s.actor().state);
    assert_eq!(game.snapshot(), s.snapshot());
    game
}

#[test]
fn offline_storage_finds_personal_space_or_rejects_the_whole_change() {
    let sim = Simulator::new(1).unwrap();
    for (swap, full, empty) in [
        (false, false, false),
        (true, false, false),
        (true, true, false),
        (false, true, false),
        (false, true, true),
    ] {
        let rules = scenario(garment(swap, full, empty), false);
        let mut game = Session::new(World::demo(7, 0), &rules).unwrap();
        let before = game.actor().state.clone();
        let action = if swap {
            Action::Wear(3)
        } else {
            Action::Remove(2)
        };
        let change = Command {
            inventory: Some(Edit {
                revision: game.snapshot().revision,
                action,
            }),
            ..Default::default()
        };
        let result = game
            .step(&sim, 1, change, &Scene::default())
            .unwrap()
            .inventory
            .unwrap();
        if full && !empty {
            assert!(matches!(result, Err(Reject::Full)), "{result:?}");
            assert_eq!(game.actor().state, before);
            let mut restored = resume(&game, &rules);
            assert!(matches!(
                restored
                    .step(&sim, 2, change, &Scene::default())
                    .unwrap()
                    .inventory,
                Some(Err(Reject::Full))
            ));
            assert_eq!(restored.actor().state, before);
        } else {
            result.unwrap();
            let mut restored = resume(&game, &rules);
            assert_eq!(
                restored.actor().state.item(2).unwrap().place.unwrap().page,
                2
            );
            if !empty {
                assert_eq!(
                    restored.actor().state.item(1).unwrap().place.unwrap().page,
                    2
                );
                restored
                    .step(
                        &sim,
                        2,
                        Command {
                            slot: Some(2),
                            ..Default::default()
                        },
                        &Scene::default(),
                    )
                    .unwrap();
                assert_eq!(restored.actor().held(), Some(1));
            }
        }
        assert_eq!(game.actor().state.ground_items().count(), 0);
    }
}

#[test]
fn physical_storage_overflow_is_still_retrievable_after_restore() {
    let sim = Simulator::new(1).unwrap();
    for swap in [false, true] {
        let rules = scenario(garment(swap, false, false), true);
        let mut game = Session::new(World::demo(7, 0), &rules).unwrap();
        let action = if swap {
            Action::Wear(3)
        } else {
            Action::Remove(2)
        };
        game.step(
            &sim,
            1,
            Command {
                inventory: Some(Edit {
                    revision: 0,
                    action,
                }),
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap()
        .inventory
        .unwrap()
        .unwrap();
        assert!(game.loose.bodies.get(1).is_some());
        let mut g = resume(&game, &rules);
        let cmd = Command {
            ground: Some(GroundRequest {
                id: 1,
                revision: g.snapshot().revision,
                action: GroundAction::Nearby,
            }),
            ..Default::default()
        };
        g.step(&sim, 2, cmd, &Scene::default())
            .unwrap()
            .inventory
            .unwrap()
            .unwrap();
        assert!(g.loose.bodies.get(1).is_none());
        assert_eq!(g.actor().state.item(1).unwrap().place.unwrap().page, 2);
    }
}

#[test]
fn container_return_respects_pickup_capability_even_after_mid_use_restore() {
    let sim = Simulator::new(1).unwrap();
    for (physical, width) in [(false, 1), (false, 2), (true, 1)] {
        let mut p = garment(false, false, false);
        p["hands"]["size"] = json!([width, 1]);
        p["items"] = json!([{"id":1,"kind":42,"place":{"page":2,"cell":[0,0]}}]);
        p["catalog"][0]["action"]["consume"]["reward"] = json!({"item":45});
        p["catalog"]
            .as_array_mut()
            .unwrap()
            .push(json!({"definition":{"id":45,"size":[1,1]},"usable":false}));
        let rules = scenario(p, physical);
        let mut game = Session::new(World::demo(7, 0), &rules).unwrap();
        let before = game.actor().state.clone();
        let mut completed = None;
        for t in 1..=31 {
            let cmd = Command {
                slot: (t == 1).then_some(2),
                primary: t == 11,
                ..Default::default()
            };
            let event = game.step(&sim, t, cmd, &Scene::default()).unwrap();
            if t == 20 {
                assert!(game.snapshot().using.is_some());
                game = resume(&game, &rules);
            }
            if !matches!(event.outcome, Outcome::Waiting) {
                assert!(completed.replace(event.outcome).is_none());
            }
        }
        let game = resume(&game, &rules);
        if !physical && width == 1 {
            assert!(matches!(completed, Some(Outcome::Cancelled)));
            assert_eq!(game.actor().state, before);
        } else {
            assert!(matches!(completed, Some(Outcome::Consumed(_))));
            if physical {
                assert!(game.loose.bodies.get(2).is_some());
                assert_eq!(game.actor().state.ground_item(2).unwrap().kind, 45);
            } else {
                assert_eq!(game.actor().state.item(2).unwrap().place.unwrap().page, 2);
            }
        }
    }
}
