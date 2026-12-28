use std::{
    path::Path,
    process::{Command, Output},
};

fn client() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_native-client"));
    // Headless commands must work even when no Vulkan driver can be selected.
    command.env(
        "VK_DRIVER_FILES",
        "nonexistent-native-client-test-driver.json",
    );
    command.env(
        "VK_ICD_FILENAMES",
        "nonexistent-native-client-test-driver.json",
    );
    command
}

fn successful_report(output: Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "status: {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("stdout contains a JSON report")
}

fn simulate(ticks: &str, workers: &str, save: &Path) -> serde_json::Value {
    successful_report(
        client()
            .args([
                "--headless",
                "--ticks",
                ticks,
                "--workers",
                workers,
                "--save",
            ])
            .arg(save)
            .output()
            .unwrap(),
    )
}

#[test]
fn headless_reports_and_saved_world_are_identical_with_one_and_four_workers() {
    let directory = tempfile::tempdir().unwrap();
    let one_save = directory.path().join("one worker.json");
    let four_save = directory.path().join("four workers.json");
    let one = simulate("90", "1", &one_save);
    let four = simulate("90", "4", &four_save);
    assert_eq!(one["mode"], "headless");
    assert_eq!(one["ticks"], 90);
    assert_eq!(one["workers"], 1);
    assert_eq!(four["workers"], 4);
    assert_eq!(one["checksum"], four["checksum"]);
    assert_eq!(
        std::fs::read(one_save).unwrap(),
        std::fs::read(four_save).unwrap()
    );
}

#[test]
fn saved_world_can_resume_with_a_different_worker_count_without_changing_results() {
    let directory = tempfile::tempdir().unwrap();
    let checkpoint = directory.path().join("checkpoint.json");
    let resumed_save = directory.path().join("resumed.json");
    let continuous_save = directory.path().join("continuous.json");
    simulate("30", "1", &checkpoint);
    let resumed = successful_report(
        client()
            .args(["--headless", "--ticks", "45", "--workers", "4", "--load"])
            .arg(&checkpoint)
            .arg("--save")
            .arg(&resumed_save)
            .output()
            .unwrap(),
    );
    let continuous = simulate("75", "2", &continuous_save);
    assert_eq!(resumed["ticks"], 75);
    assert_eq!(resumed["checksum"], continuous["checksum"]);
    assert_eq!(
        std::fs::read(resumed_save).unwrap(),
        std::fs::read(continuous_save).unwrap()
    );
}

#[test]
fn report_file_matches_stdout_and_confirms_headless_run_did_not_present_frames() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("report.json");
    let report = successful_report(
        client()
            .args(["--headless", "--ticks", "2", "--report"])
            .arg(&path)
            .output()
            .unwrap(),
    );
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(report, saved);
    assert_eq!(report["mode"], "headless");
    assert_eq!(report["ticks"], 2);
    assert_eq!(report["presented_frames"], 0);
    assert_eq!(report["validation_enabled"], false);
    assert_eq!(report["validation_errors"], 0);
    assert!(report["gpu"].is_null());
    assert!(report["gpu_allocations"].is_null());
    assert!(report["gpu_after_shutdown"].is_null());
    assert!(report["average_fps"].is_null());
    assert!(report["p99_frame_ms"].is_null());
    assert_eq!(report["measured_frames"], 0);
    assert!(report["present_mode"].is_null());
    assert_eq!(report["width"], 0);
    assert_eq!(report["height"], 0);
    assert_eq!(report["mesh"]["static_geometry_builds"], 0);
    assert_eq!(report["mesh"]["dynamic_geometry_builds"], 0);
    assert_eq!(report["mesh"]["uploaded_vertex_bytes"], 0);
}

#[test]
fn headless_default_tick_limit_matches_explicit_smoke() {
    let default = successful_report(client().arg("--headless").output().unwrap());
    let explicit = successful_report(
        client()
            .args(["--headless", "--ticks", "120", "--workers", "2"])
            .output()
            .unwrap(),
    );
    for report in [&default, &explicit] {
        assert_eq!(report["ticks"], 120);
        assert_eq!(report["presented_frames"], 0);
        assert!(report["gpu"].is_null());
    }
    assert_eq!(default["checksum"], explicit["checksum"]);
}

#[test]
fn incompatible_modes_and_unreachable_frames_are_usage_errors() {
    let mut failures = Vec::new();
    for (args, required) in [
        ("--headless --frames 1", "--frames"),
        ("--validation --headless", "--validation"),
        ("--headless --width 1280", "--width"),
        ("--headless --height 720", "--height"),
        ("--headless --outline-quality low", "--outline-quality"),
        ("--headless --interact-key f", "--interact-key"),
        ("--headless --lean-keys Q,E", "--lean-keys"),
        ("--ticks 1", "--headless"),
        ("--ticks=120 --frames 2", "--ticks"),
        ("--frames 2 --recreate-at-frame 0", "--recreate-at-frame"),
        ("--frames 2 --recreate-at-frame 2", "--recreate-at-frame"),
        ("--recreate-at-frame 3 --frames 2", "--recreate-at-frame"),
        (
            "--frames 1 --capture a.png --capture-at-frame 1",
            "--capture-at-frame",
        ),
        (
            "--capture-at-frame 3 --capture a.png --frames 2",
            "--capture-at-frame",
        ),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let mut command = client();
        command
            .current_dir(directory.path())
            .args(args.split_whitespace());
        // Even a regression in the windowed parser must stop before the event loop.
        if !args.contains("--headless") {
            command.args(["--load", "missing.json"]);
        }
        let output = command.args(["--report", "report.json"]).output().unwrap();
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        if output.status.code() != Some(2)
            || !diagnostic.contains(required)
            || !output.stdout.is_empty()
            || directory.path().read_dir().unwrap().next().is_some()
        {
            failures.push(format!("{args}: {:?} {diagnostic}", output.status.code()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn invalid_cli_inputs_fail_before_starting_a_run() {
    for args in [
        vec!["--headless", "--ticks", "0"],
        vec!["--headless", "--gpu-memory-mib", "512"],
        vec!["--headless", "--gpu-memory-mib", "0"],
        vec!["--headless", "--workers", "0"],
        vec!["--headless", "--workers", "65"],
        vec!["--headless", "--frames", "0"],
        vec!["--headless", "--capture", "forbidden.png"],
        vec!["--headless", "--uncapped"],
        vec!["--headless", "--width", "0"],
        vec!["--headless", "--height", "8193"],
        vec!["--recreate-at-frame", "30"],
        vec!["--headless", "--frames", "90", "--recreate-at-frame", "30"],
        vec!["--frames", "90", "--recreate-at-frame", "0"],
        vec!["--unknown-native-option"],
        vec!["--headless", "--audio-bank", "missing.native-audio.bank"],
        vec![
            "--headless",
            "--audio-bank-test",
            "missing.native-audio.bank",
        ],
        vec!["--audio-surface", "Tile"],
        vec!["--audio-test-surface", "Tile"],
        vec!["--effective-surfaces", "missing.json"],
        vec![
            "--scene",
            "scene.json",
            "--audio-bank",
            "bank.bin",
            "--collision-surfaces",
            "collision.json",
            "--effective-surfaces",
            "effective.json",
        ],
        vec![
            "--scene",
            "scene.json",
            "--audio-bank",
            "bank.bin",
            "--collision-surfaces",
            "collision.json",
            "--effective-surfaces",
            "effective.json",
            "--terrain-surfaces",
            "terrain.json",
            "--audio-surface",
            "Tile",
        ],
    ] {
        let output = client().args(&args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "arguments: {args:?}");
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}

#[test]
fn invalid_original_audio_bank_fails_before_device_or_vulkan_start() {
    let directory = tempfile::tempdir().unwrap();
    let bank = directory.path().join("bad.native-audio.bank");
    std::fs::write(&bank, b"bad bank").unwrap();
    let output = client()
        .arg("--audio-bank-test")
        .arg(bank)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("Vulkan"));
}

#[test]
fn malformed_or_unsupported_worlds_fail_without_creating_output_files() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("bad world.json");
    let save = directory.path().join("must not save.json");
    let report = directory.path().join("must not report.json");
    for json in [
        "{malformed JSON",
        r#"{"version":2,"tick":0,"bodies":[],"obstacles":[]}"#,
        r#"{"version":1,"tick":0,"bodies":[],"obstacles":[],"typo":1}"#,
        r#"{"version":1,"tick":0,"bodies":[{"position":[null,0,0],"velocity":[0,0,0]}],"obstacles":[]}"#,
        r#"{"version":1,"tick":0,"bodies":[],"obstacles":[{"min":[0,0,0],"max":[0,0,0]}]}"#,
    ] {
        std::fs::write(&source, json).unwrap();
        let output = client()
            .args(["--headless", "--ticks", "1", "--load"])
            .arg(&source)
            .arg("--save")
            .arg(&save)
            .arg("--report")
            .arg(&report)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "input: {json}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("native-client:"));
        assert!(!save.exists());
        assert!(!report.exists());
    }
}

#[test]
fn save_io_failure_is_returned_as_a_failed_process() {
    let directory = tempfile::tempdir().unwrap();
    let output = client()
        .args(["--headless", "--ticks", "1", "--save"])
        .arg(
            directory
                .path()
                .join("missing directory")
                .join("world.json"),
        )
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("native-client:"));
}

#[test]
fn headless_profiling_only_times_simulation_and_preserves_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("simulation.json");
    let run = |profiling: bool| {
        let mut cmd = client();
        cmd.args(["--headless", "--ticks", "90", "--workers", "2"]);
        if profiling {
            cmd.arg("--report").arg(&path);
        }
        successful_report(cmd.output().unwrap())
    };
    let unmeasured = run(false);
    let measured = run(true);
    assert_eq!(measured["checksum"], unmeasured["checksum"]);
    assert_eq!(unmeasured["cpu"]["simulation_tick"]["count"], 0);
    let tick = &measured["cpu"]["simulation_tick"];
    assert_eq!(tick["count"], 90);
    let times = ["p50_ms", "p95_ms", "p99_ms", "max_ms"].map(|k| tick[k].as_f64().unwrap());
    assert!(times.is_sorted());
    for name in [
        "prepare_view",
        "draw_including_waits",
        "previous_fence",
        "acquire_image",
        "queue_present",
    ] {
        assert_eq!(measured["cpu"][name]["count"], 0);
    }
    assert_eq!(measured["gpu_render"]["count"], 0);
    assert_eq!(measured["presentation"]["count"], 0);
    assert_eq!(
        measured,
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap()
    );
}

#[test]
fn report_never_replaces_inputs_or_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("db.json");
    simulate("5", "1", &db);
    let original = std::fs::read(&db).unwrap();
    let alias = dir.path().join("alias");
    std::fs::hard_link(&db, &alias).unwrap();
    for path in [&db, &dir.path().join("./db.json"), &alias] {
        let out = client()
            .args(["--headless", "--load"])
            .arg(&db)
            .arg("--report")
            .arg(path)
            .output()
            .unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
        assert_eq!(std::fs::read(path).unwrap(), original);
    }
    let new = dir.path().join("new");
    assert!(
        !client()
            .args(["--headless", "--save"])
            .arg(&new)
            .arg("--report")
            .arg(&new)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(!new.exists());
    successful_report(
        client()
            .args(["--headless", "--ticks", "1", "--load"])
            .arg(&db)
            .arg("--save")
            .arg(&db)
            .output()
            .unwrap(),
    );
    assert_eq!(native_host::save::load(&db).unwrap().tick, 6);
}
#[test]
fn time_horizon_is_checked_before_output() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("world");
    for (start, ticks, ok) in [
        (u64::MAX - 2, "1", true),
        (u64::MAX - 2, "2", false),
        (u64::MAX - 1, "1", false),
    ] {
        let mut w = native_engine::World::demo(42, 0);
        w.tick = start;
        std::fs::write(&p, serde_json::to_vec(&w).unwrap()).unwrap();
        let out = client()
            .args(["--headless", "--ticks", ticks, "--load"])
            .arg(&p)
            .arg("--save")
            .arg(&p)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), ok, "{:?}", out);
        assert_eq!(
            native_host::save::load(&p).unwrap().tick,
            start + u64::from(ok)
        );
    }
}

#[test]
fn sandbox_preserves_stance_intent_life_and_view_without_a_window() {
    use native_host::save::{LocalPlayer, Writer, load_local};
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("crouched");
    let mut writer = Writer::default();
    let mut life = native_engine::life::Life::default();
    life.damage(17, false);
    let stance = native_engine::PlayerStance::Crouch;
    let before = LocalPlayer {
        player: native_engine::Player::spawn([1., 0., 2.]),
        life,
        gestures: Default::default(),
        desired: stance,
        yaw: 0.72,
        pitch: -0.22,
    };
    writer
        .submit_local(path.clone(), native_engine::World::demo(42, 0), before)
        .unwrap();
    writer.finish().unwrap();
    successful_report(
        client()
            .args(["--headless", "--ticks", "24", "--load"])
            .arg(&path)
            .arg("--save")
            .arg(&path)
            .output()
            .unwrap(),
    );
    let saved = load_local(&path).unwrap().1.unwrap();
    assert_eq!(saved.desired, stance);
    assert_eq!(saved.player.stance(), stance);
    assert_eq!(saved.life.vitals().health, 83);
    assert_eq!((saved.yaw, saved.pitch), (0.72, -0.22));
}

#[test]
fn restored_first_tick_keeps_crouch_prone_or_blocked_stand_intent() {
    use native_engine::{Aabb, Player, PlayerStance as Stance, World};
    use native_host::save::{LocalPlayer, Writer, load_local};
    let d = tempfile::tempdir().unwrap();
    for (i, (pose, desired)) in [
        (Stance::Crouch, Stance::Crouch),
        (Stance::Prone, Stance::Prone),
        (Stance::Crouch, Stance::Stand),
    ]
    .into_iter()
    .enumerate()
    {
        let file = d.path().join(i.to_string());
        let mut writer = Writer::default();
        let mut world = World::demo(42, 0);
        world.obstacles.clear();
        let local = LocalPlayer {
            player: Player::spawn([0.; 3]),
            desired: pose,
            life: Default::default(),
            gestures: Default::default(),
            yaw: 0.,
            pitch: 0.,
        };
        writer.submit_local(file.clone(), world, local).unwrap();
        writer.finish().unwrap();
        let step = |path: &std::path::Path, ticks: &str| {
            successful_report(
                client()
                    .args(["--headless", "--ticks", ticks, "--load"])
                    .arg(path)
                    .arg("--save")
                    .arg(path)
                    .output()
                    .unwrap(),
            );
        };
        step(&file, "48");
        let (mut world, local) = load_local(&file).unwrap();
        let mut local = local.unwrap();
        assert_eq!(local.player.stance(), pose);
        local.desired = desired;
        if desired == Stance::Stand {
            world.obstacles.push(Aabb {
                min: [-2., local.player.height() + 0.1, -2.],
                max: [2., 3., 2.],
            });
        }
        let next = file.with_extension("resume");
        writer.submit_local(next.clone(), world, local).unwrap();
        writer.finish().unwrap();
        step(&next, "1");
        let after = load_local(&next).unwrap().1.unwrap();
        assert_eq!(after.player.stance(), pose);
        assert_eq!(after.desired, desired);
    }
}

#[test]
fn blocked_sandbox_spawn_is_checked_only_when_creating_the_avatar() {
    use native_engine::{Aabb, Player, PlayerStance, World};
    use native_host::save::{LocalPlayer, Writer};
    let d = tempfile::tempdir().unwrap();
    let bare = d.path().join("bare.json");
    let moved = d.path().join("moved.json");
    let mut world = World::demo(42, 0);
    world.obstacles = vec![Aabb {
        min: [-1., 0., 9.],
        max: [1., 3., 11.],
    }]
    .into();
    let mut w = Writer::default();
    w.submit(bare.clone(), world.clone()).unwrap();
    w.finish().unwrap();
    let load = |path: &Path| {
        client()
            .args(["--headless", "--ticks", "1", "--load"])
            .arg(path)
            .output()
            .unwrap()
    };
    let denied = load(&bare);
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("spawn intersects"));
    let mut w = Writer::default();
    w.submit_local(
        moved.clone(),
        world,
        LocalPlayer {
            player: Player::spawn([6., 0., 10.]),
            desired: PlayerStance::Stand,
            life: Default::default(),
            gestures: Default::default(),
            yaw: 0.,
            pitch: 0.,
        },
    )
    .unwrap();
    w.finish().unwrap();
    assert_eq!(successful_report(load(&moved))["ticks"], 1);
}

#[test]
fn character_png_and_imported_save_share_the_same_output_plan() {
    let dir = tempfile::tempdir().unwrap();
    let outputs = dir.path().join("assets");
    std::fs::create_dir(&outputs).unwrap();
    let hash = "0".repeat(64);
    let probe = |name: &str| {
        let run = client()
            .current_dir(dir.path())
            .env("UNTURNED_AGENT_OUTPUTS", &outputs)
            .args([
                "--scene",
                "missing-scene.json",
                "--character-preview",
                "missing-preview.json",
                "--character-preview-sha256",
                &hash,
                "--gesture-theme",
                "missing-theme.json",
                "--gesture-theme-sha256",
                &hash,
                "--inventory-profile",
                "missing-inventory.json",
                "--inventory-profile-sha256",
                &hash,
                "--player-view",
                "first",
                "--frames",
                "1",
                "--character-png",
                "slot.png",
                "--save",
            ])
            .arg(outputs.join(name))
            .output()
            .unwrap();
        assert_eq!(
            run.status.code(),
            Some(1),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(run.stdout.is_empty());
        assert_eq!(std::fs::read_dir(&outputs).unwrap().count(), 0);
        String::from_utf8(run.stderr).unwrap()
    };
    let conflict = probe("slot.png");
    assert!(conflict.contains("conflicting outputs"), "{conflict}");
    #[cfg(windows)]
    assert!(probe("SLOT.PNG").contains("conflicting outputs"));
    let distinct = probe("slot.json");
    assert!(!distinct.contains("conflicting outputs"), "{distinct}");
}
