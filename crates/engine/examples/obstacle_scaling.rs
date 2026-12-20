//! CPU only. Compare the same body and obstacle data across scheduling modes.
//! Timings exclude creation, state comparison, checksums and the initial warmup.
use native_engine::{Aabb, Simulator, World};
use std::{hint::black_box, time::Instant};

fn main() {
    const MODES: [usize; 5] = [0, 1, 2, 4, 8];
    println!("bodies,boxes,workers,p50_ns,p95_ns,p99_ns,max_ns,checksum");
    for (count, boxes) in [(0, 23), (64, 0), (4096, 23), (1024, 256)] {
        let mut start = World::demo(42, count);
        for i in 0..boxes {
            let x = (i % 16) as f32 * 4. - 32.;
            let z = (i / 16) as f32 * 4. - 32.;
            start.obstacles.push(Aabb {
                min: [x, 0., z],
                max: [x + 1., 3., z + 1.],
            });
        }
        let mut expected = start.clone();
        let mut reference = Vec::new();
        for _ in 0..125 {
            Simulator::step_serial(&mut expected);
            reference.push(expected.checksum());
        }
        let mut samples = MODES.map(|_| Vec::with_capacity(500));
        for repeat in 0..5 {
            for n in 0..MODES.len() {
                let i = (n + repeat) % MODES.len();
                let sim = (i != 0).then(|| Simulator::new(MODES[i]).unwrap());
                let mut world = start.clone();
                for (tick, hash) in reference.iter().enumerate() {
                    let t = Instant::now();
                    match &sim {
                        None => Simulator::step_serial(black_box(&mut world)),
                        Some(pool) => pool.step(black_box(&mut world)),
                    }
                    let ns = t.elapsed().as_nanos();
                    assert_eq!(&world.checksum(), hash, "tick {tick}, workers {}", MODES[i]);
                    if tick >= 25 {
                        samples[i].push(ns);
                    }
                }
                assert_eq!(world, expected);
            }
        }
        for (workers, mut ticks) in MODES.into_iter().zip(samples) {
            ticks.sort_unstable();
            println!(
                "{count},{boxes},{workers},{},{},{},{},{}",
                ticks[249],
                ticks[474],
                ticks[494],
                ticks[499],
                expected.checksum()
            );
        }
    }
}
