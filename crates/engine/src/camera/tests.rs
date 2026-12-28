use super::*;
use crate::{
    Player, RegionCoordinate, Simulator, World,
    ground::{DropWorld, GroundAction, GroundRequest, Shape},
    inventory::actor::Scenario,
    ladder::LadderVolume,
    life::Life,
    regions::{Collider, Mask, Region, Window},
    simulation::{Command, Scene, Session, TurnInput, reach::Reach},
    terrain::HeightField,
};
use Shoulder::{Left, Right};
use serde_json::json;

fn body(id: u32, centre: Vec3) -> crate::ground::Body {
    Shape {
        half: Vec3::splat(0.05),
        center: Vec3::ZERO,
        pivot: Vec3::ZERO,
        height: 0.,
        orientation: glam::Quat::IDENTITY,
    }
    .at(id, centre, 0.)
}

#[test]
fn settled_right_left_and_tilt_use_the_view_centre_without_changing_walk() {
    let player = Player::spawn([0.; 3]);
    let life = Life::default();
    let input = TurnInput::from_axes(0., -30_f32.to_radians(), [0., 1.], false, false);
    let cubes = [
        body(1, Vec3::new(0.8317, 0.18, -3.1019)),
        body(2, Vec3::new(-0.8317, 0.18, -3.1019)),
    ];
    for (side, id) in [(Right, 1), (Left, 2)] {
        let s = side.side();
        let sight = input.sight(&player, &life, Some(side), None, DropWorld::default());
        let v = sight.view;
        assert!(
            v.eye
                .abs_diff_eq(Vec3::new(s * 1.207145, 2.667079, 1.189449), 2e-6)
        );
        assert!(
            v.direction
                .abs_diff_eq(Vec3::new(-s * 0.075479, -0.5, -0.86273), 2e-6)
        );
        assert_eq!(v.item(&cubes, None, |_, _| true), Some(id));
        assert_eq!(sight.personal.item(&cubes, None, |_, _| true), None);
        assert_eq!(input.movement.wish_direction, [0., -1.]);

        let tilted = input
            .sight(&player, &life, None, Some(side), DropWorld::default())
            .view;
        assert!(
            tilted
                .eye
                .abs_diff_eq(Vec3::new(s * 0.598535, 1.644462, 0.), 2e-6)
        );
        assert!(
            tilted
                .direction
                .abs_diff_eq(Vec3::new(-s * 0.171010, -0.469846, -0.866025), 2e-6)
        );
        assert!((tilted.direction.length() - 1.).abs() < 1e-6);
        for (r, reach) in [(v, 6.), (tilted, 4.)] {
            for (n, hit) in [(reach - 0.1, true), (reach + 0.12, false)] {
                let b = body(id, r.eye + r.direction * n);
                assert_eq!(r.item([&b], None, |_, _| true), hit.then_some(id));
            }
        }
    }
}

#[test]
fn leaning_rechecks_side_clearance_and_allowed_movement() {
    let player = Player::spawn([0.; 3]);
    let life = Life::default();
    let obstacles = [Aabb {
        min: [0.75, 0., -0.5],
        max: [0.85, 3., 0.5],
    }];
    let world = DropWorld {
        boxes: &obstacles,
        ..Default::default()
    };
    let run = TurnInput::from_axes(0., 0., [0., 1.], true, false);
    let stand = TurnInput::from_axes(0., 0., [0.; 2], true, false);
    let ray =
        |input: TurnInput, life: &Life, side| input.sight(&player, life, None, side, world).view;
    let eye = Vec3::Y * 1.75;
    assert_eq!(ray(stand, &life, Some(Right)).eye, eye);
    assert_eq!(ray(stand, &life, None).eye, eye);
    assert!(ray(stand, &life, Some(Left)).eye.x < -0.59);
    assert_eq!(ray(run, &life, Some(Left)).eye, eye);
    let mut broken = Life::default();
    broken.apply(crate::life::Effect {
        broken: Some(true),
        ..Default::default()
    });
    assert!(ray(run, &broken, Some(Left)).eye.x < -0.59);
}

fn target_rules(x: f32) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":11,
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":7,"shortcuts":[null,null,null,null,null,null,null,null],"items":[],
        "spawns":[{"kind":13,"quality":47,"fill_percent":62,"yaw":0.,"position":[x,1.13,-2.]}]
    })).unwrap()
}

fn setup(x: f32) -> Session {
    let mut world = World::demo(42, 0);
    world.obstacles.clear();
    Session::new(world, &Scenario::load(&target_rules(x)).unwrap()).unwrap()
}

#[test]
fn camera_clearance_and_target_visibility_use_different_region_masks() {
    let sim = Simulator::new(1).unwrap();
    let behind = Aabb {
        min: [0., 1., 0.7],
        max: [0.61, 3., 0.93],
    };
    let ahead = Aabb {
        min: [0.75, 1., -1.1],
        max: [1.4, 2.4, -1.],
    };
    for (bounds, mask, expected) in [
        (&behind, Mask::CAMERA, false),
        (&behind, Mask::AIM, true),
        (&behind, Mask::PLAYER, true),
        (&ahead, Mask::CAMERA, true),
        (&ahead, Mask::AIM, false),
        (&ahead, Mask::ITEM, true),
    ] {
        let mut game = setup(0.928);
        let home = RegionCoordinate::checked([0.; 3]).unwrap();
        let region = Region {
            schema: 1,
            key: RegionCoordinate::checked(bounds.min).unwrap(),
            colliders: vec![Collider {
                id: 1,
                mask,
                bounds: bounds.clone(),
            }],
        };
        let window = Window::new(home, &game.world().obstacles, [&region]).unwrap();
        let scene = Scene {
            regions: Some(&window),
            ..Default::default()
        };
        let pick = Command {
            third_person: true,
            ground: Some(GroundRequest {
                action: GroundAction::Pick,
                revision: game.snapshot().revision,
                id: 1,
            }),
            ..Default::default()
        };
        let result = game.step(&sim, 1, pick, &scene).unwrap();
        assert_eq!(result.pickup.is_some(), expected, "{bounds:?} {mask:?}");
        assert_eq!(
            game.snapshot().ground.unwrap().last_request,
            Some((1, 1, expected))
        );
    }
}

#[test]
fn strict_wire_accepts_only_discrete_view_controls_and_rejects_bad_history() {
    let sim = Simulator::new(1).unwrap();
    let mut game = setup(0.928);
    let original = serde_json::to_vec(&game.freeze()).unwrap();
    let invalid = Command {
        shoulder: Some(Right),
        ..Default::default()
    };
    assert!(game.step(&sim, 1, invalid, &Scene::default()).is_err());
    for v in [
        json!({"origin":[0.,1.,0.]}),
        json!({"direction":[0.,0.,1.]}),
        json!({"eye":[0.,1.,0.]}),
        json!({"lean":1}),
        json!({"shoulder":"middle"}),
    ] {
        assert!(serde_json::from_value::<Command>(v).is_err());
    }
    for cmd in [
        Command {
            third_person: true,
            ..invalid
        },
        Command {
            lean: Some(Left),
            ..Default::default()
        },
    ] {
        assert!(cmd.valid());
        assert_eq!(
            serde_json::from_value::<Command>(serde_json::to_value(cmd).unwrap()).unwrap(),
            cmd
        );
        assert!(
            game.replay_journal_v1(&sim, 1, cmd, &Scene::default())
                .is_err()
        );
        assert!(
            game.replay_journal_v2(&sim, 1, cmd, &Scene::default())
                .is_err()
        );
    }
    assert_eq!(serde_json::to_vec(&game.freeze()).unwrap(), original);
}

#[test]
fn ladder_is_selected_by_camera_but_the_approach_starts_at_personal_aim() {
    let terrain = HeightField::new([-5.; 2], 1., [11; 2], vec![0.; 121]).unwrap();
    let triangles = StaticTriangleScene::new(Vec::new()).unwrap();
    let ladders = [LadderVolume::new(
        [0.928, 2., -2.],
        [0.928, 2., -2.],
        [0.575, 0.075, 2.],
        [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
    )
    .unwrap()];
    // Blocks the player's ordinary approach, out of the side camera and
    // also out of the personal sphere after leaning to the right.
    let boxes = [Aabb {
        min: [0.05, 0., -0.9],
        max: [0.22, 2.6, -0.75],
    }];
    let reach = Reach {
        boxes: &boxes,
        sight: &boxes,
        terrain: &terrain,
        triangles: &triangles,
        ladders: &ladders,
    };
    let world = DropWorld {
        boxes: &boxes,
        terrain: Some(&terrain),
        triangles: Some(&triangles),
    };
    let input = TurnInput::looking(0., 0.);
    for lean in [None, Some(Right)] {
        let mut player = Player::spawn([0.; 3]);
        let controls = input.aiming(&Life::default(), Some(Right), lean, world);
        let sight = controls.sight(&player);
        let hit = reach.hover(&player, sight.view).unwrap();
        assert_eq!(hit.ladder_index, 0);
        let mut distant = Player::spawn([0., 0., 8.]);
        assert!(
            controls
                .enter_ladder(&mut distant, 0, &reach, None)
                .is_none(),
            "an old view allowed a player to attach from ten metres away"
        );
        assert_eq!(distant.position, [0., 0., 8.]);
        let success = controls
            .enter_ladder(&mut player, 0, &reach, None)
            .is_some();
        assert_eq!(success, lean.is_some());
        if success {
            assert!(player.is_climbing());
            let next = input.sight(&player, &Life::default(), None, Some(Right), world);
            assert_eq!(next.personal.eye.x, player.position[0]);
        } else {
            assert_eq!(player.position, [0.; 3]);
        }
    }
}

#[test]
fn blocked_lean_below_a_ceiling_keeps_the_aim_above_the_capped_camera() {
    let boxes = [
        Aabb {
            min: [-2., 1.30, -3.],
            max: [2., 1.6, 1.],
        },
        Aabb {
            min: [0.6, 0., -1.],
            max: [0.7, 1.3, 1.],
        },
    ];
    let world = DropWorld {
        boxes: &boxes,
        ..Default::default()
    };
    let mut player = Player::spawn([0.; 3]);
    player.try_set_stance(PlayerStance::Crouch, world.boxes, None, None);
    let look = TurnInput::looking(0., 0.);
    let item = body(7, Vec3::new(0., 1.0499, -2.));
    for held in [None, Some(Right)] {
        let sight = look.sight(&player, &Life::default(), None, held, world);
        assert!(
            sight.view.eye.abs_diff_eq(Vec3::Y * 1.0499, 1e-5),
            "{:?}",
            sight.view
        );
        assert_eq!(sight.personal.eye, Vec3::Y * 1.2);
        assert_eq!(sight.view.item([&item], None, |_, _| true), Some(7));
        assert_eq!(sight.personal.item([&item], None, |_, _| true), None);
    }
}

#[test]
fn leaning_with_water_on_the_map_checks_clearance_only_for_a_real_refill() {
    use crate::{ground::WaterVolume, life::WaterKind};
    let rules = Scenario::load(
        &serde_json::to_vec(&json!({
            "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
            "catalog":[{"definition":{"id":337,"size":[2,2],"flask":{"clean_water":35}},
                "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}}}],
            "items":[{"id":2,"kind":337,"water":0,"place":{"page":2,"cell":[0,0]}}],
            "shortcuts":[2,null,null,null,null,null,null,null]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut world = World::demo(42, 0);
    world.obstacles.clear();
    world.obstacles.push(Aabb {
        min: [-2., 0., -2.05],
        max: [2., 2.5, -2.],
    });
    let mut game = Session::new(world, &rules).unwrap();
    let sim = Simulator::new(1).unwrap();
    let waters = [WaterVolume {
        center: [0.598535, 1.644462, -2.],
        size: [0.08; 3],
        water: WaterKind::Clean,
    }];
    let scene = Scene {
        waters: &waters,
        ..Default::default()
    };
    CAMERA_CHECKS.set(0);
    let mut starts = Vec::new();
    for tick in 1..=64 {
        let cmd = Command {
            lean: Some(Right),
            slot: (tick == 14).then_some(2),
            secondary: tick == 42,
            ..Command::default()
        };
        if game.step(&sim, tick, cmd, &scene).unwrap().started {
            starts.push(tick);
        }
        if matches!(tick, 12 | 41 | 43) {
            assert_eq!(CAMERA_CHECKS.get(), 0, "checks at {tick}");
        }
    }
    // The ninth 80 ms equipment step occurs at ceil(9 * 24/5) = 44.
    assert_eq!(starts, [44]);
    assert_eq!(CAMERA_CHECKS.get(), 1);
    assert_eq!(game.actor().state.item(2).unwrap().water, WaterKind::Clean);
}
