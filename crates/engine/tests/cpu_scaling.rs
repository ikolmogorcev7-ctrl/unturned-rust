// Keep the example's CLI/report contract tests in the normal `cargo test`
// suite as well as `cargo test --example cpu_scaling`.
#[path = "../examples/cpu_scaling.rs"]
mod benchmark_contract;

use native_engine::{Aabb, Simulator, World};

#[test]
fn true_serial_matches_all_worker_counts_at_every_tick_with_obstacles() {
    for seed in [0, 42, u64::MAX] {
        let mut initial = World::demo(seed, 257);
        initial.obstacles = vec![
            Aabb {
                min: [-0.1, 0.0, -15.0],
                max: [0.1, 8.0, 15.0],
            },
            Aabb {
                min: [-15.0, 0.0, -0.1],
                max: [15.0, 6.0, 0.1],
            },
            Aabb {
                min: [-3.0, 0.0, -3.0],
                max: [3.0, 1.5, 3.0],
            },
        ]
        .into();
        for (index, body) in initial.bodies.iter_mut().enumerate() {
            body.velocity = [
                (index % 3) as f32 * 4.0 - 4.0,
                -7.0,
                (index % 5) as f32 * 3.0 - 6.0,
            ];
        }
        initial.validate().unwrap();
        for workers in [1, 2, 4, 8] {
            let sim = Simulator::new(workers).unwrap();
            let mut reference = initial.clone();
            let mut actual = initial.clone();
            for tick in 0..120 {
                Simulator::step_serial(&mut reference);
                sim.step(&mut actual);
                assert_eq!(
                    reference, actual,
                    "seed {seed}, workers {workers}, tick {tick}"
                );
                assert_eq!(reference.checksum(), actual.checksum());
            }
        }
    }
}

#[test]
fn serial_reference_preserves_empty_world_and_exhausted_tick_guard() {
    let mut world = World::demo(0, 0);
    Simulator::step_serial(&mut world);
    assert_eq!(world.tick, 1);
    world.tick = u64::MAX - 1;
    let old = world.clone();
    Simulator::step_serial(&mut world);
    assert_eq!(world, old);
}
