mod bodies;
mod buttons;
mod crashes;
mod density;
mod extension;
mod landing;
mod player;
use super::*;
use crate::{outputs::Plan, session_save::tests::flask_profile};
use native_engine::{
    Simulator, World,
    inventory::actor::EquipmentAges,
    simulation::{Command, CompletedSeat, Scene, Session},
};
use serde_json::json;

fn profile() -> Vec<u8> {
    let mut profile = flask_profile();
    profile["geometry"] = json!({"spawn":[0.,4.,0.],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![4.;81]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    profile["catalog"][0]["ground"] =
        json!({"half":[0.05,0.05,0.05],"center":[0,0,0],"height":0.05,"pivot":[0,0,0]});
    profile["spawns"] =
        json!([{"kind":337,"position":[0.,4.,-2.],"yaw":0.,"quality":73,"fill_percent":37}]);
    serde_json::to_vec(&profile).unwrap()
}

fn setup() -> Session {
    Session::new(World::demo(42, 0), &Scenario::load(&profile()).unwrap()).unwrap()
}
fn binding() -> Binding {
    Binding::new([1; 32], [2; 32], profile())
}
fn controls() -> View {
    View {
        desired: PlayerStance::Stand,
        yaw: 0.73,
        pitch: -0.14,
        loot_seed: Some(42),
        third_person: false,
        left_shoulder: false,
        vision: VisionInput::new(Some(42)),
        motion: None,
    }
}
fn offline(s: &Session) -> CompletedSeat<'_> {
    let v = s.completed();
    CompletedSeat::offline(
        v.world(),
        v.player(),
        v.life(),
        v.gestures(),
        v.actor(),
        v.ground(),
    )
    .unwrap()
}

fn checkpoint(path: &Path, game: &Session, view: View) -> io::Result<()> {
    let mut plan = Plan::default();
    plan.check(Some(path), path.exists().then_some(path), &[])?;
    let mut writer = Writer::from_plan(plan);
    let seat = offline(game);
    let snapshot = seat.freeze_offline(seat.committed_input()).unwrap();
    binding().submit(&mut writer, path.to_owned(), snapshot, view)?;
    writer.finish()
}

#[test]
fn actual_file_recovers_the_same_draw_drink_and_release_without_respawning_items() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.json");
    let sim = Simulator::new(1).unwrap();
    let mut live = setup();
    for t in 0..=218 {
        if t > 0 {
            let cmd = Command {
                slot: matches!(t, 1 | 200).then_some(3),
                primary: t == 30,
                ..Default::default()
            };
            live.step(&sim, t, cmd, &Scene::default()).unwrap();
        }
        let expected = match t {
            0 | 29 | 186 | 212 => EquipmentAges::default(),
            1 | 12 | 28 => EquipmentAges {
                draw: Some(t as u32 - 1),
                ..Default::default()
            },
            34 | 35 | 91 => EquipmentAges {
                using: Some(t as u32 - 34),
                ..Default::default()
            },
            200 | 211 => EquipmentAges {
                release: Some(t as u32 - 200),
                ..Default::default()
            },
            _ => continue,
        };
        checkpoint(&path, &live, controls()).unwrap();
        let (seat, view) = binding().open(&path).unwrap();
        assert_eq!(view, controls());
        assert_eq!(
            seat.actor.equipment_ages(t, &seat.life).unwrap(),
            expected,
            "tick {t}"
        );
        assert_eq!(seat.map.as_ref().unwrap().spawn, [0., 4., 0.]);
        let resumed = CompletedSeat::offline(
            &seat.world,
            &seat.player,
            &seat.life,
            &seat.gestures,
            &seat.actor,
            seat.ground.as_ref(),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_vec(&resumed.freeze()).unwrap(),
            serde_json::to_vec(&offline(&live).freeze()).unwrap(),
            "tick {t}"
        );
        let ground = resumed.actor().state.ground_items().collect::<Vec<_>>();
        assert_eq!(ground.len(), 1);
        assert_eq!((ground[0].quality, ground[0].fill_percent), (73, 37));
        assert!(resumed.ground().unwrap().get(ground[0].id).is_some());
    }
}

#[test]
fn validation_of_staged_bytes_and_pinned_inputs_protects_the_old_slot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scene.json");
    let game = setup();
    checkpoint(&path, &game, controls()).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let mut other_rules = profile();
    other_rules.push(b' ');
    for other in [
        Binding::new([3; 32], [2; 32], profile()),
        Binding::new([1; 32], [4; 32], profile()),
        Binding::new([1; 32], [2; 32], other_rules),
    ] {
        assert!(
            other
                .open(&path)
                .err()
                .unwrap()
                .to_string()
                .contains("mismatch")
        );
    }
    let mut wrong = controls();
    wrong.vision.controls.yaw = -1.;
    let err = checkpoint(&path, &game, wrong).unwrap_err();
    assert!(err.to_string().contains("controls"), "{err}");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(binding().open(&path).is_ok());
    let mut wrong = controls();
    wrong.pitch = 2.;
    assert!(checkpoint(&dir.path().join("unused"), &game, wrong).is_err());
    assert!(!dir.path().join("unused").exists());
    let mut doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    doc["session"]["view"]["yaw"] = json!(0.47);
    std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    assert!(
        binding()
            .open(&path)
            .err()
            .unwrap()
            .to_string()
            .contains("checksum")
    );
    doc["session"]["state"]["cursor"] = json!(1);
    let mut file: File<Image> = serde_json::from_value(doc).unwrap();
    file.sha256 = save::digest(&file.session).unwrap();
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    assert!(
        binding()
            .open(&path)
            .err()
            .unwrap()
            .to_string()
            .contains("scene state")
    );
}

#[test]
fn input_marker_cannot_be_used_for_a_different_tick() {
    let mut game = setup();
    let mark = offline(&game).committed_input();
    game.step(
        &Simulator::new(1).unwrap(),
        1,
        Command::default(),
        &Scene::default(),
    )
    .unwrap();
    assert!(offline(&game).freeze_offline(mark).is_err());
    assert!(
        game.completed()
            .freeze_offline(offline(&game).committed_input())
            .is_err()
    );
}

#[test]
fn stowing_before_ready_keeps_both_clocks_and_the_previous_hand() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slot");
    let mut game = setup();
    let sim = Simulator::new(1).unwrap();
    for tick in 1..=7 {
        let cmd = Command {
            slot: matches!(tick, 1 | 4).then_some(3),
            ..Default::default()
        };
        game.step(&sim, tick, cmd, &Scene::default()).unwrap();
    }
    checkpoint(&path, &game, controls()).unwrap();
    let (seat, _) = binding().open(&path).unwrap();
    assert_eq!(seat.actor.held(), Some(2));
    assert_eq!(seat.actor.selected(), None);
    assert_eq!(
        seat.actor.equipment_ages(7, &seat.life).unwrap(),
        EquipmentAges {
            draw: Some(6),
            release: Some(3),
            using: None
        }
    );
}

fn verify(binding: &Binding, value: serde_json::Value) -> io::Result<OfflineSeat> {
    let session = Image {
        schema: SCHEMA,
        content: binding.content,
        view: controls(),
        state: serde_json::from_value(value).unwrap(),
    };
    let sha256 = save::digest(&session)?;
    binding.restore(File { session, sha256 }).map(|s| s.0)
}

#[test]
fn a_dead_checkpoint_is_a_continuation_until_an_explicit_respawn() {
    // Bleeding reaches zero health during a real Drink. Loading the slot
    // must not turn a technical resume into a new connection or respawn.
    let rules = Scenario::load(&profile()).unwrap();
    let mut live = wounded(&rules);
    let sim = Simulator::new(1).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("dead.json");
    let mut death = None;
    for t in 1..=90 {
        let cmd = Command {
            slot: (t == 1).then_some(3),
            primary: t == 30,
            ..Default::default()
        };
        live.step(&sim, t, cmd, &Scene::default()).unwrap();
        if t == 35 {
            assert!(live.actor().using.is_some());
        }
        if !live.completed().life().alive() {
            death = Some(t);
            break;
        }
    }
    let death = death.unwrap();
    assert!(death > 35);
    assert!(live.actor().using.is_none());
    checkpoint(&path, &live, controls()).unwrap();
    let (seat, _) = binding().open(&path).unwrap();
    assert!(!seat.life.alive());
    assert_eq!(seat.actor.state.ground_items().count(), 1);
    let resumed = CompletedSeat::offline(
        &seat.world,
        &seat.player,
        &seat.life,
        &seat.gestures,
        &seat.actor,
        seat.ground.as_ref(),
    )
    .unwrap();
    let mut reader = resumed.freeze().restore(&rules).unwrap();
    for t in death..=215 {
        if t > death {
            let cmd = Command {
                respawn: t == death + 5,
                ..Default::default()
            };
            live.step(&sim, t, cmd, &Scene::default()).unwrap();
            reader.step(&sim, t, cmd, &Scene::default()).unwrap();
        }
        assert_eq!(
            reader.completed().life().alive(),
            t >= death + 5,
            "tick {t}"
        );
        assert_eq!(
            serde_json::to_vec(&offline(&live).freeze()).unwrap(),
            serde_json::to_vec(&offline(&reader).freeze()).unwrap(),
            "tick {t}"
        );
        assert_eq!(reader.actor().state.ground_items().count(), 1);
        assert!(reader.actor().using.is_none());
        assert_eq!(
            reader.actor().state.item(2).unwrap().water,
            native_engine::life::WaterKind::Empty
        );
    }
}

fn wounded(rules: &Scenario) -> Session {
    let initial = setup();
    let start = offline(&initial);
    let mut hurt = start.life().clone();
    hurt.damage(99, true);
    CompletedSeat::offline(
        start.world(),
        start.player(),
        &hurt,
        start.gestures(),
        start.actor(),
        start.ground(),
    )
    .unwrap()
    .freeze()
    .restore(rules)
    .unwrap()
}

#[test]
fn the_holster_clock_survives_death_and_expires_once_after_respawn() {
    let rules = Scenario::load(&profile()).unwrap();
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slot");
    let mut game = wounded(&rules);
    for t in 1..=69 {
        game.step(
            &sim,
            t,
            Command {
                slot: matches!(t, 1 | 52).then_some(3),
                respawn: t == 56,
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
        if t >= 52 {
            checkpoint(&path, &game, controls()).unwrap();
            let (seat, _) = binding().open(&path).unwrap();
            assert_eq!(seat.life.alive(), !(53..56).contains(&t), "tick {t}");
            assert_eq!(seat.actor.changing, t < 64);
            assert_eq!(seat.actor.held(), (t < 64).then_some(2));
            assert_eq!(
                seat.actor.equipment_ages(t, &seat.life).unwrap(),
                EquipmentAges {
                    release: (t < 64).then_some(t as u32 - 52),
                    ..Default::default()
                },
                "tick {t}"
            );
        }
    }
}

#[test]
fn the_draw_clip_can_outlast_gameplay_readiness_by_three_ticks() {
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slot");
    let mut game = setup();
    for t in 1..=33 {
        game.step(
            &sim,
            t,
            Command {
                slot: (t == 4).then_some(3),
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
        if t >= 29 {
            assert!(game.actor().equip_complete);
            checkpoint(&path, &game, controls()).unwrap();
            let (seat, _) = binding().open(&path).unwrap();
            assert!(seat.actor.equip_complete);
            assert_eq!(
                seat.actor.equipment_ages(t, &seat.life).unwrap().draw,
                (t < 32).then_some(t as u32 - 4),
                "tick {t}"
            );
        }
    }
}

#[test]
fn view_motion_is_bounded_and_belongs_to_the_held_instance_before_publication() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("motion");
    let mut game = setup();
    let sim = Simulator::new(1).unwrap();
    for tick in 1..=35 {
        game.step(
            &sim,
            tick,
            Command {
                slot: (tick == 1).then_some(3),
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
    }
    assert_eq!(game.actor().held(), Some(2));
    let pose = BlendPhase {
        start: [0; 32],
        slots: 9,
        target: 1,
        duration: 15,
        remaining: 0,
    };
    let view = View {
        motion: Some(MotionPhase {
            body: pose,
            hands: Some(pose),
            preview: Some([10; 32]),
            sway: Some(SwayPhase {
                step: 3.,
                roll: 1.,
                lateral_tilt: 0.,
                previous: [0.; 4],
                current: [0.; 4],
                velocity: [0.; 4],
            }),
            held: Some(HeldPhase {
                id: 2,
                sprint: None,
                stride: Some(Stride {
                    age: 2,
                    direction: [0., -1.],
                }),
            }),
        }),
        ..controls()
    };
    checkpoint(&path, &game, view.clone()).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(binding().open(&path).unwrap().1, view);
    for range in 0..12 {
        let mut bad = view.clone();
        let phase = bad.motion.as_mut().unwrap();
        match range {
            0 => phase.body.remaining = 1,
            1 => phase.body.target = 10,
            2 => phase.hands.as_mut().unwrap().start[12] = BlendPhase::UNIT,
            3 => phase.sway.as_mut().unwrap().velocity[0] = 1e10,
            4 => phase.sway.as_mut().unwrap().step = 9.,
            5 => phase.held.as_mut().unwrap().id = 1,
            6 => phase.held.as_mut().unwrap().stride.as_mut().unwrap().age = 3,
            7 => {
                phase
                    .held
                    .as_mut()
                    .unwrap()
                    .stride
                    .as_mut()
                    .unwrap()
                    .direction[0] = 5.
            }
            8 => {
                phase.held.as_mut().unwrap().sprint = Some(SprintPhase {
                    running: true,
                    age: 19,
                    duration: 18,
                })
            }
            9 => {
                phase
                    .held
                    .as_mut()
                    .unwrap()
                    .stride
                    .as_mut()
                    .unwrap()
                    .direction = [1.4, 1.4]
            }
            10 => {
                phase
                    .held
                    .as_mut()
                    .unwrap()
                    .stride
                    .as_mut()
                    .unwrap()
                    .direction = [0., 0.]
            }
            _ => phase.body.start = [u32::MAX; 32],
        }
        let mut copy: File<Image> = serde_json::from_slice(&bytes).unwrap();
        copy.session.view = bad.clone();
        copy.sha256 = save::digest(&copy.session).unwrap();
        let changed = dir.path().join(format!("altered-{range}"));
        std::fs::write(&changed, serde_json::to_vec(&copy).unwrap()).unwrap();
        assert!(binding().open(&changed).is_err(), "{range}");
        assert!(checkpoint(&path, &game, bad).is_err(), "{range}");
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn an_imported_slot_cannot_be_relabelled_with_a_different_rules_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut changed: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    changed["catalog"][0]["equip_ticks"] = json!(31);
    let mut different = profile();
    different.push(b' ');
    let session = setup();
    let mut accepted = Vec::new();
    let a = dir.path().join("a");
    checkpoint(&a, &session, controls()).unwrap();
    let initial = std::fs::read(&a).unwrap();
    for (name, data) in [
        ("spaces", different),
        ("equip", serde_json::to_vec(&changed).unwrap()),
    ] {
        let other = || Binding::new([1; 32], [2; 32], data.clone());
        assert!(other().open(&a).is_err());
        let next = Scenario::load(&data).unwrap();
        if offline(&session).freeze().restore_offline(&next).is_ok() {
            accepted.push(("rebound", true));
        }
        let path = dir.path().join(name);
        let mut writer = Writer::default();
        let submit = other().submit(
            &mut writer,
            path.clone(),
            offline(&session).freeze(),
            controls(),
        );
        if submit.and_then(|()| writer.finish()).is_ok() || path.exists() {
            accepted.push((name, other().open(&path).is_ok()));
        }
    }
    assert_eq!(std::fs::read(&a).unwrap(), initial);
    assert!(accepted.is_empty(), "wrong v4 profiles {accepted:?}");
}

// A motion cache can carry a footstep alongside a new draw. A sprint
// overlay requires Holding, not a draw or active use, even on the same ID.
#[test]
fn the_saved_hand_cannot_sprint_over_a_draw_or_an_active_use() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transition");
    let sim = Simulator::new(1).unwrap();
    let mut game = setup();
    let pose = BlendPhase {
        start: [0; 32],
        slots: 9,
        target: 1,
        duration: 15,
        remaining: 0,
    };
    let mut wrong = vec![];
    for t in 1..=188 {
        game.step(
            &sim,
            t,
            Command {
                slot: (t == 1).then_some(3),
                primary: t == 30,
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
        if !matches!(t, 1 | 12 | 28 | 29 | 34 | 35 | 91 | 186) {
            continue;
        }
        let actor = game.completed();
        let age = actor.actor().equipment_ages(t, actor.life()).unwrap();
        let holding = matches!(t, 29 | 186);
        assert_eq!(holding, age.draw.is_none() && age.using.is_none());
        let Some(id) = game.actor().held() else {
            panic!("missing instance at {t}")
        };
        let view = View {
            motion: Some(MotionPhase {
                preview: None,
                body: pose,
                hands: None,
                sway: None,
                held: Some(HeldPhase {
                    id,
                    sprint: None,
                    stride: Some(Stride {
                        age: 0,
                        direction: [0., -1.],
                    }),
                }),
            }),
            ..controls()
        };
        checkpoint(&path, &game, view.clone()).unwrap();
        let pristine = std::fs::read(&path).unwrap();
        for running in [true, false] {
            let mut changed = view.clone();
            changed
                .motion
                .as_mut()
                .unwrap()
                .held
                .as_mut()
                .unwrap()
                .sprint = Some(SprintPhase {
                running,
                duration: 18,
                age: 0,
            });
            let session = Image {
                schema: SCHEMA,
                content: binding().content,
                view: changed.clone(),
                state: offline(&game).freeze(),
            };
            let sha256 = save::digest(&session).unwrap();
            let read = binding().restore(File { session, sha256 }).is_ok();
            let written = checkpoint(&path, &game, changed.clone()).is_ok();
            if (read, written) != (holding, holding) {
                wrong.push((t, running, read, written));
                continue;
            }
            if holding {
                assert_eq!(binding().open(&path).unwrap().1, changed);
            } else {
                assert!(std::fs::read(&path).unwrap() == pristine);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
