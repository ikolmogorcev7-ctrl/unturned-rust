use super::*;

fn sloped_terrain(gradient: [f32; 2], base: f32) -> HeightField {
    let heights = (0..33)
        .flat_map(|z| {
            (0..33).map(move |x| {
                base + (x as f32 - 16.0) * gradient[0] + (z as f32 - 16.0) * gradient[1]
            })
        })
        .collect();
    HeightField::new([-16.0; 2], 1.0, [33, 33], heights).unwrap()
}

#[test]
fn terrain_walk_follows_gentle_uphill_and_downhill_in_every_direction() {
    for axis in 0..2 {
        for slope in [-0.5, 0.5] {
            for sign in [-1.0, 1.0] {
                let mut gradient = [0.0; 2];
                gradient[axis] = slope;
                let terrain = sloped_terrain(gradient, -10.0);
                let mut player = Player::spawn_on_terrain([0.0, -100.0, 0.0], &terrain);
                let mut wish = [0.0; 2];
                wish[axis] = sign;
                for _ in 0..120 {
                    player.step_on_terrain(
                        PlayerInput {
                            wish_direction: wish,
                            ..Default::default()
                        },
                        &[],
                        &terrain,
                    );
                    assert!(
                        player.grounded,
                        "slope {slope}, sign {sign}, axis {axis}: {player:?}"
                    );
                    assert_eq!(player.velocity[1], 0.0);
                    assert_eq!(
                        player.position[1],
                        player.terrain_support(&terrain).unwrap()
                    );
                }
                close(player.position[axis * 2], 9.0 * sign);
                assert!(player.position[1] < 0.0, "no implicit Y=0 floor");
            }
        }
    }
}

#[test]
fn terrain_jump_and_fast_fall_land_without_adding_airborne_impulses() {
    let terrain = sloped_terrain([0.25, 0.125], 30.0);
    let mut player = Player::spawn_on_terrain([0.0; 3], &terrain);
    let launch_height = player.position[1];
    let mut peak = launch_height;
    for tick in 0..90 {
        player.step_on_terrain(
            PlayerInput {
                wish_direction: [1.0, 0.0],
                jump: tick < 20,
                sprint: true,
            },
            &[],
            &terrain,
        );
        peak = peak.max(player.position[1]);
        assert!(player.position[1] >= player.terrain_support(&terrain).unwrap());
        if tick < 10 {
            assert!(!player.grounded);
        }
    }
    assert!(peak > launch_height + 0.7);
    assert!(player.grounded);
    close(player.position[0], 10.5);
    player.position[1] = 100.0;
    player.velocity[1] = -TERMINAL_SPEED;
    player.grounded = false;
    for _ in 0..100 {
        player.step_on_terrain(PlayerInput::default(), &[], &terrain);
        assert!(player.position[1] >= player.terrain_support(&terrain).unwrap());
    }
    assert!(player.grounded);
    assert_eq!(
        player.position[1],
        player.terrain_support(&terrain).unwrap()
    );
}

#[test]
fn terrain_patch_edges_keep_complete_box_inside_and_allow_retreat() {
    let terrain = HeightField::new([-3000.0; 2], 4.0, [3, 3], vec![-15.0; 9]).unwrap();
    let (min, max) = terrain.bounds();
    for axis in 0..2 {
        for sign in [-1.0, 1.0] {
            let mut player = Player::spawn_on_terrain([-2996.0, -100.0, -2996.0], &terrain);
            let mut wish = [0.0; 2];
            wish[axis] = sign;
            for _ in 0..180 {
                player.step_on_terrain(
                    PlayerInput {
                        wish_direction: wish,
                        sprint: true,
                        jump: false,
                    },
                    &[],
                    &terrain,
                );
                assert!(
                    f64::from(player.position[axis * 2]) - f64::from(PLAYER_HALF_WIDTH)
                        >= f64::from(min[axis])
                );
                assert!(
                    f64::from(player.position[axis * 2]) + f64::from(PLAYER_HALF_WIDTH)
                        <= f64::from(max[axis])
                );
                assert_eq!(player.position[1], -15.0);
                assert!(player.grounded);
            }
            let edge_position = player.position[axis * 2];
            wish[axis] = -sign;
            player.step_on_terrain(
                PlayerInput {
                    wish_direction: wish,
                    ..Default::default()
                },
                &[],
                &terrain,
            );
            assert!(sign * (player.position[axis * 2] - edge_position) < 0.0);
        }
    }
}

#[test]
fn steep_terrain_blocks_climbing_from_both_signs_and_axes() {
    for axis in 0..2 {
        for sign in [-1.0, 1.0] {
            let mut gradient = [0.0; 2];
            gradient[axis] = 2.0 * sign;
            let terrain = sloped_terrain(gradient, 0.0);
            let mut player = Player::spawn_on_terrain([0.0, -100.0, 0.0], &terrain);
            let start = player.position;
            let mut wish = [0.0; 2];
            wish[axis] = sign;
            for _ in 0..120 {
                player.step_on_terrain(
                    PlayerInput {
                        wish_direction: wish,
                        sprint: true,
                        jump: false,
                    },
                    &[],
                    &terrain,
                );
                assert_eq!(player.position, start);
                assert!(player.grounded);
            }
        }
    }
}

#[test]
fn terrain_ascent_does_not_push_player_into_overhang() {
    let terrain = sloped_terrain([0.25, 0.0], 0.0);
    let ceiling = Aabb {
        min: [-1.0, 3.0, -2.0],
        max: [10.0, 4.0, 2.0],
    };
    let mut player = Player::spawn_on_terrain([0.0, -100.0, 0.0], &terrain);
    for _ in 0..150 {
        player.step_on_terrain(
            PlayerInput {
                wish_direction: [1.0, 0.0],
                ..Default::default()
            },
            std::slice::from_ref(&ceiling),
            &terrain,
        );
        assert!(f64::from(player.position[1]) + f64::from(PLAYER_HEIGHT) <= 3.0);
        assert!(player.position[1] >= player.terrain_support(&terrain).unwrap());
    }
    // On a plane, the rounded sole's offset is R*(sqrt(1+slope²)-1),
    // rather than the old square-footprint offset R*abs(slope).
    let support_offset = STANCE_RADIUS * ((1.0_f32 + 0.25 * 0.25).sqrt() - 1.0);
    let last_clear_x = (3.0 - PLAYER_HEIGHT - support_offset) / 0.25;
    assert!(player.position[0] <= last_clear_x);
    assert!(player.position[0] > last_clear_x - WALK_SPEED * FIXED_DT - CONTACT_EPSILON);
    assert!(player.grounded);
}

#[test]
fn terrain_mode_preserves_translated_thin_wall_contacts() {
    let terrain = sloped_terrain([0.0; 2], 30.0);
    for axis in [0, 2] {
        for sign in [-1.0, 1.0] {
            let mut wall = Aabb {
                min: [-3.0, 30.0, -3.0],
                max: [3.0, 34.0, 3.0],
            };
            wall.min[axis] = -0.003;
            wall.max[axis] = 0.003;
            let mut position = [0.0, 30.0, 0.0];
            position[axis] = -sign * 2.0;
            let mut player = Player::spawn_on_terrain(position, &terrain);
            let mut wish = [0.0; 2];
            wish[axis / 2] = sign;
            for _ in 0..240 {
                player.step_on_terrain(
                    PlayerInput {
                        wish_direction: wish,
                        sprint: true,
                        jump: false,
                    },
                    std::slice::from_ref(&wall),
                    &terrain,
                );
                if sign > 0.0 {
                    assert!(
                        f64::from(player.position[axis]) + f64::from(PLAYER_HALF_WIDTH)
                            <= f64::from(wall.min[axis])
                    );
                } else {
                    assert!(
                        f64::from(player.position[axis]) - f64::from(PLAYER_HALF_WIDTH)
                            >= f64::from(wall.max[axis])
                    );
                }
                assert_eq!(player.position[1], 30.0);
                assert!(player.grounded);
            }
        }
    }
}

fn mesh_quad(axis: usize, plane: f32, radius: f32) -> Vec<[[f32; 3]; 3]> {
    let others: Vec<_> = (0..3).filter(|other| *other != axis).collect();
    let point = |a, b| {
        let mut point = [0.0; 3];
        point[axis] = plane;
        point[others[0]] = a;
        point[others[1]] = b;
        point
    };
    vec![
        [
            point(-radius, -radius),
            point(-radius, radius),
            point(radius, radius),
        ],
        [
            point(-radius, -radius),
            point(radius, radius),
            point(radius, -radius),
        ],
    ]
}

#[test]
fn mesh_walls_block_every_horizontal_face_repeatedly_and_allow_retreat() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    for axis in [0, 2] {
        for plane in [-0.003, 0.0, 0.003] {
            for sign in [-1.0, 1.0] {
                for reversed in [false, true] {
                    let mut triangles = mesh_quad(axis, plane, 10.0);
                    if reversed {
                        for triangle in &mut triangles {
                            triangle.swap(0, 2);
                        }
                    }
                    let scene = StaticTriangleScene::new(triangles).unwrap();
                    let mut position = [0.0; 3];
                    position[axis] = plane - sign * 2.0;
                    let mut player = Player::spawn_on_terrain(position, &terrain);
                    let tangent = 2 - axis;
                    for tick in 0..180 {
                        let mut wish = [0.0; 2];
                        wish[axis / 2] = sign;
                        wish[tangent / 2] = if tick % 2 == 0 { 1.0 } else { -1.0 };
                        player.step_on_scene(
                            PlayerInput {
                                wish_direction: wish,
                                sprint: true,
                                jump: false,
                            },
                            &[],
                            &terrain,
                            &scene,
                        );
                        if sign > 0.0 {
                            assert!(
                                f64::from(player.position[axis]) + f64::from(PLAYER_HALF_WIDTH)
                                    <= f64::from(plane)
                            );
                        } else {
                            assert!(
                                f64::from(player.position[axis]) - f64::from(PLAYER_HALF_WIDTH)
                                    >= f64::from(plane)
                            );
                        }
                        assert!(player.grounded);
                    }
                    let before = player.position[axis];
                    let mut wish = [0.0; 2];
                    wish[axis / 2] = -sign;
                    player.step_on_scene(
                        PlayerInput {
                            wish_direction: wish,
                            ..Default::default()
                        },
                        &[],
                        &terrain,
                        &scene,
                    );
                    assert!(sign * (player.position[axis] - before) < 0.0);
                }
            }
        }
    }
}

#[test]
fn mesh_floor_ceiling_and_edge_support_remain_stable_with_repeated_jumps() {
    let terrain = sloped_terrain([0.0; 2], -10.0);
    let mut triangles = mesh_quad(1, 2.0, 2.0);
    triangles.extend(mesh_quad(1, 4.5, 2.0));
    let scene = StaticTriangleScene::new(triangles).unwrap();
    // Start within the room; falling from above would land on the two-sided
    // roof, which correctly also acts as a floor on its upper face.
    let mut player = Player::spawn_on_terrain([0.0, 2.4, 0.0], &terrain);
    for _ in 0..60 {
        player.step_on_scene(PlayerInput::default(), &[], &terrain, &scene);
    }
    assert!(player.grounded);
    assert!(player.position[1] >= 2.0 && player.position[1] < 2.001);
    let mut jumps = 0;
    for _ in 0..600 {
        let jump = player.grounded;
        jumps += usize::from(jump);
        player.step_on_scene(
            PlayerInput {
                jump,
                ..Default::default()
            },
            &[],
            &terrain,
            &scene,
        );
        assert!(player.position[1] >= 2.0);
        assert!(f64::from(player.position[1]) + f64::from(PLAYER_HEIGHT) <= 4.5);
    }
    assert!(jumps > 20);
    for _ in 0..60 {
        player.step_on_scene(PlayerInput::default(), &[], &terrain, &scene);
    }
    let mut fell = false;
    for _ in 0..300 {
        player.step_on_scene(
            PlayerInput {
                wish_direction: [1.0, 0.0],
                ..Default::default()
            },
            &[],
            &terrain,
            &scene,
        );
        if player.position[0] > 2.5 && player.position[1] < 1.9 {
            fell = true;
        }
        assert!(player.position[1] >= -10.0);
    }
    assert!(fell);
    assert_eq!(player.position[1], -10.0);
    assert!(player.grounded);
}

#[test]
fn mesh_slanted_wall_stops_capsule_at_radius_and_slides_from_both_sides() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let scene = StaticTriangleScene::new(vec![
        [[-10.0, -2.0, -10.0], [10.0, -2.0, 10.0], [10.0, 5.0, 10.0]],
        [[-10.0, -2.0, -10.0], [10.0, 5.0, 10.0], [-10.0, 5.0, -10.0]],
    ])
    .unwrap();
    for sign in [-1.0, 1.0] {
        let mut player = Player::spawn_on_terrain([-3.0 * sign, 0.0, 0.0], &terrain);
        for _ in 0..180 {
            player.step_on_scene(
                PlayerInput {
                    wish_direction: [sign, 0.0],
                    sprint: true,
                    jump: false,
                },
                &[],
                &terrain,
                &scene,
            );
            assert!(
                (f64::from(player.position[0]) - f64::from(player.position[2])) * f64::from(sign)
                    + 2.0_f64.sqrt() * f64::from(PLAYER_HALF_WIDTH)
                    <= 0.0
            );
            assert!(player.grounded);
        }
        // A circle has support R*sqrt(2) along x-z, whereas the old square
        // footprint had support 2R. The tangent motion is now preserved too.
        assert!(
            ((player.position[0] - player.position[2]).abs() - 0.4 * 2.0_f32.sqrt()).abs() < 0.001
        );
        assert!(
            scene
                .first_overlap_capsule(&player.collision_capsule().unwrap())
                .is_none()
        );
    }
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.0001, "{actual} != {expected}");
}

#[test]
fn walk_and_sprint_cover_sdk_base_distance_per_second() {
    for (sprint, speed) in [(false, WALK_SPEED), (true, SPRINT_SPEED)] {
        let mut player = Player::spawn([0.0; 3]);
        for _ in 0..60 {
            player.step(
                PlayerInput {
                    wish_direction: [1.0, 0.0],
                    sprint,
                    jump: false,
                },
                &[],
            );
        }
        close(player.position[0], speed);
        assert_eq!(player.position[1], 0.0);
        assert!(player.grounded);
    }
}

#[test]
fn diagonal_is_normalized_and_analog_input_retains_magnitude() {
    let mut player = Player::spawn([0.0; 3]);
    player.step(
        PlayerInput {
            wish_direction: [1.0, 1.0],
            ..Default::default()
        },
        &[],
    );
    close(player.velocity[0].hypot(player.velocity[2]), WALK_SPEED);
    player.step(
        PlayerInput {
            wish_direction: [0.5, 0.0],
            ..Default::default()
        },
        &[],
    );
    close(player.velocity[0], WALK_SPEED * 0.5);
    player.step(
        PlayerInput {
            wish_direction: [f32::MAX, f32::MAX],
            ..Default::default()
        },
        &[],
    );
    close(player.velocity[0].hypot(player.velocity[2]), WALK_SPEED);
}

#[test]
fn jump_lands_and_midair_requests_do_not_add_impulses() {
    let mut player = Player::spawn([0.0; 3]);
    player.step(
        PlayerInput {
            jump: true,
            ..Default::default()
        },
        &[],
    );
    assert!(player.position[1] > 0.0);
    assert!(!player.grounded);
    assert_eq!(player.velocity[1], JUMP_SPEED);
    let mut no_jump = player.clone();
    player.step(
        PlayerInput {
            jump: true,
            ..Default::default()
        },
        &[],
    );
    no_jump.step(PlayerInput::default(), &[]);
    assert_eq!(player, no_jump);
    for _ in 0..120 {
        player.step(PlayerInput::default(), &[]);
    }
    assert_eq!(player.position[1], 0.0);
    assert_eq!(player.velocity[1], 0.0);
    assert!(player.grounded);
}

#[test]
fn jump_curve_matches_sdk_movement_samples_and_sixty_hz_interpolation() {
    // Independent source reference: PlayerInput.RATE=.08, first grounded
    // jump interval uses 7m/s; each later interval deducts gravity first.
    let mut source_positions = vec![0.0_f32];
    let mut velocity = JUMP_SPEED;
    for _ in 0..8 {
        source_positions.push(source_positions.last().unwrap() + velocity * 0.08);
        velocity -= GRAVITY * 0.08;
    }
    for (index, expected) in [(1, 0.56), (2, 0.931648), (3, 1.114944), (4, 1.109888)] {
        close(source_positions[index], expected);
    }
    let mut player = Player::spawn([0.0; 3]);
    let mut peak = 0.0_f32;
    for tick in 0..36 {
        player.step(
            PlayerInput {
                jump: tick == 0,
                ..Default::default()
            },
            &[],
        );
        let time = (tick + 1) as f64 * f64::from(FIXED_DT);
        let index = (time / SDK_MOVEMENT_INTERVAL).floor() as usize;
        let fraction =
            ((time - index as f64 * SDK_MOVEMENT_INTERVAL) / SDK_MOVEMENT_INTERVAL) as f32;
        let expected = (source_positions[index]
            + (source_positions[index + 1] - source_positions[index]) * fraction)
            .max(0.0);
        assert!(
            (player.position[1] - expected).abs() < 0.00001,
            "tick {tick}: native {}, source {expected}",
            player.position[1]
        );
        peak = peak.max(player.position[1]);
    }
    assert!(peak > 1.11 && peak < 1.116);
    assert_eq!(JUMP_SPEED, 7.0);
    assert!(player.grounded);
    assert_eq!(player.source_jump_remaining, None);
}

#[test]
fn sdk_jump_phase_cancels_on_ceiling_and_resets_after_landing() {
    let ceiling = Aabb {
        min: [-1.0, 2.2, -1.0],
        max: [1.0, 3.0, 1.0],
    };
    let mut player = Player::spawn([0.0; 3]);
    for tick in 0..3 {
        player.step(
            PlayerInput {
                jump: tick == 0,
                ..Default::default()
            },
            std::slice::from_ref(&ceiling),
        );
    }
    assert!(player.position[1] <= 0.2);
    assert_eq!(player.source_jump_remaining, None);
    for _ in 0..90 {
        player.step(PlayerInput::default(), &[]);
    }
    assert!(player.grounded);
    assert_eq!(player.source_jump_remaining, None);
    let mut fresh = Player::spawn([0.0; 3]);
    for tick in 0..60 {
        let input = PlayerInput {
            jump: tick == 0,
            ..Default::default()
        };
        player.step(input, &[]);
        fresh.step(input, &[]);
        assert_eq!(player, fresh);
    }
}

#[test]
fn ceiling_between_sixty_hz_endpoint_and_source_apex_is_not_missed() {
    // The source apex is 1.114944 at t=.24, while the next 60 Hz endpoint
    // t=.25 is 1.114312. A net-displacement-only sweep misses this ceiling.
    let ceiling = Aabb {
        min: [-1.0, PLAYER_HEIGHT + 1.1146, -1.0],
        max: [1.0, 4.0, 1.0],
    };
    let mut player = Player::spawn([0.0; 3]);
    for tick in 0..15 {
        player.step(
            PlayerInput {
                jump: tick == 0,
                ..Default::default()
            },
            std::slice::from_ref(&ceiling),
        );
        assert!(
            f64::from(player.position[1]) + f64::from(PLAYER_HEIGHT) <= f64::from(ceiling.min[1])
        );
    }
    assert_eq!(player.source_jump_remaining, None);
    assert_eq!(player.velocity[1], 0.0);
    assert!((player.position[1] - 1.1146).abs() < 0.00001);
}

fn closed_mesh_box(min: [f32; 3], max: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
    let mut triangles = Vec::new();
    for axis in 0..3 {
        let others: Vec<_> = (0..3).filter(|other| *other != axis).collect();
        for high in [false, true] {
            let point = |u: bool, v: bool| {
                let mut p = [0.0; 3];
                p[axis] = if high { max[axis] } else { min[axis] };
                p[others[0]] = if u { max[others[0]] } else { min[others[0]] };
                p[others[1]] = if v { max[others[1]] } else { min[others[1]] };
                p
            };
            let [a, b, c, d] = [
                point(false, false),
                point(false, true),
                point(true, true),
                point(true, false),
            ];
            triangles.extend([[a, b, c], [a, c, d]]);
        }
    }
    triangles
}

#[test]
fn source_jump_clears_low_mesh_and_box_barriers_from_both_axes_and_sides() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    for height in [0.2, 0.4, 0.5, 0.75, 0.9, 1.0, 1.1] {
        for axis in [0, 2] {
            for sign in [-1.0, 1.0] {
                for sprint in [false, true] {
                    for diagonal in [false, true] {
                        for mesh in [false, true] {
                            let mut barrier = Aabb {
                                min: [-2.0, 0.0, -2.0],
                                max: [2.0, height, 2.0],
                            };
                            barrier.min[axis] = if sign > 0.0 { 0.0 } else { -1.0 };
                            barrier.max[axis] = if sign > 0.0 { 1.0 } else { 0.0 };
                            let scene = StaticTriangleScene::new(if mesh {
                                closed_mesh_box(barrier.min, barrier.max)
                            } else {
                                vec![]
                            })
                            .unwrap();
                            let obstacles = if mesh { vec![] } else { vec![barrier] };
                            let mut start = [0.0; 3];
                            start[axis] = -2.0 * sign;
                            let mut player = Player::spawn_on_terrain(start, &terrain);
                            let input = |tick: i32, jump| {
                                let mut wish = [0.0; 2];
                                wish[axis / 2] = sign;
                                if diagonal {
                                    wish[(2 - axis) / 2] = if tick % 2 == 0 { 1.0 } else { -1.0 };
                                }
                                PlayerInput {
                                    wish_direction: wish,
                                    sprint,
                                    jump,
                                }
                            };
                            // Press into the side before jumping, matching the report.
                            for tick in 0..60 {
                                player.step_on_scene(
                                    input(tick, false),
                                    &obstacles,
                                    &terrain,
                                    &scene,
                                );
                            }
                            for tick in 0..180 {
                                player.step_on_scene(
                                    input(tick, tick == 0),
                                    &obstacles,
                                    &terrain,
                                    &scene,
                                );
                                assert!(
                                    scene
                                        .first_overlap_capsule(&player.collision_capsule().unwrap())
                                        .is_none()
                                );
                            }
                            assert!(
                                sign * player.position[axis] > 1.0 + PLAYER_HALF_WIDTH,
                                "height {height} axis {axis} sign {sign} sprint {sprint} diagonal {diagonal} mesh {mesh}: {player:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn source_jump_does_not_add_wall_boost_or_clear_a_barrier_above_the_step_cap() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let barrier = Aabb {
        min: [0.0, 0.0, -2.0],
        // Descending CCT stepping legitimately adds up to .4m of edge reach.
        // Keep this negative barrier above source apex + that bounded step.
        max: [1.0, 1.6, 2.0],
    };
    let scene = StaticTriangleScene::new(closed_mesh_box(barrier.min, barrier.max)).unwrap();
    let mut player = Player::spawn_on_terrain([-0.5, 0.0, 0.0], &terrain);
    let mut peak = 0.0_f32;
    for tick in 0..180 {
        player.step_on_scene(
            PlayerInput {
                wish_direction: [1.0, 0.0],
                sprint: true,
                jump: tick == 0,
            },
            &[],
            &terrain,
            &scene,
        );
        peak = peak.max(player.position[1]);
        assert!(f64::from(player.position[0]) + f64::from(PLAYER_HALF_WIDTH) <= 0.0);
    }
    assert!(peak > 1.11 && peak < 1.116);
    assert!(player.grounded);
}

#[test]
fn grounded_steps_climb_only_within_sdk_offset_on_both_axes_and_sides() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    for height in [0.1, 0.2, 0.39, 0.4, 0.401, 0.5] {
        for axis in [0, 2] {
            for sign in [-1.0, 1.0] {
                for mesh in [false, true] {
                    let mut step = Aabb {
                        min: [-2.0, 0.0, -2.0],
                        max: [2.0, height, 2.0],
                    };
                    step.min[axis] = if sign > 0.0 { 0.0 } else { -10.0 };
                    step.max[axis] = if sign > 0.0 { 10.0 } else { 0.0 };
                    let scene = StaticTriangleScene::new(if mesh {
                        closed_mesh_box(step.min, step.max)
                    } else {
                        vec![]
                    })
                    .unwrap();
                    let obstacles = if mesh { vec![] } else { vec![step] };
                    let mut position = [0.0; 3];
                    position[axis] = -sign * 1.0;
                    let mut player = Player::spawn_on_terrain(position, &terrain);
                    let mut wish = [0.0; 2];
                    wish[axis / 2] = sign;
                    for _ in 0..60 {
                        let old_height = player.position[1];
                        player.step_on_scene(
                            PlayerInput {
                                wish_direction: wish,
                                ..Default::default()
                            },
                            &obstacles,
                            &terrain,
                            &scene,
                        );
                        assert!(player.position[1] - old_height <= STEP_OFFSET + CONTACT_EPSILON);
                        assert!(player.clear_of_solids(&obstacles, Some(&terrain), Some(&scene)));
                        assert!(player.grounded);
                    }
                    if height <= STEP_OFFSET {
                        assert!(
                            sign * player.position[axis] > 2.0,
                            "height {height} axis {axis} sign {sign} mesh {mesh}: {player:?}"
                        );
                        assert!((player.position[1] - height).abs() < 0.001);
                    } else {
                        assert!(sign * player.position[axis] <= -PLAYER_HALF_WIDTH);
                        assert_eq!(player.position[1], 0.0);
                    }
                }
            }
        }
    }
}

#[test]
fn stair_sequence_ascends_and_descends_without_falling_or_penetration() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    for mesh in [false, true] {
        for sprint in [false, true] {
            let mut steps = Vec::new();
            let mut triangles = Vec::new();
            for i in 0..4 {
                let b = Aabb {
                    min: [i as f32 * 0.7, 0.0, -2.0],
                    max: [
                        if i == 3 { 10.0 } else { (i + 1) as f32 * 0.7 },
                        (i + 1) as f32 * 0.2,
                        2.0,
                    ],
                };
                if mesh {
                    triangles.extend(closed_mesh_box(b.min, b.max));
                } else {
                    steps.push(b);
                }
            }
            let scene = StaticTriangleScene::new(triangles).unwrap();
            let mut player = Player::spawn_on_terrain([-1.0, 0.0, 0.0], &terrain);
            for sign in [1.0, -1.0] {
                for _ in 0..70 {
                    player.step_on_scene(
                        PlayerInput {
                            wish_direction: [sign, 0.0],
                            sprint,
                            jump: false,
                        },
                        &steps,
                        &terrain,
                        &scene,
                    );
                    assert!(
                        player.grounded,
                        "mesh {mesh} sprint {sprint} direction {sign}: {player:?}"
                    );
                    assert!(player.clear_of_solids(&steps, Some(&terrain), Some(&scene)));
                }
                if sign > 0.0 {
                    assert!((player.position[1] - 0.8).abs() < 0.001);
                } else {
                    assert_eq!(player.position[1], 0.0);
                }
            }
        }
    }
}

#[test]
fn step_up_respects_headroom_and_requires_grounded_support() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    for mesh in [false, true] {
        let step = Aabb {
            min: [0.0, 0.0, -2.0],
            max: [3.0, 0.3, 2.0],
        };
        let ceiling = Aabb {
            min: [-1.0, 2.2, -2.0],
            max: [3.0, 3.0, 2.0],
        };
        let mut triangles = Vec::new();
        if mesh {
            triangles.extend(closed_mesh_box(step.min, step.max));
        }
        let scene = StaticTriangleScene::new(triangles).unwrap();
        let obstacles = if mesh {
            vec![ceiling]
        } else {
            vec![step, ceiling]
        };
        let mut player = Player::spawn_on_terrain([-0.5, 0.0, 0.0], &terrain);
        for _ in 0..60 {
            player.step_on_scene(
                PlayerInput {
                    wish_direction: [1.0, 0.0],
                    ..Default::default()
                },
                &obstacles,
                &terrain,
                &scene,
            );
            // Rounded feet can approach the corner while the complete body
            // still cannot fit between the .3m step and the 2.2m ceiling.
            assert!(player.position[0] < 0.0);
            assert!(
                f64::from(player.position[1]) + f64::from(player.height())
                    <= f64::from(obstacles.last().unwrap().min[1]),
                "{player:?}"
            );
            assert!(player.clear_of_solids(&obstacles, Some(&terrain), Some(&scene)));
        }
    }
    let step = Aabb {
        min: [0.0, 0.0, -2.0],
        max: [3.0, 0.3, 2.0],
    };
    let mut airborne = Player::spawn_on_terrain([-0.41, 0.15, 0.0], &terrain);
    airborne.velocity[1] = 1.0;
    airborne.step_on_scene(
        PlayerInput {
            wish_direction: [1.0, 0.0],
            ..Default::default()
        },
        std::slice::from_ref(&step),
        &terrain,
        &StaticTriangleScene::new(vec![]).unwrap(),
    );
    assert!(airborne.position[1] < 0.2);
    assert!(!airborne.grounded);
    assert!(airborne.position[0] < 0.0);
    assert!(airborne.clear_of_solids(&[step], Some(&terrain), None));
}

fn test_ladder(center_y: f32, height: f32, anchor_x: f32) -> LadderVolume {
    LadderVolume::new(
        [anchor_x, center_y, 0.0],
        [0.0, center_y, 0.0],
        [0.6, 0.05, height * 0.5],
        [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
    )
    .unwrap()
}

#[test]
fn ladder_attach_climb_hold_and_look_away_follow_sdk_controls() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let scene = StaticTriangleScene::new(vec![]).unwrap();
    let ladders = [test_ladder(4.0, 8.0, 0.0)];
    for side in [-1.0, 1.0] {
        let mut player = Player::spawn_on_terrain([0.0, 0.0, side * 0.6], &terrain);
        let facing = [0.0, -side];
        for _ in 0..60 {
            player.step_on_scene_with_ladders(
                PlayerInput {
                    wish_direction: [1.0, 1.0],
                    sprint: true,
                    jump: true,
                },
                LadderInput {
                    view_forward: facing,
                    forward: 1.0,
                },
                &[],
                &terrain,
                &scene,
                &ladders,
            );
            assert!(player.is_climbing());
            assert!(!player.grounded);
            assert_eq!(player.climbing_ladder_index(), Some(0));
            assert!(player.clear_of_solids(&[], Some(&terrain), Some(&scene)));
        }
        close(player.position[1], ladder::CLIMB_SPEED);
        close(player.position[0], 0.0);
        close(player.position[2], side * 0.5);
        let held = player.position;
        for _ in 0..20 {
            player.step_on_scene_with_ladders(
                PlayerInput {
                    jump: true,
                    ..Default::default()
                },
                LadderInput {
                    view_forward: facing,
                    forward: 0.0,
                },
                &[],
                &terrain,
                &scene,
                &ladders,
            );
            assert_eq!(player.position, held);
            assert!(player.is_climbing());
        }
        player.step_on_scene_with_ladders(
            PlayerInput {
                jump: true,
                ..Default::default()
            },
            LadderInput {
                view_forward: [0.0, side],
                forward: 0.0,
            },
            &[],
            &terrain,
            &scene,
            &ladders,
        );
        assert!(!player.is_climbing());
        assert!(player.position[1] < held[1]);
        assert_eq!(player.source_jump_remaining, None);
    }
}

#[test]
fn connected_ladder_volumes_do_not_reattach_or_interrupt_vertical_motion() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let scene = StaticTriangleScene::new(vec![]).unwrap();
    let ladders = [test_ladder(2.0, 4.0, 0.0), test_ladder(6.0, 4.0, 0.2)];
    let mut player = Player::spawn_on_terrain([0.0, 0.0, 0.6], &terrain);
    let world = crate::ground::DropWorld {
        boxes: &[],
        terrain: Some(&terrain),
        triangles: Some(&scene),
    };
    for tick in 0..150 {
        player.step_on_scene_with_ladders(
            PlayerInput::default(),
            LadderInput {
                view_forward: [0.0, -1.0],
                forward: 1.0,
            },
            &[],
            &terrain,
            &scene,
            &ladders,
        );
        assert!(player.valid_saved_pose(world, &ladders));
        close(
            player.position[1],
            (tick + 1) as f32 * ladder::CLIMB_SPEED * FIXED_DT,
        );
        close(player.position[0], 0.0);
        assert!(player.is_climbing());
    }
    assert_eq!(player.climbing_ladder_index(), Some(1));
    for _ in 0..60 {
        player.step_on_scene_with_ladders(
            PlayerInput::default(),
            LadderInput {
                view_forward: [0.0, -1.0],
                forward: -1.0,
            },
            &[],
            &terrain,
            &scene,
            &ladders,
        );
        assert!(player.valid_saved_pose(world, &ladders));
    }
    close(player.position[1], 3.375);
    assert_eq!(player.climbing_ladder_index(), Some(0));
}

#[test]
fn ladder_exit_consumes_previous_climb_forward_impulse_once() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let scene = StaticTriangleScene::new(vec![]).unwrap();
    let ladders = [test_ladder(4.0, 8.0, 0.0)];
    let mut player = Player::spawn_on_terrain([0.0, 0.0, 0.6], &terrain);
    for _ in 0..30 {
        player.step_on_scene_with_ladders(
            PlayerInput::default(),
            LadderInput {
                view_forward: [0.0, -1.0],
                forward: 1.0,
            },
            &[],
            &terrain,
            &scene,
            &ladders,
        );
    }
    let before = player.position;
    player.step_on_scene_with_ladders(
        PlayerInput::default(),
        LadderInput {
            view_forward: [1.0, 0.0],
            forward: 0.0,
        },
        &[],
        &terrain,
        &scene,
        &ladders,
    );
    assert!(!player.is_climbing());
    close(player.position[0], before[0]);
    close(
        player.position[2],
        before[2] - ladder::EXIT_FORWARD_BOOST * FIXED_DT,
    );
    close(player.velocity[1], ladder::CLIMB_SPEED - GRAVITY * FIXED_DT);
    let after = player.position;
    player.step_on_scene_with_ladders(
        PlayerInput::default(),
        LadderInput {
            view_forward: [1.0, 0.0],
            forward: 0.0,
        },
        &[],
        &terrain,
        &scene,
        &ladders,
    );
    close(player.position[2], after[2]);
}

#[test]
fn ladder_ray_occlusion_and_swept_attachment_reject_blocking_solids() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let empty = StaticTriangleScene::new(vec![]).unwrap();
    let wall = Aabb {
        min: [-1.0, 0.0, 0.15],
        max: [1.0, 3.0, 0.18],
    };
    let side = Aabb {
        min: [0.6, 0.0, 0.1],
        max: [0.7, 3.0, 1.0],
    };
    for mesh in [false, true] {
        for anchor_x in [0.0, 0.5] {
            let solid = if anchor_x == 0.0 {
                wall.clone()
            } else {
                side.clone()
            };
            let scene = StaticTriangleScene::new(if mesh {
                closed_mesh_box(solid.min, solid.max)
            } else {
                vec![]
            })
            .unwrap();
            let obstacles = if mesh { vec![] } else { vec![solid] };
            let ladders = [test_ladder(2.0, 4.0, anchor_x)];
            let mut player = Player::spawn_on_terrain([0.0, 0.0, 0.6], &terrain);
            player.step_on_scene_with_ladders(
                PlayerInput::default(),
                LadderInput {
                    view_forward: [0.0, -1.0],
                    forward: 1.0,
                },
                &obstacles,
                &terrain,
                &scene,
                &ladders,
            );
            assert!(!player.is_climbing());
            close(player.position[0], 0.0);
            assert!(player.clear_of_solids(&obstacles, Some(&terrain), Some(&scene)));
        }
    }
    let mut player = Player::spawn_on_terrain([0.0, 0.0, 0.6], &terrain);
    player.step_on_scene_with_ladders(
        PlayerInput::default(),
        LadderInput {
            view_forward: [f32::NAN, 0.0],
            forward: 1.0,
        },
        &[],
        &terrain,
        &empty,
        &[test_ladder(2.0, 4.0, 0.0)],
    );
    assert!(!player.is_climbing());
}

#[test]
fn ladder_top_exit_steps_onto_a_supported_lip_and_ignores_space() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let ladders = [test_ladder(1.5, 3.0, 0.0)];
    for mesh in [false, true] {
        for side in [-1.0, 1.0] {
            let platform = Aabb {
                min: [-2.0, 0.0, if side > 0.0 { -10.0 } else { 0.0 }],
                max: [2.0, 2.7, if side > 0.0 { 0.0 } else { 10.0 }],
            };
            let scene = StaticTriangleScene::new(if mesh {
                closed_mesh_box(platform.min, platform.max)
            } else {
                vec![]
            })
            .unwrap();
            let obstacles = if mesh { vec![] } else { vec![platform] };
            let mut player = Player::spawn_on_terrain([0.0, 0.0, side * 0.6], &terrain);
            let mut exited = false;
            for _ in 0..120 {
                let jump_while_climbing = player.is_climbing();
                player.step_on_scene_with_ladders(
                    PlayerInput {
                        wish_direction: [0.0, -side],
                        jump: jump_while_climbing,
                        ..Default::default()
                    },
                    LadderInput {
                        view_forward: [0.0, -side],
                        forward: 1.0,
                    },
                    &obstacles,
                    &terrain,
                    &scene,
                    &ladders,
                );
                assert!(player.clear_of_solids(&obstacles, Some(&terrain), Some(&scene)));
                if !player.is_climbing() {
                    assert_eq!(player.pending_ladder_boost, [0.; 2]);
                }
                if !player.is_climbing() && player.grounded {
                    exited = true;
                }
            }
            assert!(exited, "mesh {mesh} side {side}: {player:?}");
            assert!((player.position[1] - 2.7).abs() < 0.001);
            assert!(side * player.position[2] < -0.4);
        }
    }
}

#[test]
fn ladder_gpu_route_rolls_across_the_last_submillimetre_of_the_landing_edge() {
    let terrain = HeightField::new([-16.0; 2], 32.0, [2, 2], vec![0.0; 4]).unwrap();
    for axis in [0, 2] {
        for side in [-1.0, 1.0] {
            for mesh in [false, true] {
                let mut axes = [[0.0; 3]; 3];
                axes[0][2 - axis] = 1.0;
                axes[1][axis] = 1.0;
                axes[2][1] = 1.0;
                let ladders = [LadderVolume::new(
                    [0.0, 1.5, 0.0],
                    [0.0, 1.5, 0.0],
                    [0.575, 0.075, 1.5],
                    axes,
                )
                .unwrap()];
                let mut platform = Aabb {
                    min: [-2.0, 2.4, -2.0],
                    max: [2.0, 2.65, 2.0],
                };
                platform.min[axis] = if side > 0.0 { -12.0 } else { 0.1 };
                platform.max[axis] = if side > 0.0 { -0.1 } else { 12.0 };
                let scene = StaticTriangleScene::new(if mesh {
                    closed_mesh_box(platform.min, platform.max)
                } else {
                    vec![]
                })
                .unwrap();
                let obstacles = if mesh { vec![] } else { vec![platform] };
                let mut start = [0.0; 3];
                start[axis] = side * 1.1;
                let mut facing = [0.0; 2];
                facing[axis / 2] = -side;
                let mut player = Player::spawn_on_terrain(start, &terrain);
                let mut attached = false;
                let mut exited = false;
                for tick in 0..90 {
                    let previous = player.is_climbing();
                    player.step_on_scene_with_ladders(
                        PlayerInput {
                            wish_direction: facing,
                            sprint: true,
                            jump: tick == 30,
                        },
                        LadderInput {
                            view_forward: facing,
                            forward: 1.0,
                        },
                        &obstacles,
                        &terrain,
                        &scene,
                        &ladders,
                    );
                    attached |= player.is_climbing();
                    exited |= previous && !player.is_climbing();
                    assert!(
                        player.clear_of_solids(&obstacles, Some(&terrain), Some(&scene)),
                        "axis {axis} side {side} mesh {mesh} tick {tick}: {player:?}"
                    );
                }
                assert!(attached && exited);
                assert!(player.grounded);
                assert!((player.position[1] - 2.65).abs() < 0.0001);
                assert!(
                    side * player.position[axis] <= -0.5,
                    "the player must exit and continue onto the landing, axis {axis} side {side} mesh {mesh}: {player:?}"
                );
            }
        }
    }
}

#[test]
fn ladder_top_assistance_cannot_bypass_ceiling_high_lip_or_missing_support() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let scene = StaticTriangleScene::new(vec![]).unwrap();
    let ladders = [test_ladder(1.5, 3.0, 0.0)];
    for case in 0..4 {
        let mut obstacles = Vec::new();
        if case != 2 {
            obstacles.push(Aabb {
                min: [-2.0, 0.0, -10.0],
                max: [2.0, if case == 0 { 3.1 } else { 2.7 }, 0.0],
            });
        }
        if case == 1 {
            obstacles.push(Aabb {
                min: [-2.0, 4.65, -2.0],
                max: [2.0, 5.0, 2.0],
            });
        }
        let mut player = Player::spawn_on_terrain([0.0, 0.0, 0.6], &terrain);
        let mut sideways = false;
        for _ in 0..150 {
            if case == 3 && player.position[1] > 2.5 {
                sideways = true;
            }
            let facing = if sideways { [1.0, 0.0] } else { [0.0, -1.0] };
            player.step_on_scene_with_ladders(
                PlayerInput {
                    wish_direction: facing,
                    ..Default::default()
                },
                LadderInput {
                    view_forward: facing,
                    forward: 1.0,
                },
                &obstacles,
                &terrain,
                &scene,
                &ladders,
            );
            assert!(player.clear_of_solids(&obstacles, Some(&terrain), Some(&scene)));
            if case == 0 {
                assert!(player.position[1] < 3.1);
                assert!(player.position[2] >= 0.0);
            }
            if case == 1 {
                assert!(player.position[1] + PLAYER_HEIGHT <= 4.65);
                assert!(player.position[2] >= 0.0);
            }
            if sideways {
                assert!(player.ladder_exit.is_none());
            }
        }
        if case == 2 || case == 3 {
            assert!(player.position[1] < 1.0);
            assert!(!player.is_climbing());
        }
    }
    // Merely being airborne at the same lip never grants the exit state.
    let mut airborne = Player::spawn_on_terrain([0.0, 2.52, 0.5], &terrain);
    airborne.velocity[1] = ladder::CLIMB_SPEED;
    let platform = Aabb {
        min: [-2.0, 0.0, -10.0],
        max: [2.0, 2.7, 0.0],
    };
    let mut genuinely_supported = false;
    for _ in 0..10 {
        if !genuinely_supported {
            assert!(
                airborne
                    .descending_jump_step(
                        [0.0, -0.075],
                        std::slice::from_ref(&platform),
                        Some(&terrain),
                        Some(&scene)
                    )
                    .is_none()
            );
        }
        airborne.step_on_scene_with_ladders(
            PlayerInput {
                wish_direction: [0.0, -1.0],
                ..Default::default()
            },
            LadderInput {
                view_forward: [0.0, -1.0],
                forward: 1.0,
            },
            std::slice::from_ref(&platform),
            &terrain,
            &scene,
            &[],
        );
        assert!(airborne.ladder_exit.is_none());
        // A genuine capsule landing on the rounded corner can become a normal
        // ground step. It never acquires the special ladder exit state.
        genuinely_supported |= airborne.grounded;
        assert!(airborne.clear_of_solids(
            std::slice::from_ref(&platform),
            Some(&terrain),
            Some(&scene)
        ));
    }
}

#[test]
fn thin_wall_catches_sprint_and_allows_sliding() {
    let wall = Aabb {
        min: [0.05, 0.0, -10.0],
        max: [0.051, 5.0, 10.0],
    };
    let mut player = Player::spawn([-0.4, 0.0, 0.0]);
    player.step(
        PlayerInput {
            wish_direction: [1.0, 1.0],
            sprint: true,
            jump: false,
        },
        &[wall],
    );
    close(player.position[0], 0.05 - PLAYER_HALF_WIDTH);
    assert_eq!(player.velocity[0], 0.0);
    assert!(player.position[2] > 0.0);
    assert!(player.grounded);
}

#[test]
fn ceiling_cancels_jump_before_head_penetrates() {
    let ceiling = Aabb {
        min: [-3.0, PLAYER_HEIGHT + 0.05, -3.0],
        max: [3.0, 4.0, 3.0],
    };
    let mut player = Player::spawn([0.0; 3]);
    player.step(
        PlayerInput {
            jump: true,
            ..Default::default()
        },
        &[ceiling],
    );
    close(player.position[1], 0.05);
    assert_eq!(player.velocity[1], 0.0);
    assert!(!player.grounded);
}

#[test]
fn platform_landing_is_swept_and_walking_off_starts_falling() {
    let platform = Aabb {
        min: [-1.0, 0.0, -1.0],
        max: [1.0, 1.0, 1.0],
    };
    let mut player = Player::spawn([0.0, 2.0, 0.0]);
    player.velocity[1] = -TERMINAL_SPEED;
    player.step(PlayerInput::default(), std::slice::from_ref(&platform));
    close(player.position[1], 1.0);
    assert!(player.grounded);
    for _ in 0..20 {
        player.step(
            PlayerInput {
                wish_direction: [1.0, 0.0],
                ..Default::default()
            },
            std::slice::from_ref(&platform),
        );
    }
    assert!(player.position[0] > 1.0 + PLAYER_HALF_WIDTH);
    assert!(player.position[1] < 1.0);
    assert!(!player.grounded);
}

#[test]
fn scripted_route_is_deterministic() {
    let obstacles = [Aabb {
        min: [1.0, 0.0, -3.0],
        max: [1.1, 3.0, 3.0],
    }];
    let mut first = Player::spawn([0.0; 3]);
    let mut second = first.clone();
    for tick in 0..240 {
        let input = PlayerInput {
            wish_direction: [1.0, if tick < 120 { 1.0 } else { -1.0 }],
            sprint: tick > 120,
            jump: tick == 30,
        };
        first.step(input, &obstacles);
        second.step(input, &obstacles);
        assert_eq!(first, second);
    }
}

#[test]
fn default_gray_boxes_block_repeated_approaches_from_every_horizontal_face() {
    let boxes = [
        Aabb {
            min: [-2.0, 0.0, 1.0],
            max: [2.0, 0.5, 4.0],
        },
        Aabb {
            min: [3.0, 0.0, -1.0],
            max: [6.0, 1.0, 2.0],
        },
        Aabb {
            min: [-6.0, 0.0, -6.0],
            max: [6.0, 2.0, -5.5],
        },
        Aabb {
            min: [-8.0, 0.0, -5.0],
            max: [-7.5, 2.0, 6.0],
        },
        Aabb {
            min: [7.5, 0.0, -5.0],
            max: [8.0, 2.0, 6.0],
        },
    ];
    for (box_index, obstacle) in boxes.iter().enumerate() {
        for axis in [0, 2] {
            let tangent = 2 - axis;
            for sign in [-1.0_f32, 1.0] {
                for sprint in [false, true] {
                    for diagonal in [false, true] {
                        let mut position = [0.0; 3];
                        position[tangent] = (obstacle.min[tangent] + obstacle.max[tangent]) * 0.5;
                        position[axis] = if sign > 0.0 {
                            obstacle.min[axis] - PLAYER_HALF_WIDTH - 3.0
                        } else {
                            obstacle.max[axis] + PLAYER_HALF_WIDTH + 3.0
                        };
                        let mut player = Player::spawn(position);
                        for tick in 0..180 {
                            let mut wish = [0.0; 2];
                            wish[axis / 2] = sign;
                            if diagonal {
                                wish[tangent / 2] = if tick % 2 == 0 { 1.0 } else { -1.0 };
                            }
                            player.step(
                                PlayerInput {
                                    wish_direction: wish,
                                    sprint,
                                    jump: false,
                                },
                                std::slice::from_ref(obstacle),
                            );
                            let (min, max) = player.bounds();
                            let blocked = if sign > 0.0 {
                                max[axis] <= obstacle.min[axis] + CONTACT_EPSILON
                            } else {
                                min[axis] >= obstacle.max[axis] - CONTACT_EPSILON
                            };
                            assert!(
                                blocked,
                                "passed gray box {box_index} axis {axis} sign {sign} sprint {sprint} diagonal {diagonal} tick {tick}: {:?}",
                                player.position
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn translated_contacts_stay_outside_and_allow_retreat() {
    for plane in [
        -3000.125_f32,
        -1000.3,
        -8.0,
        -0.05,
        0.0,
        0.05,
        7.5,
        8.0,
        1000.3,
        3000.125,
    ] {
        for axis in [0, 2] {
            for sign in [-1.0_f32, 1.0] {
                for sprint in [false, true] {
                    let mut wall = Aabb {
                        min: [-1.0, 0.0, -1.0],
                        max: [1.0, 5.0, 1.0],
                    };
                    wall.min[axis] = plane;
                    wall.max[axis] = plane + 0.001;
                    let mut position = [0.0; 3];
                    position[axis] = if sign > 0.0 {
                        wall.min[axis] - PLAYER_HALF_WIDTH - 0.5
                    } else {
                        wall.max[axis] + PLAYER_HALF_WIDTH + 0.5
                    };
                    let mut player = Player::spawn(position);
                    let mut wish = [0.0; 2];
                    wish[axis / 2] = sign;
                    for _ in 0..120 {
                        player.step(
                            PlayerInput {
                                wish_direction: wish,
                                sprint,
                                jump: false,
                            },
                            std::slice::from_ref(&wall),
                        );
                        // Test the actual mathematical box, without f32
                        // extent-addition rounding or an assertion epsilon.
                        if sign > 0.0 {
                            assert!(
                                f64::from(player.position[axis]) + f64::from(PLAYER_HALF_WIDTH)
                                    <= f64::from(wall.min[axis]),
                                "plane {plane}, axis {axis}, sign {sign}, sprint {sprint}"
                            );
                        } else {
                            assert!(
                                f64::from(player.position[axis]) - f64::from(PLAYER_HALF_WIDTH)
                                    >= f64::from(wall.max[axis]),
                                "plane {plane}, axis {axis}, sign {sign}, sprint {sprint}"
                            );
                        }
                    }
                    assert_eq!(player.velocity[axis], 0.0);
                    let before = player.position[axis];
                    wish[axis / 2] = -sign;
                    player.step(
                        PlayerInput {
                            wish_direction: wish,
                            sprint,
                            jump: false,
                        },
                        std::slice::from_ref(&wall),
                    );
                    let velocity = -sign * if sprint { SPRINT_SPEED } else { WALK_SPEED };
                    assert_eq!(player.velocity[axis], velocity);
                    assert_eq!(player.position[axis], before + velocity * FIXED_DT);
                    assert!(player.grounded);
                }
            }
        }
    }
}

#[test]
fn repeated_ceiling_contacts_and_platform_landings_stay_outside() {
    let platform = Aabb {
        min: [-1.0, 0.0, -1.0],
        max: [1.0, 0.5, 1.0],
    };
    let ceiling = Aabb {
        min: [-1.0, 2.55, -1.0],
        max: [1.0, 3.55, 1.0],
    };
    let obstacles = [platform, ceiling];
    let mut player = Player::spawn([0.0, 0.5, 0.0]);
    let mut jumps = 0;
    for _ in 0..600 {
        let jump = player.grounded;
        jumps += usize::from(jump);
        player.step(
            PlayerInput {
                jump,
                ..Default::default()
            },
            &obstacles,
        );
        assert!(player.position[1] >= obstacles[0].max[1]);
        assert!(
            f64::from(player.position[1]) + f64::from(PLAYER_HEIGHT)
                <= f64::from(obstacles[1].min[1])
        );
        assert_eq!(player.position[0], 0.0);
        assert_eq!(player.position[2], 0.0);
    }
    assert!(jumps > 20, "exercise repeated departure and landing");
    for _ in 0..30 {
        player.step(PlayerInput::default(), &obstacles);
    }
    assert_eq!(player.position[1], 0.5);
    assert_eq!(player.velocity[1], 0.0);
    assert!(player.grounded);
}

#[test]
fn stance_resize_preserves_feet_and_low_speed_ignores_sprint_and_jump() {
    for (stance, speed) in [(PlayerStance::Crouch, 2.5), (PlayerStance::Prone, 1.5)] {
        let mut player = Player::spawn([3.0, 0.0, -2.0]);
        let feet = player.position;
        assert_eq!(
            player.try_set_stance(stance, &[], None, None),
            StanceChange::Applied
        );
        assert_eq!(player.position, feet);
        assert_eq!(player.height(), stance.native_height());
        assert_eq!(player.eye_height(), stance.eye_height());
        assert_eq!(player.half_width(), 0.4);
        let (center, half) = player.collision_box();
        assert_eq!(center[1] - half[1], f64::from(feet[1]));
        assert_eq!(
            center[1] + half[1],
            f64::from(feet[1]) + f64::from(stance.native_height())
        );
        for _ in 0..60 {
            player.step(
                PlayerInput {
                    wish_direction: [1.0, 0.0],
                    sprint: true,
                    jump: true,
                },
                &[],
            );
            assert!(player.grounded);
            assert_eq!(player.position[1], 0.0);
        }
        close(player.position[0] - feet[0], speed);
        assert_eq!(player.stance(), stance);
    }
}

#[test]
fn stance_growth_cooldown_is_strict_at_thirty_ticks_and_shrinking_does_not_reset_it() {
    let mut player = Player::spawn([0.0; 3]);
    assert_eq!(
        player.try_set_stance(PlayerStance::Prone, &[], None, None),
        StanceChange::Applied
    );
    assert_eq!(player.stance_rise_cooldown, None);
    assert_eq!(
        player.try_set_stance(PlayerStance::Crouch, &[], None, None),
        StanceChange::Applied
    );
    assert_eq!(player.stance_rise_cooldown, Some(30));
    assert_eq!(
        player.try_set_stance(PlayerStance::Prone, &[], None, None),
        StanceChange::Applied
    );
    assert_eq!(player.stance_rise_cooldown, Some(30));
    for _ in 0..30 {
        player.step(PlayerInput::default(), &[]);
        assert_eq!(
            player.try_set_stance(PlayerStance::Stand, &[], None, None),
            StanceChange::BlockedByCooldown
        );
    }
    assert_eq!(player.stance_rise_cooldown, Some(0));
    player.step(PlayerInput::default(), &[]);
    assert_eq!(
        player.try_set_stance(PlayerStance::Stand, &[], None, None),
        StanceChange::Applied
    );
    assert_eq!(player.height(), 2.0);
}

#[test]
fn stance_growth_checks_full_mesh_or_box_volume_and_failed_attempt_consumes_cooldown() {
    for mesh in [false, true] {
        for overhead in [true, false] {
            let obstruction = if overhead {
                Aabb {
                    min: [-1.0, 1.0, -1.0],
                    max: [1.0, 2.5, 1.0],
                }
            } else {
                Aabb {
                    min: [0.3, 1.3, -1.0],
                    max: [1.0, 2.5, 1.0],
                }
            };
            let scene = StaticTriangleScene::new(if mesh {
                closed_mesh_box(obstruction.min, obstruction.max)
            } else {
                vec![]
            })
            .unwrap();
            let obstacles = if mesh { vec![] } else { vec![obstruction] };
            let mut player = Player::spawn([0.0; 3]);
            let low = if overhead {
                PlayerStance::Prone
            } else {
                PlayerStance::Crouch
            };
            assert_eq!(
                player.try_set_stance(low, &obstacles, None, Some(&scene)),
                StanceChange::Applied
            );
            assert!(player.clear_of_solids(&obstacles, None, Some(&scene)));
            let feet = player.position;
            assert_eq!(
                player.try_set_stance(PlayerStance::Stand, &obstacles, None, Some(&scene)),
                StanceChange::BlockedByGeometry
            );
            assert_eq!(player.position, feet);
            assert_eq!(player.stance(), low);
            assert_eq!(player.stance_rise_cooldown, Some(30));
            assert_eq!(
                player.try_set_stance(PlayerStance::Stand, &[], None, None),
                StanceChange::BlockedByCooldown
            );
            for _ in 0..31 {
                player.step(PlayerInput::default(), &obstacles);
            }
            player.position[0] = 3.0;
            let feet = player.position;
            assert_eq!(
                player.try_set_stance(PlayerStance::Stand, &obstacles, None, Some(&scene)),
                StanceChange::Applied
            );
            assert_eq!(player.position, feet);
            assert!(player.clear_of_solids(&obstacles, None, Some(&scene)));
        }
    }
}

#[test]
fn low_stances_pass_matching_clearance_and_standing_stays_blocked() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    for clearance in [1.0, 1.5] {
        for mesh in [false, true] {
            for stance in [
                PlayerStance::Stand,
                PlayerStance::Crouch,
                PlayerStance::Prone,
            ] {
                let roof = Aabb {
                    min: [0.0, clearance, -1.0],
                    max: [2.0, 2.5, 1.0],
                };
                let scene = StaticTriangleScene::new(if mesh {
                    closed_mesh_box(roof.min, roof.max)
                } else {
                    vec![]
                })
                .unwrap();
                let obstacles = if mesh { vec![] } else { vec![roof] };
                let mut player = Player::spawn_on_terrain([-1.0, 0.0, 0.0], &terrain);
                player.try_set_stance(stance, &obstacles, Some(&terrain), Some(&scene));
                for _ in 0..180 {
                    player.step_on_scene(
                        PlayerInput {
                            wish_direction: [1.0, 0.0],
                            ..Default::default()
                        },
                        &obstacles,
                        &terrain,
                        &scene,
                    );
                    assert!(player.clear_of_solids(&obstacles, Some(&terrain), Some(&scene)));
                    assert!(player.grounded);
                }
                if stance.native_height() < clearance {
                    assert!(
                        player.position[0] > 2.4,
                        "{stance:?}, clearance {clearance}, mesh {mesh}: {player:?}"
                    );
                } else {
                    // The upper hemisphere can enter the corner's bounding
                    // box, but the center cannot pass into the low passage.
                    assert!(player.position[0] < 0.0);
                }
            }
        }
    }
}

#[test]
fn low_stances_follow_terrain_and_step_with_their_actual_headroom() {
    let terrain = sloped_terrain([0.25, 0.0], 10.0);
    for stance in [PlayerStance::Crouch, PlayerStance::Prone] {
        let mut player = Player::spawn_on_terrain([0.0; 3], &terrain);
        player.try_set_stance(stance, &[], Some(&terrain), None);
        for _ in 0..60 {
            player.step_on_terrain(
                PlayerInput {
                    wish_direction: [1.0, 0.0],
                    sprint: true,
                    jump: true,
                },
                &[],
                &terrain,
            );
            assert!(player.grounded);
            assert_eq!(
                player.position[1],
                player.terrain_support(&terrain).unwrap()
            );
        }
        close(player.position[0], stance.speed(false));
    }
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let obstacles = [
        Aabb {
            min: [0.0, 0.0, -1.0],
            max: [10.0, 0.2, 1.0],
        },
        Aabb {
            min: [0.0, 1.5, -1.0],
            max: [10.0, 3.0, 1.0],
        },
    ];
    for stance in [PlayerStance::Crouch, PlayerStance::Prone] {
        let mut player = Player::spawn_on_terrain([-1.0, 0.0, 0.0], &terrain);
        player.try_set_stance(stance, &obstacles, Some(&terrain), None);
        for _ in 0..90 {
            player.step_on_terrain(
                PlayerInput {
                    wish_direction: [1.0, 0.0],
                    ..Default::default()
                },
                &obstacles,
                &terrain,
            );
            assert!(player.grounded);
            assert!(player.clear_of_solids(&obstacles, Some(&terrain), None));
        }
        assert!(player.position[0] > 1.0, "{stance:?}: {player:?}");
        close(player.position[1], 0.2);
    }
}

#[test]
fn low_stance_cannot_attach_to_ladder_and_active_climb_discards_low_requests() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let scene = StaticTriangleScene::new(vec![]).unwrap();
    let ladders = [test_ladder(4.0, 8.0, 0.0)];
    for stance in [PlayerStance::Crouch, PlayerStance::Prone] {
        let mut player = Player::spawn_on_terrain([0.0, 0.0, 0.6], &terrain);
        player.try_set_stance(stance, &[], Some(&terrain), Some(&scene));
        for _ in 0..10 {
            player.step_on_scene_with_ladders(
                PlayerInput::default(),
                LadderInput {
                    view_forward: [0.0, -1.0],
                    forward: 1.0,
                },
                &[],
                &terrain,
                &scene,
                &ladders,
            );
            assert!(!player.is_climbing());
            assert_eq!(player.position[1], 0.0);
        }
        assert_eq!(
            player.try_set_stance(PlayerStance::Stand, &[], Some(&terrain), Some(&scene)),
            StanceChange::Applied
        );
        player.step_on_scene_with_ladders(
            PlayerInput::default(),
            LadderInput {
                view_forward: [0.0, -1.0],
                forward: 1.0,
            },
            &[],
            &terrain,
            &scene,
            &ladders,
        );
        assert!(player.is_climbing());
        let position = player.position;
        assert_eq!(
            player.try_set_stance(stance, &[], Some(&terrain), Some(&scene)),
            StanceChange::BlockedWhileClimbing
        );
        assert!(player.is_climbing());
        assert_eq!(player.stance(), PlayerStance::Stand);
        assert_eq!(player.height(), 2.0);
        assert_eq!(player.position, position);
    }
}

#[test]
fn stance_limits_keep_collision_state_finite_and_reject_growth_outside_world() {
    for stance in [
        PlayerStance::Stand,
        PlayerStance::Crouch,
        PlayerStance::Prone,
    ] {
        let mut player = Player::spawn([f32::NAN, f32::INFINITY, f32::NEG_INFINITY]);
        player.try_set_stance(stance, &[], None, None);
        for direction in [[f32::NAN, 0.0], [f32::MAX, -f32::MAX], [0.0, f32::INFINITY]] {
            player.step(
                PlayerInput {
                    wish_direction: direction,
                    sprint: true,
                    jump: true,
                },
                &[],
            );
            assert!(
                player
                    .position
                    .iter()
                    .chain(&player.velocity)
                    .all(|v| v.is_finite())
            );
            let (center, half) = player.collision_box();
            assert!(center.iter().chain(&half).all(|v| v.is_finite()));
        }
    }
    let mut player = Player::spawn([0.0; 3]);
    player.try_set_stance(PlayerStance::Prone, &[], None, None);
    player.position[1] = POSITION_LIMITS[1] - player.height();
    let feet = player.position;
    assert_eq!(
        player.try_set_stance(PlayerStance::Stand, &[], None, None),
        StanceChange::BlockedByGeometry
    );
    assert_eq!(player.position, feet);
    assert_eq!(player.stance(), PlayerStance::Prone);
}

#[test]
fn queued_stance_preserves_ladder_detection_priority_and_detach_order() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let scene = StaticTriangleScene::new(vec![]).unwrap();
    let ladders = [test_ladder(4.0, 8.0, 0.0)];
    let ladder_input = LadderInput {
        view_forward: [0.0, -1.0],
        forward: 1.0,
    };
    let mut player = Player::spawn_on_terrain([0.0, 0.0, 0.6], &terrain);
    player.request_stance(PlayerStance::Crouch);
    player.step_on_scene_with_ladders(
        PlayerInput::default(),
        ladder_input,
        &[],
        &terrain,
        &scene,
        &ladders,
    );
    assert!(player.is_climbing());
    assert_eq!(player.stance(), PlayerStance::Stand);
    assert_eq!(
        player.last_stance_change(),
        StanceChange::BlockedWhileClimbing
    );
    player.request_stance(PlayerStance::Prone);
    player.step_on_scene_with_ladders(
        PlayerInput::default(),
        LadderInput {
            view_forward: [1.0, 0.0],
            forward: 0.0,
        },
        &[],
        &terrain,
        &scene,
        &ladders,
    );
    assert!(!player.is_climbing());
    assert_eq!(player.stance(), PlayerStance::Prone);
    assert_eq!(player.last_stance_change(), StanceChange::Applied);
    let mut low = Player::spawn_on_terrain([0.0, 0.0, 0.6], &terrain);
    low.try_set_stance(PlayerStance::Crouch, &[], Some(&terrain), Some(&scene));
    low.request_stance(PlayerStance::Stand);
    low.step_on_scene_with_ladders(
        PlayerInput::default(),
        ladder_input,
        &[],
        &terrain,
        &scene,
        &ladders,
    );
    assert!(!low.is_climbing());
    assert_eq!(low.stance(), PlayerStance::Stand);
    assert_eq!(low.last_stance_change(), StanceChange::Applied);
    low.step_on_scene_with_ladders(
        PlayerInput::default(),
        ladder_input,
        &[],
        &terrain,
        &scene,
        &ladders,
    );
    assert!(low.is_climbing());
    assert_eq!(low.last_stance_change(), StanceChange::Unchanged);
}

#[test]
fn held_jump_waits_for_standing_clearance_then_launches_on_the_same_tick() {
    let roof = Aabb {
        min: [-1.0, 1.0, -1.0],
        max: [1.0, 2.5, 1.0],
    };
    let mut player = Player::spawn([0.0; 3]);
    player.try_set_stance(PlayerStance::Prone, std::slice::from_ref(&roof), None, None);
    player.request_stance(PlayerStance::Stand);
    player.step(
        PlayerInput {
            jump: true,
            ..Default::default()
        },
        std::slice::from_ref(&roof),
    );
    assert_eq!(player.last_stance_change(), StanceChange::BlockedByGeometry);
    assert_eq!(player.stance(), PlayerStance::Prone);
    assert_eq!(player.position[1], 0.0);
    player.position[0] = 3.0;
    for _ in 0..30 {
        player.request_stance(PlayerStance::Stand);
        player.step(
            PlayerInput {
                jump: true,
                ..Default::default()
            },
            std::slice::from_ref(&roof),
        );
        assert_eq!(player.last_stance_change(), StanceChange::BlockedByCooldown);
        assert_eq!(player.position[1], 0.0);
    }
    player.request_stance(PlayerStance::Stand);
    player.step(
        PlayerInput {
            jump: true,
            ..Default::default()
        },
        std::slice::from_ref(&roof),
    );
    assert_eq!(player.last_stance_change(), StanceChange::Applied);
    assert_eq!(player.stance(), PlayerStance::Stand);
    assert!(!player.grounded);
    assert_eq!(player.velocity[1], JUMP_SPEED);
    assert!(player.position[1] > 0.0);
}

#[test]
fn descending_own_jump_mounts_table_height_edges_with_swept_clearance() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    for height in [1.1875, 1.2, 1.45] {
        for axis in [0, 2] {
            for sign in [-1.0, 1.0] {
                for mesh in [false, true] {
                    for sprint in [false, true] {
                        for diagonal in [false, true] {
                            let mut ledge = Aabb {
                                min: [-2.0, 0.0, -2.0],
                                max: [2.0, height, 2.0],
                            };
                            ledge.min[axis] = if sign > 0.0 { 0.0 } else { -1.0 };
                            ledge.max[axis] = if sign > 0.0 { 1.0 } else { 0.0 };
                            let scene = StaticTriangleScene::new(if mesh {
                                closed_mesh_box(ledge.min, ledge.max)
                            } else {
                                vec![]
                            })
                            .unwrap();
                            let obstacles = if mesh { vec![] } else { vec![ledge] };
                            let mut start = [0.0; 3];
                            start[axis] = -sign * 0.5;
                            let mut p = Player::spawn_on_terrain(start, &terrain);
                            let mut landed_on_top = false;
                            for tick in 0..150 {
                                let mut wish = [0.0; 2];
                                wish[axis / 2] = sign;
                                if diagonal {
                                    wish[(2 - axis) / 2] = if tick % 2 == 0 { 1.0 } else { -1.0 };
                                }
                                p.step_on_scene(
                                    PlayerInput {
                                        wish_direction: wish,
                                        sprint,
                                        jump: tick == 0,
                                    },
                                    &obstacles,
                                    &terrain,
                                    &scene,
                                );
                                assert!(p.clear_of_solids(
                                    &obstacles,
                                    Some(&terrain),
                                    Some(&scene)
                                ));
                                assert!(
                                    p.position[1]
                                        <= source_jump_apex() + STEP_OFFSET + CONTACT_EPSILON
                                );
                                if p.grounded && (p.position[1] - height).abs() < 0.001 {
                                    landed_on_top = true;
                                    assert_eq!(p.velocity[1], 0.0);
                                    assert_eq!(p.source_jump_remaining, None);
                                    assert_eq!(p.jump_takeoff_y, None);
                                }
                            }
                            assert!(
                                landed_on_top,
                                "height {height} axis {axis} sign {sign} mesh {mesh} sprint {sprint} diagonal {diagonal}: {p:?}"
                            );
                            assert!(sign * p.position[axis] > 1.0 + PLAYER_HALF_WIDTH);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn rounded_foot_advances_on_table_edge_before_apex_without_jump_impulse() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let scene = StaticTriangleScene::new(vec![]).unwrap();
    let ledge = Aabb {
        min: [0.0, 0.0, -2.0],
        max: [2.0, 1.1875, 2.0],
    };
    let mut wall = Player::spawn_on_terrain([-0.5, 0.0, 0.0], &terrain);
    let mut free = wall.clone();
    let mut sliding = false;
    for tick in 0..14 {
        let before = wall.position;
        let input = PlayerInput {
            wish_direction: [1.0, 0.0],
            sprint: true,
            jump: tick == 0,
        };
        wall.step_on_scene(input, std::slice::from_ref(&ledge), &terrain, &scene);
        free.step_on_scene(input, &[], &terrain, &scene);
        // Source vertical velocity remains unchanged. Only a genuine radial
        // contact can redirect some side movement upward along the edge.
        assert!(wall.position[1] >= free.position[1]);
        assert_eq!(wall.velocity[1], free.velocity[1]);
        assert!(!wall.grounded);
        assert!(wall.source_jump_remaining.is_some());
        assert!(wall.clear_of_solids(std::slice::from_ref(&ledge), Some(&terrain), Some(&scene)));
        sliding |= wall.position[0] > -PLAYER_HALF_WIDTH + 0.001;
        if sliding && before[0] < 0.0 {
            assert!(
                wall.position[0] - before[0] > 0.0001,
                "tick {tick}: {wall:?}"
            );
        }
    }
    assert!(sliding);
    assert!(
        wall.position[0] > 0.0,
        "the center must clear the edge before the .24s apex"
    );
}

#[test]
fn rounded_table_contacts_remain_clear_after_translated_f32_pose_rounding() {
    for plane in [-3000.125, -1000.3, 0.0, 1000.3, 3000.125] {
        for axis in [0, 2] {
            for sign in [-1.0, 1.0] {
                for mesh in [false, true] {
                    let mut origin = [-8.0; 2];
                    origin[axis / 2] += plane;
                    let terrain = HeightField::new(origin, 1.0, [17, 17], vec![0.0; 289]).unwrap();
                    let mut ledge = Aabb {
                        min: [-2.0, 0.0, -2.0],
                        max: [2.0, 1.1875, 2.0],
                    };
                    ledge.min[axis] = plane + if sign > 0.0 { 0.0 } else { -2.0 };
                    ledge.max[axis] = plane + if sign > 0.0 { 2.0 } else { 0.0 };
                    let scene = StaticTriangleScene::new(if mesh {
                        closed_mesh_box(ledge.min, ledge.max)
                    } else {
                        vec![]
                    })
                    .unwrap();
                    let obstacles = if mesh { vec![] } else { vec![ledge] };
                    let mut start = [0.0; 3];
                    start[axis] = plane - sign * 0.5;
                    let mut player = Player::spawn_on_terrain(start, &terrain);
                    let mut early_progress = false;
                    let mut landed = false;
                    for tick in 0..55 {
                        let mut wish = [0.0; 2];
                        wish[axis / 2] = sign;
                        player.step_on_scene(
                            PlayerInput {
                                wish_direction: wish,
                                sprint: true,
                                jump: tick == 0,
                            },
                            &obstacles,
                            &terrain,
                            &scene,
                        );
                        assert!(
                            player.clear_of_solids(&obstacles, Some(&terrain), Some(&scene)),
                            "plane {plane}, axis {axis}, sign {sign}, mesh {mesh}, tick {tick}: {player:?}"
                        );
                        if tick < 14 && sign * (player.position[axis] - plane) > 0.0 {
                            early_progress = true;
                        }
                        landed |= player.grounded && (player.position[1] - 1.1875).abs() < 0.001;
                    }
                    assert!(
                        early_progress && landed,
                        "plane {plane}, axis {axis}, sign {sign}, mesh {mesh}: {player:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn capsule_query_rejects_nonfinite_external_poses_and_step_recovers_finitely() {
    for axis in 0..3 {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut player = Player::spawn([0.0; 3]);
            player.position[axis] = value;
            assert!(player.collision_capsule().is_err());
            player.step(PlayerInput::default(), &[]);
            assert!(player.collision_capsule().is_ok());
            assert!(
                player
                    .position
                    .iter()
                    .chain(&player.velocity)
                    .all(|value| value.is_finite())
            );
        }
    }
    let mut player = Player::spawn([0.0; 3]);
    player.try_set_stance(PlayerStance::Prone, &[], None, None);
    let capsule = player.collision_capsule().unwrap();
    assert_eq!(capsule.height(), capsule.radius() * 2.0);
}

#[test]
fn upward_pass_does_not_allow_sideways_penetration_of_steep_terrain() {
    let heights = (0..5).flat_map(|_| [0.0, 0.0, 0.0, 8.0, 8.0]).collect();
    let terrain = HeightField::new([-2.0; 2], 1.0, [5, 5], heights).unwrap();
    let mut player = Player::spawn_on_terrain([-0.8, 0.0, 0.0], &terrain);
    for tick in 0..90 {
        player.step_on_terrain(
            PlayerInput {
                wish_direction: [1.0, 0.0],
                sprint: true,
                jump: tick == 0,
            },
            &[],
            &terrain,
        );
        assert!(
            player.position[1] >= player.terrain_support(&terrain).unwrap(),
            "tick {tick}: {player:?}"
        );
        assert!(player.position[1] <= source_jump_apex() + CONTACT_EPSILON);
    }
}

#[test]
fn steep_mesh_faces_slide_down_instead_of_hovering_airborne_with_zero_velocity() {
    let terrain = sloped_terrain([0.0; 2], -20.0);
    for angle in [45.0_f32, 58.0, 60.0, 68.0, 75.0] {
        for axis in [0, 2] {
            for sign in [-1.0, 1.0] {
                let slope = angle.to_radians().tan() * sign;
                let point = |along: f32, across: f32| {
                    let mut p = [0.0, 4.0 + slope * along, 0.0];
                    p[axis] = along;
                    p[2 - axis] = across;
                    p
                };
                let scene = StaticTriangleScene::new(vec![
                    [point(-2.0, -2.0), point(2.0, -2.0), point(2.0, 2.0)],
                    [point(-2.0, -2.0), point(2.0, 2.0), point(-2.0, 2.0)],
                ])
                .unwrap();
                let cap = Capsule::new([0.0, 20.0, 0.0], 2.0, f64::from(STANCE_RADIUS)).unwrap();
                let contact = scene.sweep_capsule(&cap, [0.0, -20.0, 0.0]).unwrap();
                let mut player = Player::spawn_on_terrain(
                    [0.0, (20.0 - 20.0 * contact.fraction + 0.00002) as f32, 0.0],
                    &terrain,
                );
                let start = player.position;
                for tick in 0..120 {
                    let before = player.position;
                    player.step_on_scene(PlayerInput::default(), &[], &terrain, &scene);
                    assert!(
                        player.clear_of_solids(&[], Some(&terrain), Some(&scene)),
                        "angle {angle} axis {axis} sign {sign} tick {tick}: {player:?}"
                    );
                    assert!(player.position[1] <= before[1] + CONTACT_EPSILON);
                }
                if angle < 59.0 {
                    assert!(player.grounded);
                    assert!((player.position[1] - start[1]).abs() < 0.001);
                    assert!(player.position[axis].abs() < 0.001);
                } else {
                    assert!(
                        player.position[1] < start[1] - 1.0,
                        "angle {angle} axis {axis} sign {sign}: {player:?}"
                    );
                    assert!(sign * player.position[axis] < -0.5);
                }
            }
        }
    }
}

#[test]
fn airborne_edge_step_requires_own_jump_headroom_and_a_walkable_top() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let empty = StaticTriangleScene::new(vec![]).unwrap();
    let ledge = Aabb {
        min: [0.0, 0.0, -2.0],
        max: [2.0, 1.2, 2.0],
    };
    let roof = Aabb {
        min: [-1.0, 3.15, -2.0],
        max: [3.0, 4.0, 2.0],
    };
    for no_own_jump in [false, true] {
        let mut p =
            Player::spawn_on_terrain([-0.5, if no_own_jump { 1.1 } else { 0.0 }, 0.0], &terrain);
        if no_own_jump {
            p.velocity[1] = -0.1;
        }
        let obstacles = if no_own_jump {
            vec![ledge.clone()]
        } else {
            vec![ledge.clone(), roof.clone()]
        };
        let mut genuinely_supported = false;
        for tick in 0..120 {
            let before_y = p.position[1];
            if no_own_jump && !genuinely_supported {
                assert!(
                    p.descending_jump_step([0.075, 0.0], &obstacles, Some(&terrain), Some(&empty))
                        .is_none()
                );
            }
            p.step_on_scene(
                PlayerInput {
                    wish_direction: [1.0, 0.0],
                    sprint: true,
                    jump: !no_own_jump && tick == 0,
                },
                &obstacles,
                &terrain,
                &empty,
            );
            if no_own_jump {
                if !genuinely_supported && !p.grounded {
                    assert!(
                        p.position[1] <= before_y,
                        "no airborne edge boost, tick {tick}: {p:?}"
                    );
                }
                genuinely_supported |= p.grounded;
                assert_eq!(p.jump_takeoff_y, None);
                assert_eq!(p.source_jump_remaining, None);
                assert!(p.position[1] <= ledge.max[1]);
            } else {
                assert!(
                    p.position[0] < 0.0,
                    "ceiling must block, tick {tick}: {p:?}"
                );
            }
            assert!(p.clear_of_solids(&obstacles, Some(&terrain), Some(&empty)));
        }
    }
    // A vertical membrane has an upper edge, but no walkable top face.
    let wall = StaticTriangleScene::new(vec![
        [[0.0, 0.0, -2.0], [0.0, 1.2, 2.0], [0.0, 1.2, -2.0]],
        [[0.0, 0.0, -2.0], [0.0, 0.0, 2.0], [0.0, 1.2, 2.0]],
    ])
    .unwrap();
    let mut p = Player::spawn_on_terrain([-0.5, 0.0, 0.0], &terrain);
    for tick in 0..120 {
        p.step_on_scene(
            PlayerInput {
                wish_direction: [1.0, 0.0],
                sprint: true,
                jump: tick == 0,
            },
            &[],
            &terrain,
            &wall,
        );
        assert!(p.position[0] < 0.0);
        assert!(
            wall.first_overlap_capsule(&p.collision_capsule().unwrap())
                .is_none()
        );
        assert!(p.position[1] < 1.116);
    }
}

#[test]
fn edge_landing_clears_the_jump_and_cannot_chain_into_a_second_airborne_raise() {
    let terrain = sloped_terrain([0.0; 2], 0.0);
    let scene = StaticTriangleScene::new(vec![]).unwrap();
    let obstacles = [
        Aabb {
            min: [0.0, 0.0, -2.0],
            max: [1.0, 1.2, 2.0],
        },
        Aabb {
            min: [1.0, 0.0, -2.0],
            max: [3.0, 1.7, 2.0],
        },
    ];
    let mut p = Player::spawn_on_terrain([-0.5, 0.0, 0.0], &terrain);
    let mut landed = false;
    for tick in 0..150 {
        p.step_on_scene(
            PlayerInput {
                wish_direction: [1.0, 0.0],
                sprint: true,
                jump: tick == 0,
            },
            &obstacles,
            &terrain,
            &scene,
        );
        if p.grounded && (p.position[1] - 1.2).abs() < 0.001 {
            landed = true;
            assert_eq!(p.source_jump_remaining, None);
            assert_eq!(p.jump_takeoff_y, None);
        }
        // The real capsule can round the first edge while still rising. Once
        // it lands, the source phase is gone and the second .5m riser cannot
        // acquire a new airborne step budget.
        assert!(
            p.position[1]
                <= if landed {
                    1.2001
                } else {
                    source_jump_apex() + STEP_OFFSET
                }
        );
        assert!(p.position[0] < 1.0);
        assert!(p.clear_of_solids(&obstacles, Some(&terrain), Some(&scene)));
    }
    assert!(landed);
}

#[test]
fn released_jump_keeps_takeoff_speed_with_air_drag_until_touchdown() {
    for sprint in [false, true] {
        let speed = if sprint { SPRINT_SPEED } else { WALK_SPEED };
        for wish in [[1., 0.], [0., -1.], [-0.6, 0.8]] {
            let mut p = Player::spawn([0.; 3]);
            let input = PlayerInput {
                wish_direction: wish,
                sprint,
                jump: false,
            };
            p.step(input, &[]);
            p.step(
                PlayerInput {
                    jump: true,
                    ..input
                },
                &[],
            );
            let start = p.position;
            let mut expected = 0.;
            let mut ticks = 0;
            while !p.grounded && ticks < 60 {
                ticks += 1;
                p.step(PlayerInput::default(), &[]);
                let v = speed - 2. * ticks as f32 * FIXED_DT;
                expected += v * FIXED_DT;
                for (i, axis) in [0, 2].into_iter().enumerate() {
                    close(p.velocity[axis], wish[i] * v);
                    close(p.position[axis] - start[axis], wish[i] * expected);
                }
            }
            assert!(ticks > 20 && p.grounded);
            let landed = p.position;
            p.step(PlayerInput::default(), &[]);
            assert_eq!(p.position, landed);
            assert_eq!(p.velocity, [0.; 3]);
        }
    }
}

#[test]
fn midair_steering_is_limited_and_never_adds_diagonal_speed() {
    let mut p = Player::spawn([0.; 3]);
    p.step(
        PlayerInput {
            wish_direction: [1., 0.],
            sprint: true,
            jump: true,
        },
        &[],
    );
    let mut braking = p.clone();
    braking.step(
        PlayerInput {
            wish_direction: [-1., 0.],
            ..Default::default()
        },
        &[],
    );
    close(
        braking.velocity[0],
        SPRINT_SPEED - 8. * WALK_SPEED * FIXED_DT,
    );
    let sideways = PlayerInput {
        wish_direction: [0., 1.],
        ..Default::default()
    };
    p.step(sideways, &[]);
    assert!(p.velocity[0] > 6. && p.velocity[2] > 0.);
    close(
        p.velocity[0].hypot(p.velocity[2]),
        SPRINT_SPEED - 2. * FIXED_DT,
    );
    for _ in 0..15 {
        let before = p.velocity[0].hypot(p.velocity[2]);
        p.step(
            PlayerInput {
                wish_direction: [1., 1.],
                ..Default::default()
            },
            &[],
        );
        assert!(p.velocity[0].hypot(p.velocity[2]) <= before + 0.00001);
    }
    let mut standing = Player::spawn([0.; 3]);
    standing.step(
        PlayerInput {
            jump: true,
            ..Default::default()
        },
        &[],
    );
    standing.step(sideways, &[]);
    close(standing.velocity[2], 8. * WALK_SPEED * FIXED_DT);
}

#[test]
fn air_collision_drops_blocked_velocity_and_keeps_wall_tangent() {
    let mut p = Player::spawn([0.; 3]);
    let wall = Aabb {
        min: [0.8, 0., -5.],
        max: [1., 5., 5.],
    };
    p.step(
        PlayerInput {
            wish_direction: [1., 1.],
            sprint: true,
            jump: true,
        },
        std::slice::from_ref(&wall),
    );
    for _ in 0..10 {
        p.step(PlayerInput::default(), std::slice::from_ref(&wall));
    }
    assert!(!p.grounded);
    close(p.position[0], 0.8 - PLAYER_HALF_WIDTH);
    close(p.velocity[0], 0.);
    assert!(p.velocity[2] > 0.);
    let before = p.position;
    p.step(PlayerInput::default(), &[]);
    close(p.position[0], before[0]);
    assert!(p.position[2] > before[2]);
}

#[test]
fn fatal_damage_cancels_active_climb_and_blocks_reentry() {
    use crate::{ground::DropWorld, life::Life, simulation::Movement};
    let terrain = sloped_terrain([0.; 2], 0.);
    let triangles = StaticTriangleScene::new(vec![]).unwrap();
    let ladders = [test_ladder(4., 8., 0.)];
    let mut player = Player::spawn_on_terrain([0., 0., 0.6], &terrain);
    let mut life = Life::default();
    for tick in 0..15 {
        if tick == 10 {
            life.damage(100, false);
            assert!(!life.alive());
        }
        let y = player.position[1];
        let movement = Movement::begin(
            &mut life,
            &player,
            PlayerInput::default(),
            Default::default(),
        );
        movement.advance(
            &mut player,
            DropWorld {
                boxes: &[],
                terrain: Some(&terrain),
                triangles: Some(&triangles),
            },
            LadderInput {
                view_forward: [0., -1.],
                forward: 1.,
            },
            &ladders,
        );
        movement.finish(&mut life, &player);
        assert_eq!(player.is_climbing(), tick < 10);
        if tick >= 10 {
            assert!(player.position[1] <= y);
        }
    }
}

#[test]
fn the_upper_world_stop_fits_the_actual_capsule_in_every_stance() {
    let mut failures = vec![];
    for stance in [
        PlayerStance::Stand,
        PlayerStance::Crouch,
        PlayerStance::Prone,
    ] {
        let mut player = Player::spawn([0.; 3]);
        player.stance = stance;
        player.grounded = false;
        player.position[1] = POSITION_LIMITS[1];
        player.clamp_for_surface(None);
        let empty = crate::ground::DropWorld::default();
        if !player.valid_in_scene(empty) {
            failures.push((stance, player.position[1]));
        }
        player.position[1] = player.position[1].next_up();
        assert!(!player.valid_in_scene(empty));
    }
    assert!(failures.is_empty(), "invalid ceiling clamp {failures:?}");
}
