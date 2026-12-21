//! Opt-in measurement of the actual CPU positions submitted to a world draw.
//! A corner passing through the reference plane does not imply a footstep.
//! No audio events, pose changes or code in normal builds.
use super::{Args, CaptureMesh, GroundMotion, character_cpu, inputs::Inputs, json};
use clap::Parser;

mod cadence;
mod stride;

type Soles = [Vec<usize>; 2];

#[derive(Clone, Copy)]
struct Sole {
    low_y: f32,
    center_z: f64,
}

fn sample(positions: &[[f32; 3]], ids: &[usize]) -> Sole {
    let mut low_y = f32::INFINITY;
    let mut z = 0.;
    for &i in ids {
        let [_, y, depth] = positions[i];
        low_y = low_y.min(y);
        z += f64::from(depth);
    }
    Sole {
        low_y,
        center_z: z / ids.len() as f64,
    }
}

// In the native player frame, moving back along the sole path means +Z.
// Keep the two directions separate. Brackets have a one-tick resolution.
fn descending(previous: Sole, current: Sole) -> Option<&'static str> {
    if previous.low_y <= 0. || current.low_y > 0. {
        return None;
    }
    Some(if current.center_z > previous.center_z {
        "rearward"
    } else if current.center_z < previous.center_z {
        "forward"
    } else {
        "stationary"
    })
}

fn check_indices(soles: &Soles, vertices: usize) -> bool {
    let mut seen = vec![false; vertices];
    soles.iter().all(|ids| {
        !ids.is_empty()
            && ids
                .iter()
                .all(|&id| id < vertices && !std::mem::replace(&mut seen[id], true))
    })
}

fn cycle(mesh: &mut CaptureMesh, soles: &Soles, slot: usize, duration: u64) -> serde_json::Value {
    let mut weights = [0.; 7];
    weights[slot] = 1.;
    let mut low = f32::INFINITY;
    let mut high = f32::NEG_INFINITY;
    let mut low_tick = 0;
    let mut low_vertex = 0;
    let mut below = 0;
    let mut previous: Option<[Sole; 2]> = None;
    let mut crossings = Vec::new();
    mesh.sample_ground(0, 1., weights).unwrap();
    let start = mesh.positions().unwrap().to_vec();
    for tick in 0..=duration {
        mesh.sample_ground(tick, 1., weights).unwrap();
        let positions = mesh.positions().unwrap();
        assert!(positions.iter().flatten().all(|v| v.is_finite()));
        let current = soles.each_ref().map(|ids| sample(positions, ids));
        if let Some(last) = previous {
            for foot in 0..2 {
                if let Some(direction) = descending(last[foot], current[foot]) {
                    crossings.push(json!([foot, tick - 1, tick, direction]));
                }
            }
        }
        previous = Some(current);
        if tick == duration {
            assert_eq!(positions, start, "cycle did not close");
            break;
        }
        let (index, p) = positions
            .iter()
            .enumerate()
            .min_by(|a, b| a.1[1].total_cmp(&b.1[1]))
            .unwrap();
        if p[1] < low {
            low = p[1];
            low_tick = tick;
            low_vertex = index;
        }
        high = high.max(p[1]);
        below += u64::from(p[1] < 0.);
    }
    json!({
        "ticks": duration, "min_y":low, "highest_min_y":high, "below_ticks":below,
        "lowest_tick": low_tick, "lowest_vertex":low_vertex, "descending_brackets": crossings
    })
}

fn fixture() -> (Inputs, Vec<Soles>) {
    let path = std::env::var("UNTURNED_GROUND_PREVIEW").unwrap();
    let key = std::env::var("UNTURNED_GROUND_SHA256").unwrap();
    let soles: Vec<Soles> =
        serde_json::from_str(&std::env::var("UNTURNED_SOLES_JSON").unwrap()).unwrap();
    let args = Args::try_parse_from([
        "client",
        "--character-live",
        "--player-view",
        "right",
        "--character-preview",
        &path,
        "--character-preview-sha256",
        &key,
    ])
    .unwrap();
    (Inputs::resolve(&args).unwrap(), soles)
}

#[test]
#[ignore = "requires a pinned local seven-cycle preview and measured sole indices"]
fn measure_native_ground() {
    let (inputs, soles) = fixture();
    let cache = character_cpu::load(&inputs.positions, Some(inputs.generation)).unwrap();
    let clips = inputs.ground.as_ref().unwrap();
    assert_eq!(soles.len(), cache.data().skins.len());
    for (ordinal, selection) in soles.iter().enumerate() {
        let mut mesh = character_cpu::prepare_ground(&cache, inputs.root, ordinal, clips).unwrap();
        let count = mesh.positions().unwrap().len();
        assert!(check_indices(selection, count));
        let sample = mesh.pose_sample().unwrap();
        for (slot, motion) in GroundMotion::ALL.iter().enumerate() {
            let duration = sample["duration_ticks"][slot].as_u64().unwrap();
            assert!(
                (1..=3600).contains(&duration),
                "probe supports cycles up to one minute"
            );
            let result = cycle(&mut mesh, selection, slot, duration);
            println!(
                "ground_probe {}",
                json!({
                    "mesh":ordinal, "vertices":count, "clip":motion.clip_name(), "measurement":result
                })
            );
        }
    }
}

#[test]
fn separates_swing_and_return_without_counting_a_flat_interval_twice() {
    let points = [
        [0., 0.4, -2.],
        [0., 0.1, 0.],
        [0., -0.1, 0.],
        [0., 0.25, 2.],
    ];
    let above = sample(&points, &[0, 1]);
    let through = sample(&points, &[2, 3]);
    assert_eq!(descending(above, through), Some("rearward"));
    assert_eq!(descending(sample(&points, &[3]), through), Some("forward"));
    let at = Sole { low_y: 0., ..above };
    assert_eq!(descending(above, at), Some("stationary"));
    assert_eq!(descending(at, through), None);
    assert_eq!(descending(through, above), None);
}

#[test]
fn requires_distinct_nonempty_soles_in_the_selected_mesh() {
    assert!(check_indices(&[vec![1, 0], vec![2]], 3));
    for ids in [
        [vec![], vec![0]],
        [vec![0, 1], vec![1]],
        [vec![0, 0], vec![1]],
        [vec![1], vec![3]],
    ] {
        assert!(!check_indices(&ids, 3));
    }
}
