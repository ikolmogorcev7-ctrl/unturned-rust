//! Exercise the native host and the same loopback endpoint used by a window.
//! Explicitly scheduled on a free machine: a wall-clock stall is a real late
//! input here. The other delivery tests have no such scheduling dependency.
#[path = "process/interrupted.rs"]
mod interrupted;
use super::{Binding, Command, PlayerId, Presses, flask_source};
use native_engine::inventory::actor::Scenario;
use native_host::network::LocalPlayer;
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    net::{SocketAddr, UdpSocket},
    path::Path,
    process::{Command as Exec, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

fn command(
    i: usize,
    tick: u64,
    start: u64,
    local: &native_engine::simulation::LocalSeat,
) -> Command {
    let step = tick - start;
    let drink = if start == 0 { i == 0 } else { i == 1 };
    let mut presses = Presses::default();
    if drink && step == 95 {
        // Only use what arrived in this seat's own state.
        let id = local.actor().held().unwrap();
        assert_eq!(id, 2 + i as u32);
        presses.primary = true;
        presses.primary_released = true;
        presses.hand = Some(id);
    }
    Command {
        slot: (start == 0 && step == 34).then_some(3),
        axes: if (42..=66).contains(&step) {
            [if i == 0 { 1000 } else { -1000 }, 0]
        } else {
            [0, 0]
        },
        presses: Some(presses),
        ..Default::default()
    }
}

fn people() -> [PlayerId; 2] {
    [500, 101].map(|n| PlayerId::new(n).unwrap())
}
fn slot(folder: &Path, start: u64) -> std::path::PathBuf {
    folder.join(if start == 0 {
        "first.json"
    } else {
        "second.json"
    })
}
struct Run {
    child: std::process::Child,
    log: BufReader<std::process::ChildStderr>,
    seats: Vec<LocalPlayer>,
}
impl Run {
    fn wait(mut self) -> (std::process::Output, String) {
        let out = self.child.wait_with_output().unwrap();
        let mut detail = String::new();
        self.log.read_to_string(&mut detail).unwrap();
        (out, detail)
    }
}

fn launch(folder: &Path, source: &[u8], start: u64, steps: u64, index: Option<&Path>) -> Run {
    let rules = folder.join("rules.json");
    let previous = folder.join("first.json");
    let path = slot(folder, start);
    let saved = people();
    let order = if start == 0 { [0, 1] } else { [1, 0] };
    let scenario = Arc::new(Scenario::load(source).unwrap());
    let clients = saved.map(|_| UdpSocket::bind("127.0.0.1:0").unwrap());
    let mut cmd = Exec::new(env!("CARGO_BIN_EXE_native-host"));
    cmd.arg("--rules")
        .arg(&rules)
        .args([
            "--ticks",
            &steps.to_string(),
            "--local-room",
            "60",
            "--checkpoint-interval",
            if index.is_some() { "30" } else { "80" },
        ])
        .arg("--checkpoint")
        .arg(&path);
    if let Some(index) = index {
        cmd.arg("--regions").arg(index);
    }
    for (n, i) in order.into_iter().enumerate() {
        let player = saved[i];
        let client = clients[i].local_addr().unwrap();
        if n == 0 {
            cmd.args(["--listen", "127.0.0.1:0", "--peer"])
                .arg(client.to_string());
        } else {
            cmd.arg("--extra-seat").arg(format!("127.0.0.1:0={client}"));
        }
        cmd.arg("--player-id").arg(player.to_string());
    }
    if start != 0 {
        cmd.arg("--resume").arg(&previous);
    }
    let mut child = cmd
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = BufReader::new(child.stderr.take().unwrap());
    let mut ready = String::new();
    log.read_line(&mut ready).unwrap();
    let ready: Value = serde_json::from_str(
        ready
            .trim()
            .strip_prefix("local-room ")
            .unwrap_or_else(|| panic!("{ready}")),
    )
    .unwrap();
    assert_eq!(ready["tick"], start);
    assert_eq!(ready["end"], start + steps);
    let endpoints: Vec<(PlayerId, SocketAddr)> =
        serde_json::from_value(ready["seats"].clone()).unwrap();
    assert_eq!(endpoints.iter().map(|s| s.0).collect::<Vec<_>>(), saved);
    let seats = clients
        .into_iter()
        .enumerate()
        .map(|(i, socket)| {
            LocalPlayer::connect(
                socket,
                endpoints[i].1,
                saved[i],
                Arc::clone(&scenario),
                index,
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    Run { child, log, seats }
}

fn play(folder: &Path, source: &[u8], start: u64) {
    let path = slot(folder, start);
    let saved = people();
    let mut run = launch(folder, source, start, 150, None);
    let seats = &mut run.seats;
    let begin = Instant::now();
    let mut last = [0; 2];
    let mut left = false;
    while run.child.try_wait().unwrap().is_none() {
        let elapsed = begin.elapsed();
        assert!(elapsed < Duration::from_secs(15), "local host stalled");
        let now = (elapsed.as_nanos() * 60 / 1_000_000_000) as u64;
        for (i, p) in seats.iter_mut().enumerate() {
            p.poll().unwrap();
            let tx = p
                .dispatch(now, |t, state| {
                    assert_eq!(state.id, saved[i]);
                    command(i, t, start, state)
                })
                .unwrap();
            assert!(tx.inputs + tx.retries + tx.parts + tx.controls <= 20);
            if let Some(result) = p.project().unwrap() {
                assert!(result.displayed >= last[i]);
                last[i] = result.displayed;
                assert!(!result.waiting);
            }
        }
        if !left
            && seats.iter().all(|p| {
                p.participant()
                    .host_tick()
                    .is_some_and(|t| t >= start + 125)
            })
        {
            seats[0].leave();
            left = true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(left && seats[0].participant().closed());
    assert!(!seats[1].participant().closed());
    for (i, p) in seats.iter_mut().enumerate() {
        let d = p.participant().delivery();
        eprintln!("start={start} seat={i} {} {d:?}", last[i]);
        assert!(
            d.accepted > 90 && d.installed >= 12 && d.early == 0,
            "{d:?}"
        );
        assert!(last[i] >= start + 125);
        p.finish().unwrap();
    }
    let (out, detail) = run.wait();
    assert!(out.status.success(), "{detail}");
    assert!(detail.contains("local-traffic "), "{detail}");
    let game = Binding::new(source).unwrap().open(&path).unwrap();
    assert_eq!(game.player_ids(), Some(saved.as_slice()));
    assert_eq!(game.tick(), start + 150);
    let snapshots = [game.snapshot(0).unwrap(), game.snapshot(1).unwrap()];
    // Compare the actual wire text. Value::from(f32) widens to f64, whereas
    // the host writes the exact shortest decimal representation of an f32.
    let mut expected = serde_json::to_vec(&snapshots).unwrap();
    expected.push(b'\n');
    assert_eq!(out.stdout, expected);
    for (i, s) in snapshots.iter().enumerate() {
        let id = 2 + i as u32;
        assert_eq!(s.held, Some(id));
        assert_eq!(s.revision, u64::from(i == 0 || start != 0));
        assert_eq!(s.using, ((i == 0) == (start == 0)).then_some(id));
        // Each leg has 25 walking steps on flat ground at 4.5 m/s.
        // The second must move again, not just retain the first position.
        let stride = if i == 0 {
            4.5_f32 / 60.
        } else {
            -4.5_f32 / 60.
        };
        let steps = if start == 0 { 25 } else { 50 };
        let expected = (0..steps).fold(0_f32, |x, _| x + stride);
        eprintln!("start={start} seat={i} position={:?}", s.position);
        assert!((s.position[0] - expected).abs() < 0.00001);
        assert_eq!(&s.position[1..], &[0., 0.]);
    }
}

#[test]
#[ignore = "two real processes on a 60 Hz local clock"]
fn negotiated_seats_resume_in_saved_order_while_their_port_order_reverses() {
    let dir = tempfile::tempdir().unwrap();
    let source = flask_source();
    fs::write(dir.path().join("rules.json"), &source).unwrap();
    play(dir.path(), &source, 0);
    let original = fs::read(dir.path().join("first.json")).unwrap();
    play(dir.path(), &source, 150);
    assert_eq!(fs::read(dir.path().join("first.json")).unwrap(), original);
}
