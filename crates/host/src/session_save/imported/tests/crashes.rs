//! Stop a dedicated copy of this test binary in the actual writer.
//! This exercises process termination, not power loss or disk firmware.
use super::*;
use crate::{
    save::interrupt,
    session_save::{self, group},
};
use native_engine::{
    inventory::use_action::Outcome,
    simulation::{PlayerId, Snapshot},
};
use std::{
    fs,
    process::{Child, Command as Process},
    time::{Duration, Instant},
};

const CHILD_POINT: &str = "NATIVE_TEST_SAVE_INTERRUPTION";
const OLD: u64 = 29;
const NEXT: u64 = 35;
const END: u64 = 211;

fn input(t: u64) -> Command {
    Command {
        slot: matches!(t, 1 | 200).then_some(3),
        primary: t == 30,
        ..Default::default()
    }
}

fn writer(path: &Path) -> Writer {
    let mut plan = Plan::default();
    plan.check(Some(path), path.exists().then_some(path), &[])
        .unwrap();
    Writer::from_plan(plan)
}

fn single(schema: u8, path: &Path, sim: &Simulator) -> Session {
    if schema == 3 {
        return session_save::open(
            path.exists().then_some(path),
            path.exists(),
            &profile(),
            sim,
            None,
        )
        .unwrap()
        .0;
    }
    assert_eq!(schema, 4);
    if !path.exists() {
        return setup();
    }
    let (seat, view) = binding().open(path).unwrap();
    assert_eq!(view, controls());
    CompletedSeat::offline(
        &seat.world,
        &seat.player,
        &seat.life,
        &seat.gestures,
        &seat.actor,
        seat.ground.as_ref(),
    )
    .unwrap()
    .freeze()
    .restore(&Scenario::load(&profile()).unwrap())
    .unwrap()
}

// This profile starts on input frame 7, consumes the contents immediately,
// and applies its salty-water effect on frame 36 (tick 173).
fn check_effect(snapshot: Snapshot, tick: u64, id: u32) {
    assert_eq!(snapshot.tick, tick);
    assert_eq!(snapshot.using, (34..173).contains(&tick).then_some(id));
    assert_eq!(snapshot.vitals.immunity, if tick < 173 { 100 } else { 74 });
}

fn run_to(schema: u8, path: &Path, end: u64) {
    let sim = Simulator::new(1).unwrap();
    if schema == 5 {
        let binding = group::Binding::new(&profile()).unwrap();
        let seats = [500, 101].map(|i| PlayerId::new(i).unwrap());
        let mut game = if path.exists() {
            binding.open(path).unwrap()
        } else {
            binding.start(&seats, 2).unwrap()
        };
        for t in (game.tick() + 1)..=end {
            game.step(&sim, t, &[input(t); 2]).unwrap();
            check_effect(game.snapshot(0).unwrap(), t, 2);
            check_effect(game.snapshot(1).unwrap(), t, 4);
        }
        let mut w = writer(path);
        binding.submit(&mut w, path.to_owned(), &game).unwrap();
        w.finish().unwrap();
        return;
    }
    let mut game = single(schema, path, &sim);
    for t in (game.world().tick + 1)..=end {
        let event = game.step(&sim, t, input(t), &Scene::default()).unwrap();
        assert_eq!(event.started, t == 34);
        assert_eq!(matches!(event.outcome, Outcome::Finished), t == 173);
        check_effect(game.snapshot(), t, 2);
    }
    if schema == 4 {
        checkpoint(path, &game, controls()).unwrap();
    } else {
        let mut w = writer(path);
        session_save::submit(
            &mut w,
            path.to_owned(),
            &game,
            Sha256::digest(profile()).into(),
            None,
        )
        .unwrap();
        w.finish().unwrap();
    }
}

// Bound the child lifetime even on a failed assertion or a slow machine.
struct WriterProcess(Child);
impl Drop for WriterProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn interrupt_at(dir: &Path, schema: u8, point: &str, old: Option<&[u8]>, next: &[u8]) {
    let module = module_path!().split_once("::").unwrap().1;
    let mut writer = WriterProcess(
        Process::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &format!("{module}::interrupted_writers_publish_one_complete_version"),
                "--test-threads=1",
                "--nocapture",
            ])
            .env(CHILD_POINT, format!("{schema}-{point}"))
            .current_dir(dir)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    while !dir.join("writer.ready").is_file() {
        assert!(
            writer.0.try_wait().unwrap().is_none(),
            "writer exited before {point}"
        );
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "writer did not reach {point}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let slot = dir.join("slot");
    if point == "published" {
        assert_eq!(fs::read(&slot).unwrap(), next);
    } else {
        if let Some(previous) = old {
            assert_eq!(fs::read(&slot).unwrap(), previous);
        } else {
            assert!(!slot.try_exists().unwrap());
        }
        // Check the sibling on disk while the writer is still paused.
        let staged = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                !matches!(
                    p.file_name().unwrap().to_str(),
                    Some("slot" | "slot.native-write-lock" | "writer.ready" | "writer.case")
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(staged.len(), 1);
        let expected = if point == "partial" {
            &next[..interrupt::PREFIX]
        } else {
            next
        };
        assert_eq!(fs::read(&staged[0]).unwrap(), expected);
    }
    if point == "locked" {
        // A second process really would contend for the same slot here.
        #[cfg(windows)]
        {
            let guard = dir.join("slot.native-write-lock");
            assert!(guard.try_exists().unwrap());
            assert!(fs::File::open(guard).is_err());
        }
        #[cfg(not(windows))]
        {
            let guard = fs::File::open(&slot).unwrap();
            assert_eq!(
                fs2::FileExt::try_lock_exclusive(&guard).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        }
    }
    assert!(writer.0.try_wait().unwrap().is_none());
    writer.0.kill().unwrap();
    assert!(!writer.0.wait().unwrap().success());
}

#[test]
fn interrupted_writers_publish_one_complete_version() {
    if let Ok(case) = std::env::var(CHILD_POINT) {
        let (schema, point) = case.split_once('-').unwrap();
        let dir = std::env::current_dir().unwrap();
        assert_eq!(fs::read_to_string(dir.join("writer.case")).unwrap(), case);
        interrupt::arm(point);
        run_to(schema.parse().unwrap(), &dir.join("slot"), NEXT);
        panic!("writer finished without stopping at {point}");
    }
    for schema in 3..=5 {
        let control = tempfile::tempdir().unwrap();
        let [old, next, end] = [OLD, NEXT, END].map(|tick| {
            let path = control.path().join(tick.to_string());
            run_to(schema, &path, tick);
            let bytes = fs::read(&path).unwrap();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let state = &json["session"]["state"];
            let game = if schema == 5 { &state["game"] } else { state };
            assert_eq!(game["world"]["tick"], tick);
            let check_drink = |kit: &serde_json::Value| {
                if tick == NEXT {
                    assert!(kit["using"].is_object());
                } else {
                    assert_eq!(kit.get("using"), Some(&serde_json::Value::Null));
                }
                let mut personal = kit["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|item| item["place"]["page"] == 2);
                let flask = personal.next().unwrap();
                assert!(personal.next().is_none());
                assert_eq!(flask["kind"], 337);
                // Drink commits the water at start (tick 34). The effect
                // finishes after our published checkpoint, exactly once.
                assert_eq!(flask["water"], if tick == OLD { 2 } else { 0 });
            };
            check_drink(&game["kit"]);
            if schema == 5 {
                check_drink(&state["guests"][0]["kit"]);
            }
            bytes
        });
        for previous in [false, true] {
            for point in ["partial", "synced", "locked", "published"] {
                if !previous && point == "locked" {
                    continue;
                }
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("slot");
                if previous {
                    fs::write(&path, &old).unwrap();
                }
                fs::write(dir.path().join("writer.case"), format!("{schema}-{point}")).unwrap();
                interrupt_at(
                    dir.path(),
                    schema,
                    point,
                    previous.then_some(old.as_slice()),
                    &next,
                );
                if point == "published" {
                    assert_eq!(fs::read(&path).unwrap(), next);
                } else if previous {
                    assert_eq!(fs::read(&path).unwrap(), old);
                } else {
                    assert!(!path.try_exists().unwrap());
                }
                // The normal open must ignore abandoned temporary files and
                // the next publication must be able to acquire the slot.
                run_to(schema, &path, END);
                assert_eq!(fs::read(&path).unwrap(), end);
                println!("resume v{schema} previous={previous} stopped={point} through={END}");
            }
        }
    }
}
