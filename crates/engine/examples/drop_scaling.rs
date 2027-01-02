//! Same deterministic floor, shape and seed for each scheduler.
//! The baseline is the original dashboard loop without visual projection.
use glam::{Quat, Vec3};
use native_engine::{
    Aabb,
    ground::{Body, DropWorld, Shape},
};
use std::{collections::BTreeMap, hint::black_box, time::Instant};

const FLOOR: [Aabb; 1] = [Aabb {
    min: [-512., -1., -512.],
    max: [512., 0., 512.],
}];
fn shape() -> Shape {
    Shape {
        half: Vec3::new(0.42, 0.14, 0.41),
        center: Vec3::Y * 0.41,
        pivot: Vec3::Y * 0.13,
        orientation: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        height: 0.41,
    }
}
fn anchor(id: u32) -> Vec3 {
    Vec3::new((id % 128) as f32 * 2., 0., (id / 128) as f32 * 2.)
}
fn world() -> DropWorld<'static> {
    DropWorld {
        boxes: &FLOOR,
        ..Default::default()
    }
}
fn stamp(b: &Body) -> [u32; 7] {
    let [x, y, z] = b.base.to_array().map(f32::to_bits);
    let [a, c, d, e] = b.rotation.to_array().map(f32::to_bits);
    [x, y, z, a, c, d, e]
}
fn run(name: &str, n: u32, mut step: impl FnMut() -> bool) {
    let mut times = Vec::with_capacity(8192);
    for _ in 0..8192 {
        let now = Instant::now();
        let done = black_box(step());
        times.push(now.elapsed().as_nanos());
        if done {
            break;
        }
    }
    assert!(times.len() < 8192);
    times.sort_unstable();
    let p = |k: usize| times[(times.len() * k).div_ceil(100) - 1];
    println!(
        "{name},{n},{},{},{},{},{}",
        times.len(),
        p(50usize),
        p(95),
        p(99),
        times[times.len() - 1]
    );
}
fn reference(n: u32) -> BTreeMap<u32, Body> {
    let s = shape();
    let mut bodies = BTreeMap::new();
    let mut live = Vec::new();
    for id in 1..=n {
        let f = s.spawn(id, anchor(id), 0.45, 0);
        live.push((id, f));
        bodies.insert(id, f.body(id, s));
    }
    run("serial", n, || {
        live.retain_mut(|(id, f)| {
            let done = f.step(s, world());
            *bodies.get_mut(id).unwrap() = f.body(*id, s);
            !done
        });
        live.is_empty()
    });
    bodies
}
fn main() {
    println!("policy,bodies,ticks,p50_ns,p95_ns,p99_ns,max_ns");
    for n in [24, 1156, 16384] {
        let expected = reference(n);
        use native_engine::{
            Simulator,
            ground::{Dynamics, Origin},
        };
        for workers in [1, 2, 4, 8] {
            if n > 1156 && workers != 4 {
                continue;
            }
            let pool = Simulator::new(workers).unwrap();
            let mut sim = Dynamics::default();
            for id in 1..=n {
                sim.insert(
                    id,
                    shape(),
                    shape().spawn(id, anchor(id), 0.45, 0),
                    Origin::Map,
                )
                .unwrap();
            }
            run(&format!("staged-{workers}"), n, || {
                sim.step(Some(&pool), world(), Vec3::ZERO, |_| {});
                sim.waiting() == 0 && sim.awake() == 0
            });
            assert_eq!(sim.values().len(), expected.len());
            for body in sim.values() {
                assert_eq!(stamp(body), stamp(&expected[&body.id]));
            }
        }
    }
}
