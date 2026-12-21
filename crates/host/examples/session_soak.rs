//! Deterministic session stress test, no device or private resources.
//! CI checks invariants. Timings are diagnostics for same-machine comparisons.
#![forbid(unsafe_code)]
use clap::Parser;
use native_engine::{
    Aabb, Simulator, World,
    inventory::actor::Scenario,
    simulation::{Command, Scene, Session, Snapshot},
};
use serde::Serialize;
use std::{error::Error, time::Instant};

#[derive(Parser)]
struct Args {
    #[arg(long, default_value_t=4096, value_parser=clap::value_parser!(u32).range(1..=65536))]
    bodies: u32,
    #[arg(long, default_value_t=4096, value_parser=clap::value_parser!(u32).range(1..=10000))]
    boxes: u32,
    #[arg(long, default_value_t=3600, value_parser=clap::value_parser!(u32).range(120..=216000))]
    ticks: u32,
    /// Recreate the test player at this interval. World tick, bodies and executor survive.
    #[arg(long, value_parser=clap::value_parser!(u32).range(120..=216000))]
    renew_every: Option<u32>,
}

#[derive(Serialize)]
struct Trial {
    workers: usize,
    bodies: u32,
    boxes: u32,
    ticks: u32,
    uses: usize,
    living_ticks: u32,
    renewals: u32,
    renewal_max_ns: u64,
    p50_ns: u64,
    p95_ns: u64,
    p99_ns: u64,
    max_ns: u64,
    total_ns: u64,
    checksum: u64,
    final_snapshot: Snapshot,
}

fn session_world(args: &Args) -> World {
    let mut w = World::demo(42, args.bodies as usize);
    let side = args.boxes.isqrt().max(1);
    // Keep spawn clear, exercise broad phase, player movement and body sweeps.
    w.obstacles = (0..args.boxes)
        .map(|i| {
            let x = (i % side) as f32 * 2. - side as f32 + 0.5;
            let z = (i / side) as f32 * 2. - side as f32 + 0.5;
            Aabb {
                min: [x, 0., z],
                max: [x + 0.45, 1.4, z + 0.45],
            }
        })
        .collect();
    w
}

fn input(tick: u32) -> Command {
    Command {
        axes: match (tick / 120) % 4 {
            0 => [1000, 0],
            1 => [0, 1000],
            2 => [-1000, 0],
            _ => [0, -1000],
        },
        jump: tick.is_multiple_of(113),
        slot: (tick == 1).then_some(2),
        primary: (40..=48).contains(&tick),
        ..Default::default()
    }
}

fn run(
    args: &Args,
    rules: &Scenario,
    workers: usize,
    reference: &mut Vec<(u64, Snapshot)>,
) -> Result<Trial, Box<dyn Error>> {
    let simulator = Simulator::new(workers)?;
    let mut game = Session::new(session_world(args), rules)
        .map_err(|e| format!("Invalid initial state {e:?}"))?;
    let scene = Scene::default();
    let mut samples = Vec::with_capacity(args.ticks as usize);
    let mut started = 0;
    let mut checkpoints = 0;
    let interval = args.renew_every.unwrap_or(args.ticks);
    let mut living_ticks = 0;
    let mut renewal_max_ns = 0;
    let mut renewals = 0;
    for tick in 1..=args.ticks {
        let local = (tick - 1) % interval + 1;
        if local == 1 && tick != 1 {
            let at = Instant::now();
            game = Session::new(game.into_world(), rules)
                .map_err(|e| format!("Failed to renew test player at {tick}: {e:?}"))?;
            renewal_max_ns = renewal_max_ns.max(u64::try_from(at.elapsed().as_nanos())?);
            renewals += 1;
        }
        let start = Instant::now();
        let event = game
            .step(&simulator, tick.into(), input(local), &scene)
            .map_err(|e| format!("Rejected command at tick {tick}: {e:?}"))?;
        let elapsed = u64::try_from(start.elapsed().as_nanos())?;
        living_ticks += u32::from(game.snapshot().vitals.health != 0);
        started += usize::from(event.started);
        if tick > 60 {
            samples.push(elapsed);
        }
        if tick.is_multiple_of(256) || tick == args.ticks {
            game.world().validate()?;
            let at = (game.world().checksum(), game.snapshot());
            if workers == 1 {
                reference.push(at);
            } else if reference.get(checkpoints) != Some(&at) {
                return Err(format!("Divergence at {tick} on {workers} workers").into());
            }
            checkpoints += 1;
        }
    }
    let expected = args.ticks.div_ceil(interval) as usize;
    if started != expected
        || renewals as usize + 1 != expected
        || game.snapshot().revision == 0
        || checkpoints != reference.len()
        || (args.renew_every.is_some() && living_ticks != args.ticks)
    {
        return Err(format!("Incomplete run, {started}/{expected} uses and {living_ticks} living ticks on {workers} workers").into());
    }
    samples.sort_unstable();
    let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    Ok(Trial {
        bodies: args.bodies,
        boxes: args.boxes,
        workers,
        ticks: args.ticks,
        uses: started,
        living_ticks,
        renewals,
        renewal_max_ns,
        p50_ns: percentile(50),
        p95_ns: percentile(95),
        p99_ns: percentile(99),
        max_ns: percentile(100),
        total_ns: samples
            .iter()
            .try_fold(0u64, |acc, &v| acc.checked_add(v))
            .ok_or("time overflow")?,
        checksum: game.world().checksum(),
        final_snapshot: game.snapshot(),
    })
}
fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    if u64::from(args.bodies) * u64::from(args.ticks) * 4 > 4_000_000_000 {
        return Err("Work budget exceeded".into());
    }
    if args
        .renew_every
        .is_some_and(|n| !args.ticks.is_multiple_of(n))
    {
        return Err("Supply a whole number of test player lifetimes".into());
    }
    let rules = Scenario::load(include_bytes!("../tests/fixtures/rules.json"))
        .map_err(|e| format!("Fixture error {e:?}"))?;
    let mut reference = Vec::with_capacity(args.ticks.div_ceil(256) as usize);
    for workers in [1, 2, 4, 8] {
        let result = run(&args, &rules, workers, &mut reference)?;
        println!("{}", serde_json::to_string(&result)?);
    }
    Ok(())
}
