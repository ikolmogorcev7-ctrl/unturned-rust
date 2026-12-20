//! Timed release workloads on a pinned local profile. No device or window.
use super::*;
use crate::{
    animation_set::AnimationSet,
    character_cpu::{CaptureMesh, load, parse_generation, prepare_set},
    gesture_mask::GestureMask,
};
use std::{env, hint::black_box, path::PathBuf, time::Instant};

const GENERATION: &str = "504f4a6440778a21a961833e06b1c740b75125ff88d4b0c9d00e68c2dce94bc2";
const SET: &str = "9e4c986e8947eb59c6af468099bf796f43902d5e323b9f1ee5c50570463b34de";
const STEPS: usize = 256;

fn inputs(n: usize) -> Vec<Request> {
    (0..n)
        .map(|i| Request {
            id: (13 * i % n) as u64,
            version: 1,
            local: i == 0,
            exact: false,
            visible: i % 4 != 3,
            distance: if i % 4 == 1 || i == 0 { 16. } else { 64. },
        })
        .collect()
}

fn reserved(s: &Scheduler) -> usize {
    size_of::<Scheduler>()
        + (s.previous.capacity() + s.next.capacity()) * size_of::<State>()
        + (s.order.capacity()
            + s.lookup.capacity()
            + s.updates.capacity()
            + s.unavailable.capacity())
            * size_of::<usize>()
}

fn logical(n: usize, mode: Mode, budget: usize) {
    let requests = inputs(n);
    let mut s = Scheduler::new(n, 16., 4).unwrap();
    let bytes = reserved(&s);
    let mut calls = 0;
    let mut missing = 0;
    let start = Instant::now();
    for tick in 1..=STEPS {
        let mut p = s
            .select(tick as u64, black_box(&requests), budget, mode)
            .unwrap();
        calls += p.updates.len();
        missing += p.unavailable.len();
        for &i in p.updates {
            p.confirm(i).unwrap();
        }
    }
    let ns = start.elapsed().as_nanos();
    assert_eq!(reserved(&s), bytes);
    if mode == Mode::Full || n == 1 {
        assert_eq!(calls, n * STEPS);
    } else if budget == n {
        assert_eq!(calls, (n / 4 + 1) * STEPS + (n / 2 - 1) * (STEPS / 4));
        assert_eq!(missing, 0);
    }
    eprintln!(
        "logical n={n} mode={mode:?} budget={budget} calls={calls} unavailable={missing} bytes={bytes} ns={ns}"
    );
}

struct Motion {
    durations: Vec<u32>,
    weights: Vec<Vec<f32>>,
    nodes: usize,
}

impl Motion {
    // All clocks come from the absolute time, including after a skipped pass.
    fn apply(&self, mesh: &mut CaptureMesh, index: usize, tick: usize, alpha: f32) {
        let slot = (index * 7 + tick / 8) % self.durations.len();
        let phase = (tick + index * 3) as u64 % (u64::from(self.durations[slot]) + 1);
        mesh.sample_overlay(
            (tick + index) as u64,
            alpha,
            &self.weights[(tick / 16 + index) % self.weights.len()],
            (slot, phase, alpha),
            None,
        )
        .unwrap();
    }

    fn check(&self, a: &CaptureMesh, b: &CaptureMesh) {
        assert_eq!(a.overlay_phase(), b.overlay_phase());
        assert_eq!(a.positions().unwrap(), b.positions().unwrap());
        for node in 0..self.nodes {
            assert_eq!(
                a.joint_in_mesh(node).unwrap().to_cols(),
                b.joint_in_mesh(node).unwrap().to_cols()
            );
            assert_eq!(
                a.attachment_scale(node).unwrap(),
                b.attachment_scale(node).unwrap()
            );
        }
    }
}

fn timed(actors: &mut [CaptureMesh], motion: &Motion, mode: Option<Mode>) {
    let n = actors.len();
    let input = inputs(n);
    let mut s = Scheduler::new(n, 16., 4).unwrap();
    let mut calls = 0;
    let start = Instant::now();
    for tick in 1..=STEPS {
        if let Some(mode) = mode {
            let mut plan = s.select(tick as u64, &input, n, mode).unwrap();
            for &i in plan.updates {
                motion.apply(&mut actors[i], i, tick, 0.5);
                plan.confirm(i).unwrap();
                calls += 1;
            }
        } else {
            for (i, mesh) in actors.iter_mut().enumerate() {
                motion.apply(mesh, i, tick, 0.5);
                calls += 1;
            }
        }
    }
    let ns = start.elapsed().as_nanos();
    black_box(actors);
    eprintln!("real n={n} mode={mode:?} calls={calls} ns={ns}");
}

fn compare(full: &mut [CaptureMesh], sparse: &mut [CaptureMesh], motion: &Motion) {
    let n = full.len();
    let mut s = Scheduler::new(n, 16., 4).unwrap();
    let mut input = inputs(n);
    let mut checked = 0;
    for tick in 1..=STEPS {
        for (i, mesh) in full.iter_mut().enumerate() {
            motion.apply(mesh, i, tick, 0.5);
        }
        let mut plan = s.select(tick as u64, &input, n, Mode::Sparse).unwrap();
        assert!(plan.unavailable.is_empty());
        for &i in plan.updates {
            motion.apply(&mut sparse[i], i, tick, 0.5);
            plan.confirm(i).unwrap();
            checked += 1;
        }
        // Check after all writes to catch state aliasing across actors.
        for &i in plan.updates {
            motion.check(&full[i], &sparse[i]);
        }
    }
    eprintln!("checked n={n} count={checked}");
    if n > 1 {
        // The invisible actor becomes exact. A failed operation is not
        // reusable. Both it and the local actor retry on the same tick.
        input[3].exact = true;
        let mut plan = s.select(STEPS as u64, &input, n, Mode::Sparse).unwrap();
        assert!(plan.updates.contains(&3));
        assert!(
            sparse[3]
                .sample_overlay(
                    STEPS as u64,
                    0.5,
                    &motion.weights[0],
                    (usize::MAX, 0, 0.),
                    None
                )
                .is_err()
        );
        assert!(!plan.usable(3));
        for &i in plan.updates {
            if i != 3 {
                motion.apply(&mut sparse[i], i, STEPS, 0.5);
                plan.confirm(i).unwrap();
            }
        }
        let mut plan = s.select(STEPS as u64, &input, n, Mode::Sparse).unwrap();
        for i in [0, 3] {
            assert!(plan.updates.contains(&i));
            motion.apply(&mut full[i], i, STEPS, 0.75);
            motion.apply(&mut sparse[i], i, STEPS, 0.75);
            plan.confirm(i).unwrap();
            motion.check(&full[i], &sparse[i]);
        }
    }
}

#[test]
#[ignore = "local catalogue-062 release measurements only"]
fn groups() {
    for n in [1, 16, 128, 1024] {
        logical(n, Mode::Full, n);
        logical(n, Mode::Sparse, n);
        if n > 1 {
            logical(n, Mode::Sparse, n / 2);
        }
    }

    let dir = PathBuf::from(env::var_os("NATIVE_INTERACTION_PROFILE").unwrap()).join("player");
    let cache = load(
        &dir.join("positions.bin"),
        Some(parse_generation(GENERATION).unwrap()),
    )
    .unwrap();
    let set = AnimationSet::load(&dir, parse_generation(SET).unwrap()).unwrap();
    let parents: Vec<_> = cache.data().nodes.iter().map(|n| n.parent).collect();
    let masks: Vec<Vec<_>> = set
        .overlays
        .iter()
        .map(|file| {
            let mask = GestureMask::new(&parents, &file.roots).unwrap();
            (0..parents.len()).map(|i| mask.contains(i)).collect()
        })
        .collect();
    let build = || prepare_set(&cache, 0, 0, &set).unwrap();
    let mut source = build();
    let durations = source
        .install_overlays(&cache, &set.overlays, &masks)
        .unwrap();
    let mut weights = vec![vec![0.; set.clips.len()]; set.clips.len()];
    for (i, w) in weights.iter_mut().enumerate() {
        w[i] = 1.;
    }
    let motion = Motion {
        durations,
        weights,
        nodes: parents.len(),
    };
    let group = |n| {
        (0..n)
            .map(|_| {
                let mut mesh = build();
                assert_eq!(
                    mesh.install_overlays_from(&source).unwrap(),
                    motion.durations
                );
                mesh
            })
            .collect::<Vec<_>>()
    };
    for n in [1, 16] {
        let mut full = group(n);
        let mut sparse = group(n);
        compare(&mut full, &mut sparse, &motion);
        timed(&mut full, &motion, None);
        timed(&mut full, &motion, Some(Mode::Full));
        timed(&mut sparse, &motion, Some(Mode::Sparse));
    }
}
