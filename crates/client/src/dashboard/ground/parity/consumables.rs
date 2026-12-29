//! Compare a real dashboard click and a separately scripted host turn.
//! Only the numeric profile and the expected instance IDs are shared.
use super::*;
use native_engine::{
    inventory::{actor::Control, refill::Button, use_action::Outcome},
    simulation::{CompletedSeat, InventoryPlayer},
};
use winit::{event::MouseButton, keyboard::KeyCode};

const GRANTS: [(DefinitionId, ItemId); 2] = [(1931, 41), (61089, 42)];
const START: u64 = 20;
const FINISH: u64 = 48;

// Same synthetic profile as native-host/tests/consumable_variants.rs.
// Build UI labels from the rules without adding presentation fields to them.
fn scenario() -> Scenario {
    let meal = |id: DefinitionId, virus: u8| {
        json!({
            "definition":{"id":id,"size":[2,2]}, "usable":true, "equip_ticks":12,
            "action":{"consume":{"ticks":24,"effect":{"virus":virus},"reward":{"item":1930}}}
        })
    };
    let profile = json!({
        "schema":1, "hands":{"page":2,"size":[6,4]}, "nearby":{"page":8,"size":[8,16]},
        "catalog":[
            meal(1931, 7), meal(61089, 19),
            {"definition":{"id":1930,"size":[2,1]},"usable":false},
            {"definition":{"id":337,"size":[2,2],"flask":{"clean_water":35}},
             "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}}}
        ],
        "items":[
            {"id":12,"kind":1931,"quality":63,"fill_percent":42,"place":{"page":2,"cell":[0,0]}},
            {"id":40,"kind":337,"quality":67,"fill_percent":37,"water":2,"place":{"page":2,"cell":[2,0]}}
        ],
        "shortcuts":[null,null,null,null,null,null,null,null]
    });
    Scenario::load_detailed(&serde_json::to_vec(&profile).unwrap()).unwrap()
}

fn granted_panel(rules: &Scenario, player: &Player) -> Panel {
    let actor = rules.spawn().unwrap();
    let catalog = actor
        .rules()
        .entries()
        .map(|rule| {
            let id = rule.definition.id;
            (
                id,
                Entry {
                    definition: rule.definition,
                    name: format!("Item {id}"),
                    icon: Icon::Other,
                    details: details::Details {
                        usable: rule.usable,
                        ..Default::default()
                    },
                    art_source: None,
                    paged: false,
                    world_quality: Default::default(),
                    legendary: false,
                    rarity: None,
                },
            )
        })
        .collect();
    let mut panel = Panel::with_actor(actor, catalog);
    panel.layout = Layout::new([1440, 810], 1., &panel.state);
    // Administrative setup before simulation. Each submit commits separately.
    for (kind, id) in GRANTS {
        assert!(panel.open_key(KeyCode::Enter));
        panel.chat.append(&format!("/i {kind}"));
        panel.key(KeyCode::Enter, None, false);
        assert!(panel.state.item(id).is_none());
        assert!(panel.commit_item_input(0, true, player, DropWorld::default()));
        assert_eq!(
            panel.chat.history.back().unwrap(),
            &format!("Received Item {kind} [{kind}] x1")
        );
        let item = panel.state.item(id).unwrap();
        assert_eq!(
            (item.kind, item.quality, item.fill_percent),
            (kind, 100, 100)
        );
    }
    panel.queue_control(Control::Stow);
    assert!(panel.commit_item_input(0, true, player, DropWorld::default()));
    assert_eq!(panel.actor.selected(), None);
    panel
}

fn granted_host(rules: &Scenario) -> Session {
    let mut actor = InventoryPlayer::from(rules.spawn().unwrap());
    for (kind, id) in GRANTS {
        let event = actor.item_command(
            None,
            ItemCommand::Grant {
                revision: actor.state.gameplay_revision(),
                kind,
                count: 1,
            },
        );
        let result = event.grant.unwrap().unwrap();
        assert_eq!(
            (result.first_id, result.carried, result.dropped),
            (id, 1, 0)
        );
    }
    actor.inventory.control_carried(Control::Stow);
    CompletedSeat::offline(
        &empty_world(),
        &Player::spawn([0.; 3]),
        &Life::default(),
        &Default::default(),
        &actor,
        None,
    )
    .unwrap()
    .freeze()
    .restore(rules)
    .unwrap()
}

fn click(panel: &mut Panel, rect: Rect, button: MouseButton) {
    panel.cursor = Some([rect.x + rect.width * 0.5, rect.y + rect.height * 0.5]);
    panel.mouse(button, true);
    panel.mouse(button, false);
}

pub(super) fn equip_from_card(panel: &mut Panel, id: ItemId) {
    let before = panel.actor.selected();
    assert!(panel.open_key(KeyCode::KeyG));
    panel
        .motion
        .advance(Instant::now() + Duration::from_secs(1), true);
    let cell = panel
        .layout
        .item(panel.state.item(id).unwrap(), &panel.catalog)
        .unwrap();
    click(panel, cell, MouseButton::Right);
    let (target, origin) = panel.context.unwrap();
    assert_eq!(target, id);
    assert_eq!(panel.actions(target)[0], Some(details::CardAction::Equip));
    let equip = panel.selection_card(target, origin).buttons[0];
    click(panel, equip, MouseButton::Left);
    assert_eq!(panel.actor.selected(), before);
}

fn host_command(tick: u64, id: ItemId) -> Command {
    // Two grants have advanced the host revision from zero to two.
    Command {
        control: (tick == 1).then_some((2, Control::Activate(id))),
        primary: tick == 16,
        ..Default::default()
    }
}

fn compare_saves(local: CompletedSeat<'_>, host: CompletedSeat<'_>, tick: u64) {
    let mut left = super::completed::gameplay(local);
    let mut right = super::completed::gameplay(host);
    if tick == 16 {
        // Both mouse edges have arrived locally. The host still has the
        // one-tick pulse. Check each level explicitly and compare the rest.
        let held = |s: &mut serde_json::Value| s["buttons"].as_object_mut().unwrap().remove("held");
        assert_eq!(held(&mut left), Some(json!(false)));
        assert_eq!(held(&mut right), Some(json!(true)));
    }
    if (16..20).contains(&tick) {
        // The level-only diagnostic command cannot record a Stop between
        // samples. Check this one additional difference through frame 4.
        assert_eq!(left["buttons"].get("stops"), Some(&json!([true, false])));
        assert!(right["buttons"].get("stops").is_none());
        right["buttons"]["stops"] = json!([true, false]);
    }
    assert_eq!(left, right, "completed state at tick {tick}");
}

fn check_state(
    seat: CompletedSeat<'_>,
    tick: u64,
    initial: &Inventory,
    chosen: Item,
    immunity: u8,
    replacement: Option<ItemId>,
) {
    assert!(seat.valid_controller(0));
    assert_eq!(seat.world().tick, tick);
    let actor = seat.actor();
    let done = tick >= FINISH;
    let active = (START..FINISH).contains(&tick);
    let held = if done { replacement } else { Some(chosen.id) };
    assert_eq!(
        (actor.held(), actor.selected()),
        (held, held),
        "hand {tick}"
    );
    assert_eq!(
        actor
            .using
            .as_ref()
            .map(|u| (u.id(), u.kind(), u.finish_frame())),
        active.then_some((chosen.id, chosen.kind, 10)),
        "use {tick}"
    );
    let ages = actor.equipment_ages(tick, seat.life()).unwrap();
    assert_eq!(ages.using, active.then(|| (tick - START) as u32));
    assert_eq!(
        seat.life().vitals().immunity,
        if done { immunity } else { 100 }
    );
    let bag = &actor.state;
    assert_eq!(bag.gameplay_revision(), 2 + u64::from(done));
    assert_eq!(bag.items().len(), 4);
    for mut item in initial.items().iter().copied() {
        if done && replacement == Some(item.id) {
            item.place = chosen.place;
        }
        let spent = done && item.id == chosen.id;
        assert_eq!(
            bag.item(item.id),
            (!spent).then_some(item),
            "item {} at {tick}",
            item.id
        );
    }
    if done {
        let reward = bag.item(43).unwrap();
        assert_eq!(
            (reward.kind, reward.quality, reward.fill_percent),
            (1930, 100, 100)
        );
    }
}

fn exercise(id: ItemId, kind: DefinitionId, immunity: u8, replacement: Option<ItemId>) {
    let rules = scenario();
    let simulator = Simulator::new(1).unwrap();
    let mut world = empty_world();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut vision = crate::vision::VisionInput::new(Some(7));
    let mut panel = granted_panel(&rules, &player);
    let mut host = granted_host(&rules);
    let mut exact = granted_host(&rules);
    assert_eq!(panel.state, host.actor().state);
    let initial = panel.state.clone();
    let chosen = initial.item(id).unwrap();
    assert_eq!(chosen.kind, kind);
    let spare = initial.item(12).unwrap();
    assert_eq!(
        (spare.kind, spare.quality, spare.fill_percent),
        (1931, 63, 42)
    );
    let flask = initial.item(40).unwrap();
    assert_eq!(
        (flask.kind, flask.quality, flask.fill_percent, flask.water),
        (337, 67, 37, WaterKind::Salty)
    );

    for tick in 1..=72 {
        if tick == 1 {
            assert_eq!(panel.actor.selected(), None);
            equip_from_card(&mut panel, id);
        }
        if tick == 16 {
            assert!(panel.actor.equip_complete);
            panel.button(Button::Primary, true, &life);
            panel.button(Button::Primary, false, &life);
        }
        let actions = panel.turn_actions(&life, false);
        assert_eq!(
            panel.commit_item_input(tick, actions.active(), &player, DropWorld::default()),
            tick == 1
        );
        assert!(panel.mode == Mode::Closed);
        let step = PlayerTick {
            lean: None,
            tick,
            input: Default::default(),
            ladder: Default::default(),
            desired: native_engine::PlayerStance::Stand,
            direction: -Vec3::Z,
            simulator: &simulator,
            world: &mut world,
            scene: Scene::default(),
            attached: false,
        };
        let local = panel
            .simulate_player(step, &mut player, &mut life, &mut gestures, 0., &mut vision)
            .unwrap()
            .hands
            .unwrap();
        let remote = host
            .step(&simulator, tick, host_command(tick, id), &Scene::default())
            .unwrap();
        let command = Command {
            primary: false,
            presses: Some(native_engine::simulation::Presses {
                hand: exact.actor().held(),
                primary: tick == 16,
                primary_released: tick == 16,
                ..Default::default()
            }),
            ..host_command(tick, id)
        };
        let result = exact
            .step(&simulator, tick, command, &Scene::default())
            .unwrap();
        assert_eq!(result.equipment, remote.equipment);
        assert_eq!(result.started, remote.started);
        assert_eq!(result.outcome, remote.outcome);
        assert_eq!(local.equipment, remote.equipment, "equipment {tick}");
        assert_eq!(local.action.started, remote.started, "start {tick}");
        assert_eq!(local.action.outcome, remote.outcome, "outcome {tick}");
        assert_eq!(local.action.started, tick == START);
        assert_eq!(local.completed_consumption, tick == FINISH);
        if tick == FINISH {
            let Outcome::Consumed(spent) = local.action.outcome else {
                panic!("missing consumption")
            };
            assert_eq!(spent.item, chosen);
            assert_eq!(spent.replacement, replacement);
            assert_eq!(spent.reward, panel.state.item(43));
        } else {
            assert_eq!(local.action.outcome, Outcome::Waiting);
        }

        let seat = panel.completed(&world, &player, &life, &gestures).unwrap();
        assert_eq!(
            super::completed::gameplay(seat),
            super::completed::gameplay(exact.completed()),
            "both button edges at tick {tick}"
        );
        compare_saves(seat, host.completed(), tick);
        for side in [seat, host.completed()] {
            check_state(side, tick, &initial, chosen, immunity, replacement);
        }
        assert_eq!(host.actor().state, panel.state, "inventory {tick}");
        assert_eq!(host.actor().equip_complete, panel.actor.equip_complete);
        assert_eq!(host.snapshot().vitals, life.vitals(), "vitals {tick}");
        if tick == 29 || tick == FINISH {
            let saved = serde_json::to_vec(&seat.freeze()).unwrap();
            assert_eq!(saved, serde_json::to_vec(&exact.freeze()).unwrap());
            assert_eq!(
                saved,
                serde_json::to_vec(&host.freeze()).unwrap(),
                "snapshot {tick}"
            );
            let loaded = serde_json::from_slice::<SessionSave>(&saved)
                .unwrap()
                .restore_offline(&rules)
                .unwrap();
            assert!(loaded.ground.is_none() && loaded.map.is_none());
            world = loaded.world;
            player = loaded.player;
            life = loaded.life;
            gestures = loaded.gestures;
            panel.actor = loaded.actor;
            panel.layout.rebuild(&panel.actor.state);
            let restored = panel.completed(&world, &player, &life, &gestures).unwrap();
            assert_eq!(serde_json::to_vec(&restored.freeze()).unwrap(), saved);
            check_state(restored, tick, &initial, chosen, immunity, replacement);
        }
    }
    let final_seat = panel.completed(&world, &player, &life, &gestures).unwrap();
    assert_eq!(
        serde_json::to_vec(&final_seat.freeze()).unwrap(),
        serde_json::to_vec(&host.freeze()).unwrap()
    );
}

#[test]
fn card_equips_granted_copy_and_consumption_draws_the_spare() {
    exercise(41, 1931, 93, Some(12));
}

#[test]
fn second_definition_has_its_own_effect_and_no_spare() {
    exercise(42, 61089, 81, None);
}
