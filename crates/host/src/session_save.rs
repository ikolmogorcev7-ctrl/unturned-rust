//! Schema 3 captures a committed tick, independent of session age. The old
//! bounded command journal is supported only as an import format by the CLI.
pub mod group;
pub mod imported;
mod migration;
use crate::{
    checkpoint::Journal,
    regions::Stream,
    save::{self, Writer, invalid},
};
pub use migration::{MigrationReport, migrate_catalog};
use native_engine::{
    Simulator, World,
    inventory::actor::Scenario,
    simulation::{Session, SessionSave},
};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use sha2::{Digest, Sha256};
use std::{
    io,
    path::{Path, PathBuf},
};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Image<T = SessionSave> {
    schema: u32,
    rules: [u8; 32],
    regions: Option<[u8; 32]>,
    state: T,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File<T = Image> {
    session: T,
    sha256: String,
}
impl<T: Serialize> Image<T> {
    fn digest(&self) -> io::Result<String> {
        save::digest(self)
    }
}

pub fn submit(
    writer: &mut Writer,
    path: PathBuf,
    game: &Session,
    rules: [u8; 32],
    stream: Option<&Stream>,
) -> io::Result<()> {
    if writer.busy() {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    writer.finish()?;
    save::validate(game.world())?;
    if game.actor().rules().source_sha256() != Some(rules) {
        return Err(invalid("session rules source mismatch"));
    }
    if !game.valid_controller() {
        return Err(invalid("invalid session player"));
    }
    let image = Image {
        schema: 3,
        rules,
        regions: stream.map(Stream::digest),
        state: game.freeze(),
    };
    writer.job(move |slot| {
        let sha256 = image.digest()?;
        save::save_json(
            slot,
            &path,
            &File {
                session: image,
                sha256,
            },
        )
    })
}
fn restore_session(
    file: File,
    scenario: &Scenario,
    index: Option<&Path>,
) -> io::Result<(Session, Option<Stream>)> {
    let File {
        session: image,
        sha256,
    } = file;
    save::validate(image.state.world())?;
    if image.schema != 3
        || scenario.rules().source_sha256() != Some(image.rules)
        || image.digest()? != sha256
    {
        return Err(invalid("session integrity, schema or rules mismatch"));
    }
    let stream = index
        .map(|p| Stream::open(p, image.state.world().obstacles.clone()))
        .transpose()?;
    if image.regions != stream.as_ref().map(Stream::digest) {
        return Err(invalid("region manifest mismatch"));
    }
    Ok((
        image
            .state
            .restore(scenario)
            .map_err(|e| invalid(&format!("invalid session state {e:?}")))?,
        stream,
    ))
}

pub fn open(
    path: Option<&Path>,
    resume: bool,
    rules: &[u8],
    sim: &Simulator,
    index: Option<&Path>,
) -> io::Result<(Session, Option<Stream>)> {
    let scenario = Scenario::load_detailed(rules)
        .map_err(|e| invalid(&format!("invalid gameplay rules: {e}")))?;
    let initial = if let Some(source) = path {
        let bytes = save::read_bounded(source, save::MAX_SAVE)?;
        #[derive(Deserialize)]
        struct Kind {
            #[serde(default)]
            session: Option<serde::de::IgnoredAny>,
            #[serde(default)]
            journal: Option<serde::de::IgnoredAny>,
        }
        let kind = serde_json::from_slice::<Kind>(&bytes)?;
        if kind.session.is_some() {
            let file = serde_json::from_slice(&bytes)?;
            drop(bytes);
            return restore_session(file, &scenario, index);
        }
        drop(bytes);
        if kind.journal.is_some() {
            let (_, game, stream) = Journal::restore_with_regions(source, rules, sim, index)?;
            return Ok((game, stream));
        }
        if resume {
            return Err(invalid("resume requires a session, use --load for a world"));
        }
        let (world, avatar) = save::load_local(source)?;
        if avatar.is_some() {
            return Err(invalid("client sandbox has no compatible gameplay rules"));
        }
        world
    } else {
        World::demo(42, 0)
    };
    start(initial, &scenario, index)
}

pub(crate) fn start(
    initial: World,
    scenario: &Scenario,
    index: Option<&Path>,
) -> io::Result<(Session, Option<Stream>)> {
    let bad = |e| invalid(&format!("invalid starting state {e:?}"));
    let prepared = Session::prepare(initial, scenario).map_err(bad)?;
    let mut stream = index
        .map(|p| Stream::open(p, prepared.obstacles().clone()))
        .transpose()?;
    let window = stream
        .as_mut()
        .map(|s| s.prepare(prepared.spawn(), [0.; 3]))
        .transpose()?;
    let game = prepared.start(window).map_err(bad)?;
    Ok((game, stream))
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::simulation::{Command, Scene};

    mod origin;
    // Test semantic validation separately from accidental corruption.
    fn write_checked(path: &Path, session: Image) {
        let archive = File {
            sha256: session.digest().unwrap(),
            session,
        };
        std::fs::write(path, serde_json::to_vec(&archive).unwrap()).unwrap();
    }

    #[test]
    fn v3_rejects_mismatched_motion_phases_even_with_a_valid_checksum() {
        use serde_json::json;
        let sim = Simulator::new(1).unwrap();
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("motion");
        let mut profile: serde_json::Value =
            serde_json::from_slice(include_bytes!("../tests/fixtures/rules.json")).unwrap();
        profile["catalog"][0]["ground"] =
            json!({"half":[0.18,0.18,0.18],"center":[0,0.18,0],"height":0.18,"pivot":[0,0,0]});
        profile["spawns"] = json!([{"kind":profile["catalog"][0]["definition"]["id"],"position":[0.,1.,-2.],"yaw":0.,"quality":99,"fill_percent":100}]);
        let rules = serde_json::to_vec(&profile).unwrap();
        let (mut game, _) = open(None, false, &rules, &sim, None).unwrap();
        let read_back = |state: serde_json::Value| {
            write_checked(
                &file,
                Image {
                    schema: 3,
                    rules: Sha256::digest(&rules).into(),
                    regions: None,
                    state: serde_json::from_value(state).unwrap(),
                },
            );
            open(Some(&file), true, &rules, &sim, None)
        };
        let pending = serde_json::to_value(game.freeze()).unwrap();
        assert_eq!(pending["physics"]["pending"].as_array().unwrap().len(), 1);
        read_back(pending.clone()).unwrap();
        let mut bad = pending;
        bad["physics"]["pending"][0]["fall"]["center"][1] = 0.into();
        assert!(read_back(bad).is_err());
        game.step(&sim, 1, Command::default(), &Scene::default())
            .unwrap();
        let active = serde_json::to_value(game.freeze()).unwrap();
        read_back(active.clone()).unwrap();
        for phase in ["sleeping", "pending"] {
            let mut bad = active.clone();
            bad["physics"][phase] = bad["physics"]["active"].take();
            bad["physics"]["active"] = json!([]);
            assert!(read_back(bad).is_err());
        }
        for quiet in [18, 255] {
            let mut bad = active.clone();
            bad["physics"]["active"][0]["fall"]["quiet"] = quiet.into();
            assert!(read_back(bad).is_err());
        }
        for t in 2..=360 {
            game.step(&sim, t, Command::default(), &Scene::default())
                .unwrap();
        }
        let sleeping = serde_json::to_value(game.freeze()).unwrap();
        assert_eq!(sleeping["physics"]["sleeping"].as_array().unwrap().len(), 1);
        read_back(sleeping.clone()).unwrap();
        let mut bad = sleeping;
        bad["physics"]["sleeping"][0]["fall"]["velocity"] = json!([0., -1., 0.]);
        assert!(read_back(bad).is_err());
    }

    #[test]
    fn nearby_inventory_and_physical_profiles_both_round_trip() {
        let sim = Simulator::new(1).unwrap();
        let d = tempfile::tempdir().unwrap();
        for physical in [false, true] {
            let mut profile: serde_json::Value =
                serde_json::from_slice(include_bytes!("../tests/fixtures/rules.json")).unwrap();
            profile["items"][0]["place"]["page"] = 8.into();
            profile["shortcuts"][0] = serde_json::Value::Null;
            if physical {
                profile["geometry"] = serde_json::json!({"spawn":[100.,4.,100.],
                    "terrain":{"origin":[90.,90.],"spacing":1.,"dimensions":[21,21],"heights":vec![4.;441]},
                    "box_colliders":[],"triangle_colliders":[],"ladders":[]});
                profile["catalog"][0]["ground"] = serde_json::json!({"half":[0.18,0.18,0.18],"center":[0,0.18,0],"height":0.18,"pivot":[0,0,0]});
            }
            let rules = serde_json::to_vec(&profile).unwrap();
            let (mut original, _) = open(None, false, &rules, &sim, None).unwrap();
            let file = d.path().join(physical.to_string());
            let mut writer = Writer::default();
            original
                .step(&sim, 1, Command::default(), &Scene::default())
                .unwrap();
            submit(
                &mut writer,
                file.clone(),
                &original,
                Sha256::digest(&rules).into(),
                None,
            )
            .unwrap();
            writer.finish().unwrap();
            let (mut game, _) = open(Some(&file), true, &rules, &sim, None).unwrap();
            for tick in 2..40 {
                game.step(&sim, tick, Command::default(), &Scene::default())
                    .unwrap();
                original
                    .step(&sim, tick, Command::default(), &Scene::default())
                    .unwrap();
                assert_eq!(game.snapshot(), original.snapshot());
                assert_eq!(game.actor().state, original.actor().state);
            }
            if physical {
                use native_engine::ground::{GroundAction, GroundRequest};
                for session in [&mut original, &mut game] {
                    let pick = Command {
                        ground: Some(GroundRequest {
                            id: 1,
                            revision: session.snapshot().revision,
                            action: GroundAction::Nearby,
                        }),
                        ..Default::default()
                    };
                    assert!(
                        session
                            .step(&sim, 40, pick, &Scene::default())
                            .unwrap()
                            .inventory
                            .unwrap()
                            .is_ok()
                    );
                    assert!(session.actor().state.ground_item(1).is_none());
                }
            }
            let valid = std::fs::read(&file).unwrap();
            for (key, value) in [
                ("/session/state/life/phase", 255),
                ("/session/state/life/last/food", 999),
                ("/session/state/buttons/clock/drawn", 999),
                ("/session/state/player/climbing_ladder", 0),
                ("/session/state/player/stance_rise_cooldown", 999),
            ] {
                let mut document: serde_json::Value = serde_json::from_slice(&valid).unwrap();
                *document.pointer_mut(key).unwrap() = value.into();
                write_checked(
                    &file,
                    serde_json::from_value::<File>(document).unwrap().session,
                );
                assert!(open(Some(&file), true, &rules, &sim, None).is_err());
            }
        }
    }

    #[test]
    fn late_drop_round_trip_preserves_physical_ownership() {
        use native_engine::ground::{GroundAction, GroundRequest};
        let sim = Simulator::new(1).unwrap();
        let d = tempfile::tempdir().unwrap();
        for physical in [false, true] {
            let mut profile: serde_json::Value =
                serde_json::from_slice(include_bytes!("../tests/fixtures/rules.json")).unwrap();
            if physical {
                profile["catalog"][0]["ground"] = serde_json::json!({"half":[0.18,0.18,0.18],"center":[0,0.18,0],"height":0.18,"pivot":[0,0,0]});
            }
            let rules = serde_json::to_vec(&profile).unwrap();
            let (mut original, _) = open(None, false, &rules, &sim, None).unwrap();
            let file = d.path().join(physical.to_string());
            let mut writer = Writer::default();
            let scene = Scene::default();
            original.step(&sim, 1, Command::default(), &scene).unwrap();
            let command = Command {
                ground: Some(GroundRequest {
                    id: 1,
                    revision: 0,
                    action: GroundAction::Drop,
                }),
                ..Default::default()
            };
            original.step(&sim, 2, command, &scene).unwrap();
            assert_eq!(original.actor().state.ground_item(1).is_some(), physical);
            submit(
                &mut writer,
                file.clone(),
                &original,
                Sha256::digest(&rules).into(),
                None,
            )
            .unwrap();
            writer.finish().unwrap();
            let (mut game, _) = open(Some(&file), true, &rules, &sim, None).unwrap();
            for tick in 3..120 {
                game.step(&sim, tick, Command::default(), &scene).unwrap();
                original
                    .step(&sim, tick, Command::default(), &scene)
                    .unwrap();
                assert_eq!(game.snapshot(), original.snapshot());
                assert_eq!(game.actor().state, original.actor().state);
            }
        }
    }

    #[test]
    fn mid_use_restores_once_and_invalid_deadlines_fail_even_with_valid_digest() {
        let rules = include_bytes!("../tests/fixtures/rules.json");
        let sim = Simulator::new(1).unwrap();
        let scene = Scene::default();
        let (mut original, _) = open(None, false, rules, &sim, None).unwrap();
        let mut tick = 0;
        while original.snapshot().using.is_none() {
            tick += 1;
            assert!(tick < 100);
            let cmd = Command {
                slot: (tick == 1).then_some(2),
                primary: tick > 9,
                ..Default::default()
            };
            original.step(&sim, tick, cmd, &scene).unwrap();
        }
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("active");
        let mut writer = Writer::default();
        submit(
            &mut writer,
            file.clone(),
            &original,
            Sha256::digest(rules).into(),
            None,
        )
        .unwrap();
        writer.finish().unwrap();
        let (mut game, _) = open(Some(&file), true, rules, &sim, None).unwrap();
        let mut transitions = 0;
        for t in tick + 1..tick + 60 {
            let active = game.snapshot().using;
            for g in [&mut original, &mut game] {
                g.step(&sim, t, Command::default(), &scene).unwrap();
            }
            assert_eq!(game.snapshot(), original.snapshot());
            assert_eq!(game.actor().state, original.actor().state);
            transitions += u32::from(active.is_some() && game.snapshot().using.is_none());
        }
        assert_eq!(transitions, 1);
        assert!(game.actor().state.item(1).is_none());
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let now = doc["session"]["state"]["life"]["frame"].as_u64().unwrap();
        for invalid in [
            now - 1,
            now,
            now + native_engine::life::Life::use_frames(12) + 1,
        ] {
            let mut broken = doc.clone();
            *broken
                .pointer_mut("/session/state/kit/using/finish_frame")
                .unwrap() = invalid.into();
            write_checked(
                &file,
                serde_json::from_value::<File>(broken).unwrap().session,
            );
            assert!(open(Some(&file), true, rules, &sim, None).is_err());
        }
    }

    pub(super) fn bad_climb() -> [(&'static str, serde_json::Value); 10] {
        use serde_json::json;
        [
            ("position", json!([3., 4.45, -0.15])),
            ("position", json!([0., 100., -0.15])),
            ("stance", json!("prone")),
            ("stance", json!("crouch")),
            ("climb_normal", json!([0., 0., 0.])),
            ("climb_normal", json!([1., 0., 0.])),
            ("velocity", json!([0., -2.25, 0.])),
            ("pending_ladder_boost", json!([0., 0.])),
            ("pending_ladder_boost", json!([0., 0.5])),
            ("pending_ladder_boost", json!([0.5, 0.])),
        ]
    }

    pub(super) fn flask_profile() -> serde_json::Value {
        use serde_json::json;
        let mut profile: serde_json::Value =
            serde_json::from_slice(include_bytes!("../tests/fixtures/rules.json")).unwrap();
        profile["catalog"] = json!([{"definition":{"id":337,"size":[2,2],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}}}]);
        profile["items"] = json!([{"id":2,"kind":337,"water":2,"place":{"page":2,"cell":[0,0]}}]);
        profile["shortcuts"] = json!([null, 2, null, null, null, null, null, null]);
        profile
    }

    #[test]
    fn v3_gestures_require_a_resolved_hold_and_free_hands() {
        use serde_json::json;
        let mut profile = flask_profile();
        profile["gestures"] =
            json!([{"id":"wave"},{"id":"hold","hold":{}},{"id":"sit","hold":{"stance":"crouch"}}]);
        let rules = serde_json::to_vec(&profile).unwrap();
        let sim = Simulator::new(1).unwrap();
        let mut game = open(None, false, &rules, &sim, None).unwrap().0;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("slot");
        let restore = |value| {
            write_checked(
                &path,
                Image {
                    schema: 3,
                    rules: Sha256::digest(&rules).into(),
                    regions: None,
                    state: serde_json::from_value(value).unwrap(),
                },
            );
            open(Some(&path), true, &rules, &sim, None)
        };
        game.step(
            &sim,
            1,
            Command {
                gesture: Some(native_engine::gestures::Command::Select(1)),
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
        let state = serde_json::to_value(game.freeze()).unwrap();
        assert_eq!(
            restore(state.clone()).unwrap().0.snapshot().gesture,
            Some(1)
        );
        for (path, value) in [
            ("/gestures/active/0", json!(0)),
            ("/gestures/active/0", json!(2)),
            ("/gestures/active/0", json!(3)),
            ("/gestures/active/1/1", json!("prone")),
            ("/gestures/active/1/0", json!("Climb")),
            ("/gestures/command", json!({"select":1})),
            ("/gestures/command", json!({"select":3})),
            ("/gestures/pending", json!(0)),
            ("/gestures/pending", json!(2)),
            ("/life/stats/health", json!(0)),
        ] {
            let mut bad = state.clone();
            *bad.pointer_mut(path).unwrap() = value;
            assert!(restore(bad).is_err(), "{path}");
        }
        game.step(
            &sim,
            2,
            Command {
                slot: Some(3),
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
        let mut drawn = serde_json::to_value(game.freeze()).unwrap();
        restore(drawn.clone()).unwrap();
        drawn["gestures"] = state["gestures"].clone();
        assert!(restore(drawn).is_err());
    }

    #[test]
    fn v3_selection_matches_the_hand_and_release_at_each_save_boundary() {
        use serde_json::json;
        let rules = serde_json::to_vec(&flask_profile()).unwrap();
        let sim = Simulator::new(1).unwrap();
        let mut game = open(None, false, &rules, &sim, None).unwrap().0;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("slot");
        let restore = |value| {
            write_checked(
                &path,
                Image {
                    schema: 3,
                    rules: Sha256::digest(&rules).into(),
                    regions: None,
                    state: serde_json::from_value(value).unwrap(),
                },
            );
            open(Some(&path), true, &rules, &sim, None)
        };
        for t in 0..=45 {
            if t > 0 {
                let cmd = Command {
                    slot: matches!(t, 1 | 31 | 32).then_some(3),
                    ..Default::default()
                };
                game.step(&sim, t, cmd, &Scene::default()).unwrap();
            }
            let state = serde_json::to_value(game.freeze()).unwrap();
            assert_eq!(
                serde_json::to_value(restore(state.clone()).unwrap().0.freeze()).unwrap(),
                state
            );
            if t == 1 {
                let mut climbing = state.clone();
                climbing["kit"]["climbing"] = json!(true);
                assert!(restore(climbing).is_err());
            }
            if t == 30 {
                let mut missing = state.clone();
                missing["kit"]["in_hand"] = json!(null);
                assert!(restore(missing).is_err());
                let mut stuck = state.clone();
                stuck["kit"]["quick"]["selected"] = json!(null);
                stuck["kit"]["selection"]["applied"][1] = json!(null);
                assert!(restore(stuck).is_err());
            }
            if (30..=43).contains(&t) {
                let changing = (31..43).contains(&t);
                assert_eq!(state["kit"]["changing"], changing);
                for (field, v) in [
                    ("changing", json!(!changing)),
                    ("selection", json!({"applied":[1,2],"releasing":null})),
                    ("selection", json!({"applied":null,"releasing":null})),
                    ("selection", json!({"applied":[0,2],"releasing":t+1})),
                ] {
                    let mut bad = state.clone();
                    bad["kit"][field] = v;
                    assert!(restore(bad).is_err(), "{field} at {t}");
                }
            }
        }
        let scenario = Scenario::load(&rules).unwrap();
        let mut world = World::demo(7, 0);
        world.tick = 650;
        let fresh = Session::new(world, &scenario).unwrap();
        restore(serde_json::to_value(fresh.freeze()).unwrap()).unwrap();
    }

    #[test]
    fn wire_keeps_flask_contents_through_a_second_players_pickup_and_drop() {
        use crate::protocol::{DATAGRAM, State};
        use native_engine::{
            ground::{GroundAction, GroundRequest},
            simulation::{BindingAck, Roster},
        };
        use serde_json::json;
        let sim = Simulator::new(1).unwrap();
        for water in 0..=3 {
            let mut profile = flask_profile();
            profile["catalog"][0]["ground"] =
                json!({"half":[0.18,0.18,0.18],"center":[0,0.18,0],"height":0.18,"pivot":[0,0,0]});
            profile["items"][0]["water"] = json!(water);
            let rules = Scenario::load(&serde_json::to_vec(&profile).unwrap()).unwrap();
            let mut game = Roster::new(World::demo(7, 0), &rules, 2).unwrap();
            for (tick, seat, action) in [
                (1, 0, GroundAction::Drop),
                (2, 1, GroundAction::Nearby),
                (3, 1, GroundAction::Drop),
            ] {
                let mut input = [Command::default(); 2];
                input[seat].ground = Some(GroundRequest {
                    id: 2,
                    revision: game.snapshot(seat).unwrap().revision,
                    action,
                });
                game.step(&sim, tick, &input).unwrap();
                let mut snap = game.snapshot(seat).unwrap();
                assert_eq!(
                    snap.ground.as_ref().unwrap().last_request,
                    Some((tick, 2, true))
                );
                if tick == 2 {
                    assert_eq!(snap.ground.unwrap().change, Some((2, None)));
                    continue;
                }
                for target in [seat, 1 - seat] {
                    snap = game.snapshot(target).unwrap();
                    snap.binding = Some(BindingAck(
                        u64::MAX,
                        7,
                        Some(u32::MAX),
                        Some(native_engine::inventory::Reject::UnknownItem),
                    ));
                    let mut bytes = [0; DATAGRAM];
                    let n = State::encode(&snap, &mut bytes).unwrap();
                    assert!(n <= 1200);
                    let doc: serde_json::Value = serde_json::from_slice(&bytes[..n]).unwrap();
                    let ground = &doc["snapshot"]["ground"];
                    for item in [&ground["sample"], &ground["change"][1]] {
                        assert_eq!(item["id"], 2);
                        assert_eq!(item["water"], water);
                        assert_eq!(item["quality"], 100);
                        assert_eq!(item["fill_percent"], 100);
                    }
                }
            }
        }
    }

    // Emulate the early v3 writer, which sampled both buttons before the
    // item was removed and left them queued until the next equipment frame.
    #[test]
    fn v3_obsolete_clicks_are_dropped_only_when_their_target_is_gone() {
        use native_engine::inventory::actor::Control;
        use serde_json::json;
        let sim = Simulator::new(1).unwrap();
        let scene = Scene::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("slot");
        let mut profile = flask_profile();
        profile["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":3,"kind":337,"water":2,"place":{"page":2,"cell":[2,0]}}));
        profile["shortcuts"][2] = 3.into();
        let flasks = serde_json::to_vec(&profile).unwrap();
        let food = include_bytes!("../tests/fixtures/rules.json");
        for case in ["consume", "stow", "toggle", "switch"] {
            let consume = case == "consume";
            let rules: &[u8] = if consume { food } else { &flasks };
            let mut original = open(None, false, rules, &sim, None).unwrap().0;
            for t in 1..=33 {
                let mut cmd = Command {
                    slot: (t == 1).then_some(if consume { 2 } else { 3 }),
                    primary: if consume {
                        (11..=29).contains(&t)
                    } else {
                        t == 30
                    },
                    secondary: !consume && t == 30,
                    ..Default::default()
                };
                if t == 31 {
                    match case {
                        "stow" => cmd.control = Some((original.snapshot().revision, Control::Stow)),
                        "toggle" => cmd.slot = Some(3),
                        "switch" => cmd.slot = Some(4),
                        _ => {}
                    }
                }
                original.step(&sim, t, cmd, &scene).unwrap();
                if (consume && t < 29) || (!consume && t < 31) {
                    continue;
                }
                let state = serde_json::to_value(original.freeze()).unwrap();
                assert!(state["buttons"]["pending"].is_null());
                assert!(state["buttons"]["secondary_pending"].is_null());
                let restore = |value: &serde_json::Value| {
                    let session = Image {
                        schema: 3,
                        rules: Sha256::digest(rules).into(),
                        regions: None,
                        state: serde_json::from_value(value.clone()).unwrap(),
                    };
                    write_checked(&path, session);
                    let bytes = std::fs::read(&path).unwrap();
                    let result = open(Some(&path), true, rules, &sim, None);
                    assert_eq!(std::fs::read(&path).unwrap(), bytes);
                    result
                };
                let mut old = state.clone();
                old["buttons"]["pending"] = if consume { 1.into() } else { 2.into() };
                if consume {
                    assert!(original.actor().state.item(1).is_none());
                } else {
                    assert!(original.actor().changing);
                    old["buttons"]["secondary_pending"] = 2.into();
                    for key in ["pending", "secondary_pending"] {
                        let mut wrong = old.clone();
                        wrong["buttons"][key] = 3.into();
                        assert!(restore(&wrong).is_err());
                    }
                    for (field, value) in [
                        ("/kit/selection/releasing", serde_json::Value::Null),
                        ("/kit/selection/applied/1", json!(3)),
                        ("/kit/changing", json!(false)),
                    ] {
                        let mut wrong = old.clone();
                        *wrong.pointer_mut(field).unwrap() = value;
                        assert!(restore(&wrong).is_err(), "{field}");
                    }
                }
                let mut resumed = restore(&old).unwrap().0;
                assert_eq!(serde_json::to_value(resumed.freeze()).unwrap(), state);
                for next in t + 1..=80 {
                    assert!(
                        !resumed
                            .step(&sim, next, Command::default(), &scene)
                            .unwrap()
                            .started
                    );
                }
                assert_eq!(resumed.actor().state, original.actor().state);
                assert_eq!(resumed.actor().held(), (case == "switch").then_some(3));
            }
        }
    }

    #[test]
    fn pending_input_and_drink_agree_with_the_actor_and_committed_water() {
        use native_engine::{inventory::use_action::Outcome, life::WaterKind};
        let rules = serde_json::to_vec(&flask_profile()).unwrap();
        let sim = Simulator::new(1).unwrap();
        let scene = Scene::default();
        let d = tempfile::tempdir().unwrap();
        let mut original = open(None, false, &rules, &sim, None).unwrap().0;
        let cycle = |s: &Session, edits: &[(&str, u64)]| {
            let path = d.path().join(format!("tick-{}", s.snapshot().tick));
            let mut writer = Writer::default();
            submit(
                &mut writer,
                path.clone(),
                s,
                Sha256::digest(&rules).into(),
                None,
            )
            .unwrap();
            writer.finish().unwrap();
            let game = open(Some(&path), true, &rules, &sim, None).unwrap().0;
            let good = std::fs::read(&path).unwrap();
            for &(field, bad) in edits {
                let mut doc: serde_json::Value = serde_json::from_slice(&good).unwrap();
                *doc.pointer_mut(field).unwrap() = bad.into();
                write_checked(&path, serde_json::from_value::<File>(doc).unwrap().session);
                assert!(
                    open(Some(&path), true, &rules, &sim, None).is_err(),
                    "{field}"
                );
            }
            game
        };
        let mut starts = Vec::new();
        for t in 1..=35 {
            let c = Command {
                slot: (t == 1).then_some(3),
                primary: t == 30,
                ..Default::default()
            };
            if original.step(&sim, t, c, &scene).unwrap().started {
                starts.push(t);
            }
            match t {
                9 => {
                    original = cycle(
                        &original,
                        &[
                            ("/session/state/buttons/pending", 2),
                            ("/session/state/buttons/secondary_pending", 2),
                            ("/session/state/buttons/clock/ready_frame", 1),
                            ("/session/state/buttons/clock/ready_frame", 60),
                        ],
                    )
                }
                30 => original = cycle(&original, &[("/session/state/buttons/pending", 1)]),
                _ => {}
            }
        }
        assert_eq!(starts, [34]);
        assert_eq!(
            original.actor().state.item(2).unwrap().water,
            WaterKind::Empty
        );
        let duration = native_engine::life::Life::use_frames(138);
        let deadline = "/session/state/kit/using/finish_frame";
        let mut resumed = cycle(
            &original,
            &[
                ("/session/state/kit/items/0/water", 2),
                (deadline, 8),
                (deadline, duration + 1),
                (deadline, duration + 6),
            ],
        );
        let mut late = false;
        let mut finishes = 0;
        for t in 36..=220 {
            if !late
                && serde_json::to_value(resumed.freeze()).unwrap()["life"]["frame"] == duration + 6
            {
                resumed = cycle(&resumed, &[]);
                late = true;
            }
            let event = resumed.step(&sim, t, Command::default(), &scene).unwrap();
            finishes += usize::from(matches!(event.outcome, Outcome::Finished));
            original.step(&sim, t, Command::default(), &scene).unwrap();
            assert_eq!(resumed.snapshot(), original.snapshot());
        }
        assert!(late);
        assert_eq!(finishes, 1);
        assert_eq!(
            resumed.actor().state.item(2).unwrap().water,
            WaterKind::Empty
        );
    }

    #[test]
    fn valid_jump_resumes_and_impossible_intervals_are_rejected_before_simulation() {
        let rules = include_bytes!("../tests/fixtures/rules.json");
        let sim = Simulator::new(1).unwrap();
        let scene = Scene::default();
        let (mut original, _) = open(None, false, rules, &sim, None).unwrap();
        original.step(&sim, 1, Command::default(), &scene).unwrap();
        original
            .step(
                &sim,
                2,
                Command {
                    jump: true,
                    ..Default::default()
                },
                &scene,
            )
            .unwrap();
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("jump");
        let mut writer = Writer::default();
        submit(
            &mut writer,
            file.clone(),
            &original,
            Sha256::digest(rules).into(),
            None,
        )
        .unwrap();
        writer.finish().unwrap();
        let (mut game, _) = open(Some(&file), true, rules, &sim, None).unwrap();
        let valid: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let field = "/session/state/player/source_jump_remaining";
        assert!(valid.pointer(field).unwrap().as_f64().unwrap() > 0.);
        for t in 3..120 {
            game.step(&sim, t, Command::default(), &scene).unwrap();
            original.step(&sim, t, Command::default(), &scene).unwrap();
            assert_eq!(game.snapshot(), original.snapshot());
        }
        for interval in [
            serde_json::Value::Null,
            (-1e30).into(),
            0.into(),
            0.081.into(),
        ] {
            let mut broken = valid.clone();
            *broken.pointer_mut(field).unwrap() = interval;
            write_checked(
                &file,
                serde_json::from_value::<File>(broken).unwrap().session,
            );
            assert!(open(Some(&file), true, rules, &sim, None).is_err());
        }
    }
}
