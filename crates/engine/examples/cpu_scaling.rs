//! CPU-001: serial/Rayon scheduling baseline for the existing AoS demo bodies.
//! No Vulkan, original assets, AI, layout changes or profiling dependencies.

use native_engine::{Body, Simulator, World};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    error::Error,
    fs::OpenOptions,
    io::Write,
    mem::size_of,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

const MAX_BODIES: usize = 1_000_000;
const MAX_LIST: usize = 8;
const MAX_TICKS: usize = 60_000;
const MAX_WARMUP: usize = 10_000;
const MAX_REPEATS: usize = 31;
const MAX_BODY_STEPS: u128 = 20_000_000_000;
const HELP: &str = "CPU-001 AoS/demo/floor scheduling baseline (no AI or Vulkan)\n\
Usage: cpu_scaling [--seed U64] [--bodies 64,4096,65536] [--workers 1,2,4,8]\n\
  [--warmup 120] [--ticks 600] [--repeats 7] [--report NEW.json]\n\
Serial execution is always included. Existing reports are never overwritten.\n\
Bounds: bodies 1..1000000, at most 8 cases/list, workers 1..64, ticks 1..60000,\n\
warmup 0..10000, repeats 1..31, estimated matrix <=20000000000 body updates.\n\
Only Simulator::step/step_serial is timed. Checks, resets and pool creation are excluded.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct Args {
    seed: u64,
    bodies: Vec<usize>,
    workers: Vec<usize>,
    warmup: usize,
    ticks: usize,
    repeats: usize,
    report: Option<PathBuf>,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            seed: 42,
            bodies: vec![64, 4096, 65536],
            workers: vec![1, 2, 4, 8],
            warmup: 120,
            ticks: 600,
            repeats: 7,
            report: None,
        }
    }
}

enum Request {
    Help(&'static str),
    Run(Args),
}

fn parse_args(values: &[String]) -> Result<Request, String> {
    if values.len() == 1 && matches!(values[0].as_str(), "--help" | "-h") {
        return Ok(Request::Help(HELP));
    }
    let mut args = Args::default();
    let mut seen = BTreeSet::new();
    let (pairs, remainder) = values.as_chunks::<2>();
    for pair in pairs {
        let flag = pair[0].as_str();
        if !seen.insert(flag) {
            return Err(format!("repeated option {flag}"));
        }
        let value = &pair[1];
        match flag {
            "--seed" => {
                args.seed = value
                    .parse()
                    .map_err(|_| "seed must be an unsigned 64-bit integer")?
            }
            "--bodies" => args.bodies = parse_list(value, MAX_BODIES, "bodies")?,
            "--workers" => args.workers = parse_list(value, 64, "workers")?,
            "--warmup" => args.warmup = parse_number(value, 0, MAX_WARMUP, "warmup")?,
            "--ticks" => args.ticks = parse_number(value, 1, MAX_TICKS, "ticks")?,
            "--repeats" => args.repeats = parse_number(value, 1, MAX_REPEATS, "repeats")?,
            "--report" if !value.is_empty() => args.report = Some(PathBuf::from(value)),
            _ => {
                return Err(format!(
                    "unknown option or invalid value: {flag}; use --help"
                ));
            }
        }
    }
    if !remainder.is_empty() {
        return Err("each option requires a value; use --help".into());
    }
    // Include lockstep serial verification, warmups and every timed trial.
    // The limit bounds accidental extreme combinations rather than just each
    // individually valid CLI number. All arithmetic is widened before use.
    let body_steps = args.bodies.iter().map(|&n| n as u128).sum::<u128>()
        * (args.warmup + args.ticks) as u128
        * ((args.workers.len() + 1) as u128 * (args.repeats + 2) as u128 + 1);
    if body_steps > MAX_BODY_STEPS {
        return Err("estimated benchmark work exceeds 20000000000 body updates; reduce counts/ticks/repeats".into());
    }
    Ok(Request::Run(args))
}

fn parse_number(value: &str, low: usize, high: usize, name: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .ok()
        .filter(|n| (low..=high).contains(n))
        .ok_or_else(|| format!("{name} must be an integer in {low}..={high}"))
}

fn parse_list(value: &str, high: usize, name: &str) -> Result<Vec<usize>, String> {
    let values: Vec<_> = value
        .split(',')
        .map(|s| parse_number(s, 1, high, name))
        .collect::<Result<_, _>>()?;
    if values.len() > MAX_LIST {
        return Err(format!("{name} accepts at most {MAX_LIST} cases"));
    }
    if values.iter().copied().collect::<BTreeSet<_>>().len() != values.len() {
        return Err(format!("{name} contains duplicate cases"));
    }
    Ok(values)
}

#[derive(Clone, Copy)]
enum Mode {
    Serial,
    Parallel(usize),
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Serial => "serial",
            Self::Parallel(_) => "rayon",
        }
    }
    fn workers(self) -> usize {
        match self {
            Self::Serial => 0,
            Self::Parallel(n) => n,
        }
    }
}

enum Executor {
    Serial,
    Parallel(Simulator),
}

impl Executor {
    fn new(mode: Mode) -> Result<Self, Box<dyn Error>> {
        Ok(match mode {
            Mode::Serial => Self::Serial,
            Mode::Parallel(n) => Self::Parallel(Simulator::new(n)?),
        })
    }
    fn step(&self, world: &mut World) {
        match self {
            Self::Serial => Simulator::step_serial(world),
            Self::Parallel(sim) => sim.step(world),
        }
    }
    fn workers(&self) -> usize {
        match self {
            Self::Serial => 0,
            Self::Parallel(sim) => sim.workers(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
struct Summary {
    min_us: f64,
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    max_us: f64,
    mean_us: f64,
    total_ms: f64,
}

fn summarize(values: &mut [f64]) -> Summary {
    values.sort_unstable_by(f64::total_cmp);
    let percentile = |p: f64| {
        values[((p * values.len() as f64).ceil() as usize)
            .saturating_sub(1)
            .min(values.len() - 1)]
    };
    let sum = values.iter().sum::<f64>();
    Summary {
        min_us: values[0],
        p50_us: percentile(0.5),
        p95_us: percentile(0.95),
        p99_us: percentile(0.99),
        max_us: values[values.len() - 1],
        mean_us: sum / values.len() as f64,
        total_ms: sum / 1000.0,
    }
}

#[derive(Serialize)]
struct Trial {
    repeat: usize,
    order_in_repeat: usize,
    actual_workers: usize,
    pool_creation_ms: f64,
    ticks: Summary,
    final_checksum: u64,
}

#[derive(Serialize)]
struct RepeatMedian {
    p50_us: f64,
    p95_us: f64,
    p99_us: f64,
    fastest_repeat_ms: f64,
    slowest_repeat_ms: f64,
}

#[derive(Serialize)]
struct ModeReport {
    execution: &'static str,
    configured_workers: usize,
    verified_ticks: usize,
    trials: Vec<Trial>,
    repeat_median: Option<RepeatMedian>,
}

#[derive(Serialize)]
struct CaseReport {
    bodies: usize,
    obstacles: usize,
    body_storage_bytes: usize,
    initial_checksum: u64,
    warmup_checksum: u64,
    expected_final_checksum: u64,
    modes: Vec<ModeReport>,
}

#[derive(Serialize)]
struct Environment {
    os: &'static str,
    arch: &'static str,
    logical_parallelism: Option<usize>,
    processor_identifier: Option<String>,
    revision: Option<String>,
    dirty_worktree: Option<bool>,
}

#[derive(Serialize)]
struct Report {
    schema: u32,
    objective: &'static str,
    fixture: &'static str,
    layout: &'static str,
    body_size_bytes: usize,
    physics_reference: &'static str,
    timing_scope: &'static str,
    quantile_method: &'static str,
    allocations_measured: bool,
    config: Args,
    environment: Environment,
    empty_instant_pair: Summary,
    cases: Vec<CaseReport>,
}

fn git_text(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn environment() -> Environment {
    Environment {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        logical_parallelism: std::thread::available_parallelism().ok().map(usize::from),
        processor_identifier: std::env::var("PROCESSOR_IDENTIFIER").ok(),
        revision: git_text(&["rev-parse", "HEAD"]),
        dirty_worktree: git_text(&["status", "--porcelain"]).map(|text| !text.is_empty()),
    }
}

/// Compare the complete state, including signed-zero bit patterns, in stable
/// storage order. A checksum alone is deliberately not the correctness oracle.
fn same_state(a: &World, b: &World) -> bool {
    a.version == b.version
        && a.tick == b.tick
        && a.bodies.len() == b.bodies.len()
        && a.obstacles.len() == b.obstacles.len()
        && a.bodies.iter().zip(&b.bodies).all(|(a, b)| {
            a.position
                .iter()
                .chain(&a.velocity)
                .zip(b.position.iter().chain(&b.velocity))
                .all(|(a, b)| a.to_bits() == b.to_bits())
        })
        && a.obstacles.iter().zip(&b.obstacles).all(|(a, b)| {
            a.min
                .iter()
                .chain(&a.max)
                .zip(b.min.iter().chain(&b.max))
                .all(|(a, b)| a.to_bits() == b.to_bits())
        })
}

fn verify(mode: Mode, initial: &World, ticks: usize) -> Result<(), Box<dyn Error>> {
    let executor = Executor::new(mode)?;
    let mut reference = initial.clone();
    let mut candidate = initial.clone();
    for tick in 0..ticks {
        Simulator::step_serial(&mut reference);
        executor.step(&mut candidate);
        if !same_state(&reference, &candidate) || reference.checksum() != candidate.checksum() {
            return Err(format!(
                "state mismatch in {} workers={} after tick {}",
                mode.name(),
                mode.workers(),
                tick + 1
            )
            .into());
        }
    }
    Ok(())
}

fn run(args: Args) -> Result<Report, Box<dyn Error>> {
    if let Some(path) = &args.report
        && path.try_exists()?
    {
        return Err(format!("report already exists: {}", path.display()).into());
    }
    let mut empty_samples = Vec::with_capacity(1000);
    for _ in 0..1000 {
        let start = Instant::now();
        empty_samples.push(start.elapsed().as_secs_f64() * 1e6);
    }
    let mut report = Report {
        schema: 1,
        objective: "CPU-001 scheduling baseline; no speedup or FPS guarantee",
        fixture: "World::demo; infinite floor; no obstacles, body-body collisions, AI, original assets or Vulkan",
        layout: "current AoS position[3]+velocity[3]",
        body_size_bytes: size_of::<Body>(),
        physics_reference: "serial execution of shared arithmetic kernel, not an independent physics implementation",
        timing_scope: "one step including normal Rayon dispatch; excludes pool creation/drop, warmup, world cloning, checksums, full-state checks, statistics and I/O",
        quantile_method: "nearest rank; per-repeat distributions and median of repeat quantiles; empty Instant overhead reported, never subtracted",
        allocations_measured: false,
        environment: environment(),
        empty_instant_pair: summarize(&mut empty_samples),
        config: args.clone(),
        cases: Vec::new(),
    };
    let modes: Vec<_> = std::iter::once(Mode::Serial)
        .chain(args.workers.iter().copied().map(Mode::Parallel))
        .collect();
    for &count in &args.bodies {
        eprintln!("CPU-001: bodies={count}, verifying {} modes", modes.len());
        let initial = World::demo(args.seed, count);
        initial.validate()?;
        for &mode in &modes {
            verify(mode, &initial, args.warmup + args.ticks)?;
        }
        let mut warm = initial.clone();
        for _ in 0..args.warmup {
            Simulator::step_serial(&mut warm);
        }
        let mut expected = warm.clone();
        for _ in 0..args.ticks {
            Simulator::step_serial(&mut expected);
        }
        let mut case = CaseReport {
            bodies: count,
            obstacles: initial.obstacles.len(),
            body_storage_bytes: count * size_of::<Body>(),
            initial_checksum: initial.checksum(),
            warmup_checksum: warm.checksum(),
            expected_final_checksum: expected.checksum(),
            modes: modes
                .iter()
                .map(|mode| ModeReport {
                    execution: if mode.workers() != 0 && Simulator::inline_step(&initial) {
                        "inline"
                    } else {
                        mode.name()
                    },
                    configured_workers: mode.workers(),
                    verified_ticks: args.warmup + args.ticks,
                    trials: Vec::with_capacity(args.repeats),
                    repeat_median: None,
                })
                .collect(),
        };
        // Rotate trial order. Only one dedicated pool is alive in each trial;
        // construction/destruction and world resets are outside tick timing.
        for repeat in 0..args.repeats {
            for order in 0..modes.len() {
                let index = (repeat + order) % modes.len();
                let mode = modes[index];
                eprintln!(
                    "CPU-001: bodies={count} repeat={}/{} {} workers={}",
                    repeat + 1,
                    args.repeats,
                    mode.name(),
                    mode.workers()
                );
                let pool_start = Instant::now();
                let executor = Executor::new(mode)?;
                let pool_creation_ms = pool_start.elapsed().as_secs_f64() * 1000.0;
                let mut world = initial.clone();
                for _ in 0..args.warmup {
                    executor.step(&mut world);
                }
                if !same_state(&world, &warm) {
                    return Err("warmup state mismatch".into());
                }
                let mut samples = Vec::with_capacity(args.ticks);
                for _ in 0..args.ticks {
                    let start = Instant::now();
                    executor.step(&mut world);
                    let elapsed = start.elapsed();
                    samples.push(elapsed.as_secs_f64() * 1e6);
                }
                if !same_state(&world, &expected) {
                    return Err("timed trial final state mismatch".into());
                }
                case.modes[index].trials.push(Trial {
                    repeat,
                    order_in_repeat: order,
                    actual_workers: executor.workers(),
                    pool_creation_ms,
                    ticks: summarize(&mut samples),
                    final_checksum: world.checksum(),
                });
            }
        }
        for mode in &mut case.modes {
            let mut p50: Vec<_> = mode.trials.iter().map(|t| t.ticks.p50_us).collect();
            let mut p95: Vec<_> = mode.trials.iter().map(|t| t.ticks.p95_us).collect();
            let mut p99: Vec<_> = mode.trials.iter().map(|t| t.ticks.p99_us).collect();
            mode.repeat_median = Some(RepeatMedian {
                p50_us: summarize(&mut p50).p50_us,
                p95_us: summarize(&mut p95).p50_us,
                p99_us: summarize(&mut p99).p50_us,
                fastest_repeat_ms: mode
                    .trials
                    .iter()
                    .map(|t| t.ticks.total_ms)
                    .fold(f64::INFINITY, f64::min),
                slowest_repeat_ms: mode
                    .trials
                    .iter()
                    .map(|t| t.ticks.total_ms)
                    .fold(0.0, f64::max),
            });
        }
        report.cases.push(case);
    }
    Ok(report)
}

/// Serialize before opening; exclusive creation never truncates an earlier
/// report, including a file created after the preflight existence check.
fn save_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(not(test))]
fn main() -> Result<(), Box<dyn Error>> {
    let values: Vec<_> = std::env::args().skip(1).collect();
    let args = match parse_args(&values)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?
    {
        Request::Help(text) => {
            println!("{text}");
            return Ok(());
        }
        Request::Run(args) => args,
    };
    let report = run(args)?;
    let bytes = serde_json::to_vec_pretty(&report)?;
    if let Some(path) = &report.config.report {
        save_new(path, &bytes)?;
    }
    println!("{}", String::from_utf8(bytes)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn defaults_and_help_describe_the_fixed_baseline() {
        let Request::Run(parsed) = parse_args(&[]).unwrap() else {
            panic!("expected run")
        };
        assert_eq!(parsed, Args::default());
        let Request::Help(text) = parse_args(&args(&["--help"])).unwrap() else {
            panic!("expected help")
        };
        assert!(text.contains("Serial execution is always included"));
    }

    #[test]
    fn cli_rejects_invalid_unbounded_duplicate_and_excessive_work() {
        for values in [
            vec!["--workers", "0"],
            vec!["--workers", "65"],
            vec!["--workers", "1,1"],
            vec!["--bodies", "0"],
            vec!["--bodies", "1000001"],
            vec!["--bodies", "1,,2"],
            vec!["--bodies", "1,2,3,4,5,6,7,8,9"],
            vec!["--ticks", "0"],
            vec!["--ticks", "60001"],
            vec!["--warmup", "10001"],
            vec!["--repeats", "32"],
            vec!["--seed", "-1"],
            vec!["--report"],
            vec!["--unknown", "1"],
            vec!["--seed", "1", "--seed", "2"],
            vec!["--bodies", "1000000", "--ticks", "60000"],
        ] {
            assert!(parse_args(&args(&values)).is_err(), "{values:?}");
        }
    }

    #[test]
    fn percentile_nearest_rank_keeps_tail_outliers_visible() {
        let mut values: Vec<_> = (1..=100).rev().map(f64::from).collect();
        let result = summarize(&mut values);
        assert_eq!(
            (
                result.min_us,
                result.p50_us,
                result.p95_us,
                result.p99_us,
                result.max_us
            ),
            (1.0, 50.0, 95.0, 99.0, 100.0)
        );
        assert_eq!(result.mean_us, 50.5);
    }

    #[test]
    fn bitwise_oracle_detects_signed_zero_and_obstacle_changes() {
        let a = World::demo(42, 1);
        let mut b = a.clone();
        b.bodies[0].velocity[1] = -0.0;
        assert!(!same_state(&a, &b));
        b = a.clone();
        b.obstacles.push(native_engine::Aabb {
            min: [-1.0; 3],
            max: [1.0; 3],
        });
        assert!(!same_state(&a, &b));
    }

    #[test]
    fn smoke_report_has_verified_trials_and_rotated_order() {
        let report = run(Args {
            bodies: vec![4],
            workers: vec![1, 2],
            warmup: 2,
            ticks: 4,
            repeats: 2,
            ..Args::default()
        })
        .unwrap();
        assert_eq!(report.cases.len(), 1);
        let case = &report.cases[0];
        assert_eq!(case.modes.len(), 3);
        for mode in &case.modes {
            assert_eq!(mode.verified_ticks, 6);
            assert_eq!(mode.trials.len(), 2);
            for trial in &mode.trials {
                assert_eq!(trial.final_checksum, case.expected_final_checksum);
                assert_eq!(trial.actual_workers, mode.configured_workers);
                assert!(trial.ticks.p99_us.is_finite());
            }
        }
        assert_eq!(case.modes[0].trials[0].order_in_repeat, 0);
        assert_eq!(case.modes[0].trials[1].order_in_repeat, 2);
        serde_json::to_vec(&report).unwrap();
    }

    #[test]
    fn report_exclusive_creation_refuses_overwrite_without_truncating() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "native-cpu-001-{}-{nonce}.json",
            std::process::id()
        ));
        save_new(&path, b"first report").unwrap();
        assert_eq!(
            save_new(&path, b"second").unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"first report");
        let error = run(Args {
            report: Some(path.clone()),
            ..Args::default()
        })
        .err()
        .unwrap()
        .to_string();
        assert!(error.contains("already exists"));
        std::fs::remove_file(path).unwrap();
    }
}
