//! Standing player prototype with fixed-step, swept AABB movement.
//!
//! Baselines from U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203:
//! Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs:
//! HEIGHT_STAND=2, SPEED_STAND=4.5, SPEED_SPRINT=7, JUMP=7;
//! gravity is Physics.gravity.y * deltaTime * 3, terminal speed -100.
//! PlayerLook.cs HEIGHT_LOOK_STAND=1.75; PlayerStance.cs RADIUS=0.4.
//! See repository LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! This implementation uses a box instead of Unity's capsule. It does not
//! implement SDK slopes, steps, stamina, skills, crouching, swimming, vehicles,
//! network prediction or the original airborne acceleration/friction model.

use crate::{Aabb, FIXED_DT, POSITION_LIMITS};

pub const PLAYER_HEIGHT: f32 = 2.0;
pub const PLAYER_EYE_HEIGHT: f32 = 1.75;
pub const PLAYER_HALF_WIDTH: f32 = 0.4;
pub const WALK_SPEED: f32 = 4.5;
pub const SPRINT_SPEED: f32 = 7.0;
pub const JUMP_SPEED: f32 = 7.0;
pub const GRAVITY: f32 = 9.81 * 3.0;
pub const TERMINAL_SPEED: f32 = 100.0;
const CONTACT_EPSILON: f32 = 0.0001;

#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerInput {
    /// World X/Z movement. Diagonals are normalized; magnitude <= 1 is retained.
    pub wish_direction: [f32; 2],
    pub sprint: bool,
    /// A one-tick jump request. The client should send this on the press edge.
    pub jump: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    /// Center of the player's feet; Y=0 is the infinite prototype floor.
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub grounded: bool,
}

impl Player {
    /// Spawns within prototype bounds. Spawn outside solid obstacles: initial
    /// penetrations are not resolved by this swept collision controller.
    pub fn spawn(position: [f32; 3]) -> Self {
        let mut player = Self {
            position,
            velocity: [0.0; 3],
            grounded: false,
        };
        player.clamp_to_world();
        player.grounded = player.position[1] == 0.0;
        player
    }

    /// One FIXED_DT tick. Obstacles must have validated finite, increasing
    /// bounds (as enforced by World::validate). Moving bodies are not obstacles.
    pub fn step(&mut self, input: PlayerInput, obstacles: &[Aabb]) {
        self.clamp_to_world();
        let direction = normalize_input(input.wish_direction);
        let speed = if input.sprint {
            SPRINT_SPEED
        } else {
            WALK_SPEED
        };
        self.velocity[0] = direction[0] * speed;
        self.velocity[2] = direction[1] * speed;
        self.velocity[1] = if self.velocity[1].is_finite() {
            self.velocity[1].clamp(-TERMINAL_SPEED, TERMINAL_SPEED)
        } else {
            0.0
        };

        let can_jump = self.grounded && self.supported(obstacles);
        if input.jump && can_jump {
            self.velocity[1] = JUMP_SPEED;
        } else {
            self.velocity[1] = (self.velocity[1] - GRAVITY * FIXED_DT).max(-TERMINAL_SPEED);
        }
        self.grounded = false;

        // Horizontal axes first permit wall sliding; Y then finds support at
        // the new horizontal position (walking off a platform starts falling).
        for axis in [0, 2, 1] {
            let delta = self.velocity[axis] * FIXED_DT;
            let mut movement = delta;
            let (body_min, body_max) = self.bounds();
            for obstacle in obstacles {
                let overlaps_other_axes = (0..3).filter(|other| *other != axis).all(|other| {
                    body_max[other] > obstacle.min[other] && body_min[other] < obstacle.max[other]
                });
                if !overlaps_other_axes {
                    continue;
                }
                if delta > 0.0 && body_max[axis] <= obstacle.min[axis] {
                    movement = movement.min(obstacle.min[axis] - body_max[axis]);
                } else if delta < 0.0 && body_min[axis] >= obstacle.max[axis] {
                    movement = movement.max(obstacle.max[axis] - body_min[axis]);
                }
            }
            self.position[axis] += movement;
            if movement != delta {
                if axis == 1 && delta < 0.0 {
                    self.grounded = true;
                }
                self.velocity[axis] = 0.0;
            }
        }
        self.clamp_to_world();
        if self.position[1] == 0.0 && self.velocity[1] <= 0.0 {
            self.velocity[1] = 0.0;
            self.grounded = true;
        } else if self.velocity[1] <= 0.0 && self.supported(obstacles) {
            self.grounded = true;
        }
    }

    fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        (
            [
                self.position[0] - PLAYER_HALF_WIDTH,
                self.position[1],
                self.position[2] - PLAYER_HALF_WIDTH,
            ],
            [
                self.position[0] + PLAYER_HALF_WIDTH,
                self.position[1] + PLAYER_HEIGHT,
                self.position[2] + PLAYER_HALF_WIDTH,
            ],
        )
    }

    fn supported(&self, obstacles: &[Aabb]) -> bool {
        if self.position[1] <= CONTACT_EPSILON {
            return true;
        }
        let (min, max) = self.bounds();
        obstacles.iter().any(|obstacle| {
            (self.position[1] - obstacle.max[1]).abs() <= CONTACT_EPSILON
                && max[0] > obstacle.min[0]
                && min[0] < obstacle.max[0]
                && max[2] > obstacle.min[2]
                && min[2] < obstacle.max[2]
        })
    }

    fn clamp_to_world(&mut self) {
        let minimum = [
            -POSITION_LIMITS[0] + PLAYER_HALF_WIDTH,
            0.0,
            -POSITION_LIMITS[2] + PLAYER_HALF_WIDTH,
        ];
        let maximum = [
            POSITION_LIMITS[0] - PLAYER_HALF_WIDTH,
            POSITION_LIMITS[1] - PLAYER_HEIGHT,
            POSITION_LIMITS[2] - PLAYER_HALF_WIDTH,
        ];
        for axis in 0..3 {
            if !self.position[axis].is_finite() {
                self.position[axis] = 0.0;
            }
            if self.position[axis] < minimum[axis] {
                self.position[axis] = minimum[axis];
                self.velocity[axis] = self.velocity[axis].max(0.0);
            } else if self.position[axis] > maximum[axis] {
                self.position[axis] = maximum[axis];
                self.velocity[axis] = self.velocity[axis].min(0.0);
            }
        }
    }
}

fn normalize_input([x, z]: [f32; 2]) -> [f32; 2] {
    if !x.is_finite() || !z.is_finite() {
        return [0.0; 2];
    }
    let scale = x.abs().max(z.abs());
    if scale > 1.0 {
        let [x, z] = [x / scale, z / scale];
        let length = (x * x + z * z).sqrt();
        [x / length, z / length]
    } else {
        let divisor = (x * x + z * z).sqrt().max(1.0);
        [x / divisor, z / divisor]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
