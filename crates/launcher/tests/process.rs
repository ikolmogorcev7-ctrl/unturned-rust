use std::{path::Path, process::Command, sync::OnceLock};

// Compile a real executable once: these tests exercise OS process creation, not a mock.
fn stub_client() -> &'static Path {
    static DIRECTORY: OnceLock<tempfile::TempDir> = OnceLock::new();
    let directory = DIRECTORY.get_or_init(|| {
        let directory = tempfile::Builder::new()
            .prefix("native launcher ' & Unicode-тест ")
            .tempdir()
            .expect("temporary client directory");
        let source = directory.path().join("client.rs");
        std::fs::write(
            &source,
            r#"fn main() {
                if std::env::args().nth(1).as_deref()==Some("--version"){
                    if let Some(marker) = std::env::var_os("NATIVE_TEST_PROBE") {
                        std::fs::File::create_new(marker).expect("duplicate version probe");
                    }
                    if let Ok(mode)=std::env::var("NATIVE_TEST_MODE") {
                        use std::io::Write;
                        let noise=[b'x';65536];
                        if mode=="stdout" || mode=="both" { let _=std::io::stdout().write_all(&noise); }
                        if mode=="stderr" || mode=="both" { let _=std::io::stderr().write_all(&noise); }
                        if mode=="sleep" {std::thread::sleep(std::time::Duration::from_secs(12));}
                    }
                    println!("{}",std::env::var("NATIVE_TEST_REPLY").unwrap_or_else(|_|env!("EXPECTED_CLIENT").into()));
                    return
                }
                for arg in std::env::args().skip(1) { println!("ARG:{arg}"); }
                if let Ok(code) = std::env::var("NATIVE_TEST_EXIT") {
                    std::process::exit(code.parse().unwrap());
                }
            }"#,
        )
        .unwrap();
        let status = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .env("EXPECTED_CLIENT", concat!("native-client ", env!("CARGO_PKG_VERSION")))
            .arg("--edition=2024")
            .arg("--crate-name=native_launcher_test_client")
            .arg(&source)
            .arg("-o")
            .arg(
                directory
                    .path()
                    .join(format!("client{}", std::env::consts::EXE_SUFFIX)),
            )
            .status()
            .expect("run rustc for the test client");
        assert!(status.success(), "test client must compile");
        directory
    });
    // Keep a stable reference alongside the directory that owns the executable.
    static CLIENT: OnceLock<std::path::PathBuf> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            directory
                .path()
                .join(format!("client{}", std::env::consts::EXE_SUFFIX))
        })
        .as_path()
}

fn launcher() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_native-launcher"));
    command
        .env_remove("NATIVE_TEST_MODE")
        .env_remove("NATIVE_TEST_EXIT")
        .env_remove("NATIVE_TEST_PROBE")
        .env_remove("NATIVE_TEST_REPLY");
    command
}

#[test]
fn smoke_passes_each_argument_to_client_in_a_path_with_spaces_and_metacharacters() {
    let output = launcher()
        .arg("--client")
        .arg(stub_client())
        .args(["smoke", "--ticks", "37", "--workers", "3"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        [
            "ARG:--headless",
            "ARG:--ticks",
            "ARG:37",
            "ARG:--workers",
            "ARG:3"
        ]
    );
}

#[test]
fn play_passes_frame_limit_without_headless_flag_and_accepts_global_override_after_command() {
    let output = launcher()
        .args(["play", "--frames", "4", "--workers", "1", "--client"])
        .arg(stub_client())
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["ARG:--workers", "ARG:1", "ARG:--frames", "ARG:4"]
    );
}

#[test]
fn play_forwards_uncapped_presentation_request() {
    let output = launcher()
        .arg("--client")
        .arg(stub_client())
        .args(["play", "--uncapped", "--frames", "2"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.lines().any(|line| line == "ARG:--uncapped"));
}

#[test]
fn play_forwards_scene_path_with_spaces_unicode_and_shell_metacharacters_as_one_argument() {
    let directory = tempfile::tempdir().unwrap();
    let scene_path = directory.path().join("scene ' & Русский.json");
    let output = launcher()
        .arg("--client")
        .arg(stub_client())
        .args(["play", "--scene"])
        .arg(&scene_path)
        .args(["--frames", "3"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        [
            "ARG:--workers".to_owned(),
            "ARG:2".to_owned(),
            "ARG:--scene".to_owned(),
            format!("ARG:{}", scene_path.display()),
            "ARG:--frames".to_owned(),
            "ARG:3".to_owned(),
        ]
    );
}

#[test]
fn child_failure_is_returned_to_caller() {
    let output = launcher()
        .env("NATIVE_TEST_EXIT", "42")
        .arg("--client")
        .arg(stub_client())
        .arg("smoke")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(42));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("status 42")
    );
}

#[cfg(windows)]
#[test]
fn windows_child_exit_status_is_not_truncated_to_eight_bits() {
    let output = launcher()
        .env("NATIVE_TEST_EXIT", "12345")
        .arg("--client")
        .arg(stub_client())
        .arg("smoke")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(12345));
}

#[test]
fn doctor_requests_client_version_without_starting_gameplay() {
    let output = launcher()
        .arg("--client")
        .arg(stub_client())
        .arg("doctor")
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("Client file present: true"));
    assert!(stdout.contains(concat!("native-client ", env!("CARGO_PKG_VERSION"))));
    assert!(!stdout.contains("ARG:--headless"));
}

#[test]
fn installed_launcher_finds_client_next_to_it_regardless_of_working_directory() {
    let installation = tempfile::tempdir().unwrap();
    let unrelated_directory = tempfile::tempdir().unwrap();
    let launcher_path = installation
        .path()
        .join(format!("launcher{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(env!("CARGO_BIN_EXE_native-launcher"), &launcher_path).unwrap();
    std::fs::copy(
        stub_client(),
        installation
            .path()
            .join(format!("native-client{}", std::env::consts::EXE_SUFFIX)),
    )
    .unwrap();
    let output = Command::new(launcher_path)
        .env_remove("NATIVE_TEST_MODE")
        .env_remove("NATIVE_TEST_EXIT")
        .env_remove("NATIVE_TEST_PROBE")
        .env_remove("NATIVE_TEST_REPLY")
        .current_dir(unrelated_directory.path())
        .arg("smoke")
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("ARG:120"));
    assert!(stdout.contains("ARG:2"));
}

#[test]
fn bare_relative_override_is_resolved_from_working_directory() {
    let directory = tempfile::tempdir().unwrap();
    let name = format!("local client & executable{}", std::env::consts::EXE_SUFFIX);
    std::fs::copy(stub_client(), directory.path().join(&name)).unwrap();
    let output = launcher()
        .current_dir(directory.path())
        .args(["--client", &name, "smoke"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("ARG:--headless")
    );
}

#[test]
fn missing_client_fails_with_actionable_error() {
    let directory = tempfile::tempdir().unwrap();
    let output = launcher()
        .arg("--client")
        .arg(directory.path().join("missing-client"))
        .arg("play")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("Cannot locate client")
    );
}

#[test]
fn no_subcommand_launches_interactive_client() {
    let output = launcher()
        .arg("--client")
        .arg(stub_client())
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("ARG:--workers"));
    assert!(stdout.contains("ARG:2"));
    assert!(!stdout.contains("ARG:--headless"));
    assert!(!stdout.contains("ARG:--frames"));
}

#[test]
fn invalid_workers_and_zero_limits_are_rejected_before_launch() {
    for args in [
        vec!["smoke", "--workers", "0"],
        vec!["smoke", "--workers", "65"],
        vec!["play", "--workers", "65"],
        vec!["smoke", "--ticks", "0"],
        vec!["play", "--frames", "0"],
        vec!["play", "--audio-bank", "missing.native-audio.bank"],
    ] {
        let output = launcher().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
    }
}

#[test]
fn audio_bank_and_scene_paths_are_forwarded_as_separate_os_arguments() {
    let scene = "Tutorial ' & тест.native-scene.json";
    let bank = "Original sounds ' & тест.native-audio.bank";
    let collision = "Collision ' & тест.json";
    let effective = "Effective ' & тест.json";
    let terrain = "Terrain ' & тест.json";
    let output = launcher()
        .arg("--client")
        .arg(stub_client())
        .args([
            "play",
            "--scene",
            scene,
            "--audio-bank",
            bank,
            "--collision-surfaces",
            collision,
            "--effective-surfaces",
            effective,
            "--terrain-surfaces",
            terrain,
            "--uncapped",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let args: Vec<_> = stdout.lines().collect();
    assert!(
        args.windows(2)
            .any(|pair| pair == ["ARG:--scene", &format!("ARG:{scene}")])
    );
    assert!(
        args.windows(2)
            .any(|pair| pair == ["ARG:--audio-bank", &format!("ARG:{bank}")])
    );
    for (flag, path) in [
        ("--collision-surfaces", collision),
        ("--effective-surfaces", effective),
        ("--terrain-surfaces", terrain),
    ] {
        assert!(
            args.windows(2)
                .any(|pair| pair == [&format!("ARG:{flag}"), &format!("ARG:{path}")])
        );
    }
}

#[test]
fn incomplete_automatic_sound_paths_fail_before_launching_the_client() {
    for args in [
        vec!["play", "--effective-surfaces", "missing.json"],
        vec!["play", "--scene", "scene.json", "--audio-bank", "bank.bin"],
        vec![
            "play",
            "--scene",
            "scene.json",
            "--audio-bank",
            "bank.bin",
            "--collision-surfaces",
            "collision.json",
            "--effective-surfaces",
            "effective.json",
        ],
    ] {
        let output = launcher().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn all_modes_reject_an_incompatible_client_before_forwarding_arguments() {
    for command in [None, Some("play"), Some("doctor"), Some("smoke")] {
        for invalid in [
            "native-assets 0.1.0",
            "native-client 9.0.0",
            "unrelated",
            "native-client 0.1.0\nnoise",
        ] {
            let out = launcher()
                .arg("--client")
                .arg(stub_client())
                .args(command)
                .env("NATIVE_TEST_REPLY", invalid)
                .output()
                .unwrap();
            assert!(
                !out.status.success(),
                "{command:?} accepted {invalid:?}: {out:?}"
            );
            assert!(String::from_utf8_lossy(&out.stderr).contains("incompatible version"));
            assert!(!String::from_utf8_lossy(&out.stdout).contains("ARG:"));
        }
    }
}

#[test]
fn hung_and_oversized_probes_never_launch_the_client() {
    for (command, mode, reason) in [
        (None, "stdout", "too large"),
        (Some("play"), "stderr", "too large"),
        (Some("smoke"), "both", "too large"),
        (Some("doctor"), "sleep", "timed out"),
    ] {
        let d = tempfile::tempdir().unwrap();
        let marker = d.path().join("probe");
        let client = stub_client();
        let start = std::time::Instant::now();
        let out = launcher()
            .arg("--client")
            .arg(client)
            .args(command)
            .env("NATIVE_TEST_PROBE", &marker)
            .env("NATIVE_TEST_MODE", mode)
            .output()
            .unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(8));
        assert!(marker.is_file());
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{mode}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!String::from_utf8_lossy(&out.stdout).contains("ARG:"));
    }
}

#[test]
fn every_mode_probes_once_and_only_doctor_stops_after_the_probe() {
    for command in [None, Some("play"), Some("doctor"), Some("smoke")] {
        let directory = tempfile::tempdir().unwrap();
        let marker = directory.path().join("probe");
        let out = launcher()
            .arg("--client")
            .arg(stub_client())
            .args(command)
            .env("NATIVE_TEST_PROBE", &marker)
            .env("NATIVE_TEST_EXIT", "42")
            .output()
            .unwrap();
        assert!(marker.is_file(), "{command:?} skipped the version check");
        let doctor = command == Some("doctor");
        assert_eq!(
            out.status.code(),
            Some(if doctor { 0 } else { 42 }),
            "{out:?}"
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).contains("ARG:"),
            !doctor
        );
    }
}
