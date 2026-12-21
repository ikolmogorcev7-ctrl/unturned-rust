use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use clap::{Parser, Subcommand};

/// Launch the native, non-commercial PC port without Unity or C#.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// Path to native-client; by default it must be next to this launcher.
    #[arg(long, global = true, value_name = "PATH")]
    client: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Open the Vulkan client. This is also the default when no command is given.
    Play {
        /// Load an imported native preview scene.
        #[arg(long)]
        scene: Option<PathBuf>,
        /// Load an imported native movement PCM bank with the scene.
        #[arg(long, requires_all = ["scene", "collision_surfaces", "effective_surfaces", "terrain_surfaces"])]
        audio_bank: Option<PathBuf>,
        #[arg(long, requires_all = ["audio_bank", "effective_surfaces", "terrain_surfaces"])]
        collision_surfaces: Option<PathBuf>,
        #[arg(long, requires_all = ["audio_bank", "collision_surfaces", "terrain_surfaces"])]
        effective_surfaces: Option<PathBuf>,
        #[arg(long, requires_all = ["audio_bank", "collision_surfaces", "effective_surfaces"])]
        terrain_surfaces: Option<PathBuf>,
        /// Prefer uncapped presentation for GPU measurements.
        #[arg(long)]
        uncapped: bool,
        /// Exit after this many rendered frames (useful for GPU smoke tests).
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
        frames: Option<u64>,
        /// Number of CPU simulation workers.
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u16).range(1..=64))]
        workers: u16,
    },
    /// Run a bounded CPU simulation with no window or GPU required.
    Smoke {
        #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..))]
        ticks: u64,
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u16).range(1..=64))]
        workers: u16,
    },
    /// Check the local client installation and print version information.
    Doctor,
}

fn client_path(override_path: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(path) = override_path {
        // Resolve relative overrides explicitly: a bare filename must not search PATH.
        return std::fs::canonicalize(&path)
            .map_err(|error| format!("Cannot locate client {}: {error}", path.display()));
    }
    let executable = std::env::current_exe()
        .map_err(|error| format!("Cannot find the launcher executable: {error}"))?;
    let directory = executable
        .parent()
        .ok_or_else(|| "Launcher has no parent directory".to_owned())?;
    Ok(directory.join(format!("native-client{}", std::env::consts::EXE_SUFFIX)))
}

fn run_child(path: &Path, args: &[OsString]) -> Result<i32, String> {
    // Arguments are separate OS strings. No shell is involved, including for paths with spaces.
    let status = Command::new(path)
        .args(args)
        .status()
        .map_err(|error| format!("Cannot start {}: {error}", path.display()))?;
    match status.code() {
        Some(0) => Ok(0),
        Some(code) => {
            eprintln!("Native client exited with status {code}.");
            Ok(code)
        }
        None => Err("Native client was terminated by a signal".to_owned()),
    }
}

// Only --version is bounded. An interactive game owns its own lifetime.
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4);
const PROBE_LIMIT: u64 = 4096;

fn probe_response(child: &mut std::process::Child) -> Result<Vec<u8>, String> {
    use std::{
        io::Read,
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };
    let deadline = Instant::now() + PROBE_TIMEOUT;
    // Read both pipes concurrently. A full stderr pipe must not keep stdout
    // open indefinitely. Each reader reports at EOF or the first excess byte.
    let (tx, rx) = mpsc::channel();
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().expect("piped stdout")),
        Box::new(child.stderr.take().expect("piped stderr")),
    ];
    for (i, pipe) in pipes.into_iter().enumerate() {
        let sender = tx.clone();
        thread::Builder::new()
            .spawn(move || {
                let mut buf = Vec::new();
                let result = pipe
                    .take(PROBE_LIMIT + 1)
                    .read_to_end(&mut buf)
                    .map(|_| (i, buf));
                let _ = sender.send(result);
            })
            .map_err(|e| format!("Cannot start version check reader: {e}"))?;
    }
    drop(tx);
    let remaining = || {
        deadline
            .checked_duration_since(Instant::now())
            .ok_or("Client version check timed out")
    };
    let mut stdout = Vec::new();
    for _ in 0..2 {
        let (i, bytes) = rx
            .recv_timeout(remaining()?)
            .map_err(|err| match err {
                mpsc::RecvTimeoutError::Timeout => "Client version check timed out",
                mpsc::RecvTimeoutError::Disconnected => "Client version check reader stopped",
            })?
            .map_err(|e| format!("Cannot read client version: {e}"))?;
        if bytes.len() as u64 > PROBE_LIMIT {
            return Err(format!(
                "Client version response too large (limit {PROBE_LIMIT} bytes per stream)"
            ));
        }
        if i == 0 {
            stdout = bytes;
        }
    }
    // A client can close both pipes before exiting.
    loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| format!("Cannot wait for client version: {e}"))?
        {
            return if status.success() {
                Ok(stdout)
            } else {
                Err(format!("Client version check failed ({status})"))
            };
        }
        thread::sleep(remaining()?.min(Duration::from_millis(5)));
    }
}

fn probe_client(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!(
            "Native client is missing: {}. Build with cargo build --workspace, or use --client PATH.",
            path.display()
        ));
    }
    use std::process::Stdio;
    let mut child = Command::new(path)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot check {}: {e}", path.display()))?;
    let out = probe_response(&mut child).inspect_err(|_| {
        // Always reap the probe, including overflow and read failures.
        let _ = child.kill();
        let _ = child.wait();
    })?;
    let expected = concat!("native-client ", env!("CARGO_PKG_VERSION"));
    let line = std::str::from_utf8(&out).map_err(|_| "Invalid client version encoding")?;
    if line.trim_end_matches(['\r', '\n']) != expected {
        return Err(format!(
            "Expected {expected} at {}, got incompatible version response",
            path.display()
        ));
    }
    Ok(())
}

fn run(cli: Cli) -> Result<i32, String> {
    let path = client_path(cli.client)?;
    if matches!(cli.command, Some(Action::Doctor)) {
        println!("Native launcher {}", env!("CARGO_PKG_VERSION"));
        println!("Client: {}", path.display());
        println!("Client file present: {}", path.is_file());
    }
    probe_client(&path)?;
    let args: Vec<OsString> = match cli.command.unwrap_or(Action::Play {
        frames: None,
        workers: 2,
        uncapped: false,
        scene: None,
        audio_bank: None,
        collision_surfaces: None,
        effective_surfaces: None,
        terrain_surfaces: None,
    }) {
        Action::Play {
            frames,
            workers,
            uncapped,
            scene,
            audio_bank,
            collision_surfaces,
            effective_surfaces,
            terrain_surfaces,
        } => {
            let mut args = vec!["--workers".into(), workers.to_string().into()];
            if let Some(scene) = scene {
                args.extend(["--scene".into(), scene.into_os_string()]);
            }
            if let Some(bank) = audio_bank {
                args.extend(["--audio-bank".into(), bank.into_os_string()]);
            }
            for (name, path) in [
                ("--collision-surfaces", collision_surfaces),
                ("--effective-surfaces", effective_surfaces),
                ("--terrain-surfaces", terrain_surfaces),
            ] {
                if let Some(path) = path {
                    args.extend([name.into(), path.into_os_string()]);
                }
            }
            if uncapped {
                args.push("--uncapped".into());
            }
            if let Some(frames) = frames {
                args.extend(["--frames".into(), frames.to_string().into()]);
            }
            args
        }
        Action::Smoke { ticks, workers } => vec![
            "--headless".into(),
            "--ticks".into(),
            ticks.to_string().into(),
            "--workers".into(),
            workers.to_string().into(),
        ],
        Action::Doctor => {
            println!("native-client {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
    };
    run_child(&path, &args)
}

fn main() {
    let code = match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("Launcher error: {error}");
            1
        }
    };
    // Unlike ExitCode::from(u8), this preserves Windows' full native exit status.
    std::process::exit(code);
}
