use super::*;
use native_engine::life::Life;

#[test]
#[ignore = "local inventory and validated durations, no window or audio"]
fn local_selection_and_use_match_with_or_without_a_character() {
    let replay = |with_view: bool| {
        let (mut d, preview, _menu) = local::load_with_menu("inventory/inventory.json", 42);
        let mut view = with_view.then_some(preview);
        let mut life = Life::default();
        life.apply(native_engine::life::Effect {
            food: -80,
            health: -60,
            ..Default::default()
        });
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.set_mode(Mode::Closed);
        let id = p
            .state
            .items()
            .iter()
            .find(|i| i.kind == 13 && i.place.is_some_and(|p| p.page < 8))
            .unwrap()
            .id;
        p.try_draw(id);
        d.step_equipment(view.as_mut(), 0, &life).unwrap();
        d.primary_button(true, &life);
        let mut history = Vec::new();
        for tick in 1..=380 {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            let events = d.hands().unwrap().step(&mut life, tick, false, None);
            if with_view {
                d.present_inventory(tick, events, view.as_mut()).unwrap();
            }
            if d.using_item() {
                d.primary_button(false, &life);
            }
            let p = &d.active.as_deref().unwrap().0;
            assert_eq!(p.state.item(id).is_none(), life.input_frame() >= 76);
            history.push((
                p.held(),
                p.equip_complete,
                d.using_item(),
                p.state.revision(),
                life.vitals(),
            ));
        }
        assert_eq!(life.vitals().food, 75);
        history
    };
    assert_eq!(replay(false), replay(true));
}

#[test]
#[ignore = "local equipment and animation profile, no window or audio"]
fn local_ladder_clears_draw_and_pending_use_on_the_first_frame() {
    let (mut d, mut preview, _menu) = local::load_with_menu("inventory/inventory.json", 42);
    let mut life = Life::default();
    let mut start = 0;
    for (kind, key) in [(13, Digit3), (363, Digit1), (97, Digit2), (337, Digit3)] {
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.set_mode(Mode::Closed);
        let item = *p.state.items().iter().find(|i| i.kind == kind).unwrap();
        let revision = p.state.revision();
        if key == Digit3 {
            assert!(p.actor.inventory.bind_slot(0, Some(item.id)));
        }
        let binding = p.quick().key(item.id).unwrap();
        p.try_draw(item.id);
        d.sync_equipment(&mut preview, start, &life).unwrap();
        assert_eq!(d.active.as_deref().unwrap().0.held(), Some(item.id));
        d.primary_button(true, &life);
        d.secondary_button(true, &life);
        for offset in 1..=12 {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            let tick = start + offset;
            let events = d.hands().unwrap().step(&mut life, tick, offset <= 6, None);
            d.present_inventory(tick, events, Some(&mut preview))
                .unwrap();
            assert!(!d.hands_busy());
            assert!(!d.using_item());
            let p = &mut d.active.as_deref_mut().unwrap().0;
            assert_eq!(p.state.revision(), revision);
            assert_eq!(p.state.item(item.id), Some(item));
            assert_eq!(p.quick().key(item.id), Some(binding));
            if offset <= 6 {
                assert!(p.select_key(key));
                assert!(!p.hands_busy());
            }
        }
        start += 12;
    }
}

// Host side reads only the numeric rules. On the other side, real local
// presentation can run after a hand update but must not change its result.
#[test]
#[ignore = "local matching inventory and gameplay rules, no window or audio"]
fn local_session_and_client_items_agree_every_tick() {
    use native_engine::{
        Simulator, World,
        inventory::actor::{Control, Scenario},
        simulation::{Command, Scene, Session},
    };
    let bytes = std::fs::read(std::env::var_os("NATIVE_GAMEPLAY_RULES").unwrap()).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let mut session = Session::new(World::demo(42, 0), &rules).unwrap();
    let sim = Simulator::new(1).unwrap();
    let scene = Scene::default();
    let id = session
        .actor()
        .state
        .items()
        .iter()
        .find(|i| i.kind == 13 && i.place.is_some_and(|p| p.page == 2))
        .unwrap()
        .id;
    let (mut client, mut view, _menu) = local::load_with_menu("inventory/inventory.json", 42);
    let mut life = Life::default();
    // The local profile can also allocate stationary world items. Rebuild
    // these from the authored input, not from either revision counter. The
    // tested consumption neither grants nor touches world instances, so the
    // additions commute with the action. With no spawns this is an exact
    // comparison of the two unmodified inventories.
    #[derive(serde::Deserialize)]
    struct Spawn {
        kind: u16,
        quality: Option<u8>,
        fill_percent: u8,
    }
    #[derive(serde::Deserialize)]
    struct Map {
        spawns: Vec<Spawn>,
    }
    let dir = std::path::PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let map: Map =
        serde_json::from_slice(&std::fs::read(dir.join("inventory/ground.json")).unwrap()).unwrap();
    let populated = |session: &Session| {
        let mut expected = session.actor().state.clone();
        for entry in &map.spawns {
            if expected.definition(entry.kind).is_some() {
                expected
                    .spawn_ground(
                        expected.revision(),
                        entry.kind,
                        entry.quality.expect("fixed-quality fixture"),
                        entry.fill_percent,
                    )
                    .unwrap();
            }
        }
        expected
    };
    assert_eq!(
        client.active.as_deref().unwrap().0.state,
        populated(&session)
    );
    let mut starts = 0;
    let mut consumed = 0;
    for tick in 1..=480 {
        let control = (tick == 1).then(|| (session.snapshot().revision, Control::Activate(id)));
        let primary = (60..=70).contains(&tick);
        let host = session
            .step(
                &sim,
                tick,
                Command {
                    primary,
                    control,
                    ..Default::default()
                },
                &scene,
            )
            .unwrap();
        if tick == 1 {
            client.active.as_deref_mut().unwrap().0.try_draw(id);
        }
        client.primary_button(primary, &life);
        life.begin_tick(Default::default(), Default::default());
        life.finish_tick(false, false, None);
        let local = client.hands().unwrap().step(&mut life, tick, false, None);
        assert_eq!(host.started, local.action.started, "start at {tick}");
        assert_eq!(host.outcome, local.action.outcome, "completion at {tick}");
        assert_eq!(host.equipment, local.equipment, "equipment at {tick}");
        starts += usize::from(host.started);
        consumed += usize::from(local.completed_consumption);
        client
            .present_inventory(tick, local, Some(&mut view))
            .unwrap();
        let panel = &client.active.as_deref().unwrap().0;
        let snapshot = session.snapshot();
        assert_eq!(snapshot.held, panel.held(), "selection at {tick}");
        assert_eq!(
            snapshot.using,
            panel.using.as_ref().map(|u| u.id()),
            "use at {tick}"
        );
        assert_eq!(snapshot.vitals, life.vitals(), "vitals at {tick}");
        assert_eq!(populated(&session), panel.state, "inventory at {tick}");
    }
    assert_eq!((starts, consumed), (1, 1));
    assert!(session.actor().state.item(id).is_none());
}
