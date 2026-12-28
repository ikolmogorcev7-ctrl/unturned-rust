//! Exercise the real session and region worker without sockets or frame pacing.
//! The short route reverses across the same seam every tick. The longer
//! route allows prefetch to run for several steps before the crossing.
#![forbid(unsafe_code)]
use clap::{Parser, ValueEnum};
use native_engine::{
    RegionCoordinate, Simulator, inventory::actor::MAX_RULES_BYTES, simulation::Command,
};
use native_host::{regions, save, session_save};
use native_metrics::{Samples, WARMUP, process};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{io, path::PathBuf, time::Instant};

#[derive(Debug, Clone, Copy, Serialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
enum Route {
    Seam,
    Walk,
}

impl Route {
    fn span(self) -> u64 {
        match self {
            Self::Seam => 1,
            Self::Walk => 28,
        }
    }
    fn input(self, tick: u64) -> Command {
        let moving = self.span();
        Command {
            axes: [
                if ((tick - 1) / moving).is_multiple_of(2) {
                    1000
                } else {
                    -1000
                },
                0,
            ],
            ..Default::default()
        }
    }
}

#[derive(Parser)]
struct Args {
    #[arg(long)]
    rules: PathBuf,
    #[arg(long)]
    regions: PathBuf,
    #[arg(long, value_enum)]
    route: Route,
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u8).range(1..=64))]
    workers: u8,
    /// Number of crossings after warmup. Keep the two measurement streams exact.
    #[arg(long,default_value_t=1024,value_parser=clap::value_parser!(u16).range(1..=2000))]
    crossings: u16,
    /// Require this many bodies to advance on every measured step.
    #[arg(long, default_value_t = 0)]
    falling: usize,
}

fn hash<T: Serialize>(state: &T) -> io::Result<String> {
    let mut digest = Sha256::new();
    serde_json::to_writer(&mut digest, state)?;
    Ok(format!("{:x}", digest.finalize()))
}

// Two endpoint scans outside the timing intervals verify that the same
// IDs are still in free fall. Counting work inside each interval is O(1).
fn falling_motion(
    game: &native_engine::simulation::Session,
    count: usize,
) -> Result<Vec<(u32, f32)>, Box<dyn std::error::Error>> {
    let mut heights = Vec::new();
    if let Some(ground) = game.completed().ground() {
        for (id, center, v) in ground.active_motion() {
            if !center.is_finite() || !v.is_finite() || v.y >= 0. {
                return Err(format!("body {id} is not falling").into());
            }
            heights.push((id, center.y));
        }
    }
    if heights.len() != count {
        return Err("incomplete falling population".into());
    }
    heights.sort_unstable_by_key(|&(id, _)| id);
    if heights.windows(2).any(|p| p[0].0 == p[1].0) {
        return Err("duplicate falling id".into());
    }
    Ok(heights)
}

fn step_updates(previous: &mut u64, total: u64, expected: usize, tick: u64) -> Result<u64, String> {
    let advanced = total.wrapping_sub(*previous);
    if advanced != expected as u64 {
        return Err(format!(
            "expected {expected} updated bodies at {tick}, got {advanced}"
        ));
    }
    *previous = total;
    Ok(advanced)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", measure(Args::parse())?);
    Ok(())
}

fn measure(args: Args) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let load = Instant::now();
    let rules = save::read_bounded(&args.rules, MAX_RULES_BYTES as u64)?;
    let sim = Simulator::new(args.workers as usize)?;
    if sim.workers() != usize::from(args.workers) {
        return Err("worker count differs from the requested configuration".into());
    }
    let (mut game, mut stream) =
        session_save::open(None, false, &rules, &sim, Some(&args.regions))?;
    let load_ms = load.elapsed().as_secs_f64() * 1000.;
    let stream = stream.as_mut().ok_or("no regions")?;
    let expected = u64::from(args.crossings);
    let ticks = expected * args.route.span();
    if ticks > native_metrics::EXACT as u64 {
        return Err("too many ticks".into());
    }
    let mut previous: Option<RegionCoordinate> = None;
    let mut windows = Samples::default();
    let mut times = Samples::default();
    let mut active_steps = 0u64;
    let mut previous_advanced = 0;
    let mut advanced_steps = 0u64;
    let mut initial = Vec::new();
    let mut baseline = stream.stats();
    // The heavy cohort is admitted in batches. Measure full occupancy only.
    let warmup = if args.falling > 0 {
        WARMUP.max(96)
    } else {
        WARMUP
    };
    for tick in 1..=warmup + ticks {
        let cmd = args.route.input(tick);
        let start = Instant::now();
        let scene = regions::scene(Some(stream), &game, cmd)?;
        let wait = start.elapsed();
        game.step(&sim, tick, cmd, &scene)
            .map_err(|why| io::Error::other(format!("step {tick}: {why:?}")))?;
        let elapsed = start.elapsed();
        let center = scene
            .regions
            .as_ref()
            .ok_or("missing region window")?
            .center();
        let switched = previous.replace(center).is_some_and(|p| p != center);
        if tick <= warmup {
            if tick == warmup {
                baseline = stream.stats();
                initial = falling_motion(&game, args.falling)?;
                previous_advanced = game.completed().ground().map_or(0, |g| g.advanced_total());
            }
            continue;
        }
        times.add(elapsed);
        if switched {
            windows.add(wait);
        }
        let ground = game.completed().ground();
        let (count, active, waiting) =
            ground.map_or((0, 0, 0), |g| (g.len(), g.awake(), g.waiting()));
        if (count, active, waiting) != (args.falling, args.falling, 0) {
            return Err(format!(
                "invalid falling population at {tick}: {active}/{count}, {waiting} pending"
            )
            .into());
        }
        let total = ground.map_or(0, |g| g.advanced_total());
        let advanced = step_updates(&mut previous_advanced, total, args.falling, tick)?;
        active_steps += active as u64;
        advanced_steps += advanced;
    }
    let stats = stream.stats();
    stream.finish()?;
    if windows.count() != expected
        || times.count() != ticks
        || stats.reads - baseline.reads != expected
        || stats.evictions - baseline.evictions != expected
        || stats.resident != 3
    {
        return Err(format!(
            "unexpected crossings {} of {expected}, before {baseline:?} after {stats:?}",
            windows.count()
        )
        .into());
    }
    let final_heights = falling_motion(&game, args.falling)?;
    for ((id, y), (final_id, final_y)) in initial.into_iter().zip(final_heights) {
        if final_id != id || final_y >= y {
            return Err(format!("body {id} did not descend over the measured interval").into());
        }
    }
    let memory = process::read().ok_or("no process counters")?;
    let mut index_hex = String::with_capacity(64);
    for b in stream.digest() {
        use std::fmt::Write;
        write!(&mut index_hex, "{b:02x}")?;
    }
    let summary = json!({
        "schema":1,"route":args.route,"workers":sim.workers(),
        "warmup":warmup, "ticks":game.world().tick,"load_ms":load_ms,
        "simulation_tick":times.finish(),"region_transition":windows.finish(),
        "reads":stats.reads-baseline.reads,"evictions":stats.evictions-baseline.evictions,
        "resident":stats.resident, "falling":args.falling, "worker_io":stream.work(),"active_steps":active_steps,
        "advanced_steps":advanced_steps,
        "process_memory":memory,
        "state_sha256":hash(&game.freeze())?,
        "rules_sha256":format!("{:x}",Sha256::digest(&rules)),
        "regions_sha256":index_hex,
    });
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skipped_and_doubled_steps_cannot_reuse_the_previous_sample() {
        let mut previous = u64::MAX - 511;
        assert_eq!(step_updates(&mut previous, 512, 1024, 97), Ok(1024));
        assert!(step_updates(&mut previous, 512, 1024, 98).is_err());
        assert!(step_updates(&mut previous, 2560, 1024, 98).is_err());
        assert_eq!(step_updates(&mut previous, 1536, 1024, 98), Ok(1024));
        assert_eq!(step_updates(&mut previous, 1536, 0, 99), Ok(0));
    }

    #[test]
    fn both_routes_reverse_without_accumulating_input() {
        for route in [Route::Seam, Route::Walk] {
            for i in 1..=route.span() {
                assert_eq!(route.input(i).axes, [1000, 0]);
                assert_eq!(route.input(i + route.span()).axes, [-1000, 0]);
                assert_eq!(route.input(i + 2 * route.span()).axes, [1000, 0]);
            }
        }
    }
}
