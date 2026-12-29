#![forbid(unsafe_code)]
mod group;
use clap::Parser;
use native_engine::{Simulator, inventory::actor::MAX_RULES_BYTES, simulation::PlayerId};
use native_host::{protocol::Inbox, save, udp::Udp};
use native_host::{regions, session_save};
use sha2::{Digest, Sha256};
use std::{net::SocketAddr, path::PathBuf, time::Instant};

/// Standalone 60 Hz simulation. No display, sound device or art files required.
#[derive(Parser)]
struct Args {
    #[arg(long)]
    rules: PathBuf,
    /// Copy an exact v3/v5 snapshot to a new slot under a larger catalog.
    #[arg(long,requires_all=["resume","save"],conflicts_with_all=[
        "ticks","workers","listen","peer","extra_seat","player_id","load","save_world",
        "checkpoint","checkpoint_interval","local_room"
    ])]
    migrate_from_rules: Option<PathBuf>,
    #[arg(long,default_value_t=600,value_parser=clap::value_parser!(u64).range(1..=5_184_000))]
    ticks: u64,
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u8).range(1..=64))]
    workers: u8,
    #[arg(long, requires = "peer")]
    listen: Option<SocketAddr>,
    #[arg(long, requires = "listen")]
    peer: Option<SocketAddr>,
    /// Additional player on this machine. Repeat LISTEN=PEER up to seven times.
    #[arg(long, requires="listen", value_parser=group::parse, conflicts_with_all=["save_world","load"])]
    extra_seat: Vec<(SocketAddr, SocketAddr)>,
    /// Stable nonzero ID per group seat, first --listen then each --extra-seat.
    /// Required for a group save or resume. The checkpoint retains turn order.
    #[arg(long, requires = "extra_seat")]
    player_id: Vec<PlayerId>,
    /// Negotiate local group connections. Close an inactive seat after this many
    /// ticks. Requires IDs and distinct loopback endpoints for all group seats.
    #[arg(long, requires_all=["extra_seat","player_id"],value_parser=clap::value_parser!(u64).range(2..))]
    local_room: Option<u64>,
    #[arg(long)]
    load: Option<PathBuf>,
    /// Immutable region index, shared by a new session and its replays.
    #[arg(long)]
    regions: Option<PathBuf>,
    /// Save a full session including the player, gear and moving drops.
    #[arg(long)]
    save: Option<PathBuf>,
    /// Export only physics bodies, obstacles and time. No player or inventory.
    #[arg(long,conflicts_with_all=["save","checkpoint","resume"])]
    save_world: Option<PathBuf>,
    /// Publish the last completed tick at this interval, coalescing busy writes.
    #[arg(long,default_value_t=600,value_parser=clap::value_parser!(u64).range(1..))]
    checkpoint_interval: u64,
    /// Restore a complete standalone session instead of importing a world.
    #[arg(long, conflicts_with = "load")]
    resume: Option<PathBuf>,
    /// Persist the current session, including unfinished actions.
    #[arg(long, conflicts_with = "save")]
    checkpoint: Option<PathBuf>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    run(Args::parse(), |endpoint, game, inbox| {
        if let Some(mut net) = endpoint {
            let result = net.finish_with(game.snapshot());
            net.peers()[0].report(0, inbox);
            result?;
        }
        Ok(())
    })
}

fn run(
    args: Args,
    finish_udp: impl FnOnce(
        Option<Udp>,
        &native_engine::simulation::Session,
        &Inbox,
    ) -> std::io::Result<()>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(old) = args.migrate_from_rules.as_deref() {
        let result = session_save::migrate_catalog(
            args.resume.as_deref().ok_or("missing source slot")?,
            args.save.as_deref().ok_or("missing destination slot")?,
            old,
            &args.rules,
            args.regions.as_deref(),
        )?;
        println!("{}", serde_json::to_string(&result)?);
        return Ok(());
    }
    let mut plan = native_host::outputs::Plan::default();
    let inputs = [Some(args.rules.as_path()), args.regions.as_deref()];
    plan.check(
        args.save.as_deref(),
        args.load.as_deref(),
        &[inputs[0], inputs[1], args.resume.as_deref()],
    )?;
    plan.check(
        args.checkpoint.as_deref(),
        args.resume.as_deref(),
        &[inputs[0], inputs[1], args.load.as_deref()],
    )?;
    plan.check(
        args.save_world.as_deref(),
        None,
        &[
            inputs[0],
            inputs[1],
            args.load.as_deref(),
            args.resume.as_deref(),
        ],
    )?;
    let data = save::read_bounded(&args.rules, MAX_RULES_BYTES as u64)?;
    let sim = Simulator::new(args.workers as usize)?;
    if !args.extra_seat.is_empty() {
        return group::run(&args, &sim, &data, plan);
    }
    let (mut game, mut stream) = session_save::open(
        args.resume.as_deref().or(args.load.as_deref()),
        args.resume.is_some(),
        &data,
        &sim,
        args.regions.as_deref(),
    )
    .map_err(|e| {
        format!(
            "profile {} (rules {}): {e}",
            args.rules.display(),
            format_args!("{:x}", Sha256::digest(&data))
        )
    })?;
    if let Some(id) = game.item_below_standalone_floor() {
        eprintln!(
            "Ground item {id} below standalone floor. Recovering submerged items on physics activation."
        );
    }
    game.world().checked_end_tick(args.ticks)?;
    let dest = args.checkpoint.or(args.save);
    let mut writer = save::Writer::from_plan(plan);
    let digest = Sha256::digest(&data).into();
    let endpoint = args
        .listen
        .zip(args.peer)
        .map(|(local, peer)| Udp::spawn(local, peer, &game.snapshot()))
        .transpose()?;
    let mut inbox = Inbox::default();
    let start = Instant::now();
    for step in 1..=args.ticks {
        let now = game.world().tick;
        if let Some(net) = &endpoint {
            let deadline = start + native_engine::simulation::clock::deadline(step);
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            net.drain(now, &mut inbox);
        }
        let cmd = if endpoint.is_some() {
            inbox.take(now + 1)
        } else {
            Default::default()
        };
        let scene = match regions::scene(stream.as_mut(), &game, cmd) {
            Ok(scene) => scene,
            Err(error) => {
                let failure = rejected(error, finish_regions(stream.as_mut()));
                return Err(finish_previous(failure, &mut writer).into());
            }
        };
        if let Err(e) = game.step(&sim, now + 1, cmd, &scene) {
            let failure = rejected(
                std::io::Error::other(format!("Tick {} rejected {e:?}", now + 1)),
                finish_regions(stream.as_mut()),
            );
            return Err(finish_previous(failure, &mut writer).into());
        }
        if let Some(path) = &dest
            && step < args.ticks
            && step % args.checkpoint_interval == 0
            && !writer.busy()
        {
            session_save::submit(&mut writer, path.clone(), &game, digest, stream.as_ref())?;
        }
        if let Some(net) = &endpoint
            && step < args.ticks
        {
            net.publish(&game.snapshot());
        }
    }
    // Only reached after a successful final tick. Shutdown errors must not
    // skip the independent save or turn a failed run into a success report.
    let network = finish_udp(endpoint, &game, &inbox);
    let regions = finish_regions(stream.as_mut());
    let summary = game.snapshot();
    let publish = (|| {
        writer.finish()?;
        if let Some(path) = dest {
            session_save::submit(&mut writer, path, &game, digest, stream.as_ref())?;
        } else if let Some(path) = args.save_world {
            writer.submit(path, game.into_world())?;
        }
        writer.finish()
    })();
    report_shutdown(network, regions, publish)?;
    println!("{}", serde_json::to_string(&summary)?);
    Ok(())
}

fn finish_regions(stream: Option<&mut regions::Stream>) -> std::io::Result<()> {
    stream.map_or(Ok(()), |loader| {
        let result = loader.finish();
        log_region_io(loader.stats(), loader.work());
        result
    })
}

// A rejected tick must not take the final publication path. Preserve the
// primary error (including its kind) if the worker also failed to join.
fn rejected(error: std::io::Error, shutdown: std::io::Result<()>) -> std::io::Error {
    if let Err(other) = shutdown {
        eprintln!("Region worker shutdown: {other}");
    }
    error
}

// Do not queue a final checkpoint for a failed step. Observe an older
// checkpoint even if the primary error comes from simulation or streaming.
fn finish_previous(error: std::io::Error, writer: &mut save::Writer) -> std::io::Error {
    if let Err(previous) = writer.finish() {
        eprintln!("Previous checkpoint failed: {previous}");
    }
    error
}

fn log_region_io(stats: regions::Stats, work: regions::Work) {
    eprintln!("Region IO {stats:?}");
    eprintln!("Region worker {work:?}");
}

fn report_shutdown(
    network: std::io::Result<()>,
    regions: std::io::Result<()>,
    publish: std::io::Result<()>,
) -> Result<(), Box<dyn std::error::Error>> {
    let failures = [("UDP", network), ("region IO", regions), ("save", publish)]
        .into_iter()
        .filter_map(|(name, result)| result.err().map(|error| format!("{name}: {error}")))
        .collect::<Vec<_>>();
    if !failures.is_empty() {
        return Err(failures.join(", ").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io};

    #[test]
    fn local_room_requires_a_group_with_ids_and_a_usable_timeout() {
        let base = [
            "host",
            "--rules",
            "r",
            "--listen",
            "127.0.0.1:0",
            "--peer",
            "127.0.0.1:5001",
        ];
        let seat = ["--extra-seat", "127.0.0.1:0=127.0.0.1:5002"];
        let ids = ["--player-id", "500", "--player-id", "101"];
        let parse = |extra: &[&str], players: &[&str], opt: &[&str]| {
            Args::try_parse_from(base.iter().chain(extra).chain(players).chain(opt))
        };
        for n in ["0", "1"] {
            assert!(parse(&seat, &ids, &["--local-room", n]).is_err());
        }
        let opt = ["--local-room", "2"];
        assert!(parse(&[], &[], &opt).is_err());
        assert!(parse(&seat, &[], &opt).is_err());
        assert_eq!(parse(&seat, &ids, &opt).unwrap().local_room, Some(2));
        assert_eq!(parse(&seat, &ids, &[]).unwrap().local_room, None);
        assert!(
            parse(
                &seat,
                &ids,
                &[
                    "--local-room",
                    "60",
                    "--migrate-from-rules",
                    "s",
                    "--resume",
                    "a",
                    "--save",
                    "b"
                ]
            )
            .is_err()
        );
    }

    #[test]
    fn udp_shutdown_does_not_skip_the_final_save_or_hide_a_slot_collision() {
        let temp = tempfile::tempdir().unwrap();
        let rules = temp.path().join("rules.json");
        let bytes = include_bytes!("../tests/fixtures/rules.json");
        fs::write(&rules, bytes).unwrap();
        for flag in ["--save", "--save-world", "--checkpoint"] {
            for collision in [false, true] {
                let path = temp.path().join(format!("{flag}-{collision}.json"));
                let args = Args::parse_from([
                    "host",
                    "--rules",
                    rules.to_str().unwrap(),
                    "--ticks",
                    "1",
                    flag,
                    path.to_str().unwrap(),
                ]);
                let result = run(args, |_, game, _| {
                    assert_eq!(game.world().tick, 1);
                    if collision {
                        fs::write(&path, b"other slot").unwrap();
                    }
                    Err(io::Error::other("udp stopped"))
                });
                let message = result.unwrap_err().to_string();
                assert!(message.contains("UDP: udp stopped"), "{message}");
                assert_eq!(message.contains("save:"), collision, "{message}");
                if collision {
                    assert_eq!(fs::read(path).unwrap(), b"other slot");
                } else if flag == "--save-world" {
                    assert_eq!(save::load(&path).unwrap().tick, 1);
                } else {
                    let sim = Simulator::new(1).unwrap();
                    let (restored, _) =
                        session_save::open(Some(&path), true, bytes, &sim, None).unwrap();
                    assert_eq!(restored.world().tick, 1);
                }
            }
        }
    }
}
