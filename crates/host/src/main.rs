#![forbid(unsafe_code)]
mod group;
use clap::Parser;
use native_engine::{
    Simulator, World,
    inventory::actor::{MAX_RULES_BYTES, Scenario},
};
use native_host::{protocol::Inbox, save, udp::Udp};
use native_host::{regions, session_save};
use sha2::{Digest, Sha256};
use std::{net::SocketAddr, path::PathBuf, time::Instant};

/// Standalone 60 Hz simulation. No display, sound device or art files required.
#[derive(Parser)]
struct Args {
    #[arg(long)]
    rules: PathBuf,
    #[arg(long,default_value_t=600,value_parser=clap::value_parser!(u64).range(1..=5_184_000))]
    ticks: u64,
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u8).range(1..=64))]
    workers: u8,
    #[arg(long, requires = "peer")]
    listen: Option<SocketAddr>,
    #[arg(long, requires = "listen")]
    peer: Option<SocketAddr>,
    /// Additional player on this machine. Repeat LISTEN=PEER up to seven times.
    #[arg(long, requires="listen", value_parser=group::parse, conflicts_with_all=["checkpoint","save","save_world","load","resume","regions"])]
    extra_seat: Vec<(SocketAddr, SocketAddr)>,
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
    let args = Args::parse();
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
        return group::run(&args, &sim, &data);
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
    game.world().checked_end_tick(args.ticks)?;
    let dest = args.checkpoint.or(args.save);
    let mut writer = save::Writer::from_plan(plan);
    let digest = Sha256::digest(&data).into();
    let mut endpoint = args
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
        let scene = regions::scene(stream.as_mut(), &game, cmd)?;
        game.step(&sim, now + 1, cmd, &scene)
            .map_err(|e| format!("Tick {} rejected {e:?}", now + 1))?;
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
    if let Some(mut net) = endpoint.take() {
        net.finish_with(game.snapshot())?;
        net.peers()[0].report(0, &inbox);
    }
    if let Some(loader) = stream.as_mut() {
        loader.finish()?;
        eprintln!("Region IO {:?}", loader.stats());
    }
    let summary = serde_json::to_string(&game.snapshot())?;
    writer.finish()?;
    if let Some(path) = dest {
        session_save::submit(&mut writer, path, &game, digest, stream.as_ref())?;
    } else if let Some(path) = args.save_world {
        writer.submit(path, game.into_world())?;
    }
    writer.finish()?;
    println!("{summary}");
    Ok(())
}
