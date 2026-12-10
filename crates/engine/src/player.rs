//! Standing player prototype with fixed-step, swept AABB movement.
//!
//! Baselines from U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203:
//! Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs:
//! HEIGHT_STAND=2, SPEED_STAND=4.5, SPEED_SPRINT=7, JUMP=7;
//! gravity is Physics.gravity.y * deltaTime * 3, terminal speed -100.
//! PlayerLook.cs HEIGHT_LOOK_STAND=1.75; PlayerStance.cs RADIUS=0.4.
//! See repository LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! This implementation uses a box instead of Unity's capsule. Bounded steps
//! and vertical ladder interaction are implemented without claiming complete
//! SDK slope/capsule parity. Stamina, skills, crouching, swimming, vehicles,
//! network prediction and airborne acceleration/friction remain separate work.

use crate::{
    Aabb, FIXED_DT, POSITION_LIMITS,
    collision::StaticTriangleScene,
    ladder::{self, LadderInput, LadderVolume},
    terrain::HeightField,
};

pub const PLAYER_HEIGHT: f32 = 2.0;
pub const PLAYER_EYE_HEIGHT: f32 = 1.75;
pub const PLAYER_HALF_WIDTH: f32 = 0.4;
pub const WALK_SPEED: f32 = 4.5;
pub const SPRINT_SPEED: f32 = 7.0;
pub const JUMP_SPEED: f32 = 7.0;
pub const GRAVITY: f32 = 9.81 * 3.0;
pub const TERMINAL_SPEED: f32 = 100.0;
/// Player_Server.prefab CharacterController.m_StepOffset in the pinned SDK.
pub const STEP_OFFSET: f32 = 0.4;
/// PlayerMovement's grounded snap length is controller.stepOffset + SKIN_WIDTH.
const GROUND_SNAP_LENGTH: f32 = STEP_OFFSET + 0.1;
// PlayerMovement's normal ground slope threshold is 59 degrees by default.
const WALKABLE_NORMAL_Y: f64 = 0.515_038_074_910_054_2;
const CONTACT_EPSILON: f32 = 0.0001;
/// PlayerInput.RATE in the pinned SDK (four 0.02s input samples). The original
/// jump applies velocity 7 for this entire first movement interval, then updates
/// gravity at the next interval. Replacing that interval with 1/60 changed the
/// reachable height even though both constants were copied correctly.
const SDK_MOVEMENT_INTERVAL: f64 = 0.08;

struct VerticalStep {
    delta: f32,
    /// Upward excursion before a possible source-interval apex inside this tick.
    peak: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct LadderExit {
    origin: [f32; 3],
    forward: [f32; 2],
}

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
    /// Center of the player's feet. `step` uses the prototype Y=0 floor;
    /// `step_on_terrain` uses the supplied bounded heightfield instead.
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub grounded: bool,
    /// Time remaining at the current SDK jump velocity. Vertical motion is
    /// integrated over this piecewise source curve while collision stays 60 Hz.
    /// Walking off a ledge still uses the prototype's ordinary fixed-tick fall.
    source_jump_remaining: Option<f64>,
    climbing_ladder: Option<usize>,
    climb_normal: [f32; 3],
    ladder_exit: Option<LadderExit>,
    pending_ladder_boost: [f32; 2],
}

impl Player {
    /// Spawns within prototype bounds. Spawn outside solid obstacles: initial
    /// penetrations are not resolved by this swept collision controller.
    pub fn spawn(position: [f32; 3]) -> Self {
        let mut player = Self {
            position,
            velocity: [0.0; 3],
            grounded: false,
            source_jump_remaining: None,
            climbing_ladder: None,
            climb_normal: [0.0; 3],
            ladder_exit: None,
            pending_ladder_boost: [0.0; 2],
        };
        player.clamp_to_world();
        player.grounded = player.position[1] == 0.0;
        player
    }

    /// Spawn on a bounded patch. A position below ground is lifted onto its
    /// surface; a position above remains airborne. Static AABB intersections
    /// must still be excluded by the caller when choosing a spawn.
    pub fn spawn_on_terrain(position: [f32; 3], terrain: &HeightField) -> Self {
        let mut player = Self {
            position,
            velocity: [0.0; 3],
            grounded: false,
            source_jump_remaining: None,
            climbing_ladder: None,
            climb_normal: [0.0; 3],
            ladder_exit: None,
            pending_ladder_boost: [0.0; 2],
        };
        player.clamp_for_surface(Some(terrain));
        if let Some(height) = player.terrain_support(terrain) {
            player.position[1] = player.position[1].max(height);
            player.grounded = (player.position[1] - height).abs() <= CONTACT_EPSILON;
        }
        player
    }

    /// One FIXED_DT tick on the infinite demo floor. Obstacles must have
    /// validated finite, increasing bounds (World::validate). Moving bodies
    /// are not obstacles. Original AABB-only movement remains available to QA.
    pub fn step(&mut self, input: PlayerInput, obstacles: &[Aabb]) {
        self.clear_ladder_state();
        self.step_on_surface(input, obstacles, None, None);
    }

    /// One tick on a bounded native terrain patch, with no infinite Y=0 floor.
    /// The box is supported by the highest triangle point under its footprint.
    /// Gentle slopes (up to 45 degrees) are followed while grounded; steeper
    /// ascents block horizontal movement. The patch edge is a temporary closed
    /// boundary until adjacent-region streaming exists. This is not SDK capsule
    /// or step/slope physics parity.
    pub fn step_on_terrain(
        &mut self,
        input: PlayerInput,
        obstacles: &[Aabb],
        terrain: &HeightField,
    ) {
        self.clear_ladder_state();
        self.step_on_surface(input, obstacles, Some(terrain), None);
    }

    /// Adds exact two-sided static mesh contact to the terrain controller.
    /// Collision uses the standing box with a bounded 0.4m ground step. The
    /// caller must choose a spawn outside meshes.
    pub fn step_on_scene(
        &mut self,
        input: PlayerInput,
        obstacles: &[Aabb],
        terrain: &HeightField,
        scene: &StaticTriangleScene,
    ) {
        self.clear_ladder_state();
        self.step_on_surface(input, obstacles, Some(terrain), Some(scene));
    }

    pub fn is_climbing(&self) -> bool {
        self.climbing_ladder.is_some()
    }

    pub fn climbing_ladder_index(&self) -> Option<usize> {
        self.climbing_ladder
    }

    /// SDK-style yaw-ray ladder interaction, with native standing-box clearance.
    /// Volumes are interaction targets, never solid obstacles. Space, strafe and
    /// sprint do not detach or accelerate a climb. Looking away or missing the
    /// trigger at its end returns to ordinary collision-checked movement.
    pub fn step_on_scene_with_ladders(
        &mut self,
        input: PlayerInput,
        ladder_input: LadderInput,
        obstacles: &[Aabb],
        terrain: &HeightField,
        scene: &StaticTriangleScene,
        ladders: &[LadderVolume],
    ) {
        self.clamp_for_surface(Some(terrain));
        let hit = ladder::detect_ladder(ladders, self.position, ladder_input.view_forward).filter(
            |hit| {
                let origin = [
                    f64::from(self.position[0]),
                    f64::from(self.position[1]) + f64::from(ladder::ATTACH_RAY_HEIGHT),
                    f64::from(self.position[2]),
                ];
                let displacement =
                    std::array::from_fn(|axis| f64::from(hit.point[axis]) - origin[axis]);
                solid_sweep_fraction(origin, [0.00001; 3], displacement, obstacles, Some(scene))
                    .is_none()
            },
        );
        if let Some(hit) = hit {
            let already_climbing = self.climbing_ladder.is_some();
            let mut attached = self.clone();
            attached.position = hit.attach_position;
            let displacement = std::array::from_fn(|axis| {
                f64::from(attached.position[axis]) - f64::from(self.position[axis])
            });
            let (center, half) = self.collision_box();
            if already_climbing
                || (attached.clear_of_solids(obstacles, Some(terrain), Some(scene))
                    && solid_sweep_fraction(center, half, displacement, obstacles, Some(scene))
                        .is_none())
            {
                if !already_climbing {
                    self.position = attached.position;
                }
                self.climbing_ladder = Some(hit.ladder_index);
                self.climb_normal = hit.normal;
                self.ladder_exit = None;
                self.pending_ladder_boost =
                    ladder::exit_boost(ladder_input.forward, ladder_input.view_forward);
                self.source_jump_remaining = None;
                self.velocity = ladder::climb_velocity(ladder_input.forward);
                self.grounded = false;
                self.move_axis(1, self.velocity[1] * FIXED_DT, obstacles, Some(scene));
                self.clamp_for_surface(Some(terrain));
                if let Some(height) = self.terrain_support(terrain)
                    && self.position[1] < height
                {
                    self.position[1] = height;
                    self.velocity[1] = self.velocity[1].max(0.0);
                }
                self.grounded = false;
                return;
            }
        }
        if let Some(previous) = self.climbing_ladder.take() {
            let facing = normalize_facing(ladder_input.view_forward);
            let towards = facing
                .is_some_and(|f| f[0] * self.climb_normal[0] + f[1] * self.climb_normal[2] < -0.9);
            let top = ladders.get(previous).map(|volume| {
                volume.center()[1]
                    + (0..3)
                        .map(|axis| volume.axes()[axis][1].abs() * volume.half_extents()[axis])
                        .sum::<f32>()
            });
            if self.velocity[1] > 0.0
                && ladder_input.forward > 0.1
                && towards
                && top.is_some_and(|top| self.position[1] + ladder::ATTACH_RAY_HEIGHT >= top)
            {
                self.ladder_exit = Some(LadderExit {
                    origin: self.position,
                    forward: facing.unwrap_or([0.0; 2]),
                });
            }
        }
        if let Some(exit) = &self.ladder_exit {
            let continuing = normalize_facing(ladder_input.view_forward)
                .is_some_and(|f| f[0] * exit.forward[0] + f[1] * exit.forward[1] > 0.9);
            if ladder_input.forward <= 0.1
                || !continuing
                || (self.position[0] - exit.origin[0]).hypot(self.position[2] - exit.origin[2])
                    > ladder::ATTACH_DISTANCE
                || self.position[1] < exit.origin[1] - STEP_OFFSET
                || self.position[1] > exit.origin[1] + STEP_OFFSET + CONTACT_EPSILON
            {
                self.ladder_exit = None;
            }
        }
        self.step_on_surface(input, obstacles, Some(terrain), Some(scene));
    }

    fn clear_ladder_state(&mut self) {
        self.climbing_ladder = None;
        self.ladder_exit = None;
        self.pending_ladder_boost = [0.0; 2];
    }

    fn collision_box(&self) -> ([f64; 3], [f64; 3]) {
        (
            [
                f64::from(self.position[0]),
                f64::from(self.position[1]) + f64::from(PLAYER_HEIGHT) * 0.5,
                f64::from(self.position[2]),
            ],
            [
                f64::from(PLAYER_HALF_WIDTH),
                f64::from(PLAYER_HEIGHT) * 0.5,
                f64::from(PLAYER_HALF_WIDTH),
            ],
        )
    }

    fn step_on_surface(
        &mut self,
        input: PlayerInput,
        obstacles: &[Aabb],
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) {
        self.clamp_for_surface(terrain);
        let direction = normalize_input(input.wish_direction);
        let speed = if input.sprint {
            SPRINT_SPEED
        } else {
            WALK_SPEED
        };
        let boost = std::mem::take(&mut self.pending_ladder_boost);
        self.velocity[0] = direction[0] * speed + boost[0];
        self.velocity[2] = direction[1] * speed + boost[1];
        self.velocity[1] = if self.velocity[1].is_finite() {
            self.velocity[1].clamp(-TERMINAL_SPEED, TERMINAL_SPEED)
        } else {
            0.0
        };
        let can_jump = self.grounded && self.supported(obstacles, terrain, scene);
        let jumping = input.jump && can_jump;
        if jumping {
            self.ladder_exit = None;
            self.velocity[1] = JUMP_SPEED;
            self.source_jump_remaining = Some(SDK_MOVEMENT_INTERVAL);
        } else if can_jump {
            self.source_jump_remaining = None;
        }
        let vertical_step = if self.source_jump_remaining.is_some() {
            self.advance_source_jump(f64::from(FIXED_DT))
        } else {
            self.velocity[1] = (self.velocity[1] - GRAVITY * FIXED_DT).max(-TERMINAL_SPEED);
            let delta = self.velocity[1] * FIXED_DT;
            VerticalStep {
                delta,
                peak: delta.max(0.0),
            }
        };
        let previous_position = self.position;
        let previous_support = terrain.and_then(|grid| self.terrain_support(grid));
        let step_start = self.clone();
        let desired_horizontal = [self.velocity[0] * FIXED_DT, self.velocity[2] * FIXED_DT];
        self.grounded = false;

        // Horizontal axes first preserve sliding along static AABB walls.
        for axis in [0, 2] {
            self.move_axis(axis, self.velocity[axis] * FIXED_DT, obstacles, scene);
        }
        if (can_jump || self.ladder_exit.is_some())
            && !jumping
            && let Some(candidate) = step_start.ground_step_candidate(
                desired_horizontal,
                self.position,
                obstacles,
                terrain,
                scene,
            )
            && self.ladder_exit.as_ref().is_none_or(|exit| {
                candidate.position[1] <= exit.origin[1] + STEP_OFFSET + CONTACT_EPSILON
            })
        {
            *self = candidate;
        }
        self.clamp_for_surface(terrain);
        if let Some(grid) = terrain {
            let support = self.terrain_support(grid);
            if let (Some(before), Some(after)) = (previous_support, support) {
                let travel = (self.position[0] - previous_position[0])
                    .hypot(self.position[2] - previous_position[2]);
                let on_ground = can_jump
                    && !jumping
                    && (previous_position[1] - before).abs() <= CONTACT_EPSILON;
                let gentle = (after - before).abs() <= travel + CONTACT_EPSILON;
                let landing_on_rise = self.velocity[1] <= 0.0
                    && after > self.position[1]
                    && after - self.position[1] <= travel + CONTACT_EPSILON;
                if gentle && (on_ground || landing_on_rise) {
                    // Sweep the vertical ground adjustment too: an overhang or
                    // platform may occupy the interval between the two heights.
                    let old_height = self.position[1];
                    self.move_axis(1, after - old_height, obstacles, scene);
                    if self.position[1] < after {
                        // Insufficient headroom: discard this horizontal move
                        // instead of pushing the box through the ceiling.
                        self.position = previous_position;
                        self.velocity[0] = 0.0;
                        self.velocity[2] = 0.0;
                    }
                } else if after > self.position[1] + vertical_step.delta.max(0.0) {
                    // Airborne feet cannot enter a hillside sideways, and a
                    // sharp rise cannot teleport the player onto a cliff.
                    self.position = previous_position;
                    self.velocity[0] = 0.0;
                    self.velocity[2] = 0.0;
                }
            }
        }
        // A terrain adjustment may already have hit a floor or ceiling.
        if self.velocity[1] != 0.0 {
            if vertical_step.peak > vertical_step.delta.max(0.0) {
                // A source velocity change can put the apex *inside* a 60 Hz
                // tick. Sweep to that peak, then down to the endpoint, so a
                // ceiling between those two heights cannot be missed.
                self.move_axis(1, vertical_step.peak, obstacles, scene);
                if self.velocity[1] != 0.0 {
                    self.move_axis(
                        1,
                        vertical_step.delta - vertical_step.peak,
                        obstacles,
                        scene,
                    );
                }
            } else {
                self.move_axis(1, vertical_step.delta, obstacles, scene);
            }
        }
        self.clamp_for_surface(terrain);
        if let Some(grid) = terrain {
            if let Some(height) = self.terrain_support(grid)
                && self.position[1] <= height
                && self.velocity[1] <= 0.0
            {
                self.position[1] = height;
                self.velocity[1] = 0.0;
                self.grounded = true;
            }
        } else if self.position[1] == 0.0 && self.velocity[1] <= 0.0 {
            self.velocity[1] = 0.0;
            self.grounded = true;
        }
        if self.velocity[1] <= 0.0 && self.supported(obstacles, terrain, scene) {
            self.grounded = true;
        }
        // Follow a descending stair only from an already grounded state. This
        // never snaps a jump or a large drop, and the complete down sweep still
        // sees any intervening platform rather than assigning a sampled height.
        if can_jump
            && !jumping
            && !self.grounded
            && self.velocity[1] <= 0.0
            && let Some(candidate) =
                self.support_below(GROUND_SNAP_LENGTH, obstacles, terrain, scene)
            && previous_position[1] - candidate.position[1] <= GROUND_SNAP_LENGTH + CONTACT_EPSILON
        {
            *self = candidate;
        }
        if self.grounded {
            self.source_jump_remaining = None;
            self.ladder_exit = None;
        }
    }

    /// Try a grounded up-horizontal-down route, committing only if it improves
    /// movement and ends on a real walkable surface no more than 0.4m higher.
    /// Every leg uses the same collision geometry as ordinary player movement.
    fn ground_step_candidate(
        &self,
        desired: [f32; 2],
        ordinary_position: [f32; 3],
        obstacles: &[Aabb],
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) -> Option<Self> {
        let distance = desired[0].hypot(desired[1]);
        if distance <= CONTACT_EPSILON {
            return None;
        }
        let progress = |position: [f32; 3]| {
            ((position[0] - self.position[0]) * desired[0]
                + (position[2] - self.position[2]) * desired[1])
                / distance
        };
        if progress(ordinary_position) >= distance - CONTACT_EPSILON {
            return None;
        }
        let mut candidate = self.clone();
        candidate.grounded = false;
        candidate.move_axis(1, STEP_OFFSET + CONTACT_EPSILON, obstacles, scene);
        let lift = candidate.position[1] - self.position[1];
        if lift <= CONTACT_EPSILON {
            return None;
        }
        candidate.move_axis(0, desired[0], obstacles, scene);
        candidate.move_axis(2, desired[1], obstacles, scene);
        if progress(candidate.position) <= progress(ordinary_position) + CONTACT_EPSILON {
            return None;
        }
        let mut candidate =
            candidate.support_below(lift + CONTACT_EPSILON, obstacles, terrain, scene)?;
        let rise = candidate.position[1] - self.position[1];
        if rise <= CONTACT_EPSILON
            || rise > STEP_OFFSET + CONTACT_EPSILON
            || !candidate.clear_of_solids(obstacles, terrain, scene)
        {
            return None;
        }
        candidate.velocity[1] = 0.0;
        candidate.source_jump_remaining = None;
        Some(candidate)
    }

    fn support_below(
        &self,
        distance: f32,
        obstacles: &[Aabb],
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) -> Option<Self> {
        let mut candidate = self.clone();
        candidate.grounded = false;
        let normal = candidate.move_axis(1, -distance, obstacles, scene);
        let floor = terrain.map_or(Some(0.0), |grid| candidate.terrain_support(grid));
        let mut walkable = normal.is_some_and(|normal| normal[1] >= WALKABLE_NORMAL_Y);
        if let Some(height) = floor
            && height <= self.position[1]
            && height >= candidate.position[1]
        {
            candidate.position[1] = height;
            walkable = true;
        }
        if !walkable || !candidate.clear_of_solids(obstacles, terrain, scene) {
            return None;
        }
        candidate.velocity[1] = 0.0;
        candidate.grounded = true;
        candidate.source_jump_remaining = None;
        Some(candidate)
    }

    fn clear_of_solids(
        &self,
        obstacles: &[Aabb],
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) -> bool {
        let center = [
            f64::from(self.position[0]),
            f64::from(self.position[1]) + f64::from(PLAYER_HEIGHT) * 0.5,
            f64::from(self.position[2]),
        ];
        let half = [
            f64::from(PLAYER_HALF_WIDTH),
            f64::from(PLAYER_HEIGHT) * 0.5,
            f64::from(PLAYER_HALF_WIDTH),
        ];
        if obstacles.iter().any(|obstacle| {
            (0..3).all(|axis| {
                center[axis] + half[axis] > f64::from(obstacle.min[axis])
                    && center[axis] - half[axis] < f64::from(obstacle.max[axis])
            })
        }) || scene.is_some_and(|mesh| mesh.first_overlap_box(center, half).is_some())
        {
            return false;
        }
        terrain.is_none_or(|grid| {
            self.terrain_support(grid)
                .is_some_and(|height| self.position[1] >= height)
        })
    }

    /// Split a 60 Hz displacement at each SDK 0.08s jump boundary. The first
    /// interval has no gravity deduction, matching PlayerMovement.simulate's
    /// grounded-jump branch; later velocities are held for the source interval.
    /// No additional impulse, wall boost or change to JUMP_SPEED is introduced.
    fn advance_source_jump(&mut self, mut elapsed: f64) -> VerticalStep {
        let mut remaining = self.source_jump_remaining.unwrap_or(SDK_MOVEMENT_INTERVAL);
        let mut displacement = 0.0;
        let mut peak = 0.0_f64;
        while elapsed > 0.0 {
            let interval = remaining.min(elapsed);
            displacement += f64::from(self.velocity[1]) * interval;
            peak = peak.max(displacement);
            remaining -= interval;
            elapsed -= interval;
            if remaining <= 1e-12 {
                self.velocity[1] = (self.velocity[1] - GRAVITY * SDK_MOVEMENT_INTERVAL as f32)
                    .max(-TERMINAL_SPEED);
                remaining = SDK_MOVEMENT_INTERVAL;
            }
        }
        self.source_jump_remaining = Some(remaining);
        VerticalStep {
            delta: displacement as f32,
            peak: peak as f32,
        }
    }

    /// Sweeps a single axis, keeping contact planes outside the solid in f64.
    fn move_axis(
        &mut self,
        axis: usize,
        delta: f32,
        obstacles: &[Aabb],
        scene: Option<&StaticTriangleScene>,
    ) -> Option<[f64; 3]> {
        let mut target = self.position[axis] + delta;
        let mut collided = false;
        let mut normal = [0.0; 3];
        let min_offset = [
            -f64::from(PLAYER_HALF_WIDTH),
            0.0,
            -f64::from(PLAYER_HALF_WIDTH),
        ];
        let max_offset = [
            f64::from(PLAYER_HALF_WIDTH),
            f64::from(PLAYER_HEIGHT),
            f64::from(PLAYER_HALF_WIDTH),
        ];
        let body_min: [f64; 3] =
            std::array::from_fn(|i| f64::from(self.position[i]) + min_offset[i]);
        let body_max: [f64; 3] =
            std::array::from_fn(|i| f64::from(self.position[i]) + max_offset[i]);
        for obstacle in obstacles {
            let overlaps_other_axes = (0..3).filter(|other| *other != axis).all(|other| {
                body_max[other] > f64::from(obstacle.min[other])
                    && body_min[other] < f64::from(obstacle.max[other])
            });
            if !overlaps_other_axes {
                continue;
            }
            // Repairs only tiny existing contact roundoff, not general overlap.
            if delta > 0.0
                && body_max[axis] <= f64::from(obstacle.min[axis]) + f64::from(CONTACT_EPSILON)
            {
                let contact = outward_below(f64::from(obstacle.min[axis]) - max_offset[axis]);
                if target >= contact {
                    target = contact;
                    collided = true;
                    normal[axis] = -1.0;
                }
            } else if delta < 0.0
                && body_min[axis] >= f64::from(obstacle.max[axis]) - f64::from(CONTACT_EPSILON)
            {
                let contact = outward_above(f64::from(obstacle.max[axis]) - min_offset[axis]);
                if target <= contact {
                    target = contact;
                    collided = true;
                    normal[axis] = 1.0;
                }
            }
        }
        if let Some(scene) = scene {
            let center = [
                f64::from(self.position[0]),
                f64::from(self.position[1]) + f64::from(PLAYER_HEIGHT) * 0.5,
                f64::from(self.position[2]),
            ];
            let half = [
                f64::from(PLAYER_HALF_WIDTH),
                f64::from(PLAYER_HEIGHT) * 0.5,
                f64::from(PLAYER_HALF_WIDTH),
            ];
            // Existing AABBs may already have shortened this movement.
            let remaining = f64::from(target) - f64::from(self.position[axis]);
            let mut displacement = [0.0; 3];
            displacement[axis] = remaining;
            if let Some(hit) = scene.sweep_box(center, half, displacement) {
                // Leave a 10 micrometre gap, rounded away from the contact. This
                // absorbs SAT arithmetic error while retaining stable support.
                let travel = (remaining.abs() * hit.fraction - 0.00001).max(0.0);
                let contact = f64::from(self.position[axis]) + remaining.signum() * travel;
                target = if remaining > 0.0 {
                    outward_below(contact)
                } else {
                    outward_above(contact)
                };
                collided = true;
                normal = hit.normal;
            }
        }
        self.position[axis] = target;
        if collided {
            if axis == 1 {
                self.source_jump_remaining = None;
            }
            if axis == 1 && delta < 0.0 {
                self.grounded = true;
            }
            self.velocity[axis] = 0.0;
        }
        collided.then_some(normal)
    }

    fn terrain_support(&self, terrain: &HeightField) -> Option<f32> {
        let (min, max) = terrain.bounds();
        terrain.max_height_in_rect(
            [
                outward_below(f64::from(self.position[0]) - f64::from(PLAYER_HALF_WIDTH))
                    .max(min[0]),
                outward_below(f64::from(self.position[2]) - f64::from(PLAYER_HALF_WIDTH))
                    .max(min[1]),
            ],
            [
                outward_above(f64::from(self.position[0]) + f64::from(PLAYER_HALF_WIDTH))
                    .min(max[0]),
                outward_above(f64::from(self.position[2]) + f64::from(PLAYER_HALF_WIDTH))
                    .min(max[1]),
            ],
        )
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

    fn supported(
        &self,
        obstacles: &[Aabb],
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) -> bool {
        let on_ground = terrain.map_or(self.position[1] <= CONTACT_EPSILON, |grid| {
            self.terrain_support(grid)
                .is_some_and(|height| (self.position[1] - height).abs() <= CONTACT_EPSILON)
        });
        if on_ground {
            return true;
        }
        if let Some(scene) = scene {
            let center = [
                f64::from(self.position[0]),
                f64::from(self.position[1]) + f64::from(PLAYER_HEIGHT) * 0.5,
                f64::from(self.position[2]),
            ];
            let half = [
                f64::from(PLAYER_HALF_WIDTH),
                f64::from(PLAYER_HEIGHT) * 0.5,
                f64::from(PLAYER_HALF_WIDTH),
            ];
            if scene.sweep_box(center, half, [0.0, -0.001, 0.0]).is_some() {
                return true;
            }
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
        self.clamp_for_surface(None);
    }

    fn clamp_for_surface(&mut self, terrain: Option<&HeightField>) {
        let mut minimum = [
            -POSITION_LIMITS[0] + PLAYER_HALF_WIDTH,
            if terrain.is_some() {
                -POSITION_LIMITS[1]
            } else {
                0.0
            },
            -POSITION_LIMITS[2] + PLAYER_HALF_WIDTH,
        ];
        let mut maximum = [
            POSITION_LIMITS[0] - PLAYER_HALF_WIDTH,
            POSITION_LIMITS[1] - PLAYER_HEIGHT,
            POSITION_LIMITS[2] - PLAYER_HALF_WIDTH,
        ];
        if let Some(grid) = terrain {
            let (min, max) = grid.bounds();
            for (horizontal, axis) in [0, 2].into_iter().enumerate() {
                minimum[axis] = minimum[axis].max(outward_above(
                    f64::from(min[horizontal]) + f64::from(PLAYER_HALF_WIDTH),
                ));
                maximum[axis] = maximum[axis].min(outward_below(
                    f64::from(max[horizontal]) - f64::from(PLAYER_HALF_WIDTH),
                ));
            }
        }
        for axis in 0..3 {
            if !self.position[axis].is_finite() {
                self.position[axis] = 0.0;
            }
            if self.position[axis] < minimum[axis] {
                self.position[axis] = minimum[axis];
                self.velocity[axis] = self.velocity[axis].max(0.0);
                if axis == 1 {
                    self.source_jump_remaining = None;
                }
            } else if self.position[axis] > maximum[axis] {
                self.position[axis] = maximum[axis];
                self.velocity[axis] = self.velocity[axis].min(0.0);
                if axis == 1 {
                    self.source_jump_remaining = None;
                }
            }
        }
    }
}

fn normalize_facing(direction: [f32; 2]) -> Option<[f32; 2]> {
    if direction.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let scale = direction[0].abs().max(direction[1].abs());
    if scale == 0.0 {
        return None;
    }
    let scaled = [direction[0] / scale, direction[1] / scale];
    let length = scaled[0].hypot(scaled[1]);
    Some([scaled[0] / length, scaled[1] / length])
}

/// Earliest solid contact for a full-vector attachment path or a narrow ray
/// probe. Initial intersections are separately rejected by destination checks.
fn solid_sweep_fraction(
    center: [f64; 3],
    half: [f64; 3],
    displacement: [f64; 3],
    obstacles: &[Aabb],
    scene: Option<&StaticTriangleScene>,
) -> Option<f64> {
    let mut nearest = scene
        .and_then(|scene| scene.sweep_box(center, half, displacement))
        .map(|hit| hit.fraction);
    for obstacle in obstacles {
        let mut entry = f64::NEG_INFINITY;
        let mut exit = f64::INFINITY;
        let mut separated = false;
        for axis in 0..3 {
            let low = f64::from(obstacle.min[axis]) - half[axis];
            let high = f64::from(obstacle.max[axis]) + half[axis];
            if displacement[axis] == 0.0 {
                if center[axis] <= low || center[axis] >= high {
                    separated = true;
                    break;
                }
            } else {
                let mut near = (low - center[axis]) / displacement[axis];
                let mut far = (high - center[axis]) / displacement[axis];
                if near > far {
                    std::mem::swap(&mut near, &mut far);
                }
                entry = entry.max(near);
                exit = exit.min(far);
                if entry > exit {
                    separated = true;
                    break;
                }
            }
        }
        if !separated && (0.0..=1.0).contains(&entry) && exit > 0.0 {
            nearest = Some(nearest.map_or(entry, |old| old.min(entry)));
        }
    }
    nearest
}

/// A cast rounds to nearest; a contact needs the representable point outside
/// the solid. One adjacent f32 value is sufficient after an f64 plane solve.
fn outward_below(value: f64) -> f32 {
    let rounded = value as f32;
    if f64::from(rounded) > value {
        rounded.next_down()
    } else {
        rounded
    }
}

fn outward_above(value: f64) -> f32 {
    let rounded = value as f32;
    if f64::from(rounded) < value {
        rounded.next_up()
    } else {
        rounded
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
        assert!(player.position[0] > 3.0 && player.position[0] < 3.7);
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
    fn mesh_slanted_wall_stops_box_at_actual_diagonal_from_both_sides() {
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
                    f64::from(player.position[0]) * f64::from(sign)
                        + 2.0 * f64::from(PLAYER_HALF_WIDTH)
                        <= 0.0
                );
                assert!(player.grounded);
            }
            assert!((player.position[0].abs() - 0.8).abs() < 0.001);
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
                f64::from(player.position[1]) + f64::from(PLAYER_HEIGHT)
                    <= f64::from(ceiling.min[1])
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
                                        wish[(2 - axis) / 2] =
                                            if tick % 2 == 0 { 1.0 } else { -1.0 };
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
                                    let center = [
                                        f64::from(player.position[0]),
                                        f64::from(player.position[1]) + 1.0,
                                        f64::from(player.position[2]),
                                    ];
                                    assert!(
                                        scene
                                            .first_overlap_box(
                                                center,
                                                [
                                                    f64::from(PLAYER_HALF_WIDTH),
                                                    1.0,
                                                    f64::from(PLAYER_HALF_WIDTH)
                                                ]
                                            )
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
    fn source_jump_does_not_add_wall_boost_or_clear_a_taller_barrier() {
        let terrain = sloped_terrain([0.0; 2], 0.0);
        let barrier = Aabb {
            min: [0.0, 0.0, -2.0],
            max: [1.0, 1.2, 2.0],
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
                            assert!(
                                player.position[1] - old_height <= STEP_OFFSET + CONTACT_EPSILON
                            );
                            assert!(player.clear_of_solids(
                                &obstacles,
                                Some(&terrain),
                                Some(&scene)
                            ));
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
                assert!(f64::from(player.position[0]) + f64::from(PLAYER_HALF_WIDTH) <= 0.0);
                assert_eq!(player.position[1], 0.0);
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
        assert!(airborne.position[0] <= -PLAYER_HALF_WIDTH);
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
                    assert!(player.position[2] >= 0.4);
                }
                if case == 1 {
                    assert!(player.position[1] + PLAYER_HEIGHT <= 4.65);
                    assert!(player.position[2] >= 0.4);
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
        for _ in 0..10 {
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
            assert!(airborne.position[2] >= 0.4);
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
                            position[tangent] =
                                (obstacle.min[tangent] + obstacle.max[tangent]) * 0.5;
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
}
