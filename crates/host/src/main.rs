#![forbid(unsafe_code)]
mod group;
use clap::Parser;
use native_engine::{
    Simulator, World,
    inventory::actor::{MAX_RULES_BYTES, Scenario},
    simulation::Session,
};
use native_host::{
    checkpoint::Journal,
    regions::{self, Stream},
};
use native_host::{protocol::Inbox, save, udp::Udp};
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
    #[arg(long, requires="listen", value_parser=group::parse, conflicts_with_all=["checkpoint","save","load","resume","regions"])]
    extra_seat: Vec<(SocketAddr, SocketAddr)>,
    #[arg(long)]
    load: Option<PathBuf>,
    /// Immutable region index, shared by a new session and its replays.
    #[arg(long)]
    regions: Option<PathBuf>,
    #[arg(long)]
    save: Option<PathBuf>,
    /// Restore a complete standalone session instead of importing a world.
    #[arg(long, conflicts_with = "load")]
    resume: Option<PathBuf>,
    /// Persist the complete command stream, including unfinished actions.
    #[arg(long, conflicts_with = "save")]
    checkpoint: Option<PathBuf>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let data = save::read_bounded(&args.rules, MAX_RULES_BYTES as u64)?;
    let sim = Simulator::new(args.workers as usize)?;
    if !args.extra_seat.is_empty() {
        return group::run(&args, &sim, &data);
    }
    let (mut game, mut journal, mut stream) = if let Some(path) = &args.resume {
        let (journal, session, stream) =
            Journal::restore_with_regions(path, &data, &sim, args.regions.as_deref())?;
        (session, args.checkpoint.as_ref().map(|_| journal), stream)
    } else {
        let scenario =
            Scenario::load(&data).map_err(|e| format!("Invalid gameplay rules {e:?}"))?;
        let world = args
            .load
            .as_deref()
            .map(save::load)
            .transpose()?
            .unwrap_or_else(|| World::demo(42, 0));
        let session =
            Session::new(world, &scenario).map_err(|e| format!("Invalid starting state {e:?}"))?;
        let stream = args
            .regions
            .as_deref()
            .map(|p| Stream::open(p, session.world().obstacles.clone()))
            .transpose()?;
        let journal = args
            .checkpoint
            .as_ref()
            .map(|_| {
                let journal = Journal::new(session.world(), &data)?;
                match &stream {
                    Some(s) => journal.with_stream(s),
                    None => Ok(journal),
                }
            })
            .transpose()?;
        (session, journal, stream)
    };
    if game.world().tick.saturating_add(args.ticks) == u64::MAX {
        return Err("requested simulation would overflow the tick counter".into());
    }
    if let Some(j) = &journal {
        j.check_horizon(args.ticks, args.listen.is_some())?;
    }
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
        let cmd = inbox.take(now + 1);
        if let Some(j) = &mut journal {
            j.record(cmd)?;
        }
        let scene = regions::scene(stream.as_mut(), &game, cmd)?;
        game.step(&sim, now + 1, cmd, &scene)
            .map_err(|e| format!("Tick rejected {e:?}"))?;
        if let Some(net) = &endpoint
            && step < args.ticks
        {
            net.publish(&game.snapshot());
        }
    }
    if let Some(mut net) = endpoint.take() {
        net.finish_with(game.snapshot())?;
    }
    if let Some(loader) = stream.as_mut() {
        loader.finish()?;
        eprintln!("Region IO {:?}", loader.stats());
    }
    println!("{}", serde_json::to_string(&game.snapshot())?);
    if let Some((path, journal)) = args.checkpoint.zip(journal) {
        let mut writer = save::Writer::default();
        journal.submit(path, &mut writer)?;
        writer.finish()?;
    }
    if let Some(path) = args.save {
        let mut writer = save::Writer::default();
        writer.submit(path, game.into_world())?;
        writer.finish()?;
    }
    Ok(())
}
