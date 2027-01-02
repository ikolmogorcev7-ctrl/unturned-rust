//! Synthetic, exact binary32 controls for publishing a pose and both meshes together.
use native_engine::rig::{
    Affine, Influences, PreparedSkin, RendererFrames, RigError, RigInstance, Skeleton, SkinBinding,
    SkinOutput, SkinUpdateError,
};
use rayon::{ThreadPool, ThreadPoolBuilder};

const COUNT: usize = 257; // Two full chunks and one vertex in the final chunk.

fn translate(x: f32, y: f32, z: f32) -> Affine {
    Affine::from_trs([x, y, z], [0., 0., 0., 1.], [1.; 3]).unwrap()
}

fn quarter_turn() -> Affine {
    // (x, y, z) -> (1 - y, x - 1, z + 2)
    Affine::from_rows([
        0., -1., 0., 1., 1., 0., 0., -1., 0., 0., 1., 2., 0., 0., 0., 1.,
    ])
    .unwrap()
}

struct Pair {
    rig: RigInstance,
    skins: [PreparedSkin; 2],
    outputs: [SkinOutput; 2],
}

impl Pair {
    fn new() -> Self {
        let skeleton = Skeleton::new(&[None, Some(0)]).unwrap();
        let bindings = [[0, 1], [1, 0]].map(|bones| {
            SkinBinding::new(skeleton.clone(), 0, &bones, &[Affine::IDENTITY; 2]).unwrap()
        });
        let rig = RigInstance::new(skeleton, &bindings).unwrap();
        let weights = Influences {
            indices: [0, 1, 0, 0],
            weights: [0.25, 0.75, 0., 0.],
        };
        let mut points: [[f32; 3]; COUNT] = std::array::from_fn(|i| [i as f32, 2., 3.]);
        let first = PreparedSkin::new(bindings[0].clone(), &points, &[weights; COUNT]).unwrap();
        points[COUNT - 1][0] = 8192.;
        let last = PreparedSkin::new(bindings[1].clone(), &points, &[weights; COUNT]).unwrap();
        let skins = [first, last];
        let outputs = skins.each_ref().map(|mesh| SkinOutput::new(mesh).unwrap());
        Self {
            rig,
            skins,
            outputs,
        }
    }

    fn update(
        &mut self,
        child: Affine,
        offset: f32,
        pool: Option<&ThreadPool>,
    ) -> Result<(), SkinUpdateError> {
        self.rig.update_skinned(
            &[translate(1., 2., -1.), child],
            translate(4. + offset, 2., 4.),
            RendererFrames::Worlds(&[
                translate(5. + offset, 4., 3.),
                translate(4. + offset, 6., 0.),
            ]),
            &self.skins.each_ref(),
            &mut self.outputs,
            pool,
        )
    }

    fn snapshot(&self) -> (u64, Vec<u32>) {
        let frame = self.rig.frame().unwrap();
        let mut bits = Vec::new();
        for (i, output) in self.outputs.iter().enumerate() {
            bits.extend(frame.pose().world(i).unwrap().to_cols().map(f32::to_bits));
            let slot = frame.renderer(i).unwrap();
            bits.extend(slot.world().to_cols().map(f32::to_bits));
            for matrix in slot.palette().matrices().unwrap() {
                bits.extend(matrix.to_cols().map(f32::to_bits));
            }
            for point in output.positions().unwrap() {
                bits.extend(point.map(f32::to_bits));
            }
        }
        (frame.revision(), bits)
    }

    fn check_positions(&self, turned: bool) {
        let a = self.outputs[0].positions().unwrap();
        let b = self.outputs[1].positions().unwrap();
        assert_eq!((a.len(), b.len()), (COUNT, COUNT));
        // Child weight is 3/4 in A and 1/4 in B. B also has a (1,-2,3) frame offset.
        for i in 0..COUNT {
            let x = i as f32;
            let u = if i == COUNT - 1 { 8192. } else { x };
            if turned {
                assert_eq!(a[i], [0.25 * x - 0.75, 0.75 * x - 0.25, 4.5]);
                assert_eq!(b[i], [0.75 * u + 0.75, 0.25 * u - 0.75, 6.5]);
            } else {
                assert_eq!(a[i], [x, 2., 3.]);
                assert_eq!(b[i], [u + 1., 0., 6.]);
            }
        }
    }
}

#[test]
fn absolute_pose_round_trip_is_bit_identical_across_execution_modes() {
    let pool = ThreadPoolBuilder::new().num_threads(3).build().unwrap();
    let mut serial = Pair::new();
    let mut parallel = Pair::new();
    let mut initial = Vec::new();
    for (revision, child, offset) in [
        (1, Affine::IDENTITY, 0.),
        (2, quarter_turn(), 7.),
        (3, Affine::IDENTITY, 0.),
    ] {
        serial.update(child, offset, None).unwrap();
        parallel.update(child, offset, Some(&pool)).unwrap();
        serial.check_positions(revision == 2);
        let state = serial.snapshot();
        assert_eq!(state.0, revision);
        assert_eq!(parallel.snapshot(), state);
        if revision == 1 {
            initial = state.1;
        } else if revision == 3 {
            assert_eq!(state.1, initial);
        }
    }
}

#[test]
fn last_vertex_failure_publishes_neither_mesh_and_recovery_matches_a_clean_update() {
    let workers = ThreadPoolBuilder::new().num_threads(3).build().unwrap();
    // Every palette is finite. Only 8192 * 1e35 overflows during deformation.
    let bad = Affine::from_trs([0.; 3], [0., 0., 0., 1.], [1e35, 1., 1.]).unwrap();
    let failure = SkinUpdateError::Skin {
        index: 1,
        error: RigError::VertexFailure(COUNT - 1),
    };
    for pool in [None, Some(&workers)] {
        let mut pair = Pair::new();
        assert_eq!(pair.update(bad, 4., pool).unwrap_err(), failure);
        assert_eq!(pair.rig.frame().unwrap_err(), RigError::NotEvaluated);
        for output in &pair.outputs {
            assert_eq!(output.positions().unwrap_err(), RigError::NotEvaluated);
        }
        pair.update(Affine::IDENTITY, 0., pool).unwrap();
        let before = pair.snapshot();
        assert_eq!(before.0, 1);
        assert_eq!(pair.update(bad, -5., pool).unwrap_err(), failure);
        assert_eq!(pair.snapshot(), before);

        pair.update(quarter_turn(), 7., pool).unwrap();
        let mut clean = Pair::new();
        clean.update(quarter_turn(), 7., None).unwrap();
        assert_eq!(pair.snapshot(), (2, clean.snapshot().1));
    }
}

/// Small two-mesh workload. No GPU, asset I/O, pool creation or frame pacing
/// inside the timed interval. Report observations without a machine-specific gate.
#[test]
#[ignore = "manual CPU measurement in release mode"]
fn measure_two_mesh_updates() {
    let workers = ThreadPoolBuilder::new().num_threads(3).build().unwrap();
    let poses = [Affine::IDENTITY, quarter_turn()];
    let mut reference = None;
    for (mode, pool) in [("serial", None), ("rayon3", Some(&workers))] {
        let mut pair = Pair::new();
        const SAMPLES: usize = 4096;
        let mut times = Vec::with_capacity(SAMPLES);
        for i in 0..256 + SAMPLES {
            let pose = poses[i % 2];
            let start = std::time::Instant::now();
            pair.update(pose, 0., pool).unwrap();
            std::hint::black_box(&pair);
            let elapsed = start.elapsed().as_nanos();
            if i >= 256 {
                times.push(elapsed);
            }
        }
        let state = pair.snapshot();
        if let Some(expected) = &reference {
            assert_eq!(expected, &state);
        }
        reference = Some(state);
        times.sort_unstable();
        println!(
            "mode={mode} vertices={} updates={SAMPLES} median_ns={} p99_ns={}",
            2 * COUNT,
            times[SAMPLES / 2],
            times[(99 * SAMPLES).div_ceil(100) - 1]
        );
    }
}
