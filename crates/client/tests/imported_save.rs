//! Opt-in windowed check of a completed imported session. Never use a player save.
#[path = "imported_save/checks.rs"]
mod checks;
#[path = "imported_save/extension.rs"]
mod extension;

use native_host::save::read_bounded;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::File,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const HALF: u64 = 12;
const SAVE_LIMIT: u64 = 64 << 20; // host save::MAX_SAVE
const LOG_LIMIT: u64 = 4 << 20;

fn input(name: &str) -> PathBuf {
    let path = env::var_os(name)
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| panic!("set {name} for the imported save test"));
    PathBuf::from(path)
        .canonicalize()
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn digest(path: &Path) -> sha2::digest::Output<Sha256> {
    let mut sha = Sha256::new();
    let mut file = File::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
    assert!(file.metadata().unwrap().is_file());
    assert!(std::io::copy(&mut file, &mut sha).unwrap() > 0);
    sha.finalize()
}

struct Inputs {
    scene: PathBuf,
    content: Value,
    pinned: [(&'static str, PathBuf, String); 3],
}

impl Inputs {
    fn new(root: &Path, scene: &Path, profile: &str) -> Self {
        Self::for_inventory(root, scene, root.join(profile).join("inventory.json"))
    }
    fn for_inventory(root: &Path, scene: &Path, inventory: PathBuf) -> Self {
        let preview = root.join("player/preview.json");
        let theme = root.join("ui/player.json");
        let inventory_hash = digest(&inventory);
        let content = json!({
            "scene": digest(scene)[..],
            "inventory": inventory_hash[..],
            "rules": digest(&inventory.with_file_name("rules.json"))[..],
        });
        Self {
            scene: scene.to_owned(),
            content,
            pinned: [
                (
                    "character-preview",
                    preview.clone(),
                    format!("{:x}", digest(&preview)),
                ),
                (
                    "gesture-theme",
                    theme.clone(),
                    format!("{:x}", digest(&theme)),
                ),
                (
                    "inventory-profile",
                    inventory,
                    format!("{inventory_hash:x}"),
                ),
            ],
        }
    }

    fn binding(&self) -> native_host::session_save::imported::Binding {
        // Use the identities pinned before either process starts.
        let identity =
            |field: &str| serde_json::from_value::<[u8; 32]>(self.content[field].clone()).unwrap();
        let inventory = &self
            .pinned
            .iter()
            .find(|(flag, _, _)| *flag == "inventory-profile")
            .unwrap()
            .1;
        let rules = read_bounded(
            &inventory.with_file_name("rules.json"),
            native_engine::inventory::actor::MAX_RULES_BYTES as u64,
        )
        .unwrap();
        assert_eq!(<[u8; 32]>::from(Sha256::digest(&rules)), identity("rules"));
        native_host::session_save::imported::Binding::new(
            identity("scene"),
            identity("inventory"),
            rules,
        )
    }

    fn base(&self, slot: &Path, camera: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_native-client"));
        command
            .args(["--character-live", "--player-view", camera, "--scene"])
            .arg(&self.scene)
            .arg("--save")
            .arg(slot);
        for (flag, path, sha) in &self.pinned {
            command
                .arg(format!("--{flag}"))
                .arg(path)
                .arg(format!("--{flag}-sha256"))
                .arg(sha);
        }
        command
    }
    fn command(&self, slot: &Path, camera: &str, frames: u64, resume: bool) -> Command {
        let mut command = self.base(slot, camera);
        command
            .args([
                "--validation",
                "--player-smoke",
                "--loot-seed",
                "42",
                "--workers",
                "1",
                "--frames",
            ])
            .arg(frames.to_string());
        if resume {
            command.arg("--load").arg(slot);
        } else {
            command.args(["--smoke-hotkey", "3"]);
        }
        command
    }
}

// File-backed output prevents a full validation pipe blocking a child. Bound the
// entire client, including shutdown, and reap only the process started here.
fn launch(dir: &Path, mut command: Command) -> (Option<i32>, Vec<u8>, Vec<u8>) {
    let stdout = dir.join("stdout.log");
    let stderr = dir.join("stderr.log");
    let mut child = command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(File::create(&stdout).unwrap())
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .expect("start native-client");
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return (
                    status.code(),
                    read_bounded(&stdout, LOG_LIMIT).unwrap(),
                    read_bounded(&stderr, LOG_LIMIT).unwrap(),
                );
            }
            Ok(None) if start.elapsed() < Duration::from_secs(90) => {
                thread::sleep(Duration::from_millis(25));
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("client timed out or wait failed: {result:?}");
            }
        }
    }
}

#[test]
#[ignore = "requires -Gpu, validation, NATIVE_INTERACTION_PROFILE and NATIVE_INTERACTION_SCENE"]
fn imported_scene_resumes_without_duplicating_items() {
    let root = input("NATIVE_INTERACTION_PROFILE");
    let scene = input("NATIVE_INTERACTION_SCENE");
    let normal = Inputs::new(&root, &scene, "normal");
    let tutorial = Inputs::new(&root, &scene, "inventory");
    assert_ne!(
        normal.content, tutorial.content,
        "need two distinct profiles"
    );

    for (profile, inputs, foreign) in [
        ("Normal", &normal, &tutorial),
        ("Tutorial", &tutorial, &normal),
    ] {
        for (saved, requested) in [("first", "right"), ("right", "first")] {
            let temp = tempfile::tempdir().unwrap();
            let dir = temp.path();
            let slot = dir.join("split.json");
            let run = |path: &Path, resume: bool, frames, tick| {
                let camera = if resume { requested } else { saved };
                let cmd = inputs.command(path, camera, frames, resume);
                let (code, out, err) = launch(dir, cmd);
                assert_eq!(
                    code,
                    Some(0),
                    "{profile}/{saved} tick {tick}: {}",
                    String::from_utf8_lossy(&err)
                );
                let report: Value =
                    serde_json::from_slice(&out).expect("one JSON report on stdout");
                let bytes = read_bounded(path, SAVE_LIMIT).expect("read temporary save");
                let file: Value = serde_json::from_slice(&bytes).expect("JSON save");
                checks::inspect(
                    file,
                    &report,
                    &inputs.content,
                    saved == "right",
                    frames,
                    tick,
                )
                .unwrap_or_else(|reason| panic!("{profile}/{saved} tick {tick}: {reason}"))
            };

            let binding = inputs.binding();
            let whole_path = dir.join("whole.json");
            let whole = run(&whole_path, false, HALF * 2, HALF * 2);
            let first = run(&slot, false, HALF, HALF);
            let before = read_bounded(&slot, SAVE_LIMIT).unwrap();
            let (code, out, err) = launch(dir, foreign.command(&slot, saved, HALF, true));
            let after = read_bounded(&slot, SAVE_LIMIT).expect("slot must survive rejection");
            checks::rejected(code, &out, &err, &before, &after).expect("wrong-profile load");
            // Request the opposite camera to prove the saved view wins on load.
            let resumed = run(&slot, true, HALF, HALF * 2);
            let items = checks::compare(&whole, &first, &resumed).expect("continuous vs split");
            for file in [&whole_path, &slot] {
                let (seat, view) = binding
                    .open(file)
                    .expect("ordinary reader must accept the final slot");
                assert_eq!(seat.world.tick, HALF * 2);
                assert_eq!(view.third_person, saved == "right");
            }
            let mut invalid: Value =
                serde_json::from_slice(&read_bounded(&slot, SAVE_LIMIT).unwrap()).unwrap();
            invalid["sha256"] = json!("0".repeat(64));
            let broken = dir.join("bad-digest.json");
            std::fs::write(&broken, serde_json::to_vec(&invalid).unwrap()).unwrap();
            let err = binding.open(&broken).err().expect("bad digest accepted");
            assert!(err.to_string().contains("checksum mismatch"), "{err}");
            println!(
                "{profile}/{saved}: 24 vs 12+12, {items} instances, requested {requested} on resume, foreign profile rejected"
            );
        }
    }
}

#[test]
fn fresh_and_resumed_commands_use_only_the_synthetic_kit_and_slot() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for path in [
        "player/preview.json",
        "ui/player.json",
        "normal/inventory.json",
        "normal/rules.json",
        "map",
    ] {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, path).unwrap();
    }
    let slot = root.join("split.json");
    let inputs = Inputs::new(root, &root.join("map"), "normal");
    for (resume, camera) in [(false, "first"), (true, "right")] {
        let cmd = inputs.command(&slot, camera, HALF, resume);
        let args: Vec<_> = cmd.get_args().collect();
        let value = |key: &str| args.windows(2).find(|a| a[0] == key).map(|a| a[1]);
        assert_eq!(value("--save"), Some(slot.as_os_str()));
        assert_eq!(value("--load"), resume.then_some(slot.as_os_str()));
        assert_eq!(value("--smoke-hotkey"), (!resume).then_some("3".as_ref()));
        assert_eq!(value("--player-view"), Some(camera.as_ref()));
        assert_eq!(value("--loot-seed"), Some("42".as_ref()));
        assert_eq!(value("--frames"), Some("12".as_ref()));
        for flag in ["--player-smoke", "--validation", "--character-live"] {
            assert!(args.contains(&flag.as_ref()));
        }
        for (flag, source) in [
            ("--inventory-profile-sha256", "normal/inventory.json"),
            ("--gesture-theme-sha256", "ui/player.json"),
            ("--character-preview-sha256", "player/preview.json"),
        ] {
            let hash = native_assets::source::sha256(source.as_bytes());
            assert_eq!(value(flag), Some(hash.as_ref()));
        }
        assert!(!slot.exists());
    }
}
