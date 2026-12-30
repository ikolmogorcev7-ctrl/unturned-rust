//! Physical releases, overflow and the same actions without a world.
use super::*;

fn panel(
    kind_size: Size,
    profile: bool,
    grow: bool,
) -> (crate::simulation::InventoryPlayer, crate::ground::Shape) {
    use crate::inventory::actor::{Actor, GroundRule, Rule, Rules};
    let ground = GroundRule {
        half: [0.18; 3],
        center: [0.; 3],
        pivot: [0.; 3],
        height: 0.18,
    };
    let definition = def(1, kind_size);
    let mut world = Inventory::new(grid(2, [2, 2]), grid(8, [1, 3]), [definition], vec![]).unwrap();
    if grow {
        world = world.with_growing_nearby();
    }
    assert_eq!(world.apply(0, Action::Give(1)), Ok(1));
    let rules = Rules::new([Rule {
        definition,
        usable: false,
        equip_ticks: None,
        action: None,
        ground: profile.then_some(ground),
    }])
    .unwrap();
    (
        Actor::new(world, rules).unwrap().into(),
        ground.shape().unwrap(),
    )
}

#[test]
fn the_same_legacy_panel_can_run_with_separate_colliders_or_without_a_world() {
    use crate::inventory::actor::Edit;
    use crate::{
        ground::DropWorld,
        simulation::{GridCommand, ItemCommand, ItemSession},
    };
    use glam::Vec3;
    let mut failures = Vec::new();
    for size in [[1, 1], [2, 2]] {
        for profile in [false, true] {
            for physical in [false, true] {
                for grow in [true, false] {
                    for drag in [false, true] {
                        let (mut player, shape) = panel(size, profile, grow);
                        let before = player.state.clone();
                        let mut ground = physical.then(ItemSession::default);
                        if let Some(bodies) = ground.as_mut() {
                            bodies
                                .initialize(
                                    &player.inventory,
                                    Vec3::ZERO,
                                    DropWorld::default(),
                                    |_| Some(shape),
                                    |_, _| {},
                                )
                                .unwrap();
                        }
                        let edit = Edit {
                            revision: 1,
                            action: Action::Transfer(1, 8),
                        };
                        let grid = if drag {
                            GridCommand::Drag(edit)
                        } else {
                            GridCommand::Apply(edit, true)
                        };
                        let result = player
                            .item_command(ground.as_mut(), ItemCommand::Grid(grid, None, None))
                            .response
                            .edit
                            .unwrap();
                        if profile && !physical {
                            assert!(matches!(result, Err(Reject::InvalidData)));
                            assert_eq!(player.state, before);
                            assert_eq!(player.ground_revision(), 0);
                            continue;
                        }
                        let succeeds = size == [1, 1] || (physical && grow);
                        if succeeds != result.is_ok() {
                            failures.push((size, profile, physical, grow, drag, result.is_ok()));
                            continue;
                        }
                        if !succeeds {
                            assert!(matches!(result, Err(Reject::Full)));
                            assert_eq!(player.state, before);
                            assert_eq!(player.ground_revision(), 0);
                            assert_eq!(player.state.item(1).unwrap().place, Some(at(2, 0, 0, 0)));
                            continue;
                        }
                        assert!(result.unwrap().sent_to_ground);
                        assert_eq!(player.state.item(1).is_some(), size == [1, 1]);
                        assert_eq!(player.state.ground_items().count(), 1);
                        assert_eq!(player.state.gameplay_revision(), 2);
                        assert_eq!(player.ground_revision(), 2);
                        if let Some(mut bodies) = ground {
                            let mut count = 0;
                            bodies
                                .reconcile(
                                    &player.state,
                                    Vec3::ZERO,
                                    0.,
                                    |_| Some(shape),
                                    |p, d, _| p + d,
                                    |_, body, manual| {
                                        assert!(manual);
                                        assert_eq!(body.id, 1);
                                        count += 1;
                                    },
                                )
                                .unwrap();
                            assert_eq!(count, 1);
                            assert_eq!(bodies.len(), 1);
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn an_overflow_grant_preserves_ids_and_remains_atomic_without_bodies() {
    use crate::{
        ground::DropWorld,
        simulation::{ItemCommand, ItemSession},
    };
    use glam::Vec3;
    for physical in [false, true] {
        let (mut player, shape) = panel([2, 2], true, true);
        let before = player.state.clone();
        let mut ground = physical.then(ItemSession::default);
        if let Some(bodies) = ground.as_mut() {
            bodies
                .initialize(
                    &player.inventory,
                    Vec3::ZERO,
                    DropWorld::default(),
                    |_| Some(shape),
                    |_, _| {},
                )
                .unwrap();
        }
        let give = || ItemCommand::Grant {
            revision: 1,
            kind: 1,
            count: 3,
        };
        let result = player.item_command(ground.as_mut(), give()).grant.unwrap();
        if let Some(mut bodies) = ground {
            let granted = result.unwrap();
            assert_eq!(
                (granted.first_id, granted.carried, granted.dropped),
                (2, 0, 3)
            );
            assert_eq!(player.state.gameplay_revision(), 2);
            assert_eq!(player.state.items(), before.items());
            assert_eq!(player.ground_revision(), 2);
            let mut ids = Vec::new();
            bodies
                .reconcile(
                    &player.state,
                    Vec3::ZERO,
                    0.,
                    |_| Some(shape),
                    |p, d, _| p + d,
                    |i, _, manual| {
                        ids.push(i.id);
                        assert!(!manual);
                    },
                )
                .unwrap();
            assert_eq!(ids, [2, 3, 4]);
            assert_eq!(bodies.len(), 3);
            // The very next command without a world has no such permission.
            let expected = player.state.clone();
            assert!(matches!(
                player
                    .item_command(
                        None,
                        ItemCommand::Grant {
                            revision: 2,
                            kind: 1,
                            count: 1
                        }
                    )
                    .grant,
                Some(Err(Reject::Full))
            ));
            assert_eq!(player.state, expected);
        } else {
            assert!(matches!(result, Err(Reject::Full)));
            assert_eq!(player.state, before);
        }
    }
}

#[test]
fn grid_drop_and_drag_both_publish_one_manual_body_despite_the_short_gaps() {
    use crate::inventory::actor::{Actor, Edit, GroundRule, Rule, Rules};
    use crate::{
        ground::{DropWorld, scatter},
        simulation::{GridCommand, InventoryPlayer, ItemCommand, ItemSession},
    };
    use glam::Vec3;
    let ground = GroundRule {
        half: [0.18; 3],
        center: [0.; 3],
        pivot: [0.; 3],
        height: 0.18,
    };
    let shape = ground.shape().unwrap();
    let rules = Rules::new([def(1, [8, 16]), def(2, [8, 15])].map(|definition| Rule {
        definition,
        usable: false,
        equip_ticks: None,
        action: None,
        ground: Some(ground),
    }))
    .unwrap();
    for count in [4, MAX_LOCAL_ITEMS] {
        let mut world = page(count, true);
        for step in 0..=2 {
            world.refresh_nearby(|id| visible(step, id)).unwrap();
        }
        world.take_ground(1, Some(at(2, 0, 0, 0))).unwrap();
        assert_eq!(world.item(1).unwrap().place, Some(at(2, 0, 0, 0)));
        assert_eq!(rows(&world), [Some(0), Some(16), Some(0), Some(47)]);
        let revision = world.revision();
        let gameplay = world.gameplay_revision();
        for drag in [false, true] {
            let mut player =
                InventoryPlayer::from(Actor::new(world.clone(), rules.clone()).unwrap());
            let mut bodies = ItemSession::default();
            let feet = Vec3::new(0.0, 0.0, 1.0);
            let surface = DropWorld::default();
            bodies
                .initialize(&player.inventory, feet, surface, |_| Some(shape), |_, _| {})
                .unwrap();
            assert_eq!(bodies.len(), count - 1);
            let edit = Edit {
                revision,
                action: Action::Transfer(1, 8),
            };
            let request = if drag {
                GridCommand::Drag(edit)
            } else {
                GridCommand::Apply(edit, true)
            };
            let send = |player: &mut InventoryPlayer, bodies: &mut ItemSession| {
                player.item_command(Some(bodies), ItemCommand::Grid(request, None, None))
            };
            let result = send(&mut player, &mut bodies).response.edit.unwrap();
            let moved = result.unwrap_or_else(|e| panic!("count={count} drag={drag} {e:?}"));
            assert!(moved.sent_to_ground && !moved.picked_up && moved.id == 1);
            assert_eq!(player.ground_revision(), revision + 1);
            assert_eq!(player.state.gameplay_revision(), gameplay + 1);
            assert!(matches!(
                send(&mut player, &mut bodies).response.edit,
                Some(Err(Reject::Stale))
            ));
            assert_eq!(player.state.revision(), revision + 1);
            let yaw = 0.37;
            let (offset, _) = scatter(1, gameplay + 1, yaw, false);
            let anchor = surface.settle(feet, offset, shape.half.max_element());
            assert_ne!(
                anchor,
                surface.settle(
                    feet,
                    scatter(1, gameplay + 1, yaw, true).0,
                    shape.half.max_element()
                )
            );
            for round in 0..=1 {
                let mut cues = Vec::new();
                let mut copies = 0;
                bodies
                    .reconcile(
                        &player.state,
                        feet,
                        yaw,
                        |_| Some(shape),
                        |o, d, r| surface.settle(o, d, r),
                        |item, body, manual| {
                            if manual {
                                cues.push(item.id)
                            }
                            if item.id == 1 {
                                copies += 1;
                                assert_eq!(body.anchor, anchor);
                                assert_eq!((item.quality, item.fill_percent), (57, 81));
                            }
                        },
                    )
                    .unwrap();
                assert_eq!(copies, 1);
                assert_eq!(cues, if round == 0 { vec![1] } else { vec![] });
                assert_eq!(bodies.len(), count);
                assert_eq!(player.state.gameplay_revision(), gameplay + 1);
            }
            let ids = (1..=count as u32).collect();
            let changed = player.inventory.project_nearby(&ids).unwrap();
            assert_eq!(changed, count == MAX_LOCAL_ITEMS);
            if changed {
                assert_eq!(rows(&player.state), [Some(0), Some(16), Some(32), Some(47)]);
            }
            assert_eq!(player.state.instance_count(), count);
            assert_eq!(player.state.gameplay_revision(), gameplay + 1);
            assert!(!player.inventory.project_nearby(&ids).unwrap());
        }
    }
}
