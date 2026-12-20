use super::*;
use crate::{Body, Simulator, World};
const HOME: RegionCoordinate = RegionCoordinate { x: 32, y: 32 };
fn cell(n: u16) -> Region {
    Region {
        schema: 1,
        key: HOME,
        colliders: (0..n)
            .map(|id| Collider {
                id,
                mask: if id % 2 == 0 {
                    Mask::PLAYER | Mask::CAMERA
                } else {
                    Mask::BODY | Mask::AIM
                },
                bounds: Aabb {
                    min: [f32::from(id), 0., 0.],
                    max: [f32::from(id) + 1., 1., 1.],
                },
            })
            .collect(),
    }
}
#[test]
fn masked_queries_preserve_authored_ids_in_scan_and_tree() {
    for count in [6, 64] {
        let r = cell(count);
        let win = Window::new(HOME, &Obstacles::default(), [&r]).unwrap();
        for mask in [
            Mask::PLAYER,
            Mask::AIM,
            Mask::BODY,
            Mask::CAMERA,
            Mask::ITEM,
            Mask::ALL,
        ] {
            let q = win.query(mask);
            let actual: Vec<_> = q
                .view()
                .query([0.; 3], [128.; 3])
                .map(|(i, _)| win.id(i).unwrap())
                .collect();
            let expected: Vec<_> = r
                .colliders
                .iter()
                .filter(|c| c.mask.intersects(mask))
                .map(|c| ColliderId::Regional(HOME, c.id))
                .collect();
            assert_eq!(actual, expected);
        }
        let mut item = Body {
            position: [0.5, 2., 0.5],
            velocity: [0., -120., 0.],
        };
        let mut blocked = item.clone();
        crate::integrate_body(&mut item, win.query(Mask::ITEM).view());
        crate::integrate_body(&mut blocked, win.query(Mask::PLAYER).view());
        assert!(item.position[1] < blocked.position[1]);
    }
}
#[test]
fn guard_grid_and_mask_validation_reject_ambiguous_colliders() {
    assert!(RegionCoordinate::checked([f32::from_bits(4096f32.to_bits() - 1), 0., 0.]).is_none());
    assert_eq!(
        RegionCoordinate::checked([-4096., 0., -4096.]),
        Some(RegionCoordinate { x: 0, y: 0 })
    );
    assert!(Mask::try_from(0).is_err());
    assert!(Mask::try_from(32).is_err());
    let mut r = cell(2);
    assert!(r.valid());
    assert!(Window::new(HOME, &Obstacles::default(), [&r, &r]).is_none());
    r.colliders[1].id = 0;
    assert!(!r.valid());
    r.colliders[1].id = 1;
    r.colliders[1].bounds.max[0] = 128.01;
    assert!(!r.valid());
    r.colliders[1].bounds.max[0] = 128.;
    assert!(r.valid());
}
#[test]
fn inactive_bodies_are_retained_and_wake_on_region_change() {
    let mut world = World::demo(3, 0);
    world.bodies = vec![
        Body {
            position: [10., 5., 1.],
            velocity: [1., 0., 0.],
        },
        Body {
            position: [130., 5., 1.],
            velocity: [0.; 3],
        },
    ];
    let a = Window::new(HOME, &world.obstacles, []).unwrap();
    let b = Window::new(RegionCoordinate { x: 33, y: 32 }, &world.obstacles, []).unwrap();
    let sim = Simulator::new(2).unwrap();
    let start = world.bodies.clone();
    sim.step_active(&mut world, &a);
    assert_eq!(world.bodies[1], start[1]);
    assert_ne!(world.bodies[0], start[0]);
    let first = world.bodies[0].clone();
    sim.step_active(&mut world, &b);
    assert_eq!(world.bodies[0], first);
    assert_ne!(world.bodies[1], start[1]);
    assert_eq!(world.tick, 2);
}
