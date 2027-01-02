//! Optional local stress run on the numeric profile produced by item_pages.
use crate::{
    Simulator, World,
    inventory::actor::Scenario,
    simulation::{Command, Scene, Session},
};
use serde_json::json;

#[test]
#[ignore = "requires a local full catalog with the numeric collision map"]
fn full_catalog_poses_on_imported_map() {
    let path = std::env::var_os("NATIVE_FULL_MAP_RULES").expect("NATIVE_FULL_MAP_RULES");
    let mut profile: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let definitions = profile["catalog"].as_array().unwrap();
    let count = definitions.len();
    assert_eq!(count, crate::inventory::MAX_LOCAL_ITEMS);
    assert!(
        !profile["geometry"]["triangle_colliders"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let spawns = definitions
        .iter()
        .enumerate()
        .map(|(i, d)| {
            json!({
                "kind":d["definition"]["id"],"fill_percent":100,"quality":100,"yaw":0,
                "position":[(i%128) as f64*0.45-28.8,36+i%5,(i/128) as f64*0.45-28.8]
            })
        })
        .collect::<Vec<_>>();
    profile["items"] = json!([]);
    profile["shortcuts"] = json!(vec![None::<usize>; 8]);
    profile["spawns"] = json!(spawns);
    let sc = Scenario::load(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let checkpoints = [1, 32, 120, 600, 1359, 1800, 3000, 10800];
    let mut reference = Vec::new();
    for workers in [1, 2, 4, 8] {
        let sim = Simulator::new(workers).unwrap();
        let mut game = Session::new(World::demo(42, 0), &sc).unwrap();
        let mut times = Vec::with_capacity(10800);
        let mut index = 0;
        let mut admitted = 0;
        for tick in 1..=10800 {
            let at = std::time::Instant::now();
            game.step(&sim, tick, Command::default(), &Scene::default())
                .unwrap();
            times.push(at.elapsed());
            let bodies = &game.loose.bodies;
            if admitted == 0 && bodies.waiting() == 0 {
                admitted = tick;
            }
            if !checkpoints.contains(&tick) {
                continue;
            }
            assert_eq!(bodies.len(), count);
            for b in bodies.values() {
                assert!(b.base.is_finite() && b.rotation.is_normalized());
                let item = game.actor.state.ground_item(b.id).unwrap();
                let pose = (
                    item.id,
                    item.kind,
                    b.base.to_array().map(f32::to_bits),
                    b.rotation.to_array().map(f32::to_bits),
                );
                if workers == 1 {
                    reference.push(pose)
                } else {
                    assert_eq!(
                        reference[index], pose,
                        "tick {tick}, worker count {workers}"
                    );
                }
                index += 1;
            }
        }
        assert_eq!(index, count * checkpoints.len());
        assert_ne!(admitted, 0);
        times.sort_unstable();
        eprintln!(
            "workers={workers} checked={index} admitted={admitted} still_active={} p99={:?} max={:?}",
            game.loose.bodies.awake(),
            times[times.len() * 99 / 100],
            times.last().unwrap()
        );
    }
}
