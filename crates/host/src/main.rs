#![forbid(unsafe_code)]
use clap::Parser;
use native_engine::{
    Simulator, World,
    inventory::actor::{MAX_RULES_BYTES, Scenario},
    simulation::{Scene, Session},
};
use native_host::checkpoint::Journal;
use native_host::{protocol::Inbox, save, udp::Udp};
use std::{
    net::SocketAddr,
    path::PathBuf,
    time::{Duration, Instant},
};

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
    #[arg(long)]
    load: Option<PathBuf>,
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
    let (mut game, mut journal) = if let Some(path) = &args.resume {
        let (journal, session) = Journal::restore(path, &data, &sim)?;
        (session, args.checkpoint.as_ref().map(|_| journal))
    } else {
        let scenario =
            Scenario::load(&data).map_err(|e| format!("Invalid gameplay rules {e:?}"))?;
        let world = args
            .load
            .as_deref()
            .map(save::load)
            .transpose()?
            .unwrap_or_else(|| World::demo(42, 0));
        let journal = args
            .checkpoint
            .as_ref()
            .map(|_| Journal::new(&world, &data))
            .transpose()?;
        (
            Session::new(world, &scenario).map_err(|e| format!("Invalid starting state {e:?}"))?,
            journal,
        )
    };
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
            let deadline = start + Duration::from_nanos(step * 1_000_000_000 / 60);
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            net.drain(now, &mut inbox);
        }
        let cmd = inbox.take(now + 1);
        if let Some(j) = &mut journal {
            j.record(cmd)?;
        }
        game.step(&sim, now + 1, cmd, &Scene::default())
            .map_err(|e| format!("Tick rejected {e:?}"))?;
        if let Some(net) = &endpoint {
            net.publish(&game.snapshot());
        }
    }
    if let Some(mut net) = endpoint.take() {
        net.finish()?;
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
