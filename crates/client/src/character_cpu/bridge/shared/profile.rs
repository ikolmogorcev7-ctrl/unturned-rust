use crate::{
    animation_set::AnimationSet,
    character_cpu::{CaptureMesh, load, parse_generation, prepare_set},
    gesture_mask::GestureMask,
};
use sha2::{Digest, Sha256};
use std::{env, path::PathBuf, time::Instant};

const GENERATION: &str = "504f4a6440778a21a961833e06b1c740b75125ff88d4b0c9d00e68c2dce94bc2";
const SET: &str = "9e4c986e8947eb59c6af468099bf796f43902d5e323b9f1ee5c50570463b34de";

fn trace(
    mesh: &mut CaptureMesh,
    durations: &[u32],
    count: usize,
    nodes: usize,
    seed: usize,
) -> String {
    let mut sha = Sha256::new();
    let mut weights = vec![0.; count];
    for i in 0..durations.len() {
        let slot = (i + seed) % durations.len();
        weights.fill(0.);
        weights[(i + seed) % count] = 1.;
        let end = u64::from(durations[slot]);
        for (elapsed, fraction) in [(0, 0.), (1, 0.25), (end / 2, 0.75), (end, 1.)] {
            mesh.sample_overlay(
                103 + i as u64,
                0.5,
                &weights,
                (slot, elapsed, fraction),
                None,
            )
            .unwrap();
            sha.update(mesh.overlay_phase().unwrap().1.to_le_bytes());
            for n in 0..nodes {
                for v in mesh
                    .joint_in_mesh(n)
                    .unwrap()
                    .to_cols()
                    .into_iter()
                    .chain(mesh.attachment_scale(n).unwrap())
                {
                    sha.update(v.to_le_bytes());
                }
            }
            for &v in mesh.positions().unwrap().iter().flatten() {
                sha.update(v.to_le_bytes());
            }
        }
    }
    format!("{:x}", sha.finalize())
}

#[test]
#[ignore = "local pinned catalogue-062 only"]
fn two_players() {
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
    let (mut a, mut b) = (build(), build());
    let paths = &set.overlays;
    let bytes = paths
        .iter()
        .map(|g| g.file.path.metadata().unwrap().len())
        .sum::<u64>();
    eprintln!(
        "input bytes={bytes} clips={} nodes={}",
        paths.len(),
        parents.len()
    );
    let start = Instant::now();
    let durations = a.install_overlays(&cache, paths, &masks).unwrap();
    let first = start.elapsed().as_micros();
    let start = Instant::now();
    assert_eq!(
        b.install_overlays(&cache, paths, &masks).unwrap(),
        durations
    );
    eprintln!("one_us={first} second_us={}", start.elapsed().as_micros());
    let x = trace(&mut a, &durations, set.clips.len(), parents.len(), 0);
    let y = trace(&mut b, &durations, set.clips.len(), parents.len(), 7);
    eprintln!("trace {x} {y}");
    let start = Instant::now();
    for _ in 0..100 {
        assert_eq!(
            b.install_overlays(&cache, paths, &masks).unwrap(),
            durations
        );
    }
    eprintln!("repeat_us={}", start.elapsed().as_micros());
    use crate::character_cpu::bridge::MeshOutput;
    use crate::resources::Cache;
    drop((a, b));
    let (mut c, mut d) = (build(), build());
    let mut owner = Cache::new(32 * 1024 * 1024);
    let start = Instant::now();
    assert_eq!(
        c.install_overlays_cached(&cache, paths, &masks, &mut owner)
            .unwrap(),
        durations
    );
    eprintln!(
        "cold_us={} cold={:?}",
        start.elapsed().as_micros(),
        owner.stats()
    );
    let cold = owner.stats();
    // equip_184 and equip_214 have identical bytes, role and mask.
    assert_eq!((cold.entries, cold.hits, cold.prepares), (96, 1, 96));
    let start = Instant::now();
    assert_eq!(
        d.install_overlays_cached(&cache, paths, &masks, &mut owner)
            .unwrap(),
        durations
    );
    eprintln!(
        "warm_us={} warm={:?}",
        start.elapsed().as_micros(),
        owner.stats()
    );
    let start = Instant::now();
    for _ in 0..100 {
        assert_eq!(
            d.install_overlays_cached(&cache, paths, &masks, &mut owner)
                .unwrap(),
            durations
        );
    }
    let warm = owner.stats();
    eprintln!(
        "warm_repeat_us={} stats={warm:?}",
        start.elapsed().as_micros()
    );
    assert_eq!(warm.hits, cold.hits + 101 * paths.len() as u64);
    assert_eq!(warm.prepares, cold.prepares);
    assert_eq!(warm.bytes, cold.bytes);
    drop(d);
    let mut d = build();
    let start = Instant::now();
    assert_eq!(d.install_overlays_from(&c).unwrap(), durations);
    let share = start.elapsed().as_nanos();
    let start = Instant::now();
    for _ in 0..100 {
        assert_eq!(d.install_overlays_from(&c).unwrap(), durations);
    }
    eprintln!(
        "group_second_ns={share} group_repeat_ns={}",
        start.elapsed().as_nanos()
    );
    assert_eq!(warm, owner.stats());
    assert_eq!(owner.clear_unused(), 0);
    let MeshOutput::Ground(player) = &c.output else {
        unreachable!()
    };
    eprintln!(
        "old_per_player,unique,handles,scratch={:?}",
        player.overlay_costs()
    );
    assert_eq!(
        x,
        trace(&mut c, &durations, set.clips.len(), parents.len(), 0)
    );
    assert_eq!(
        y,
        trace(&mut d, &durations, set.clips.len(), parents.len(), 7)
    );
    assert_eq!(warm, owner.stats());
    drop(c);
    assert_eq!(owner.clear_unused(), 0);
    drop(d);
    assert_eq!(owner.clear_unused(), cold.entries);
    assert_eq!(owner.stats().bytes, 0);
}
