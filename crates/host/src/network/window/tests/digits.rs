//! The same digit can arrive at either side of a draw. Test the time
//! of the presented hand separately from the time of execution.
use super::*;

mod moved;
use native_engine::inventory::{
    Action, Place,
    actor::{Control, Edit},
};

fn digit(slot: u8) -> Command {
    Command {
        slot: Some(slot),
        ..neutral()
    }
}

// A remembered cell can name an item with no current assignment.
fn sample(key: u8, seat: usize) -> Command {
    if key == 0 {
        Command {
            control: Some((0, Control::Activate([7, 9][seat]))),
            ..neutral()
        }
    } else {
        digit(key)
    }
}

fn prepare(seat: usize, key: u8) -> (Play, SeatImage, SeatImage) {
    // Slots 3 and 4 are zero-based, i.e. physical digits 4 and 5.
    // The explicit Activate case has no binding on the target.
    let mut data: serde_json::Value = serde_json::from_slice(&flasks()).unwrap();
    if key == 0 {
        data["shortcuts"][2] = json!(null);
    }
    let mut p = Play::new(&serde_json::to_vec(&data).unwrap(), seat, 60);
    for now in 0..15 {
        p.step(now);
    }
    let empty = p.image();
    let actor = empty.local().actor();
    assert!(actor.held().is_none());
    assert_eq!(actor.quick().iter().nth(3), Some(Some([2, 8][seat])));
    assert_eq!(
        actor.quick().iter().nth(4),
        Some((key != 0).then_some([7, 9][seat]))
    );
    assert_eq!(
        actor.state.item([7, 9][seat]).unwrap().place.unwrap().cell,
        [2, 0]
    );
    p.submit(15, digit(3));
    for now in 15..35 {
        p.step(now);
    }
    let drawing = p.image();
    let a = drawing.local().actor();
    assert_eq!(a.held(), Some([2, 8][seat]));
    assert!(!a.equip_complete);
    assert!(!a.changing);
    (p, empty, drawing)
}

fn expected(seat: usize, key: u8) -> Option<u32> {
    (key != 3).then_some([7, 9][seat])
}

#[test]
fn an_unfinished_draw_on_screen_cannot_queue_a_digit_to_fire_after_readiness() {
    let mut wrong = vec![];
    for seat in 0..2 {
        for key in [0, 3, 4] {
            let (mut p, _, drawing) = prepare(seat, key);
            for now in 35..55 {
                p.step(now);
            }
            let first = Some([2, 8][seat]);
            assert_eq!(p.image().local().actor().holster_target(), first);
            // The missed number key may not suppress a simultaneous jump.
            p.shared
                .submit(
                    &drawing,
                    Command {
                        jump: true,
                        ..sample(key, seat)
                    },
                    55,
                )
                .unwrap();
            for now in 55..80 {
                p.step(now);
                if now == 59 {
                    assert!(p.room.active().game().snapshot(seat).unwrap().position[1] > 0.);
                }
            }
            let at = p.sent.iter().find(|(t, _)| *t == 60).unwrap().1;
            assert!(at.jump);
            if at.slot.is_some()
                || at.control.is_some()
                || p.image().local().actor().held() != first
            {
                wrong.push((seat, key, at.slot));
            } else {
                p.submit(80, sample(key, seat));
                for now in 80..110 {
                    p.step(now);
                }
                assert_eq!(p.image().local().actor().held(), expected(seat, key));
                let events: Vec<_> = p
                    .sent
                    .iter()
                    .filter_map(|(t, c)| c.slot.or(c.control.map(|_| 0)).map(|k| (*t, k)))
                    .collect();
                assert_eq!(events, [(20, 3), (85, key)]);
            }
            p.finish();
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn on_the_host_the_draw_becomes_ready_at_the_end_of_48() {
    let mut wrong = vec![];
    for seat in 0..2 {
        for key in [0, 3, 4] {
            for at in [47, 48, 49] {
                let (mut p, empty, _) = prepare(seat, key);
                for now in 35..80 {
                    if now + 5 == at {
                        // This picture really did allow the digit, while on
                        // the host another key had already drawn a flask.
                        p.shared
                            .submit(
                                &empty,
                                Command {
                                    yaw: 7500,
                                    ..sample(key, seat)
                                },
                                now,
                            )
                            .unwrap();
                    }
                    p.step(now);
                }
                let events: Vec<_> = p
                    .sent
                    .iter()
                    .filter_map(|(t, c)| c.slot.or(c.control.map(|_| 0)).map(|k| (*t, k)))
                    .collect();
                assert_eq!(events, [(20, 3), (at, key)]);
                let goal = if at <= 48 {
                    Some([2, 8][seat])
                } else {
                    expected(seat, key)
                };
                let shown = p.image();
                assert_eq!(shown.local().view().yaw, 7500);
                let a = shown.local().actor();
                assert_eq!(a.state.gameplay_revision(), 0);
                if a.selected() != goal || a.held() != goal {
                    wrong.push((seat, key, at, a.selected(), a.held()));
                }
                p.finish();
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn suppressing_the_digit_preserves_the_drag_and_the_button_edges() {
    let mut unexpected = vec![];
    for seat in 0..2 {
        let (mut p, _, drawing) = prepare(seat, 3);
        let id = [2, 8][seat];
        let spare = [7, 9][seat];
        let to = Place {
            page: 2,
            cell: [3, 1],
            turn: 0,
        };
        let edit = Edit {
            revision: 0,
            action: Action::Move(spare, to),
        };
        p.shared
            .submit(
                &drawing,
                Command {
                    slot: Some(3),
                    inventory: Some(edit),
                    ..actions::tap(true)
                },
                35,
            )
            .unwrap();
        for now in 35..60 {
            p.step(now);
        }
        let cmd = p.sent.iter().find(|(t, _)| *t == 40).unwrap().1;
        assert_eq!(cmd.inventory, Some(edit));
        let b = cmd.presses.unwrap();
        assert_eq!(
            (b.hand, b.primary, b.primary_released),
            (Some(id), true, true)
        );
        let image = p.image();
        let a = image.local().actor();
        assert_eq!(a.state.item(spare).unwrap().place, Some(to));
        assert_eq!(a.state.gameplay_revision(), 1);
        assert!(a.using.is_none());
        if cmd.slot.is_some() || a.held() != Some(id) {
            unexpected.push((seat, cmd.slot, a.held()));
        }
        p.finish();
    }
    assert!(unexpected.is_empty(), "{unexpected:?}");
}

// A card action is a directed request. A raw Activate is intentionally
// still a toggle for single-player journals and explicit command scripts.
#[derive(Clone, Copy, Debug)]
enum Intent {
    Equip,
    Dequip,
    Portrait,
}
impl Intent {
    fn on(self, id: u32) -> Control {
        match self {
            Self::Equip => Control::Draw(id),
            Self::Dequip => Control::Holster(id),
            Self::Portrait => Control::CancelDraw(id),
        }
    }
}

fn action(control: Control) -> Command {
    Command {
        control: Some((0, control)),
        ..neutral()
    }
}

#[test]
fn the_card_and_portrait_do_not_reverse_the_action_after_a_switch() {
    let mut reversed = vec![];
    for seat in 0..2 {
        for intent in [Intent::Equip, Intent::Dequip, Intent::Portrait] {
            let (mut p, a, b) = switched(seat);
            let first = a.local().actor().holster_target().unwrap();
            let second = b.local().actor().holster_target().unwrap();
            assert_ne!(first, second);
            let ids = if matches!(intent, Intent::Equip) {
                (second, first)
            } else {
                (first, second)
            };
            let issued = intent.on(ids.0);
            let fresh = intent.on(ids.1);
            // The old action was legitimate at release. The other item
            // was already drawn when the packet reached the host.
            p.shared.submit(&a, action(issued), 115).unwrap();
            for now in 115..135 {
                p.step(now);
            }
            let snapshot = p.image();
            let actor = snapshot.local().actor();
            if actor.holster_target() != Some(second) {
                reversed.push((seat, intent, actor.selected(), actor.held()));
                p.finish();
                continue;
            }
            assert!(p.shared.submit(&a, action(fresh), 135).is_err());
            p.shared.submit(&b, action(fresh), 135).unwrap();
            for now in 135..180 {
                p.step(now);
            }
            let sent: Vec<_> = p
                .sent
                .iter()
                .filter_map(|(t, c)| c.control.map(|(_, which)| (*t, which)))
                .collect();
            assert_eq!(sent, [(120, issued), (140, fresh)]);
            let image = p.image();
            let current = image.local().actor();
            let target = matches!(intent, Intent::Equip).then_some(first);
            assert_eq!((current.selected(), current.held()), (target, target));
            assert_eq!(current.state.gameplay_revision(), 0);
            p.finish();
        }
    }
    assert!(reversed.is_empty(), "{reversed:?}");
}

#[test]
fn only_the_portrait_can_interrupt_the_draw_of_this_instance() {
    for seat in 0..2 {
        let (mut p, _, a) = prepare(seat, 3);
        let id = a.local().actor().held().unwrap();
        assert_eq!(a.local().actor().holster_target(), None);
        assert!(
            p.shared
                .submit(&a, action(Control::Holster(id)), 35)
                .is_err()
        );
        p.shared
            .submit(&a, action(Intent::Portrait.on(id)), 35)
            .unwrap();
        for now in 35..60 {
            p.step(now);
            if now == 39 {
                let snapshot = p.room.active().game().snapshot(seat).unwrap();
                assert_eq!(snapshot.held, Some(id));
                assert!(snapshot.using.is_none());
            }
        }
        let image = p.image();
        let current = image.local().actor();
        assert_eq!((current.selected(), current.held()), (None, None));
        let sent: Vec<_> = p
            .sent
            .iter()
            .filter_map(|(t, c)| c.control.map(|(_, which)| (*t, which)))
            .collect();
        assert_eq!(sent, [(40, Intent::Portrait.on(id))]);
        p.finish();
    }
}

#[test]
fn the_previous_portrait_cannot_cancel_its_successor_during_release() {
    let mut wrong = vec![];
    for seat in 0..2 {
        let (mut p, _, _) = prepare(seat, 3);
        for now in 35..56 {
            p.step(now);
        }
        let a = p.image();
        let id = a.local().actor().holster_target().unwrap();
        let b = [7, 9][seat];
        p.submit(56, digit(4));
        for now in 56..60 {
            p.step(now);
        }
        p.shared
            .submit(&a, action(Intent::Portrait.on(id)), 60)
            .unwrap();
        for now in 60..115 {
            p.step(now);
            if now == 63 || now == 64 {
                let owner = ids()[seat];
                let state = p
                    .room
                    .active()
                    .game()
                    .observation(owner)
                    .unwrap()
                    .personal
                    .install(&Scenario::load_detailed(&flasks()).unwrap())
                    .unwrap();
                let actor = state.actor();
                assert_eq!(actor.held(), Some(id));
                if actor.selected() != Some(b) {
                    wrong.push((seat, now + 1, actor.selected()));
                }
            }
        }
        let current = p.image();
        if current.local().actor().holster_target() != Some(b) {
            wrong.push((seat, 115, current.local().actor().held()));
        }
        let sent: Vec<_> = p
            .sent
            .iter()
            .filter_map(|(t, c)| c.control.map(|(_, which)| (*t, which)))
            .collect();
        assert_eq!(sent, [(65, Intent::Portrait.on(id))]);
        p.finish();
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_held_button_can_cross_readiness_when_a_number_on_the_same_turn_cannot() {
    for seat in 0..2 {
        for up in [48, 50] {
            let (mut p, _, a) = prepare(seat, 3);
            let first = [2, 8][seat];
            let second = [7, 9][seat];
            let spare = a.local().actor().state.item(second);
            for now in 35..205 {
                if now == 42 {
                    p.shared
                        .submit(
                            &a,
                            Command {
                                primary: true,
                                ..digit(4)
                            },
                            now,
                        )
                        .unwrap();
                }
                if now + 5 == up {
                    p.submit(now, neutral());
                }
                p.step(now);
                let state = p.room.active().game().snapshot(seat).unwrap();
                let t = now + 1;
                let drank = up == 50 && t >= 53;
                assert_eq!(state.held, Some(first));
                assert_eq!(
                    state.using,
                    (drank && t < 192).then_some(first),
                    "{seat} {up} {t}"
                );
                assert_eq!(state.revision, u64::from(drank));
            }
            let image = p.image();
            let state = &image.local().actor().state;
            assert_eq!(state.item(second), spare);
            assert_eq!(
                state.item(first).unwrap().water == native_engine::life::WaterKind::Empty,
                up == 50
            );
            let clicks: Vec<_> = p
                .sent
                .iter()
                .filter_map(|(t, c)| {
                    let b = c.presses.unwrap();
                    (b.primary || b.primary_released).then_some((
                        *t,
                        b.primary,
                        b.primary_released,
                        b.hand,
                        c.slot,
                    ))
                })
                .collect();
            assert_eq!(
                clicks,
                [
                    (47, true, false, Some(first), None),
                    (up, false, true, Some(first), None)
                ]
            );
            p.finish();
        }
    }
}

fn weapons(occupied: bool, any: bool) -> Vec<u8> {
    let weapon = |id: u16, slot: &str| {
        json!({
            "definition":{"id":id,"size":[1,1],"slot":slot},"usable":true,"equip_ticks":28,
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"height":0.18,"pivot":[0,0,0]}
        })
    };
    let mut profile = json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[weapon(22,"primary"),weapon(23,"secondary")],
        "items":[{"kind":22,"id":1,"place":{"page":0,"cell":[0,0]}},
                 {"kind":23,"id":2,"place":{"page":2,"cell":[2,0]}}],
        "shortcuts":[null,null,null,null,null,null,null,null]
    });
    if occupied {
        if any {
            profile["catalog"]
                .as_array_mut()
                .unwrap()
                .push(weapon(24, "any"));
        }
        profile["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"kind":if any {24}else{23},"id":3,"place":{"page":1,"cell":[0,0]}}));
    }
    serde_json::to_vec(&profile).unwrap()
}

// The picture either precedes the first choice, or shows a still
// drawing weapon when the same hand has already become ready remotely.
#[test]
fn the_equipment_gate_never_rolls_back_a_successful_weapon_move() {
    let mut bad = vec![];
    for seat in 0..2 {
        for (occupied, any) in [(false, false), (true, false), (true, true)] {
            let rules = weapons(occupied, any);
            for first in 0..=u8::from(occupied) {
                for drag in [false, true] {
                    for at in [47, 48, 49, 60] {
                        let mut p = Play::new(&rules, seat, 60);
                        for now in 0..15 {
                            p.step(now);
                        }
                        let empty = p.image();
                        let old = empty.local().actor().state.weapon(first).unwrap().id;
                        let occupant = empty.local().actor().state.weapon(1).map(|w| w.id);
                        let spare = empty
                            .local()
                            .actor()
                            .state
                            .items()
                            .iter()
                            .find(|it| it.place.unwrap().page == 2)
                            .unwrap()
                            .id;
                        assert_ne!(old, spare);
                        p.submit(15, digit(first));
                        for now in 15..35 {
                            p.step(now);
                        }
                        let drawing = p.image();
                        assert_eq!(drawing.local().actor().held(), Some(old));
                        assert!(!drawing.local().actor().equip_complete);
                        let source = if at == 60 { &drawing } else { &empty };
                        let action = if drag {
                            let edit = match occupant {
                                None => Action::Move(
                                    spare,
                                    Place {
                                        page: 1,
                                        cell: [0, 0],
                                        turn: 0,
                                    },
                                ),
                                Some(other) => Action::Swap {
                                    moving: spare,
                                    other,
                                    turn: 0,
                                },
                            };
                            Command {
                                inventory: Some(Edit {
                                    revision: 0,
                                    action: edit,
                                }),
                                ..neutral()
                            }
                        } else {
                            Command {
                                control: Some((0, Control::Activate(spare))),
                                ..neutral()
                            }
                        };
                        for now in 35..83 {
                            if now + 5 == at {
                                p.shared
                                    .submit(
                                        source,
                                        Command {
                                            yaw: 7500,
                                            ..action
                                        },
                                        now,
                                    )
                                    .unwrap();
                            }
                            p.step(now);
                        }
                        assert_eq!(
                            p.sent
                                .iter()
                                .filter(|(_, c)| c.inventory.is_some() || c.control.is_some())
                                .map(|(t, _)| *t)
                                .collect::<Vec<_>>(),
                            [at]
                        );
                        let sent = &p.sent.iter().find(|(t, _)| *t == at).unwrap().1;
                        assert_eq!(sent.store_only, at == 60 && drag && !occupied);
                        let result = p.image();
                        let a = result.local().actor();
                        assert_eq!(a.state.gameplay_revision(), 1);
                        assert_eq!(a.state.weapon(1).unwrap().id, spare);
                        assert_eq!(result.local().view().yaw, 7500);
                        if let Some(other) = occupant {
                            let place = a.state.item(other).unwrap().place.unwrap();
                            assert_eq!((place.page, place.cell), (2, [2, 0]));
                        }
                        let allowed = first == 1 || at >= 49 && !(at == 60 && drag && !occupied);
                        let expected = Some(if allowed { spare } else { old });
                        if a.selected() != expected || a.held() != expected {
                            bad.push((
                                seat,
                                occupied,
                                any,
                                first,
                                drag,
                                at,
                                expected,
                                a.selected(),
                                a.held(),
                            ));
                        }
                        if !allowed && a.selected() == expected {
                            p.submit(83, digit(1));
                            for now in 83..111 {
                                p.step(now);
                            }
                            assert_eq!(p.image().local().actor().held(), Some(spare));
                        }
                        p.finish();
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

// A command journal records the original implicit request to draw. It
// has no older screen to consult before executing the transfer.
#[test]
fn the_standalone_weapon_journal_retains_the_original_draw_request() {
    use crate::{checkpoint::Journal, save::Writer};
    use native_engine::World;
    use sha2::{Digest, Sha256};
    let sim = Simulator::new(1).unwrap();
    let mut world = World::demo(42, 0);
    world.obstacles.clear();
    let dir = tempfile::tempdir().unwrap();
    for occupied in [false, true] {
        let rules = weapons(occupied, false);
        for drag in [false, true] {
            let mut j = Journal::new(&world, &rules).unwrap();
            let edit = if occupied {
                Action::Swap {
                    moving: 2,
                    other: 3,
                    turn: 0,
                }
            } else {
                Action::Move(
                    2,
                    Place {
                        page: 1,
                        cell: [0, 0],
                        turn: 0,
                    },
                )
            };
            for t in 1..=64 {
                let c = match t {
                    1 => Command {
                        slot: Some(0),
                        ..Default::default()
                    },
                    28 if drag => Command {
                        inventory: Some(Edit {
                            revision: 0,
                            action: edit,
                        }),
                        ..Default::default()
                    },
                    28 => Command {
                        control: Some((0, Control::Activate(2))),
                        ..Default::default()
                    },
                    _ => Command::default(),
                };
                j.record(c).unwrap();
            }
            let path = dir.path().join(format!("new-{occupied}-{drag}"));
            let mut writer = Writer::default();
            j.submit(path.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            let original: &[u8] = match (occupied, drag) {
                (false, false) => include_bytes!("../../../../tests/fixtures/weapon-v4-00.json"),
                (false, true) => include_bytes!("../../../../tests/fixtures/weapon-v4-01.json"),
                (true, false) => include_bytes!("../../../../tests/fixtures/weapon-v4-10.json"),
                (true, true) => include_bytes!("../../../../tests/fixtures/weapon-v4-11.json"),
            };
            let sha = format!("{:x}", Sha256::digest(original));
            // Exact serialized v4 output captured before the gameplay gate.
            let expected = match (occupied, drag) {
                (false, false) => {
                    "bc674e89f7ceb528d890906cbade65de94662afbc02b287406ec916d6152c93e"
                }
                (false, true) => "41bcb8716be350787afd4b67316f1262a57c31141e3a79b78dde6e0f313d839a",
                (true, false) => "34839351da5f2faa01406a2f4fa89d56db52de75be899b64dae407cb5b2dd787",
                (true, true) => "962fa14a13cd08ab0d11042d57a4a074df8cb02a28003e037faa73b25ce49d8e",
            };
            assert_eq!(sha, expected);
            let old = dir.path().join(format!("old-{occupied}-{drag}"));
            std::fs::write(&old, original).unwrap();
            let (converted, restored) = Journal::restore(&old, &rules, &sim).unwrap();
            let (_, current) = Journal::restore(&path, &rules, &sim).unwrap();
            assert_eq!(restored.snapshot(), current.snapshot());
            assert_eq!(
                serde_json::to_vec(&restored.freeze()).unwrap(),
                serde_json::to_vec(&current.freeze()).unwrap()
            );
            let migrated = dir.path().join(format!("continued-{occupied}-{drag}"));
            let mut writer = Writer::default();
            converted.submit(migrated.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            let header = |file: &std::path::Path| {
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(file).unwrap()).unwrap()
                    ["journal"]
                    .clone()
            };
            for file in [&path, &migrated] {
                let bytes = std::fs::read(file).unwrap();
                eprintln!(
                    "weapon occupied={occupied} drag={drag} migrated={} {} {:x}",
                    file == &migrated,
                    bytes.len(),
                    Sha256::digest(&bytes)
                );
            }
            let archived = header(&old);
            let fresh = header(&path);
            let opened = header(&migrated);
            assert_eq!(archived["schema"], 4);
            assert_eq!(fresh["schema"], 5);
            assert_eq!(opened["schema"], 5);
            assert!(fresh.get("release_ticks").is_none());
            assert_eq!(opened["release_ticks"], 64);
            assert_eq!(archived["runs"], fresh["runs"]);
            assert_eq!(opened["runs"], fresh["runs"]);
            let (_, again) = Journal::restore(&migrated, &rules, &sim).unwrap();
            assert_eq!(restored.snapshot(), again.snapshot());
            assert_eq!(std::fs::read(old).unwrap(), original);
            let a = restored.actor();
            assert_eq!(a.state.weapon(1).unwrap().id, 2);
            assert_eq!((a.selected(), a.held()), (Some(2), Some(2)));
        }
    }
}

#[test]
fn only_a_drag_to_a_weapon_slot_can_omit_its_equip_request() {
    let store = Command {
        store_only: true,
        ..neutral()
    };
    assert!(!store.valid());
    let place = Place {
        page: 1,
        cell: [0, 0],
        turn: 0,
    };
    let cmd = |action| Command {
        inventory: Some(Edit {
            revision: 0,
            action,
        }),
        ..store
    };
    let movement = cmd(Action::Move(2, place));
    assert!(movement.valid_explicit());
    assert!(
        !Command {
            slot: Some(1),
            ..movement
        }
        .valid()
    );
    for wrong in [
        Action::Move(2, Place { page: 2, ..place }),
        Action::Move(2, Place { page: 8, ..place }),
        Action::Move(2, Place { turn: 4, ..place }),
        Action::Swap {
            moving: 2,
            other: 3,
            turn: 0,
        },
        Action::SlotWeapon(2),
        Action::Wear(2),
    ] {
        assert!(!cmd(wrong).valid());
    }

    // The local hand could already be ready by execution time. The
    // recorded omission is preserved across a save, not inferred again.
    use crate::{checkpoint::Journal, save::Writer};
    let sim = Simulator::new(1).unwrap();
    let mut world = native_engine::World::demo(42, 0);
    world.obstacles.clear();
    let rules = weapons(false, false);
    let mut history = Journal::new(&world, &rules).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::default();
    let file = dir.path().join("store");
    for tick in 1..=64 {
        history
            .record(match tick {
                1 => digit(0),
                34 => movement,
                _ => neutral(),
            })
            .unwrap();
    }
    history.submit(file.clone(), &mut writer).unwrap();
    writer.finish().unwrap();
    let (_, game) = Journal::restore(&file, &rules, &sim).unwrap();
    let a = game.actor();
    assert_eq!(a.state.weapon(1).unwrap().id, 2);
    assert_eq!((a.held(), a.selected()), (Some(1), Some(1)));
}
