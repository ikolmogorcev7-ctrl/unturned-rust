use super::*;
use native_engine::simulation::{
    MissingInput::{Disconnected, Gap},
    Presses,
};

fn flask_bytes(drink: bool) -> Vec<u8> {
    let mut p: Value = serde_json::from_slice(&rules()).unwrap();
    p["geometry"] = json!({"spawn":[0.,4.,0.],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![4.;81]},
        "box_colliders":[[[-2.,4.,-2.05],[2.,6.,-2.]]],"triangle_colliders":[],"ladders":[]});
    p["waters"] = json!([{"center":[0.,5.75,-2.],"size":[0.08,0.08,0.08],"water":1}]);
    if !drink {
        p["items"][0]["water"] = json!(0);
    }
    serde_json::to_vec(&p).unwrap()
}
fn flasks(drink: bool) -> Binding {
    Binding::new(&flask_bytes(drink)).unwrap()
}

fn step_input(r: &Roster, i: usize) -> Command {
    Command {
        presses: Some(Presses {
            hand: r.snapshot(i).unwrap().held,
            ..Default::default()
        }),
        ..Command::default()
    }
}

fn saved(r: &Roster) -> Value {
    serde_json::to_value(r.freeze().unwrap()).unwrap()
}

fn reopen(b: &Binding, r: &Roster) -> Roster {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("group");
    store(b, &path, r);
    let next = b.open(&path).unwrap();
    assert_eq!(saved(r), saved(&next));
    next
}

#[test]
fn explicit_release_a_missing_packet_and_a_disconnect_differ_on_both_sides_of_action_start() {
    let sim = Simulator::new(1).unwrap();
    for drink in [true, false] {
        let binding = flasks(drink);
        for leave in [0, 1] {
            for disconnect_before in [true, false] {
                let mut r = binding.start(&ids(), 2).unwrap();
                for tick in 1..=185 {
                    let mut cmds = [step_input(&r, 0), step_input(&r, 1)];
                    for (seat, c) in cmds.iter_mut().enumerate() {
                        match tick {
                            1 => c.slot = Some(3),
                            30 => {
                                assert_eq!(c.presses.unwrap().hand, Some(2 + seat as u32));
                                let press = c.presses.as_mut().unwrap();
                                press.primary = drink;
                                press.secondary = !drink;
                                c.primary = drink;
                                c.secondary = !drink;
                            }
                            31 if seat == leave && disconnect_before => {
                                *c = r.missing_input(seat, Disconnected).unwrap()
                            }
                            // Otherwise leave a normal release on one seat
                            // and a one-tick gap on the other.
                            31 if seat != leave => *c = r.missing_input(seat, Gap).unwrap(),
                            35 if seat == leave => {
                                *c = r.missing_input(seat, Disconnected).unwrap()
                            }
                            _ => {}
                        }
                        assert!(c.presses.is_some());
                    }
                    r.step(&sim, tick, &cmds).unwrap();
                    if matches!(tick, 30 | 31 | 34 | 35) {
                        r = reopen(&binding, &r);
                    }
                    for seat in 0..2 {
                        let id = seat as u32 + 2;
                        let active = seat != leave || !disconnect_before;
                        let view = r.snapshot(seat).unwrap();
                        let until = if drink { 173 } else { 116 };
                        assert_eq!(
                            view.using,
                            (active && (34..until).contains(&tick)).then_some(id),
                            "{drink} seat {seat} tick {tick}"
                        );
                        if drink {
                            assert_eq!(
                                view.vitals.immunity,
                                if active && tick >= 173 { 74 } else { 100 }
                            );
                        }
                        if matches!(tick, 30 | 31 | 34 | 35 | 185) {
                            let state = saved(&r);
                            let s = if seat == 0 {
                                &state["game"]
                            } else {
                                &state["guests"][0]
                            };
                            let key = if drink {
                                "pending"
                            } else {
                                "secondary_pending"
                            };
                            let hold = if drink { "held" } else { "secondary_held" };
                            assert_eq!(
                                s["buttons"].get(key),
                                Some(&json!((tick == 30 || tick == 31 && active).then_some(id)))
                            );
                            assert_eq!(
                                s["buttons"][hold],
                                tick == 30 || tick == 31 && seat != leave
                            );
                            let water = match (drink, tick >= 34 && active) {
                                (true, false) => 2,
                                (false, true) => 1,
                                _ => 0,
                            };
                            assert_eq!(s["kit"]["items"][0]["water"], water);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_gap_on_the_miss_or_the_next_tick_cannot_create_a_legacy_retry() {
    let sim = Simulator::new(1).unwrap();
    let b = flasks(false);
    for gap in [34, 35] {
        let mut game = b.start(&ids(), 2).unwrap();
        for tick in 1..=40 {
            let mut cmds = [step_input(&game, 0), step_input(&game, 1)];
            for (i, c) in cmds.iter_mut().enumerate() {
                if tick == 1 {
                    c.slot = Some(3);
                }
                if matches!(tick, 33 | 34) {
                    c.yaw = 18000;
                }
                if tick == 33 {
                    c.presses.as_mut().unwrap().secondary = true;
                }
                c.secondary = tick >= 33 && (i == 1 || tick <= gap);
                if tick == gap {
                    *c = game.missing_input(i, Gap).unwrap();
                }
                assert!(c.presses.is_some());
            }
            game.step(&sim, tick, &cmds).unwrap();
            if matches!(tick, 33 | 34 | 35 | 38) {
                game = reopen(&b, &game);
            }
            if matches!(tick, 34 | 35 | 38) {
                let state = saved(&game);
                for key in [
                    "/game/buttons/secondary_pending",
                    "/guests/0/buttons/secondary_pending",
                ] {
                    assert_eq!(state.pointer(key), Some(&Value::Null), "{gap} {tick}");
                }
            }
            assert_eq!(game.snapshot(0).unwrap().using, None);
            assert_eq!(game.snapshot(1).unwrap().using, (tick >= 39).then_some(3));
        }
    }
}

#[test]
fn saved_aim_has_one_valid_entry_per_seat_or_is_absent_for_old_groups() {
    let b = flasks(false);
    let mut r = b.start(&ids(), 2).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("legacy");
    store(&b, &original, &r);
    let mut empty: Value = serde_json::from_slice(&fs::read(original).unwrap()).unwrap();
    assert!(empty["session"]["state"].get("views").is_none());
    let sim = Simulator::new(1).unwrap();
    let input = [step_input(&r, 0), step_input(&r, 1)];
    r.step(&sim, 1, &input).unwrap();
    let path = dir.path().join("slot");
    store(&b, &path, &r);
    let file: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let ok = &file["session"];
    let views = &ok["state"]["views"];
    assert_eq!(views.as_array().unwrap().len(), 2);
    empty["session"]["state"]["views"] = views.clone();
    let mut bad = vec![empty["session"].clone()];
    for (field, val) in [
        ("/state/views", json!([])),
        ("/state/views", json!([views[0]])),
        ("/state/views/0/yaw", json!(18001)),
        ("/state/views/1/pitch", json!(-9001)),
        ("/state/views/1/shoulder", json!("left")),
        ("/state/views/0/pitch", json!(9000)),
        ("/state/views/1/pitch", json!(-9000)),
    ] {
        let mut copy = ok.clone();
        *copy.pointer_mut(field).unwrap() = val;
        bad.push(copy);
    }
    for copy in bad {
        let (opened, published) = probe_image(&b, copy);
        assert!(opened.is_err() && !published);
    }
    let (opened, published) = probe_image(&b, ok.clone());
    assert!(opened.is_ok() && published);
}

#[test]
fn a_group_restart_keeps_stops_and_both_physical_levels_until_the_sample() {
    let sim = Simulator::new(1).unwrap();
    let b = flasks(false);
    let mut r = b.start(&ids(), 2).unwrap();
    for tick in 1..=160 {
        let commands = std::array::from_fn::<_, 2, _>(|i| {
            let mut cmd = step_input(&r, i);
            cmd.slot = (tick == 1).then_some(3);
            cmd.primary = (33..=144).contains(&tick) || tick == 146 || (i == 1 && tick >= 147);
            let edges = cmd.presses.as_mut().unwrap();
            edges.primary = matches!(tick, 33 | 146);
            edges.secondary = tick == 38;
            cmd
        });
        r.step(&sim, tick, &commands).unwrap();
        if matches!(tick, 34 | 39 | 144..=149 | 154) {
            r = reopen(&b, &r);
        }
        if (144..=160).contains(&tick) {
            for i in 0..2 {
                let shot = r.snapshot(i).unwrap();
                assert_eq!(
                    shot.using,
                    (i == 1 && tick >= 154).then_some(3),
                    "seat {i} tick {tick}"
                );
            }
        }
    }
}

fn both(tick: u64, mut cmd: Command) -> Command {
    cmd.slot = (tick == 1).then_some(3);
    if tick == 34 {
        cmd.primary = true;
        cmd.secondary = true;
        let edges = cmd.presses.as_mut().unwrap();
        edges.primary = true;
        edges.secondary = true;
    }
    cmd
}

#[test]
fn an_up_edge_ending_high_requires_a_new_press_before_any_seat_advances() {
    let sim = Simulator::new(1).unwrap();
    let b = flasks(false);
    let mut group = b.start(&ids(), 2).unwrap();
    for tick in 1..=34 {
        let input = [0, 1].map(|i| both(tick, step_input(&group, i)));
        group.step(&sim, tick, &input).unwrap();
    }
    let old = saved(&group);
    let mut failures = Vec::new();
    for seat in 0..2 {
        for first in [true, false] {
            let mut r = reopen(&b, &group);
            let mut input = [0, 1].map(|i| step_input(&r, i));
            input[1 - seat].axes[0] = 1000;
            let cmd = &mut input[seat];
            cmd.primary = first;
            cmd.secondary = !first;
            let edges = cmd.presses.as_mut().unwrap();
            edges.primary_released = first;
            edges.secondary_released = !first;
            let valid = cmd.valid();
            let advanced = r.step(&sim, 35, &input).is_ok();
            if valid || advanced || saved(&r) != old {
                failures.push((seat, first));
            }
            // The same final level and release are possible with a new down.
            let edges = input[seat].presses.as_mut().unwrap();
            edges.primary = first;
            edges.secondary = !first;
            assert!(input[seat].valid());
            let mut good = reopen(&b, &group);
            good.step(&sim, 35, &input).unwrap();
        }
    }
    assert!(
        failures.is_empty(),
        "advanced or accepted an impossible release {failures:?}"
    );
}

fn change_stop(buttons: &mut Value, removed: usize) {
    for field in ["held", "secondary_held"] {
        assert_eq!(buttons.get(field), Some(&json!(false)));
    }
    for field in ["primary_latched", "secondary_latched"] {
        assert_eq!(buttons.get(field), Some(&json!(true)));
    }
    assert_eq!(buttons.get("stops"), Some(&json!([true, true])));
    if removed < 2 {
        buttons["stops"][removed] = json!(false);
    } else {
        buttons.as_object_mut().unwrap().remove("stops");
    }
}

#[test]
fn an_acknowledged_button_cannot_lose_its_release_on_group_restore_or_publication() {
    let sim = Simulator::new(1).unwrap();
    let b = flasks(false);
    let mut r = b.start(&ids(), 2).unwrap();
    for tick in 1..=35 {
        let input = [0, 1].map(|i| both(tick, step_input(&r, i)));
        r.step(&sim, tick, &input).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("group.json");
    store(&b, &path, &r);
    let file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let ok = &file["session"];
    let mut failures = Vec::new();
    for location in ["/state/game/buttons", "/state/guests/0/buttons"] {
        for removed in 0..3 {
            let mut bad = ok.clone();
            change_stop(bad.pointer_mut(location).unwrap(), removed);
            let (opened, published) = probe_image(&b, bad);
            if opened.is_ok() || published {
                failures.push((location, removed, opened.is_ok(), published));
            }
        }
    }
    let (opened, published) = probe_image(&b, ok.clone());
    assert!(opened.is_ok() && published);
    assert!(
        failures.is_empty(),
        "impossible group releases {failures:?}"
    );
}

#[test]
fn a_recomputed_checksum_cannot_hide_a_lost_button_release_in_v3() {
    use crate::session_save;
    use native_engine::simulation::Scene;
    let sim = Simulator::new(1).unwrap();
    let bytes = flask_bytes(false);
    let (mut game, _) = session_save::open(None, false, &bytes, &sim, None).unwrap();
    for tick in 1..=35 {
        let cmd = both(
            tick,
            Command {
                presses: Some(Presses {
                    hand: game.actor().held(),
                    ..Default::default()
                }),
                ..Command::default()
            },
        );
        game.step(&sim, tick, cmd, &Scene::default()).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v3.json");
    let mut writer = Writer::default();
    session_save::submit(
        &mut writer,
        path.clone(),
        &game,
        game.actor().rules().source_sha256().unwrap(),
        None,
    )
    .unwrap();
    writer.finish().unwrap();
    let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let _ = session_save::open(Some(&path), true, &bytes, &sim, None).unwrap();
    let mut failures = Vec::new();
    for removed in 0..3 {
        let mut bad = file["session"].clone();
        change_stop(&mut bad["state"]["buttons"], removed);
        let session: session_save::Image = serde_json::from_value(bad).unwrap();
        let image = session_save::File {
            sha256: session.digest().unwrap(),
            session,
        };
        let changed = dir.path().join(format!("altered-{removed}.json"));
        std::fs::write(&changed, serde_json::to_vec(&image).unwrap()).unwrap();
        if session_save::open(Some(&changed), true, &bytes, &sim, None).is_ok() {
            failures.push(removed);
        }
    }
    assert!(failures.is_empty(), "impossible solo releases {failures:?}");
}
