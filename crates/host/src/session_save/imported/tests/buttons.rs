use super::*;
use native_engine::{life::WaterKind, simulation::Presses};

fn water_setup() -> (Scenario, Binding) {
    let mut profile: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    profile["items"][0]["water"] = json!(0);
    profile["spawns"] = json!([]);
    profile["geometry"]["box_colliders"] = json!([[[-2., 4., -2.05], [2., 6., -2.]]]);
    profile["waters"] = json!([{"center":[0.,5.75,-2.],"size":[0.08,0.08,0.08],"water":1}]);
    let bytes = serde_json::to_vec(&profile).unwrap();
    let scenario = Scenario::load(&bytes).unwrap();
    let binding = Binding::new([1; 32], [2; 32], bytes);
    (scenario, binding)
}

#[test]
fn closing_the_window_after_a_miss_preserves_a_real_click_but_drops_a_physical_hold() {
    let dir = tempfile::tempdir().unwrap();
    let (scenario, binding) = water_setup();
    let sim = Simulator::new(1).unwrap();
    for (cut, clicked, expected) in [
        (30, true, Some(34)),
        (34, false, None),
        (35, false, None),
        (38, false, None),
        (35, true, Some(39)),
        (38, true, Some(39)),
    ] {
        let mut game = Session::new(World::demo(42, 0), &scenario).unwrap();
        let mut starts = Vec::new();
        for tick in 1..=49 {
            let press = tick == 33 || clicked && tick == if cut == 30 { 30 } else { 35 };
            let cmd = Command {
                slot: (tick == 1).then_some(3),
                yaw: if cut != 30 && tick == 34 { 18000 } else { 0 },
                secondary: cut != 30 && tick >= 33 && tick <= cut && (!clicked || tick < 35),
                presses: Some(Presses {
                    hand: game.actor().held(),
                    secondary: press && tick <= cut,
                    ..Default::default()
                }),
                ..Command::default()
            };
            if game
                .step(&sim, tick, cmd, &Scene::default())
                .unwrap()
                .started
            {
                starts.push(tick);
            }
            if tick == cut {
                let seat = offline(&game);
                let path = dir.path().join(format!("{cut}-{clicked}.json"));
                let mut writer = Writer::default();
                Binding::new([1; 32], [2; 32], binding.rules.clone())
                    .submit(
                        &mut writer,
                        path.clone(),
                        seat.freeze_offline(seat.committed_input()).unwrap(),
                        controls(),
                    )
                    .unwrap();
                writer.finish().unwrap();
                let file: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                let saved = &file["session"]["state"]["buttons"];
                assert_eq!(saved.get("secondary_held"), Some(&json!(cmd.secondary)));
                assert_eq!(
                    saved.get("secondary_pending"),
                    Some(&json!(clicked.then_some(2)))
                );
                let (s, _) = binding.open(&path).unwrap();
                let loaded = CompletedSeat::offline(
                    &s.world,
                    &s.player,
                    &s.life,
                    &s.gestures,
                    &s.actor,
                    s.ground.as_ref(),
                )
                .unwrap()
                .freeze();
                let state = serde_json::to_value(&loaded).unwrap();
                assert_eq!(state["buttons"]["secondary_held"], false);
                assert_eq!(
                    state["buttons"]["secondary_pending"],
                    saved["secondary_pending"]
                );
                game = loaded.restore(&scenario).unwrap();
            }
        }
        assert_eq!(
            starts,
            expected.into_iter().collect::<Vec<_>>(),
            "{cut} {clicked}"
        );
        assert_eq!(
            game.actor().state.item(2).unwrap().water,
            if clicked {
                WaterKind::Clean
            } else {
                WaterKind::Empty
            }
        );
    }
}

#[test]
fn reopening_a_window_clears_the_previous_stop_but_keeps_an_accepted_click() {
    let dir = tempfile::tempdir().unwrap();
    let (scenario, binding) = water_setup();
    let sim = Simulator::new(1).unwrap();
    for cut in [144, 145] {
        let mut game = Session::new(World::demo(42, 0), &scenario).unwrap();
        let mut starts = Vec::new();
        for tick in 1..=310 {
            let cmd = Command {
                slot: (tick == 1).then_some(3),
                primary: (33..=144).contains(&tick),
                presses: Some(Presses {
                    hand: game.actor().held(),
                    primary: tick == 33 || tick == cut + 1,
                    secondary: tick == 38,
                    ..Default::default()
                }),
                ..Command::default()
            };
            if game
                .step(&sim, tick, cmd, &Scene::default())
                .unwrap()
                .started
            {
                starts.push(tick);
            }
            if tick == cut || tick == 147 {
                let seat = offline(&game);
                let path = dir.path().join(format!("open-{cut}-{tick}.json"));
                let mut writer = Writer::default();
                Binding::new([1; 32], [2; 32], binding.rules.clone())
                    .submit(
                        &mut writer,
                        path.clone(),
                        seat.freeze_offline(seat.committed_input()).unwrap(),
                        controls(),
                    )
                    .unwrap();
                writer.finish().unwrap();
                let file: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                let saved = &file["session"]["state"]["buttons"];
                assert_eq!(saved["held"], tick == 144);
                assert_eq!(saved["pending"], json!((tick == 147).then_some(2)));
                let (s, _) = binding.open(&path).unwrap();
                let loaded = CompletedSeat::offline(
                    &s.world,
                    &s.player,
                    &s.life,
                    &s.gestures,
                    &s.actor,
                    s.ground.as_ref(),
                )
                .unwrap()
                .freeze();
                let state = serde_json::to_value(&loaded).unwrap();
                for field in [
                    "held",
                    "secondary_held",
                    "primary_latched",
                    "secondary_latched",
                ] {
                    assert_eq!(
                        state["buttons"].get(field),
                        Some(&json!(false)),
                        "{cut} {tick} {field}"
                    );
                }
                assert!(state["buttons"].get("stops").is_none());
                assert_eq!(state["buttons"]["pending"], saved["pending"]);
                game = loaded.restore(&scenario).unwrap();
            }
        }
        assert_eq!(starts, [39, 149], "{cut}");
        assert_eq!(game.actor().state.item(2).unwrap().water, WaterKind::Empty);
    }
}
