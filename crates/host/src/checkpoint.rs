//! Replay checkpoints for the deterministic, fixed-scene host. The record
//! contains no paths and cannot inject inventory effects. Restore validates
//! rules, file bounds and total replay work before advancing a fresh session.
use crate::regions::{self, Stream};
use crate::save::{MAX_SAVE, Writer, invalid, read_bounded, save_json, validate};
use native_engine::{
    Simulator, World,
    inventory::actor::Scenario,
    simulation::{Command, Session},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io,
    path::{Path, PathBuf},
};

// This is the replay envelope ("journal"), separate from the direct
// session and imported-slot envelopes. Independent historical cutoffs
// preserve pitch, ray, item order, shortcuts and ground placement
// across repeated runs.
const SCHEMA: u32 = 5;
const MAX_TICKS: u64 = 216_000;
const MAX_RUNS: usize = 65_536;
const MAX_BODY_STEPS: u64 = 64 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    command: Command,
    count: u32,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    schema: u32,
    // Length of imported history, relative to initial.tick. A command run
    // can span this boundary when the first new input repeats the last one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    legacy_ticks: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    eyes_ticks: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    order_ticks: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    release_ticks: Option<u64>,
    rules: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    regions: Option<[u8; 32]>,
    // Derived again from authenticated rules on restore. Never trust a count from disk.
    #[serde(skip)]
    map_items: usize,
    initial: World,
    ticks: u64,
    runs: Vec<Run>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    journal: Journal,
    sha256: String,
}

fn valid_cost(world: &World, map_items: usize, ticks: u64) -> bool {
    ticks <= MAX_TICKS
        && ticks.saturating_mul(world.bodies.len().saturating_add(map_items) as u64)
            <= MAX_BODY_STEPS
        && world.tick.saturating_add(ticks) < u64::MAX
}
impl Journal {
    pub fn new(world: &World, rules: &[u8]) -> io::Result<Self> {
        let scenario = Scenario::load_detailed(rules)
            .map_err(|e| invalid(&format!("invalid scenario: {e}")))?;
        validate(world)?;
        Ok(Self {
            schema: SCHEMA,
            legacy_ticks: None,
            eyes_ticks: None,
            order_ticks: None,
            release_ticks: None,
            rules: format!("{:x}", Sha256::digest(rules)),
            regions: None,
            map_items: scenario.initial_ground_bodies(),
            initial: world.clone(),
            ticks: 0,
            runs: Vec::new(),
        })
    }
    pub fn with_stream(mut self, stream: &Stream) -> io::Result<Self> {
        if self.ticks != 0 || self.regions.is_some() {
            return Err(invalid("region binding already fixed"));
        }
        self.regions = Some(stream.digest());
        Ok(self)
    }
    /// Validate the complete requested horizon before accepting any new input.
    /// UDP can produce a different command every tick. Offline input is always
    /// neutral, including the first tick of a resumed recording.
    pub fn check_horizon(&self, additional: u64, networked: bool) -> io::Result<()> {
        let ticks = self
            .ticks
            .checked_add(additional)
            .filter(|&n| valid_cost(&self.initial, self.map_items, n))
            .ok_or_else(|| invalid("checkpoint would exceed replay ticks or body work"))?;
        let needed = if networked {
            ticks - self.ticks
        } else {
            u64::from(
                additional != 0
                    && self
                        .runs
                        .last()
                        .is_none_or(|r| r.command != Command::default()),
            )
        };
        if needed > MAX_RUNS.saturating_sub(self.runs.len()) as u64 {
            return Err(invalid(
                "checkpoint lacks capacity for requested command changes",
            ));
        }
        Ok(())
    }
    pub fn record(&mut self, command: Command) -> io::Result<()> {
        if !command.valid_single()
            || !valid_cost(&self.initial, self.map_items, self.ticks.saturating_add(1))
        {
            return Err(invalid("session replay limit or command"));
        }
        if let Some(run) = self.runs.last_mut()
            && run.command == command
        {
            run.count += 1;
        } else {
            if self.runs.len() >= MAX_RUNS {
                return Err(invalid("too many command changes"));
            }
            self.runs.push(Run { command, count: 1 });
        }
        self.ticks += 1;
        Ok(())
    }
    fn digest(&self) -> io::Result<String> {
        let mut h = Sha256::new();
        serde_json::to_writer(&mut h, self)?;
        Ok(format!("{:x}", h.finalize()))
    }
    pub fn submit(self, path: PathBuf, writer: &mut Writer) -> io::Result<()> {
        writer.job(move |slot| {
            let sha256 = self.digest()?;
            save_json(
                slot,
                &path,
                &Archive {
                    journal: self,
                    sha256,
                },
            )
        })
    }
    pub fn restore(path: &Path, rules: &[u8], sim: &Simulator) -> io::Result<(Self, Session)> {
        let (j, game, _) = Self::restore_with_regions(path, rules, sim, None)?;
        Ok((j, game))
    }
    pub fn restore_with_regions(
        path: &Path,
        rules: &[u8],
        sim: &Simulator,
        index: Option<&Path>,
    ) -> io::Result<(Self, Session, Option<Stream>)> {
        let bytes = read_bounded(path, MAX_SAVE)?;
        let Archive {
            mut journal,
            sha256,
        } = serde_json::from_slice(&bytes)?;
        validate(&journal.initial)?;
        // Older formats could carry the cutoffs of their predecessors.
        // Each imported prefix must fit inside the next one.
        let mut end = journal.ticks;
        let mut supported = (1..=SCHEMA).contains(&journal.schema);
        for (since, prefix) in [
            (5, journal.release_ticks),
            (4, journal.order_ticks),
            (3, journal.eyes_ticks),
            (2, journal.legacy_ticks),
        ] {
            if journal.schema < since {
                supported &= prefix.is_none();
            } else {
                let count = prefix.unwrap_or_default();
                supported &= count <= end;
                end = count;
            }
        }
        if !supported
            || !valid_cost(&journal.initial, 0, journal.ticks)
            || journal.runs.len() > MAX_RUNS
            || journal
                .runs
                .iter()
                .any(|r| r.count == 0 || !r.command.valid_single())
            || journal.runs.iter().map(|r| u64::from(r.count)).sum::<u64>() != journal.ticks
            || journal.rules != format!("{:x}", Sha256::digest(rules))
            || sha256 != journal.digest()?
        {
            return Err(invalid("incompatible or damaged session"));
        }
        let scenario = Scenario::load_detailed(rules)
            .map_err(|e| invalid(&format!("invalid scenario: {e}")))?;
        journal.map_items = scenario.initial_ground_bodies();
        journal.check_horizon(0, false)?;
        let (mut session, mut stream) =
            crate::session_save::start(journal.initial.clone(), &scenario, index)?;
        if stream.as_ref().map(Stream::digest) != journal.regions {
            return Err(invalid("region manifest mismatch"));
        }
        // Authenticate before migration. One repeated input may cross
        // all historical cutoffs, including an ongoing use.
        if journal.schema == 1 {
            journal.legacy_ticks = Some(journal.ticks);
        }
        if journal.schema < 3 {
            journal.eyes_ticks = Some(journal.ticks);
        }
        if journal.schema < 4 {
            journal.order_ticks = Some(journal.ticks);
        }
        if journal.schema < 5 {
            journal.release_ticks = Some(journal.ticks);
        }
        journal.schema = SCHEMA;
        let legacy = journal.legacy_ticks.unwrap_or_default();
        let eyes = journal.eyes_ticks.unwrap_or_default();
        let order = journal.order_ticks.unwrap_or_default();
        let release = journal.release_ticks.unwrap_or_default();
        for run in &journal.runs {
            for _ in 0..run.count {
                let scene = regions::scene(stream.as_mut(), &session, run.command)?;
                let tick = session.world().tick;
                let result = if tick - journal.initial.tick < legacy {
                    session.replay_journal_v1(sim, tick + 1, run.command, &scene)
                } else if tick - journal.initial.tick < eyes {
                    session.replay_journal_v2(sim, tick + 1, run.command, &scene)
                } else if tick - journal.initial.tick < order {
                    session.replay_journal_v3(sim, tick + 1, run.command, &scene)
                } else if tick - journal.initial.tick < release {
                    session.replay_journal_v4(sim, tick + 1, run.command, &scene)
                } else {
                    session.step(sim, tick + 1, run.command, &scene)
                };
                result.map_err(|e| {
                    invalid(&format!(
                        "invalid replay at tick {}: {e:?}",
                        session.world().tick + 1
                    ))
                })?;
            }
        }
        Ok((journal, session, stream))
    }
}

#[cfg(test)]
mod tests {
    mod release;
    use super::*;
    use native_engine::simulation::Scene;
    #[test]
    fn preflight_includes_history_body_work_and_worst_case_udp_changes() {
        let world = World::demo(7, 1024);
        assert!(valid_cost(&world, 1024, MAX_BODY_STEPS / 2048));
        assert!(!valid_cost(&world, 1024, MAX_BODY_STEPS / 2048 + 1));
        let mut j = Journal::new(
            &World::demo(7, 0),
            include_bytes!("../tests/fixtures/rules.json"),
        )
        .unwrap();
        j.check_horizon(MAX_TICKS, false).unwrap();
        assert!(j.check_horizon(MAX_TICKS + 1, false).is_err());
        assert!(j.check_horizon(MAX_RUNS as u64 + 1, true).is_err());
        j.check_horizon(MAX_RUNS as u64, true).unwrap();
        j.record(Command::default()).unwrap();
        assert!(j.check_horizon(MAX_TICKS, false).is_err());
        assert!(j.check_horizon(u64::MAX, true).is_err());
        assert!(j.check_horizon(MAX_RUNS as u64, true).is_err());
        j.check_horizon(MAX_TICKS - 1, false).unwrap();
        let k = Journal::new(
            &World::demo(7, 1024),
            include_bytes!("../tests/fixtures/rules.json"),
        )
        .unwrap();
        k.check_horizon(MAX_BODY_STEPS / 1024, false).unwrap();
        assert!(k.check_horizon(MAX_BODY_STEPS / 1024 + 1, false).is_err());
    }
    #[test]
    fn replay_preflight_counts_physical_nearby_and_map_spawns_once() {
        let world = World::demo(7, 1024);
        let mut p: serde_json::Value =
            serde_json::from_slice(include_bytes!("../tests/fixtures/rules.json")).unwrap();
        p["items"][0]["place"]["page"] = 8.into();
        p["shortcuts"][0] = serde_json::Value::Null;
        let old_limit = MAX_BODY_STEPS / 1024;
        let no_physics = Journal::new(&world, &serde_json::to_vec(&p).unwrap()).unwrap();
        no_physics.check_horizon(old_limit, false).unwrap();
        p["catalog"][0]["ground"] = serde_json::json!({"half":[0.18,0.18,0.18],"center":[0,0.18,0],"height":0.18,"pivot":[0,0,0]});
        for count in [1, 2] {
            if count == 2 {
                p["spawns"] = serde_json::json!([{"kind":42,"quality":47,"fill_percent":62,"yaw":0.0,"position":[0.,0.82,-2.]}]);
            }
            let rules = serde_json::to_vec(&p).unwrap();
            let mut j = Journal::new(&world, &rules).unwrap();
            let limit = MAX_BODY_STEPS / (1024 + count);
            j.check_horizon(limit, false).unwrap();
            assert!(j.check_horizon(limit + 1, false).is_err());
            assert!(j.check_horizon(old_limit, false).is_err());
            j.ticks = limit + 1;
            j.runs.push(Run {
                command: Command::default(),
                count: j.ticks as u32,
            });
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("over");
            let mut writer = Writer::default();
            j.submit(path.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            // The bad horizon must reject even before the region file is opened.
            let err = Journal::restore_with_regions(
                &path,
                &rules,
                &Simulator::new(1).unwrap(),
                Some(&temp.path().join("missing")),
            )
            .err()
            .unwrap();
            assert!(
                err.to_string().contains("replay ticks or body work"),
                "{err}"
            );
        }
    }

    fn level_view_rules() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
            "gestures":[{"id":"stay","hold":{"stance":"stand","level_view":true}}],
            "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":11,
                "action":{"consume":{"ticks":60,"effect":{"food":55}}},
                "ground":{"half":[0.36,0.36,0.36],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.36}}],
            "loot_seed":7,"shortcuts":[1,null,null,null,null,null,null,null],
            "items":[{"kind":13,"id":1,"place":{"page":2,"cell":[0,0]}}],
            "spawns":[{"kind":13,"position":[0.,0.,-2.],"yaw":0.,"quality":47,"fill_percent":62}]
        })).unwrap()
    }

    fn level_pick() -> Command {
        Command {
            pitch: -3100,
            ground: Some(native_engine::ground::GroundRequest {
                revision: 1,
                id: 2,
                action: native_engine::ground::GroundAction::Pick,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn roster_pauses_are_rejected_before_extending_a_single_seat_journal() {
        let sim = Simulator::new(1).unwrap();
        let rules = level_view_rules();
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("v1");
        std::fs::write(&old, include_bytes!("../tests/fixtures/level-before.json")).unwrap();
        let mut bad = Vec::new();
        for resumed in [false, true] {
            for cancel in [false, true] {
                let (mut journal, mut live) = if resumed {
                    Journal::restore(&old, &rules, &sim).unwrap()
                } else {
                    let mut world = World::demo(42, 0);
                    world.obstacles.clear();
                    let live = Session::new(world, &Scenario::load(&rules).unwrap()).unwrap();
                    (Journal::new(live.world(), &rules).unwrap(), live)
                };
                let cmd = Command::default();
                let t = live.world().tick + 1;
                journal.record(cmd).unwrap();
                live.step(&sim, t, cmd, &Scene::default()).unwrap();
                let previous = journal.digest().unwrap();
                let pause = Command::pause_input(cancel);
                assert!(pause.valid_explicit());
                let accepted = journal.record(pause).is_ok();
                if !accepted {
                    assert_eq!(journal.digest().unwrap(), previous);
                    assert!(live.step(&sim, t + 1, pause, &Scene::default()).is_err());
                    assert_eq!(live.world().tick, t);
                    journal.record(cmd).unwrap();
                    live.step(&sim, t + 1, cmd, &Scene::default()).unwrap();
                }
                let path = dir.path().join(format!("{resumed}-{cancel}"));
                let mut writer = Writer::default();
                journal.submit(path.clone(), &mut writer).unwrap();
                writer.finish().unwrap();
                let result = Journal::restore(&path, &rules, &sim);
                if accepted {
                    bad.push((resumed, cancel, result.is_ok()));
                } else {
                    let (restored, game) = result.unwrap();
                    assert_eq!(restored.ticks, t + 1);
                    assert_eq!(game.snapshot(), live.snapshot());
                    assert!(restored.runs.last().unwrap().count >= 2);
                }
            }
        }
        assert!(
            bad.is_empty(),
            "standalone journal admitted a roster command {bad:?}"
        );
    }

    #[test]
    fn level_view_limits_pick_but_old_journal_keeps_its_original_result() {
        let rules = level_view_rules();
        let mut world = World::demo(42, 0);
        world.obstacles.clear();
        let sim = Simulator::new(1).unwrap();
        let scene = Scene::default();
        let mut game = Session::new(world, &Scenario::load(&rules).unwrap()).unwrap();
        let mut journal = Journal::new(game.world(), &rules).unwrap();
        for tick in 1..=180 {
            let cmd = Command {
                gesture: (tick == 160).then_some(native_engine::gestures::Command::Select(0)),
                ..Default::default()
            };
            game.step(&sim, tick, cmd, &scene).unwrap();
            journal.record(cmd).unwrap();
        }
        let before = game.snapshot();
        assert_eq!(before.gesture, Some(0));
        assert_eq!(before.revision, level_pick().ground.unwrap().revision);
        let tmp = tempfile::tempdir().unwrap();
        let write = |j: Journal, name: &str| {
            let path = tmp.path().join(name);
            let mut writer = Writer::default();
            j.submit(path.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            Journal::restore(&path, &rules, &sim)
        };
        // Byte-for-byte outputs of the schema 1 writer on 57e5ec6d.
        let old = |bytes: &[u8], name: &str| {
            let path = tmp.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            Journal::restore(&path, &rules, &sim).unwrap()
        };
        let (mut prefix, mut horizontal) = old(
            include_bytes!("../tests/fixtures/level-before.json"),
            "before",
        );
        let (historical, imported) = old(
            include_bytes!("../tests/fixtures/level-picked.json"),
            "after",
        );
        assert_eq!(before, horizontal.snapshot());
        let item = imported.actor().state.item(2).unwrap();
        assert_eq!((item.kind, item.quality, item.fill_percent), (13, 47, 62));
        assert!(imported.actor().state.ground_item(2).is_none());
        assert_eq!(
            imported.snapshot().ground.unwrap().last_request,
            Some((181, 2, true))
        );
        assert_eq!(historical.legacy_ticks, Some(181));
        let (_, again) = write(historical, "upgraded").unwrap();
        assert_eq!(again.snapshot(), imported.snapshot());

        let mut clamped = level_pick();
        clamped.pitch = 0;
        assert!(
            horizontal
                .step(&sim, 181, clamped, &scene)
                .unwrap()
                .pickup
                .is_none()
        );
        assert!(
            game.step(&sim, 181, level_pick(), &scene)
                .unwrap()
                .pickup
                .is_none()
        );
        assert_eq!(game.snapshot(), horizontal.snapshot());
        assert_eq!(
            game.snapshot().ground.unwrap().last_request,
            Some((181, 2, false))
        );
        // A new journal and the same live command appended to imported history
        // both use the current rule. Verify it after another full disk cycle.
        journal.record(level_pick()).unwrap();
        prefix.record(level_pick()).unwrap();
        for (j, name, count) in [(journal, "new", None), (prefix, "extended", Some(180))] {
            let (mut j, restored) = write(j, name).unwrap();
            assert_eq!(j.legacy_ticks, count);
            assert_eq!(restored.snapshot(), game.snapshot());
            assert_eq!(game.actor().state, restored.actor().state);
            j.legacy_ticks = Some(j.ticks + 1);
            assert!(write(j, &format!("{name}-bad")).is_err());
        }
        // Cancelling the gesture cannot remove the restriction retroactively.
        let mut cancel = level_pick();
        cancel.gesture = Some(native_engine::gestures::Command::Cancel);
        assert!(
            game.step(&sim, 182, cancel, &scene)
                .unwrap()
                .pickup
                .is_none()
        );
        assert!(
            game.step(&sim, 183, level_pick(), &scene)
                .unwrap()
                .pickup
                .is_some()
        );
    }

    #[test]
    fn an_empty_slot_does_not_imply_a_holster_request_in_a_continued_journal() {
        let sim = Simulator::new(1).unwrap();
        let source = include_bytes!("../tests/fixtures/rules.json");
        let mut world = World::demo(42, 0);
        world.obstacles.clear();
        let mut j = Journal::new(&world, source).unwrap();
        j.schema = 3;
        let empty = Command {
            slot: Some(3),
            ..Command::default()
        };
        for tick in 1..=20 {
            j.record(match tick {
                1 => Command {
                    slot: Some(2),
                    ..Command::default()
                },
                20 => empty,
                _ => Command::default(),
            })
            .unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let reopen = |journal: Journal, name: &str| {
            let path = dir.path().join(name);
            let mut writer = Writer::default();
            journal.submit(path.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            Journal::restore(&path, source, &sim).unwrap()
        };
        let (mut j, mut game) = reopen(j, "old");
        assert_eq!(j.order_ticks, Some(20));
        assert_eq!(game.actor().selected(), Some(1));
        assert_eq!(game.actor().held(), Some(1));
        let chunks = j.runs.len();
        j.record(empty).unwrap();
        assert_eq!(j.runs.len(), chunks);
        game.step(&sim, 21, empty, &Scene::default()).unwrap();
        assert_eq!(game.actor().selected(), Some(1));
        let holster = Command {
            control: Some((0, native_engine::inventory::actor::Control::Holster(1))),
            ..Command::default()
        };
        j.record(holster).unwrap();
        game.step(&sim, 22, holster, &Scene::default()).unwrap();
        assert_eq!(game.actor().selected(), None);
        assert_eq!(game.actor().held(), Some(1));
        let (j, resumed) = reopen(j, "extended");
        assert_eq!(j.order_ticks, Some(20));
        assert_eq!(game.snapshot(), resumed.snapshot());
        assert_eq!(resumed.actor().selected(), None);
    }

    #[test]
    fn named_hand_actions_are_valid_only_after_the_original_journal_prefix() {
        use native_engine::inventory::actor::Control::{Activate, CancelDraw, Draw, Holster};
        let sim = Simulator::new(1).unwrap();
        let source = include_bytes!("../tests/fixtures/rules.json");
        let mut world = World::demo(42, 0);
        world.obstacles.clear();
        let dir = tempfile::tempdir().unwrap();
        let read_back = |journal: Journal, file: String| {
            let path = dir.path().join(file);
            let mut writer = Writer::default();
            journal.submit(path.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            Journal::restore(&path, source, &sim)
        };
        let request = |action| Command {
            control: Some((0, action)),
            ..Default::default()
        };
        for schema in 1..=3 {
            let make = || {
                let mut initial = Journal::new(&world, source).unwrap();
                initial.schema = schema;
                initial
            };
            for control in [Draw(1), CancelDraw(1), Holster(1)] {
                let mut j = make();
                j.record(request(control)).unwrap();
                let Err(error) = read_back(j, format!("bad-{schema}-{control:?}")) else {
                    panic!("new action in pre-v4 prefix");
                };
                assert!(
                    error.to_string().contains("invalid replay at tick 1"),
                    "{error}"
                );
            }
            let mut j = make();
            j.record(Command {
                store_only: true,
                inventory: Some(native_engine::inventory::actor::Edit {
                    revision: 0,
                    action: native_engine::inventory::Action::Move(
                        1,
                        native_engine::inventory::Place {
                            page: 1,
                            cell: [0, 0],
                            turn: 0,
                        },
                    ),
                }),
                ..Default::default()
            })
            .unwrap();
            let Err(error) = read_back(j, format!("bad-store-{schema}")) else {
                panic!("new storage request in pre-v4 prefix");
            };
            assert!(
                error.to_string().contains("invalid replay at tick 1"),
                "{error}"
            );

            let mut initial = make();
            initial.record(request(Activate(1))).unwrap();
            let (mut current, game) = read_back(initial, format!("old-{schema}")).unwrap();
            assert_eq!(game.actor().equipped_target(), Some(1));
            assert_eq!(game.actor().holster_target(), None);
            for wrong in [Draw(0), CancelDraw(0), Holster(0)] {
                assert!(current.record(request(wrong)).is_err());
                assert_eq!((current.ticks, current.runs.len()), (1, 1));
            }
            current.record(request(CancelDraw(1))).unwrap();
            let (mut current, game) = read_back(current, format!("cancel-{schema}")).unwrap();
            assert_eq!(current.order_ticks, Some(1));
            assert_eq!(
                (game.actor().selected(), game.actor().held()),
                (None, Some(1))
            );
            for _ in 3..=14 {
                current.record(Command::default()).unwrap();
            }
            current.record(request(Draw(1))).unwrap();
            for _ in 16..=31 {
                current.record(Command::default()).unwrap();
            }
            // The very same explicit Equip request cannot toggle the item off.
            current.record(request(Draw(1))).unwrap();
            let (current, game) = read_back(current, format!("new-{schema}")).unwrap();
            assert_eq!((current.ticks, current.order_ticks), (32, Some(1)));
            assert_eq!(game.actor().holster_target(), Some(1));
        }
    }

    #[test]
    fn pitch_and_camera_cutoffs_are_independent_inside_a_repeated_run() {
        let sim = Simulator::new(1).unwrap();
        let rules = level_view_rules();
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("v1");
        std::fs::write(&old, include_bytes!("../tests/fixtures/level-before.json")).unwrap();
        let (mut j, mut live) = Journal::restore(&old, &rules, &sim).unwrap();
        assert_eq!((j.legacy_ticks, j.eyes_ticks), (Some(180), Some(180)));
        let write = |j: Journal, name: &str| {
            let path = d.path().join(name);
            let mut writer = Writer::default();
            j.submit(path.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            Journal::restore(&path, &rules, &sim)
        };
        // Schema 2 may itself contain a schema 1 prefix. Extend its last
        // repeated neutral command through both relative boundaries.
        j.schema = 2;
        j.eyes_ticks = None;
        j.order_ticks = None;
        j.release_ticks = None;
        let cmd = j.runs.last().unwrap().command;
        let count = j.runs.len();
        j.record(cmd).unwrap();
        live.replay_journal_v2(&sim, 181, cmd, &Scene::default())
            .unwrap();
        let (mut j, restored) = write(j, "v2").unwrap();
        assert_eq!((j.legacy_ticks, j.eyes_ticks), (Some(180), Some(181)));
        assert_eq!(j.order_ticks, Some(181));
        assert_eq!(live.snapshot(), restored.snapshot());
        j.schema = 3;
        j.order_ticks = None;
        j.release_ticks = None;
        j.record(cmd).unwrap();
        live.replay_journal_v3(&sim, 182, cmd, &Scene::default())
            .unwrap();
        let (mut j, restored) = write(j, "source-v3").unwrap();
        assert_eq!(j.order_ticks, Some(182));
        assert_eq!(live.snapshot(), restored.snapshot());
        j.schema = 4;
        j.release_ticks = None;
        j.record(cmd).unwrap();
        live.replay_journal_v4(&sim, 183, cmd, &Scene::default())
            .unwrap();
        let (mut j, restored) = write(j, "source-v4").unwrap();
        assert_eq!(live.snapshot(), restored.snapshot());
        assert_eq!(j.release_ticks, Some(183));
        j.record(cmd).unwrap();
        live.step(&sim, 184, cmd, &Scene::default()).unwrap();
        let (j, restored) = write(j, "v5").unwrap();
        assert_eq!(j.release_ticks, Some(183));
        assert_eq!(j.order_ticks, Some(182));
        assert_eq!(j.runs.len(), count);
        assert_eq!((j.legacy_ticks, j.eyes_ticks), (Some(180), Some(181)));
        assert_eq!(live.snapshot(), restored.snapshot());
        for (i, (schema, legacy, eyes)) in [
            (3, Some(183), Some(181)),
            (3, Some(180), None),
            (3, None, Some(185)),
            (2, Some(180), Some(181)),
            (1, None, Some(181)),
        ]
        .into_iter()
        .enumerate()
        {
            let (mut bad, _) = Journal::restore(&d.path().join("v5"), &rules, &sim).unwrap();
            bad.schema = schema;
            bad.release_ticks = None;
            bad.order_ticks = None;
            bad.legacy_ticks = legacy;
            bad.eyes_ticks = eyes;
            assert!(write(bad, &format!("bad-{i}")).is_err());
        }
        for (i, (schema, order)) in [(4, None), (4, Some(180)), (4, Some(185)), (3, Some(182))]
            .into_iter()
            .enumerate()
        {
            let (mut bad, _) = Journal::restore(&d.path().join("v5"), &rules, &sim).unwrap();
            bad.schema = schema;
            bad.release_ticks = None;
            bad.order_ticks = order;
            assert!(write(bad, &format!("bad-order-{i}")).is_err());
        }
        for (i, (schema, cutoff)) in [(5, None), (5, Some(181)), (5, Some(185)), (4, Some(183))]
            .into_iter()
            .enumerate()
        {
            let (mut bad, _) = Journal::restore(&d.path().join("v5"), &rules, &sim).unwrap();
            bad.schema = schema;
            bad.release_ticks = cutoff;
            assert!(write(bad, &format!("bad-release-{i}")).is_err());
        }
    }

    #[test]
    fn gesture_hold_survives_checkpoint_and_releases_on_the_same_tick() {
        use native_engine::gestures::{Change, Command as Gesture};
        let mut data: serde_json::Value =
            serde_json::from_slice(include_bytes!("../tests/fixtures/rules.json")).unwrap();
        data["gestures"] = serde_json::json!([{"id":"hold","hold":{}}]);
        let bytes = serde_json::to_vec(&data).unwrap();
        let scenario = Scenario::load(&bytes).unwrap();
        let a = Simulator::new(1).unwrap();
        let b = Simulator::new(8).unwrap();
        let mut source = Session::new(World::demo(3, 70), &scenario).unwrap();
        let mut journal = Journal::new(source.world(), &bytes).unwrap();
        let scene = Scene::default();
        for tick in 1..=12 {
            let cmd = Command {
                gesture: (tick == 6).then_some(Gesture::Select(0)),
                ..Default::default()
            };
            journal.record(cmd).unwrap();
            source.step(&a, tick, cmd, &scene).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hold.session");
        let mut writer = Writer::default();
        journal.submit(path.clone(), &mut writer).unwrap();
        writer.finish().unwrap();
        let (_, mut restored) = Journal::restore(&path, &bytes, &b).unwrap();
        assert_eq!(restored.snapshot().gesture, Some(0));
        assert_eq!(source.snapshot(), restored.snapshot());
        let release = Command {
            gesture: Some(Gesture::Cancel),
            ..Default::default()
        };
        for (sim, session) in [(&a, &mut source), (&b, &mut restored)] {
            let events = session.step(sim, 13, release, &scene).unwrap();
            assert_eq!(events.gesture, Some(Change::Stop));
            assert_eq!(session.snapshot().gesture, None);
        }
        assert_eq!(source.world().checksum(), restored.world().checksum());
    }

    #[test]
    fn resume_in_progress_consumption_once_after_change_of_workers() {
        let src=br#"{"schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":30,"action":{"consume":{"ticks":322,"effect":{"food":55}}}}],
        "items":[{"kind":13,"id":1,"place":{"page":2,"cell":[0,0]}}],"shortcuts":[1,null,null,null,null,null,null,null]}"#;
        let scenario = Scenario::load(src).unwrap();
        let a = Simulator::new(1).unwrap();
        let b = Simulator::new(4).unwrap();
        let mut original = Session::new(World::demo(42, 128), &scenario).unwrap();
        let mut journal = Journal::new(original.world(), src).unwrap();
        for tick in 1..=97 {
            let cmd = Command {
                primary: (60..68).contains(&tick),
                slot: (tick == 1).then_some(2),
                ..Command::default()
            };
            journal.record(cmd).unwrap();
            original.step(&a, tick, cmd, &Scene::default()).unwrap();
        }
        assert_eq!(original.snapshot().using, Some(1));
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("checkpoint");
        let mut w = Writer::default();
        journal.submit(path.clone(), &mut w).unwrap();
        w.finish().unwrap();
        assert!(Journal::restore(&path, b"wrong rules", &b).is_err());
        let (_, mut resumed) = Journal::restore(&path, src, &b).unwrap();
        assert_eq!(original.snapshot(), resumed.snapshot());
        let checkpoint = folder.path().join("v3");
        crate::session_save::submit(
            &mut w,
            checkpoint.clone(),
            &original,
            Sha256::digest(src).into(),
            None,
        )
        .unwrap();
        w.finish().unwrap();
        let (mut current, _) =
            crate::session_save::open(Some(&checkpoint), true, src, &b, None).unwrap();
        assert_eq!(original.snapshot(), current.snapshot());
        for tick in 98..=452 {
            current
                .step(&b, tick, Command::default(), &Scene::default())
                .unwrap();
            original
                .step(&a, tick, Command::default(), &Scene::default())
                .unwrap();
            resumed
                .step(&b, tick, Command::default(), &Scene::default())
                .unwrap();
            assert_eq!(original.snapshot(), resumed.snapshot());
            assert_eq!(original.actor().state, resumed.actor().state);
            assert_eq!(original.snapshot(), current.snapshot());
            assert_eq!(original.actor().state, current.actor().state);
        }
        assert!(resumed.actor().state.items().is_empty());
        assert_eq!(original.world().checksum(), resumed.world().checksum());
        let mut damaged: Archive = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        damaged.journal.runs[0].count = u32::MAX;
        damaged.sha256 = damaged.journal.digest().unwrap();
        save_json(
            &mut crate::outputs::Slot::existing(&path).unwrap(),
            &path,
            &damaged,
        )
        .unwrap();
        assert!(Journal::restore(&path, src, &b).is_err());
    }
    #[test]
    fn replay_accepts_control_commands_without_replaying_ui() {
        use native_engine::inventory::actor::Control;
        let src = include_bytes!("../tests/fixtures/rules.json");
        let sim = Simulator::new(1).unwrap();
        let mut game = Session::new(World::demo(42, 1), &Scenario::load(src).unwrap()).unwrap();
        let mut journal = Journal::new(game.world(), src).unwrap();
        let id = game.actor().quick().iter().nth(2).unwrap().unwrap();
        for tick in 1..=90 {
            let command = Command {
                control: match tick {
                    1 => Some((
                        0,
                        Control::Bind {
                            index: 7,
                            item: Some(id),
                        },
                    )),
                    2 => Some((0, Control::Activate(id))),
                    3 => Some((1, Control::Stow)), // stale request has no effect
                    _ => None,
                },
                ..Default::default()
            };
            journal.record(command).unwrap();
            game.step(&sim, tick, command, &Scene::default()).unwrap();
        }
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("controls");
        let mut writer = Writer::default();
        journal.submit(path.clone(), &mut writer).unwrap();
        writer.finish().unwrap();
        let (_, restored) = Journal::restore(&path, src, &Simulator::new(4).unwrap()).unwrap();
        assert_eq!(restored.actor().quick().iter().nth(9), Some(Some(id)));
        assert_eq!(restored.actor().selected(), Some(id));
        assert_eq!(restored.snapshot().held, Some(id));
        assert_eq!(game.snapshot(), restored.snapshot());
    }

    #[test]
    fn replay_keeps_moved_cells_and_removed_shortcuts() {
        use native_engine::inventory::{Action, Place, actor::Edit};
        let src = include_bytes!("../tests/fixtures/rules.json");
        let scenario = Scenario::load(src).unwrap();
        let sim = Simulator::new(1).unwrap();
        let mut game = Session::new(World::demo(42, 1), &scenario).unwrap();
        let mut journal = Journal::new(game.world(), src).unwrap();
        let id = game.actor().quick().iter().nth(2).unwrap().unwrap();
        let to = Place {
            page: 2,
            cell: [2, 1],
            turn: 0,
        };
        let cmd = Command {
            inventory: Some(Edit {
                revision: 0,
                action: Action::Move(id, to),
            }),
            slot: Some(2),
            ..Command::default()
        };
        journal.record(cmd).unwrap();
        game.step(&sim, 1, cmd, &Scene::default()).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("moved");
        let mut writer = Writer::default();
        journal.submit(path.clone(), &mut writer).unwrap();
        writer.finish().unwrap();
        let (_, restored) = Journal::restore(&path, src, &Simulator::new(4).unwrap()).unwrap();
        assert_eq!(game.actor().state, restored.actor().state);
        assert_eq!(restored.actor().state.item(id).unwrap().place, Some(to));
        assert_eq!(restored.actor().quick().iter().nth(2), Some(None));
        assert_eq!(restored.actor().selected(), None);
        assert_eq!(game.snapshot(), restored.snapshot());
    }
}
