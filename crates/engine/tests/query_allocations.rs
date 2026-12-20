//! Regression guard for the per-tick broad phase, using the system allocator.
#[path = "../../test_support/allocations.rs"]
mod allocations;
use allocations::measured;
use native_engine::{Aabb, BoxSource, Obstacles};
use std::hint::black_box;

fn cases() -> Obstacles {
    (0..4096)
        .map(|i| {
            let x = (i % 64) as f32;
            let z = (i / 64) as f32;
            Aabb {
                min: [x, 0., z],
                max: [x + 0.5, 1., z + 0.5],
            }
        })
        .collect()
}

#[test]
fn bounded_queries_reuse_local_storage_and_dense_queries_preserve_order() {
    let source = cases();
    let view = source.view();
    // Initialize the tree before measuring, and compare every result to a
    // source-order scan. Touch edges to include adjacent cells deliberately.
    for (width, count) in [(0.5, 1), (1., 4), (2., 9), (3., 16), (4., 25), (63., 4096)] {
        let lo = [0.; 3];
        let hi = [width, 1., width];
        let brute = source.as_slice().view();
        assert_eq!(view.query(lo, hi).count(), count);
        assert!(view.query(lo, hi).eq(brute.query(lo, hi)));
        let repeats = if count > 16 { 1 } else { 1024 };
        let allocations = measured(|| {
            for _ in 0..repeats {
                let found = view
                    .query(black_box(lo), black_box(hi))
                    .fold(0usize, |acc, (i, _)| acc.wrapping_add(i));
                black_box(found);
            }
        });
        eprintln!("{count} hits * {repeats} queries = {allocations} allocations");
        if count <= 16 {
            assert_eq!(allocations, 0);
        }
    }
}

#[test]
fn sweep_handles_more_than_the_inline_capacity_without_losing_ties() {
    let obstacles = cases();
    let from = [0.25, 0.5, 0.25];
    let half = [0.25, 0.5, 0.25];
    for n in [0., 1., 14.5, 15., 15.5, 16., 17., 63., 65.] {
        let delta = [n, 0., 0.];
        assert!(
            obstacles
                .view()
                .sweep(from, half, delta)
                .eq(obstacles.as_slice().view().sweep(from, half, delta))
        );
    }
}
