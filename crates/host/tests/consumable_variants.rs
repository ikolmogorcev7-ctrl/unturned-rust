//! Public grant -> instance selection -> consumption across two host v3 saves.
#![forbid(unsafe_code)]

use native_engine::{
    Player, Simulator, World,
    inventory::{
        DefinitionId, Item, ItemId,
        actor::{Control, Scenario},
        use_action::Outcome,
    },
    life::{Life, WaterKind},
    simulation::{Command, CompletedSeat, InventoryPlayer, ItemCommand, Scene, Session, Snapshot},
};
use native_host::{
    protocol::{DATAGRAM, Input, State, VERSION},
    save::Writer,
    session_save,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

const LOSSES: [u8; 2] = [7, 19];
const START: u64 = 20;
const FINISH: u64 = 48;

fn rules(losses: [u8; 2]) -> Vec<u8> {
    let meal = |id: DefinitionId, virus: u8| {
        json!({
            "definition":{"id":id,"size":[2,2]}, "usable":true, "equip_ticks":12,
            "action":{"consume":{"ticks":24,"effect":{"virus":virus},"reward":{"item":1930}}}
        })
    };
    serde_json::to_vec(&json!({
        "schema":1, "hands":{"page":2,"size":[6,4]}, "nearby":{"page":8,"size":[8,16]},
        "catalog":[
            meal(1931, losses[0]), meal(61089, losses[1]),
            {"definition":{"id":1930,"size":[2,1]},"usable":false},
            {"definition":{"id":337,"size":[2,2],"flask":{"clean_water":35}},
             "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}}}
        ],
        "items":[
            {"id":12,"kind":1931,"quality":63,"fill_percent":42,"place":{"page":2,"cell":[0,0]}},
            {"id":40,"kind":337,"quality":67,"fill_percent":37,"water":2,"place":{"page":2,"cell":[2,0]}}
        ],
        "shortcuts":[null,null,null,null,null,null,null,null]
    })).unwrap()
}

// Only the owner can issue grants. Enter the session through a validated seat
// with empty hands so that the first wire command must actually choose an ID.
fn granted(scenario: &Scenario) -> (Session, [ItemId; 2]) {
    let mut actor = InventoryPlayer::from(scenario.spawn().unwrap());
    let ids = [1931, 61089].map(|kind| {
        let grant = actor
            .item_command(
                None,
                ItemCommand::Grant {
                    revision: actor.state.gameplay_revision(),
                    kind,
                    count: 1,
                },
            )
            .grant
            .unwrap()
            .unwrap();
        assert_eq!((grant.carried, grant.dropped), (1, 0));
        let item = actor.state.item(grant.first_id).unwrap();
        assert_eq!(
            (item.kind, item.quality, item.fill_percent),
            (kind, 100, 100)
        );
        grant.first_id
    });
    assert_eq!(ids, [41, 42]);
    actor.inventory.control_carried(Control::Stow);
    assert_eq!((actor.selected(), actor.held()), (None, None));
    let game = CompletedSeat::offline(
        &World::demo(42, 0),
        &Player::spawn([0.; 3]),
        &Life::default(),
        &Default::default(),
        &actor,
        None,
    )
    .unwrap()
    .freeze()
    .restore(scenario)
    .unwrap();
    (game, ids)
}

fn reopen(game: &Session, sim: &Simulator, file: &Path, profile: &[u8], wrong: &[u8]) -> Session {
    let mut writer = Writer::default();
    session_save::submit(
        &mut writer,
        file.into(),
        game,
        Sha256::digest(profile).into(),
        None,
    )
    .unwrap();
    writer.finish().unwrap();
    let bytes = fs::read(file).unwrap();
    let doc: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(doc["session"]["schema"], 3);
    let error = session_save::open(Some(file), true, wrong, sim, None)
        .err()
        .expect("different rules accepted");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert!(error.to_string().contains("rules mismatch"), "{error}");
    assert_eq!(fs::read(file).unwrap(), bytes);

    let (loaded, stream) = session_save::open(Some(file), true, profile, sim, None).unwrap();
    assert!(stream.is_none());
    assert_eq!(
        serde_json::to_value(loaded.freeze()).unwrap(),
        serde_json::to_value(game.freeze()).unwrap()
    );
    loaded
}

fn through_input(tick: u64, command: Command) -> Input {
    let bytes = serde_json::to_vec(&Input {
        version: VERSION,
        tick,
        command,
    })
    .unwrap();
    let input = Input::decode(&bytes).unwrap();
    assert_eq!(
        (input.version, input.tick, input.command),
        (VERSION, tick, command)
    );
    input
}

fn state_matches(state: &Value, snapshot: &Snapshot) -> bool {
    state.get("tick") == Some(&json!(snapshot.tick))
        && state.get("revision") == Some(&json!(snapshot.revision))
        && state.get("held") == Some(&json!(snapshot.held))
        && state.get("using") == Some(&json!(snapshot.using))
        && state.get("vitals") == Some(&json!(snapshot.vitals))
        && state.pointer("/vitals/immunity").and_then(Value::as_u64)
            == Some(u64::from(snapshot.vitals.immunity))
}

fn check_state(snapshot: &Snapshot) {
    let mut bytes = [0; DATAGRAM];
    let len = State::encode(snapshot, &mut bytes).unwrap();
    let data: Value = serde_json::from_slice(&bytes[..len]).unwrap();
    assert_eq!(data["version"], VERSION);
    let state = &data["snapshot"];
    assert!(state_matches(state, snapshot), "{state} vs {snapshot:?}");

    // On completion "using" is null, and without a spare so is "held".
    // Both keys must remain present even when their values are null.
    if snapshot.tick == 29 || snapshot.tick == FINISH {
        for (parent, key) in [
            ("", "tick"),
            ("", "revision"),
            ("", "held"),
            ("", "using"),
            ("", "vitals"),
            ("/vitals", "immunity"),
        ] {
            let mut changed = state.clone();
            let object = changed
                .pointer_mut(parent)
                .unwrap()
                .as_object_mut()
                .unwrap();
            let value = object.remove(key).unwrap();
            assert!(!state_matches(&changed, snapshot), "missing {key}");
            changed.pointer_mut(parent).unwrap()["renamed"] = value;
            assert!(!state_matches(&changed, snapshot), "renamed {key}");
        }
    }
}

fn check_inventory(
    game: &Session,
    snapshot: &Snapshot,
    chosen: Item,
    other: Item,
    mut spare: Item,
    flask: Item,
) {
    let bag = &game.actor().state;
    let done = snapshot.tick >= FINISH;
    let held = if !done {
        Some(chosen.id)
    } else if chosen.kind == spare.kind {
        spare.place = chosen.place;
        Some(spare.id)
    } else {
        None
    };
    assert_eq!(game.actor().selected(), held);
    assert_eq!(snapshot.held, held);
    assert_eq!(bag.items().len(), 4);
    for preserved in [other, spare, flask] {
        assert_eq!(bag.item(preserved.id), Some(preserved));
    }
    assert_eq!(bag.item(chosen.id), (!done).then_some(chosen));
    if done {
        let reward = bag.item(43).unwrap();
        assert_eq!(
            (reward.kind, reward.quality, reward.fill_percent),
            (1930, 100, 100)
        );
    }
}

fn exercise(index: usize, immunity: u8) {
    let profile = rules(LOSSES);
    let scenario = Scenario::load_detailed(&profile).unwrap();
    let mut altered = LOSSES;
    altered[index] += 1;
    let wrong = rules(altered);
    Scenario::load_detailed(&wrong).unwrap();
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (mut reference, ids) = granted(&scenario);
    let (mut game, _) = granted(&scenario);
    let item = |id| reference.actor().state.item(id).unwrap();
    let (chosen, other, spare, flask) =
        (item(ids[index]), item(ids[1 - index]), item(12), item(40));
    assert_eq!(
        (spare.kind, spare.quality, spare.fill_percent),
        (1931, 63, 42)
    );
    assert_eq!(
        (flask.kind, flask.water, flask.quality, flask.fill_percent),
        (337, WaterKind::Salty, 67, 37)
    );
    assert_eq!(reference.snapshot().vitals.immunity, 100);
    let revision = reference.snapshot().revision;

    // Input frames 4 and 10 land on native ticks 20 and 48. A duration
    // of 24 native ticks needs six input frames (strictly greater).
    for tick in 1..=FINISH + 24 {
        let command = Command {
            control: (tick == 1).then_some((revision, Control::Activate(chosen.id))),
            primary: tick == 16,
            ..Command::default()
        };
        let expected = reference
            .step(&sim, tick, command, &Scene::default())
            .unwrap();
        let input = through_input(tick, command);
        let event = game
            .step(&sim, input.tick, input.command, &Scene::default())
            .unwrap();
        assert_eq!(event.equipment, expected.equipment);
        assert_eq!(event.started, expected.started);
        assert_eq!(event.outcome, expected.outcome);
        assert_eq!(event.started, tick == START, "start at {tick}");
        if tick == FINISH {
            let Outcome::Consumed(spent) = event.outcome else {
                panic!("missing consumption")
            };
            assert_eq!(spent.item, chosen);
            assert_eq!(spent.replacement, (index == 0).then_some(spare.id));
            assert_eq!(spent.reward, game.actor().state.item(43));
        } else {
            assert_eq!(event.outcome, Outcome::Waiting, "tick {tick}");
        }
        let snapshot = game.snapshot();
        assert_eq!(snapshot, reference.snapshot(), "tick {tick}");
        assert_eq!(game.actor().state, reference.actor().state);
        assert_eq!(snapshot.revision, revision + u64::from(tick >= FINISH));
        assert_eq!(
            snapshot.vitals.immunity,
            if tick < FINISH { 100 } else { immunity }
        );
        let active = (START..FINISH).contains(&tick);
        assert_eq!(snapshot.using, active.then_some(chosen.id));
        assert_eq!(
            game.actor()
                .using
                .as_ref()
                .map(|u| (u.kind(), u.finish_frame())),
            active.then_some((chosen.kind, 10))
        );
        check_inventory(&game, &snapshot, chosen, other, spare, flask);
        check_state(&snapshot);
        if tick == 29 || tick == FINISH {
            let path = dir.path().join(format!("tick-{tick}"));
            game = reopen(&game, &sim, &path, &profile, &wrong);
            assert_eq!(game.snapshot(), snapshot);
            let ages = game
                .actor()
                .equipment_ages(tick, game.completed().life())
                .unwrap();
            assert_eq!(ages.using, active.then_some(9));
        }
    }
}

#[test]
fn granted_1931_consumes_the_selected_copy_and_equips_its_spare() {
    exercise(0, 93);
}

#[test]
fn granted_61089_uses_its_own_effect_and_leaves_the_hand_empty() {
    exercise(1, 81);
}
