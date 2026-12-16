//! Release-only scaling probe. No terrain, window, GPU or audio.
//! Each batch starts in the same pose and simulates 16 diagonal ticks.
use native_engine::{Aabb, Player, PlayerInput};
use std::{hint::black_box, time::Instant};

const TICKS: usize = 16;
const SAMPLES: usize = 101;

fn walk(boxes: &[Aabb]) -> Player {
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
    println!("scenario,boxes,p50_ns_per_tick,p95_ns_per_tick,p99_ns_per_tick");
    for wall in [false, true] {
        let scenario = if wall { "slide" } else { "free" };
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
                let x = 5. + 2. * (boxes.len() % 100) as f32;
                let z = 5. + 2. * (boxes.len() / 100) as f32;
                boxes.push(Aabb {
                    min: [x, 0., z],
                    max: [x + 1., 2., z + 1.],
                });
            }
            // Off-path boxes must not affect controller state or ordering.
            for _ in 0..8 {
                assert_eq!(walk(black_box(&boxes)), reference);
            }
            let mut times = [0; SAMPLES];
            for time in &mut times {
                let start = Instant::now();
                let result = black_box(walk(black_box(&boxes)));
                *time = start.elapsed().as_nanos() / TICKS as u128;
                assert_eq!(result, reference);
            }
            times.sort_unstable();
            println!(
                "{scenario},{count},{},{},{}",
                times[50], times[95], times[99]
            );
        }
    }
}
