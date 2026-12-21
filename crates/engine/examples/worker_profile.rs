//! Instrument the real body kernel in fixed chunks on the shared Rayon pool.
//! Per-worker elapsed times overlap and include instrumentation. Compare
//! end-to-end costs using obstacle_scaling, not the sum of these samples.
use native_engine::{Body, BoxSource, Simulator, World, integrate_body};
use std::time::Instant;

const GRAIN: usize = 64;
struct Block<'a> {
    bodies: &'a mut [Body],
    worker: usize,
    ns: u64,
}
#[derive(Default)]
struct Lane {
    bodies: usize,
    times: Vec<u64>,
}

fn profile(
    workers: usize,
    bodies: usize,
    ticks: usize,
) -> Result<(u64, Vec<Lane>), Box<dyn std::error::Error>> {
    let sim = Simulator::new(workers)?;
    let mut world = World::demo(42, bodies);
    let mut reference = world.clone();
    let mut lanes: Vec<_> = (0..workers).map(|_| Lane::default()).collect();
    let boxes = world.obstacles.view();
    let mut blocks: Vec<_> = world
        .bodies
        .chunks_mut(GRAIN)
        .map(|bodies| Block {
            bodies,
            worker: usize::MAX,
            ns: 0,
        })
        .collect();
    for tick in 0..ticks + 5 {
        // Only disjoint mutable ranges are passed to workers. Aggregate
        // samples and compare to the uninstrumented session after the barrier.
        sim.executor()
            .for_each_indexed(&mut blocks, 2, 1, |_, block| {
                block.worker = rayon::current_thread_index().unwrap_or(0);
                let start = Instant::now();
                for body in block.bodies.iter_mut() {
                    integrate_body(body, boxes);
                }
                block.ns = start.elapsed().as_nanos().try_into().unwrap_or(u64::MAX);
            });
        sim.step(&mut reference);
        for (block, expected) in blocks.iter().zip(reference.bodies.chunks(GRAIN)) {
            assert_eq!(block.bodies, expected);
            if tick >= 5 {
                let lane = &mut lanes[block.worker];
                lane.bodies += block.bodies.len();
                lane.times.push(block.ns);
            }
        }
    }
    assert_eq!(
        lanes.iter().map(|l| l.bodies).sum::<usize>(),
        bodies * ticks
    );
    Ok((reference.checksum(), lanes))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut expected = None;
    println!("workers,lane,bodies,chunks,p50_ns,p95_ns,p99_ns,checksum");
    for workers in [1, 2, 4, 8] {
        let (checksum, lanes) = profile(workers, 4096, 240)?;
        assert_eq!(*expected.get_or_insert(checksum), checksum);
        for (i, mut lane) in lanes.into_iter().enumerate() {
            lane.times.sort_unstable();
            let n = lane.times.len();
            let at = |p: usize| {
                if n == 0 {
                    0
                } else {
                    lane.times[(n * p).div_ceil(100) - 1]
                }
            };
            println!(
                "{workers},{i},{},{n},{},{},{},{checksum}",
                lane.bodies,
                at(50),
                at(95),
                at(99)
            );
        }
    }
    Ok(())
}

#[test]
fn instrumented_chunks_include_the_tail_and_match_production() {
    for count in [1, 2, 4, 8] {
        let (_, lanes) = profile(count, GRAIN * 5 + 1, 4).unwrap();
        assert_eq!(lanes.iter().map(|s| s.times.len()).sum::<usize>(), 24);
        assert_eq!(
            lanes.iter().map(|s| s.bodies).sum::<usize>(),
            4 * (GRAIN * 5 + 1)
        );
    }
}
