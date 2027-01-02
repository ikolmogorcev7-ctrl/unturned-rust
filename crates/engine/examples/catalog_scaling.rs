//! Measure actual garment replacement, including preparation of the draft
//! inventory. The number of owned instances stays fixed while definitions grow.
use native_engine::inventory::{Action, Definition, Grid, Inventory};
use std::{hint::black_box, time::Instant};

fn main() {
    let grid = |page| Grid { page, size: [5, 3] };
    println!("definitions,changes_per_batch,p50_ns_per_change,p95_ns_per_change,p99_ns_per_change");
    for count in [19, 183, 256, 4096] {
        let definitions = (1..=count).map(|id| Definition {
            id,
            size: [2, 2],
            storage: (id <= 2).then(|| grid(3)),
            slot: Default::default(),
            flask: None,
            initial_state: Default::default(),
        });
        let mut inventory = Inventory::new(grid(2), grid(8), definitions, vec![]).unwrap();
        let a = inventory.give_or_drop(0, 1, 1).unwrap().first_id;
        let b = inventory
            .give_or_drop(inventory.revision(), 2, 1)
            .unwrap()
            .first_id;
        let mut change = |id| {
            inventory
                .apply(inventory.revision(), Action::Wear(id))
                .unwrap();
            black_box(&inventory);
        };
        change(a);
        let mut samples = [0; 101];
        for batch in 0..111 {
            let start = Instant::now();
            for _ in 0..32 {
                change(b);
                change(a);
            }
            let ns = start.elapsed().as_nanos() / 64;
            if batch >= 10 {
                samples[batch - 10] = ns;
            }
        }
        assert!(inventory.item(a).unwrap().place.is_none());
        assert!(inventory.item(b).unwrap().place.is_some());
        samples.sort_unstable();
        println!("{count},64,{},{},{}", samples[50], samples[95], samples[99]);
    }
}
