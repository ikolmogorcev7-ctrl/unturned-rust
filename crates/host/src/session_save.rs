//! Schema 3 captures a committed tick, independent of session age. The old
//! bounded command journal is supported only as an import format by the CLI.
use crate::{
    checkpoint::Journal,
    regions::Stream,
    save::{self, Writer, invalid},
};
use native_engine::{
    Simulator, World,
    inventory::actor::Scenario,
    simulation::{Session, SessionSave},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io,
    path::{Path, PathBuf},
};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    schema: u32,
    rules: [u8; 32],
    regions: Option<[u8; 32]>,
    state: SessionSave,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    session: Image,
    sha256: String,
}
impl Image {
    fn digest(&self) -> io::Result<String> {
        let mut sha = Sha256::new();
        serde_json::to_writer(&mut sha, self)?;
        Ok(format!("{:x}", sha.finalize()))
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
            let File {
                session: image,
                sha256,
            } = serde_json::from_slice(&bytes)?;
            save::validate(image.state.world())?;
            if image.schema != 3
                || image.rules != <[u8; 32]>::from(Sha256::digest(rules))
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
            return Ok((
                image
                    .state
                    .restore(&scenario)
                    .map_err(|e| invalid(&format!("invalid session state {e:?}")))?,
                stream,
            ));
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

    fn flask_profile() -> serde_json::Value {
        use serde_json::json;
        let mut profile: serde_json::Value =
            serde_json::from_slice(include_bytes!("../tests/fixtures/rules.json")).unwrap();
        profile["catalog"] = json!([{"definition":{"id":337,"size":[2,2],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}}}]);
        profile["items"] = json!([{"id":2,"kind":337,"water":2,"place":{"page":2,"cell":[0,0]}}]);
        profile["shortcuts"] = json!([null, 2, null, null, null, null, null, null]);
        profile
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
        let mut resumed = cycle(&original, &[("/session/state/kit/items/0/water", 2)]);
        let mut finishes = 0;
        for t in 36..=220 {
            let event = resumed.step(&sim, t, Command::default(), &scene).unwrap();
            finishes += usize::from(matches!(event.outcome, Outcome::Finished));
            original.step(&sim, t, Command::default(), &scene).unwrap();
            assert_eq!(resumed.snapshot(), original.snapshot());
        }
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
