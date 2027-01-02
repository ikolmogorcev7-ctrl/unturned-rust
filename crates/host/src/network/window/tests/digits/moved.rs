//! Empty -> drawing -> ready are distinct snapshots of the same hand.
//! Changing cell keeps the item ID, but dequips the previous instance.
use super::*;

fn moving_weapon(pocket: bool) -> Vec<u8> {
    let mut profile: serde_json::Value = serde_json::from_slice(&weapons(false, false)).unwrap();
    if pocket {
        profile["catalog"][1]["definition"]["slot"] = json!("any");
    } else {
        profile["items"][0]["place"] = json!({"page":2,"cell":[4,0]});
        profile["items"][1]["place"] = json!({"page":1,"cell":[0,0]});
    }
    serde_json::to_vec(&profile).unwrap()
}

fn local(p: &Play, scenario: &Scenario) -> native_engine::simulation::LocalSeat {
    p.room
        .active()
        .game()
        .observation(ids()[p.seat])
        .unwrap()
        .personal
        .install(scenario)
        .unwrap()
}

fn after_move(p: &Play, rules: &[u8]) {
    use crate::save::Writer;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("moved.json");
    let binding = Binding::new(rules).unwrap();
    let mut writer = Writer::default();
    p.room
        .active()
        .submit(&binding, &mut writer, path.clone())
        .unwrap();
    writer.finish().unwrap();
    let loaded = binding.open_in(&path, None).unwrap();
    let before = serde_json::to_vec(&p.room.active().game().freeze().unwrap()).unwrap();
    let after = serde_json::to_vec(&loaded.game().freeze().unwrap()).unwrap();
    assert!(before == after);
}

#[test]
fn moving_the_held_id_with_a_late_screen_resets_the_old_hand_and_its_click() {
    let mut bad = vec![];
    for pocket in [false, true] {
        let rules = moving_weapon(pocket);
        let scenario = Scenario::load(&rules).unwrap();
        let destination = u8::from(pocket);
        for seat in 0..2 {
            // The final case includes a digit valid on the empty screen.
            // At dispatch the digit must be ignored, but the original equip
            // request following the move must still reach the new cell.
            for (at, screen, ready, number) in [
                (47, 15, 72, None),
                (48, 15, 77, None),
                (49, 15, 77, None),
                (60, 35, 0, None),
                (60, 55, 87, None),
                (48, 15, 77, Some(0)),
            ] {
                let mut p = Play::new(&rules, seat, 60);
                for now in 0..15 {
                    p.step(now);
                }
                let empty = p.image();
                let id = empty
                    .local()
                    .actor()
                    .state
                    .items()
                    .iter()
                    .find(|it| it.kind == 23)
                    .unwrap()
                    .id;
                p.submit(
                    15,
                    if pocket {
                        Command {
                            control: Some((0, Control::Draw(id))),
                            ..neutral()
                        }
                    } else {
                        digit(1)
                    },
                );
                for now in 15..35 {
                    p.step(now);
                }
                let drawing = p.image();
                assert_eq!(drawing.local().actor().held(), Some(id));
                assert!(!drawing.local().actor().equip_complete);
                let mut mismatch = None;
                for now in 35..129 {
                    if at == 60 && now == 54 {
                        p.submit(now, actions::tap(true));
                    }
                    if now + 5 == at {
                        let shown = match screen {
                            15 => empty.clone(),
                            35 => drawing.clone(),
                            55 => p.image(),
                            _ => unreachable!(),
                        };
                        if screen == 55 {
                            assert_eq!(shown.local().actor().holster_target(), Some(id));
                        }
                        let action = Action::Move(
                            id,
                            Place {
                                page: destination,
                                cell: [0, 0],
                                turn: 0,
                            },
                        );
                        p.shared
                            .submit(
                                &shown,
                                Command {
                                    slot: number,
                                    inventory: Some(Edit {
                                        revision: 0,
                                        action,
                                    }),
                                    ..neutral()
                                },
                                now,
                            )
                            .unwrap();
                    }
                    if ready == 0 && now == 90 {
                        p.submit(now, digit(destination));
                    }
                    p.step(now);
                    let t = now + 1;
                    if t == 59 && at == 60 {
                        assert!(!local(&p, &scenario).actor().buttons.idle());
                    }
                    if t < at {
                        continue;
                    }
                    let state = local(&p, &scenario);
                    let actor = state.actor();
                    assert_eq!(actor.state.gameplay_revision(), 1);
                    assert_eq!(actor.state.weapon(destination).unwrap().id, id);
                    if t == at {
                        assert_eq!(
                            p.sent
                                .iter()
                                .filter(|(_, c)| c.inventory.is_some())
                                .map(|(t, c)| (*t, c.slot, c.store_only))
                                .collect::<Vec<_>>(),
                            [(at, number, screen == 35)]
                        );
                        after_move(&p, &rules);
                    }
                    let wanted = (ready != 0 || t >= 95).then_some(id);
                    let target = (t >= if ready == 0 { 120 } else { ready }).then_some(id);
                    let got = (
                        actor.selected(),
                        actor.held(),
                        actor.holster_target(),
                        actor.buttons.idle(),
                    );
                    if got != (wanted, wanted, target, true) && mismatch.is_none() {
                        mismatch = Some((t, got));
                    }
                }
                if let Some(first) = mismatch {
                    bad.push((pocket, seat, at, screen, first));
                }
                p.finish();
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

// The historical standalone input has no displayed seat. A prior raw
// move of the held ID keeps the old clock. New store-only moves opt out
// explicitly without changing playback of the same serialized edit.
#[test]
fn the_old_same_weapon_journal_retains_the_original_clock() {
    use crate::{checkpoint::Journal, save::Writer};
    let sim = Simulator::new(1).unwrap();
    let mut world = native_engine::World::demo(42, 0);
    world.obstacles.clear();
    let dir = tempfile::tempdir().unwrap();
    for pocket in [false, true] {
        let rules = moving_weapon(pocket);
        let page = u8::from(pocket);
        for store_only in [false, true] {
            let mut j = Journal::new(&world, &rules).unwrap();
            for t in 1..=35 {
                let cmd = match t {
                    1 if pocket => Command {
                        control: Some((0, Control::Activate(2))),
                        ..Default::default()
                    },
                    1 => Command {
                        slot: Some(1),
                        ..Default::default()
                    },
                    28 => Command {
                        store_only,
                        inventory: Some(Edit {
                            revision: 0,
                            action: Action::Move(
                                2,
                                Place {
                                    page,
                                    cell: [0, 0],
                                    turn: 0,
                                },
                            ),
                        }),
                        ..Default::default()
                    },
                    _ => Command::default(),
                };
                j.record(cmd).unwrap();
            }
            let path = dir.path().join(format!("same-hand-{page}-{store_only}"));
            let mut writer = Writer::default();
            j.submit(path.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            let (_, restored) = Journal::restore(&path, &rules, &sim).unwrap();
            let actor = restored.actor();
            let target = (!store_only).then_some(2);
            assert_eq!(actor.state.weapon(page).unwrap().id, 2);
            assert_eq!(
                (actor.selected(), actor.held(), actor.holster_target()),
                (target, target, target)
            );
        }
    }
}
