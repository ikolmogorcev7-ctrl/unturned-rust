//! CPU only. Opt into the timing loop with CULLING_CPU_SAMPLES=1 and an
//! exact test filter. No window, assets, device or graphics commands.
use super::{
    DrawStats, Frustum, Visibility, for_each_object_draw,
    frame_tests::{cache, objects, scan},
};
use crate::scene::{SceneGeometry, StaticObject};
use glam::Mat4;
use native_engine::Simulator;
use std::{hint::black_box, ops::Range, time::Instant};

struct Input {
    raw: Vec<StaticObject>,
    scene: Option<SceneGeometry>,
}

impl Input {
    fn new(count: usize, profile: &str) -> Self {
        let raw = objects(count, profile);
        // SceneCache::validate caps instances at 10,000. Larger slices
        // exercise the kernel alone, without relaxing that import budget.
        let scene = (count <= 10_000).then(|| SceneGeometry::from_cache(&cache(&raw)).unwrap());
        Self { raw, scene }
    }
    fn items(&self) -> &[StaticObject] {
        self.scene
            .as_ref()
            .map_or(&self.raw, |g| g.static_objects().unwrap())
    }
    fn serial(&self, matrix: Mat4, emit: impl FnMut(Range<u32>)) -> DrawStats {
        if let Some(g) = &self.scene {
            for_each_object_draw(g, matrix, true, emit)
        } else {
            scan(&self.raw, matrix, emit)
        }
    }
    fn candidate(
        &self,
        frame: &mut Visibility,
        matrix: Mat4,
        emit: impl FnMut(Range<u32>),
    ) -> DrawStats {
        frame.draw_partition(self.items(), 6, &Frustum::new(matrix).unwrap(), emit)
    }
}

fn verify(input: &Input, frame: &mut Visibility, m: Mat4) {
    let mut expected = Vec::new();
    let mut actual = Vec::new();
    let stats = input.serial(m, |r| expected.push(r));
    assert_eq!(scan(&input.raw, m, |r| actual.push(r)), stats);
    assert_eq!(actual, expected);
    actual.clear();
    assert_eq!(input.candidate(frame, m, |r| actual.push(r)), stats);
    assert_eq!(actual, expected);
    if let Some(g) = &input.scene {
        actual.clear();
        assert_eq!(
            frame.for_each_object_draw(g, m, true, |r| actual.push(r)),
            stats
        );
        assert_eq!(actual, expected);
    }
}

#[derive(Clone, Copy)]
enum Path {
    Fresh,
    Moving,
    Repeat,
}

const SECOND: Mat4 = Mat4::from_cols(
    glam::Vec4::X,
    glam::Vec4::Y,
    glam::Vec4::Z,
    glam::Vec4::new(0.125, 0., 0., 1.),
);

fn measure(input: &Input, frame: &mut Visibility, threads: usize, profile: &str, path: Path) {
    let label = match path {
        Path::Fresh => "cull_cpu",
        Path::Moving => "cull_moving",
        Path::Repeat => "cull_repeat",
    };
    const SAMPLES: usize = 301;
    let count = input.raw.len();
    let emit = |r| {
        black_box(r);
    };
    let mut run = |candidate: bool, i: usize| {
        let matrix = black_box(if matches!(path, Path::Moving) && i % 2 == 1 {
            SECOND
        } else {
            Mat4::IDENTITY
        });
        let start = Instant::now();
        let stats = if candidate {
            match path {
                Path::Fresh => input.candidate(frame, matrix, emit),
                _ => frame.for_each_object_draw(input.scene.as_ref().unwrap(), matrix, true, emit),
            }
        } else {
            input.serial(matrix, emit)
        };
        black_box(stats);
        start.elapsed().as_nanos() as u64
    };
    for i in 0..16 {
        run(false, i);
        run(true, i);
    }
    let mut old = [0; SAMPLES];
    let mut new = [0; SAMPLES];
    for i in 0..SAMPLES {
        if i & 1 == 0 {
            old[i] = run(false, i);
            new[i] = run(true, i);
        } else {
            new[i] = run(true, i);
            old[i] = run(false, i);
        }
    }
    old.sort_unstable();
    new.sort_unstable();
    let scratch = frame.scratch_bytes();
    println!(
        "{label} {threads} {profile} {count} {scratch} {} {} {} {} {} {}",
        old[150], old[285], old[297], new[150], new[285], new[297]
    );
}

#[test]
fn paired_cpu_cost_and_order() {
    let timing = std::env::var("CULLING_CPU_SAMPLES").as_deref() == Ok("1");
    for threads in [1, 2, 4, 8] {
        let sim = Simulator::new(threads).unwrap();
        let mut frame = Visibility::new(sim.executor().clone()).unwrap();
        frame.prepare_probe();
        for profile in ["mixed", "inside", "alternating", "reject"] {
            for count in [32, 1024, 4096, 8192, 10000, 32768] {
                if !timing && count != 32768 {
                    continue;
                }
                let input = Input::new(count, profile);
                verify(&input, &mut frame, Mat4::IDENTITY);
                verify(&input, &mut frame, SECOND);
                if timing {
                    measure(&input, &mut frame, threads, profile, Path::Fresh);
                    if input.scene.is_some() && (frame.admits(count) || profile == "mixed") {
                        measure(&input, &mut frame, threads, profile, Path::Moving);
                        measure(&input, &mut frame, threads, profile, Path::Repeat);
                    }
                }
            }
        }
    }
}
