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

#[test]
fn spatial_queries_match_full_scan_before_motion_after_motion_and_removal() {
    use crate::ground::InteractionRay;
    for n in [1000, 10000] {
        let mut d = Dynamics::default();
        for i in 1..=n {
            add(&mut d, i, 100. + i as f32, Origin::Map)
        }
        let eye = Vec3::new(15.99, 0.875, 0.);
        let ray = InteractionRay {
            eye,
            direction: Vec3::X,
            third_person: true,
        };
        for id in [n + 2, n + 1] {
            let mut s = shape();
            s.half = Vec3::new(3.9, 0.5, 0.7);
            d.insert(id, s, s.spawn(id, Vec3::X * 21., 0.4, 1), Origin::Released)
                .unwrap();
        }
        let compare = |d: &Dynamics| {
            let check = |_: Vec3, _: Vec3| true;
            assert_eq!(
                ray.item(d.values(), None, check),
                ray.item(d.candidates(eye), None, check)
            );
            assert!(d.candidates(eye).count() <= 2);
            assert_eq!(ray.item(d.candidates(eye), None, |_, _| false), None);
        };
        compare(&d);
        d.step(None, floor(), eye, |_| {});
        compare(&d);
        d.remove(n + 1);
        compare(&d);
        d.retain(|_| false);
        assert_eq!(d.candidates(eye).count(), 0);
    }
}

#[test]
fn dense_tied_hits_keep_the_reference_winner() {
    let mut d = Dynamics::default();
    for id in (1..=1000).rev() {
        // Spawn randomizes orientation by seed. Use one seed for a true tie.
        let s = shape();
        d.insert(id, s, s.spawn(1, Vec3::X * 3., 0., 0), Origin::Map)
            .unwrap();
    }
    let eye = d.get(1).unwrap().center.with_x(0.);
    let ray = crate::ground::InteractionRay {
        eye,
        direction: Vec3::X,
        third_person: false,
    };
    assert_eq!(d.candidates(eye).count(), 1000);
    let id = ray.item(d.candidates(eye), None, |_, _| true);
    assert_eq!(id, ray.item(d.values(), None, |_, _| true));
    assert_eq!(id, Some(1));
}

#[test]
fn one_batch_of_stranded_bodies_returns_in_the_same_order_with_all_worker_counts() {
    let terrain = crate::terrain::HeightField::new([-4., -4.], 1., [9, 9], vec![4.; 81]).unwrap();
    // At least 16 boxes exercise the indexed minimum. There is still a
    // real lower platform by the Z axis, but this batch misses it.
    let boxes: crate::Obstacles = (0..17)
        .map(|i| Aabb {
            min: [-2., -2. - i as f32, -3.],
            max: [-1., -1. - i as f32, 3.],
        })
        .collect();
    let world = DropWorld {
        terrain: Some(&terrain),
        boxes: &boxes,
        triangles: None,
    };
    let count = 2 * PARALLEL_MIN;
    let trace = |workers| {
        let sim = Simulator::new(workers).unwrap();
        let mut d = Dynamics::default();
        for index in 0..count {
            let id = 1 + index as u32;
            let pos = Vec3::new(9., -21., (index % 5) as f32 - 2.);
            d.insert(id, shape(), shape().spawn(id, pos, 0., 0), Origin::Released)
                .unwrap();
        }
        let mut frames = Vec::new();
        for tick in 1..=90 {
            let mut ids = Vec::new();
            let moved = d.step(Some(&sim), world, Vec3::ZERO, |body| ids.push(body.id));
            if tick == 1 {
                assert_eq!(moved, count);
                assert_eq!(ids, (1..=count as u32).collect::<Vec<_>>());
                assert!(d.values().all(|body| body.base.x < 4. && body.base.y > 3.9));
            }
            if [1, 2, 12, 30, 90].contains(&tick) {
                frames.push((ids, serde_json::to_vec(&d.freeze()).unwrap()));
            }
        }
        assert_eq!((d.len(), d.awake(), d.waiting()), (count, 0, 0));
        frames
    };
    let one = trace(1);
    for workers in [2, 4, 8] {
        assert_eq!(trace(workers), one, "workers={workers}");
    }
}

#[test]
fn an_item_taller_than_the_entire_room_is_kept_on_the_roof() {
    let terrain = crate::terrain::HeightField::new([-4., -4.], 1., [9, 9], vec![4.; 81]).unwrap();
    let roof = [Aabb {
        min: [-4., 6., -4.],
        max: [4., 6.2, 4.],
    }];
    let world = DropWorld {
        terrain: Some(&terrain),
        boxes: &roof,
        triangles: None,
    };
    let feet = Vec3::new(0., 4., 0.);
    let player = crate::Player::spawn_on_terrain(feet.into(), &terrain);
    assert!(player.valid_in_scene(world));
    let mut d = Dynamics {
        spawn: Some(feet),
        ..Default::default()
    };
    let shape = Shape {
        half: Vec3::splat(1.05),
        center: Vec3::ZERO,
        ..shape()
    };
    let fall = shape.spawn(1, Vec3::new(8., -6., 0.), 0., 0);
    d.insert(1, shape, fall, Origin::Released).unwrap();
    for tick in 1..=600 {
        d.step(None, world, feet, |_| {});
        assert_eq!(d.len(), 1);
        assert!(d.get(1).unwrap().center.y > 7.23, "tick {tick}");
    }
    assert_eq!(d.awake(), 0);
    assert!(d.supported_on_map(world));
}

#[test]
fn restored_sleep_uses_the_same_implicit_floor_as_simulation() {
    let empty = DropWorld::default();
    let mut flat = Dynamics::standalone();
    let mut scene = Dynamics::default();
    for sim in [&mut flat, &mut scene] {
        add(sim, 4, 0., Origin::Released);
    }
    for _ in 0..600 {
        flat.step(None, empty, Vec3::ZERO, |_| {});
        scene.step(None, floor(), Vec3::ZERO, |_| {});
    }
    for sim in [&flat, &scene] {
        assert_eq!((sim.awake(), sim.waiting(), sim.sleeping.len()), (0, 0, 1));
        assert!(sim.get(4).unwrap().base.y.abs() < 0.01);
    }
    assert!(flat.supported_on_map(empty));
    assert!(scene.supported_on_map(floor()));
    let mut shelf = Dynamics::standalone();
    let raised = [Aabb {
        max: [512., 0.4, 512.],
        ..FLOOR
    }];
    let room = DropWorld {
        boxes: &raised,
        ..empty
    };
    add(&mut shelf, 4, 0., Origin::Released);
    for _ in 0..600 {
        shelf.step(None, room, Vec3::ZERO, |_| {});
    }
    assert_eq!(shelf.sleeping.len(), 1);
    assert!(shelf.supported_on_map(room));
    assert!(!shelf.supported_on_map(empty));
    // The same pose cannot be supported in a scene with no zero plane.
    assert!(!scene.supported_on_map(empty));
}

#[test]
fn the_collider_center_decides_regional_admission_in_both_directions() {
    use crate::{RegionCoordinate as Key, regions::Window};
    let scene = |x| Window::new(Key { x, y: 32 }, &crate::Obstacles::default(), []).unwrap();
    let near = scene(32);
    let far = scene(33);
    let mut observed = vec![];
    for (x, offset) in [(256.05, -0.25), (255.95, 0.25)] {
        let mut d = Dynamics::standalone();
        let s = Shape {
            center: Vec3::X * offset,
            ..shape()
        };
        let anchor = Vec3::new(x, 4., 64.);
        let first = d
            .insert(1, s, s.spawn(1, anchor, 0., 0), Origin::Map)
            .unwrap();
        assert_ne!(
            near.supports_item(first.anchor.to_array()),
            near.supports_item(first.center.to_array())
        );
        let mut frames = vec![];
        for window in [&near, &near, &far, &near] {
            let previous = d.get(1).unwrap().center.y;
            let moved = d.step_in(
                None,
                DropWorld::default(),
                Vec3::new(127., 0., 64.),
                Some(window),
                |_| {},
            );
            let fell = d.get(1).unwrap().center.y < previous;
            frames.push((d.waiting(), moved, fell));
        }
        observed.push(frames);
    }
    let yes = (0, 1, true);
    let no = (1, 0, false);
    assert_eq!(observed, [vec![yes; 4], vec![no, no, yes, (0, 0, false)]]);
}

#[test]
fn pending_items_follow_a_change_in_the_second_active_region() {
    use crate::{
        RegionCoordinate as Key,
        regions::{Centers, Window},
    };
    let mut d = Dynamics::standalone();
    let first = [-1., 0., 0.];
    let last = [1024., 0., 0.];
    let scene = |point| {
        Window::around(
            Centers::from_keys([first, point].map(|p| Key::checked(p).unwrap())).unwrap(),
            &crate::Obstacles::default(),
            [],
        )
        .unwrap()
    };
    let old = scene([128., 0., 0.]);
    let next = scene(last);
    assert_eq!(old.center(), next.center());
    // Nearest to seat zero remains dormant, the later entry moves into the active set.
    add(&mut d, 1, 640., Origin::Map);
    add(&mut d, 2, last[0], Origin::Map);
    let mut events = vec![];
    for _ in 0..2 {
        d.step_in(
            None,
            DropWorld::default(),
            Vec3::from_array(first),
            Some(&old),
            |b| events.push(b.id),
        );
    }
    assert_eq!(d.waiting(), 2);
    d.step_in(
        None,
        DropWorld::default(),
        Vec3::from_array(first),
        Some(&next),
        |b| events.push(b.id),
    );
    assert_eq!(events, [2]);
    assert_eq!(d.waiting(), 1);
    let y = d.get(2).unwrap().base.y;
    d.step_in(
        None,
        DropWorld::default(),
        Vec3::from_array(first),
        Some(&old),
        |b| events.push(b.id),
    );
    assert_eq!(d.get(2).unwrap().base.y, y);
    d.step_in(
        None,
        DropWorld::default(),
        Vec3::from_array(first),
        Some(&next),
        |b| events.push(b.id),
    );
    assert!(d.get(2).unwrap().base.y < y);
    assert_eq!(events, [2, 2]);
}

#[test]
fn active_bodies_outside_the_window_do_not_count_as_simulated_work() {
    use crate::{
        RegionCoordinate,
        regions::{Centers, Window},
    };
    let scene = |x| {
        Window::around(
            Centers::from_keys([RegionCoordinate::checked([x, 0., 0.]).unwrap()]).unwrap(),
            &crate::Obstacles::default(),
            [],
        )
        .unwrap()
    };
    let mut d = Dynamics::standalone();
    for i in 1..=1024 {
        add(
            &mut d,
            i,
            if i == 1024 { 257. } else { 127. },
            Origin::Released,
        );
    }
    let pool = Simulator::new(4).unwrap();
    let mut previous = d.advanced_total();
    assert_eq!(previous, 0);
    for (x, moved) in [(129., 1024), (127., 1023), (1024., 0)] {
        let before = d.get(1024).unwrap().base;
        let mut published = 0;
        assert_eq!(
            d.step_in(
                Some(&pool),
                DropWorld::default(),
                Vec3::X * x,
                Some(&scene(x)),
                |_| published += 1
            ),
            moved
        );
        assert_eq!((d.len(), d.awake(), d.waiting()), (1024, 1024, 0));
        let current = d.advanced_total();
        assert_eq!(
            (current.wrapping_sub(previous), published),
            (moved as u64, moved)
        );
        previous = current;
        assert_eq!(d.get(1024).unwrap().base != before, moved == 1024);
        assert_eq!(d.active_motion().filter(|(_, _, v)| v.y < 0.).count(), 1024);
    }
    d.step_in(None, DropWorld::default(), Vec3::ZERO, None, |_| {});
    assert_eq!(d.advanced_total(), 1024 + 1023 + 1024);
    d.retain(|_| false);
    d.step_in(None, DropWorld::default(), Vec3::ZERO, None, |_| {});
    assert_eq!(d.advanced_total(), 1024 + 1023 + 1024);
}
