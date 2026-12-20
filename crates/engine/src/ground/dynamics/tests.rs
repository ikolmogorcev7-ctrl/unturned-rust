use super::*;
use glam::Quat;

const FLOOR: Aabb = Aabb {
    min: [-512., -1., -512.],
    max: [512., 0., 512.],
};
fn shape() -> Shape {
    Shape {
        half: Vec3::splat(0.125),
        center: Vec3::Y * 0.125,
        pivot: Vec3::ZERO,
        height: 0.125,
        orientation: Quat::IDENTITY,
    }
}
fn add(sim: &mut Dynamics, id: u32, x: f32, origin: Origin) {
    let s = shape();
    sim.insert(id, s, s.spawn(id, Vec3::X * x, 0., 0), origin)
        .unwrap();
}
fn floor() -> DropWorld<'static> {
    DropWorld {
        boxes: &[FLOOR],
        ..DropWorld::default()
    }
}

#[test]
fn pickup_before_admission_does_not_revive_a_stale_pose() {
    let mut sim = Dynamics::default();
    for id in (1..=300).rev() {
        add(&mut sim, id, id as f32, Origin::Map);
    }
    assert_eq!(sim.values().len(), 300);
    assert_eq!(sim.get(300).unwrap().anchor, Vec3::X * 300.);
    let mut published = Vec::new();
    sim.step(None, floor(), Vec3::ZERO, |b| published.push(b.id));
    assert_eq!(published, (1..=INITIAL_BATCH as u32).collect::<Vec<_>>());
    assert!(sim.remove(299).is_some());
    assert!(sim.remove(299).is_none());
    add(&mut sim, 299, -1., Origin::Released);
    published.clear();
    sim.step(None, floor(), Vec3::X * 300., |b| published.push(b.id));
    assert!(published.contains(&300));
    assert_eq!(published.iter().filter(|&&id| id == 299).count(), 1);
    assert_eq!(sim.get(299).unwrap().anchor, -Vec3::X);
    sim.retain(|id| id == 299);
    assert_eq!((sim.values().len(), sim.awake(), sim.waiting()), (1, 1, 0));
}

#[test]
fn sleep_no_dispatch_and_partial_wake_on_removed_floor() {
    let mut sim = Dynamics::default();
    add(&mut sim, 4, 0., Origin::Released);
    add(&mut sim, 22, 10., Origin::Released);
    for _ in 0..400 {
        sim.step(None, floor(), Vec3::ZERO, |_| {});
    }
    let before = sim.get(4).unwrap().base;
    assert_eq!(
        sim.step(None, floor(), Vec3::ZERO, |_| panic!("republished sleeper")),
        0
    );
    assert_eq!(
        sim.wake_in(Aabb {
            min: [f32::NAN; 3],
            max: [1.; 3]
        }),
        0
    );
    assert_eq!(
        sim.wake_in(Aabb {
            min: [2.; 3],
            max: [1.; 3]
        }),
        0
    );
    assert_eq!(
        sim.wake_in(Aabb {
            min: [-1.; 3],
            max: [1., 0., 1.]
        }),
        1
    );
    assert_eq!(sim.wake_in(FLOOR), 1);
    assert_eq!(sim.wake_in(FLOOR), 0);
    sim.remove(22);
    assert_eq!(
        sim.step(None, DropWorld::default(), Vec3::ZERO, |b| assert_eq!(
            b.id,
            4
        )),
        1
    );
    assert!(sim.get(4).unwrap().base.y < before.y);
    assert_eq!(sim.get(4).unwrap().anchor, Vec3::ZERO);
}

#[test]
fn rejection_leaves_publication_and_motion_unchanged() {
    let mut sim = Dynamics::default();
    add(&mut sim, 7, 0., Origin::Map);
    let s = shape();
    let f = s.spawn(7, Vec3::Y, 0., 0);
    assert_eq!(
        sim.insert(7, s, f, Origin::Released).unwrap_err(),
        InsertError::Duplicate
    );
    assert_eq!(
        sim.insert(
            8,
            Shape {
                half: Vec3::ZERO,
                ..s
            },
            f,
            Origin::Released
        )
        .unwrap_err(),
        InsertError::Invalid
    );
    assert_eq!(
        sim.insert(8, s, s.spawn(8, Vec3::NAN, 0., 0), Origin::Released)
            .unwrap_err(),
        InsertError::Invalid
    );
    assert_eq!((sim.values().len(), sim.awake(), sim.waiting()), (1, 0, 1));
}

#[test]
fn every_commit_matches_with_one_two_four_and_eight_workers() {
    fn trace(n: usize) -> Vec<(u32, [u32; 3], [u32; 4])> {
        let mut sim = Dynamics::default();
        for id in 1..=180 {
            add(&mut sim, id, (id % 13) as f32, Origin::Map);
        }
        let pool = Simulator::new(n).unwrap();
        let mut result = Vec::new();
        for t in 0..36 {
            if t == 12 {
                sim.retain(|id| id % 7 != 2);
            }
            sim.step(Some(&pool), floor(), Vec3::ZERO, |b| {
                result.push((
                    b.id,
                    b.base.to_array().map(f32::to_bits),
                    b.rotation.to_array().map(f32::to_bits),
                ))
            });
            result.push((0, [t, sim.awake() as u32, sim.waiting() as u32], [0; 4]));
        }
        result
    }
    let one = trace(1);
    for n in [2, 4, 8] {
        assert_eq!(one, trace(n));
    }
}
