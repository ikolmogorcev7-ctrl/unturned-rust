//! Release-only scaling probe. No terrain, window, GPU or audio.
//! Each batch starts in the same pose and simulates 16 diagonal ticks.
use native_engine::{Aabb, Player, PlayerInput};
use std::{hint::black_box, time::Instant};

const TICKS: usize = 16;
const SAMPLES: usize = 101;

fn walk(boxes: &(impl native_engine::BoxSource + ?Sized)) -> Player {
    let mut player = Player::spawn([0.; 3]);
    let input = PlayerInput {
        wish_direction: [1., -1.],
        ..PlayerInput::default()
    };
    for _ in 0..TICKS {
        player.step(input, boxes);
    }
    player
}

fn main() {
    println!("scenario,boxes,source,build_ns,p50_ns_per_tick,p95_ns_per_tick,p99_ns_per_tick");
    for scenario in ["free", "slide", "district"] {
        let wall = scenario != "free";
        let mut boxes = Vec::new();
        if wall {
            boxes.push(Aabb {
                min: [0.6, 0., -3.],
                max: [0.7, 3., 3.],
            });
        }
        let reference = walk(&boxes);
        assert_eq!(reference.position[0] < 0.3, wall);
        for count in [boxes.len(), 23, 256, 1024, 10000] {
            while boxes.len() < count {
                let (x, z) = if scenario == "district" {
                    // Four enclosing blocks with overlapping bounds and a clear aisle.
                    let n = boxes.len() - 1;
                    let x = 1.5 + 0.125 * ((n / 4) % 50) as f32;
                    let z = 1.5 + 0.125 * (n / 200) as f32;
                    (
                        if n & 1 == 0 { x } else { -x - 1. },
                        if n & 2 == 0 { z } else { -z - 1. },
                    )
                } else {
                    (
                        5. + 2. * (boxes.len() % 100) as f32,
                        5. + 2. * (boxes.len() / 100) as f32,
                    )
                };
                boxes.push(Aabb {
                    min: [x, 0., z],
                    max: [x + 1., 2., z + 1.],
                });
            }
            let set = native_engine::Obstacles::from(boxes.clone());
            let start = Instant::now();
            let _ = black_box(native_engine::BoxSource::view(&set));
            let build = start.elapsed().as_nanos();
            for scanned in [true, false] {
                let (mode, build_ns, source): (&str, u128, &dyn native_engine::BoxSource) =
                    if scanned {
                        ("scan", 0, &boxes)
                    } else {
                        ("world", build, &set)
                    };
                for _ in 0..8 {
                    assert_eq!(walk(black_box(source)), reference);
                }
                let mut times = [0; SAMPLES];
                for time in &mut times {
                    let start = Instant::now();
                    let result = black_box(walk(black_box(source)));
                    *time = start.elapsed().as_nanos() / TICKS as u128;
                    assert_eq!(result, reference);
                }
                times.sort_unstable();
                println!(
                    "{scenario},{count},{mode},{build_ns},{},{},{}",
                    times[50], times[95], times[99]
                );
            }
        }
    }
}
