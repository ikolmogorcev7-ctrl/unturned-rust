//! Standing, crouched and prone player with fixed-step, swept AABB movement.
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
//! SDK slope/capsule parity. Stamina, skills, swimming, vehicles,
//! network prediction and airborne acceleration/friction remain separate work.

use crate::{
    Aabb, FIXED_DT, POSITION_LIMITS,
    collision::StaticTriangleScene,
    ladder::{self, LadderInput, LadderVolume},
    stance::{PlayerStance, RISE_COOLDOWN_SECONDS, STANCE_RADIUS},
    terrain::HeightField,
};

/// Standing defaults retained for callers that do not yet select a stance.
pub const PLAYER_HEIGHT: f32 = PlayerStance::Stand.native_height();
pub const PLAYER_EYE_HEIGHT: f32 = PlayerStance::Stand.eye_height();
pub const PLAYER_HALF_WIDTH: f32 = STANCE_RADIUS;
pub const WALK_SPEED: f32 = PlayerStance::Stand.speed(false);
pub const SPRINT_SPEED: f32 = PlayerStance::Stand.speed(true);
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
    /// Per-tick jump request, including a held key. Only an eligible grounded
    /// standing player can consume it; low stances and climbing cannot jump.
    pub jump: bool,
}

/// A stance request is separate from movement input and the actual stance.
/// Clients can retain a desired stance after a cooldown or headroom rejection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StanceChange {
    Unchanged,
    Applied,
    BlockedByCooldown,
    BlockedByGeometry,
    BlockedWhileClimbing,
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
    jump_takeoff_y: Option<f32>,
    climbing_ladder: Option<usize>,
    climb_normal: [f32; 3],
    ladder_exit: Option<LadderExit>,
    pending_ladder_boost: [f32; 2],
    stance: PlayerStance,
    /// Remaining nominal 60 Hz ticks for the strict SDK .5s rising gate. At
    /// zero the gate is still closed, becoming eligible on the following tick.
    /// Shrinking does not change it; failed clearance consumes an attempt.
    stance_rise_cooldown: Option<u32>,
    pending_stance: Option<PlayerStance>,
    last_stance_change: StanceChange,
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
            jump_takeoff_y: None,
            climbing_ladder: None,
            climb_normal: [0.0; 3],
            ladder_exit: None,
            pending_ladder_boost: [0.0; 2],
            stance: PlayerStance::Stand,
            stance_rise_cooldown: None,
            pending_stance: None,
            last_stance_change: StanceChange::Unchanged,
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
            jump_takeoff_y: None,
            climbing_ladder: None,
            climb_normal: [0.0; 3],
            ladder_exit: None,
            pending_ladder_boost: [0.0; 2],
            stance: PlayerStance::Stand,
            stance_rise_cooldown: None,
            pending_stance: None,
            last_stance_change: StanceChange::Unchanged,
        };
        player.clamp_for_surface(Some(terrain));
        if let Some(height) = player.terrain_support(terrain) {
            player.position[1] = player.position[1].max(height);
            player.grounded = (player.position[1] - height).abs() <= CONTACT_EPSILON;
        }
        player
    }

    pub fn stance(&self) -> PlayerStance {
        self.stance
    }

    pub fn height(&self) -> f32 {
        self.stance.native_height()
    }

    pub fn half_width(&self) -> f32 {
        STANCE_RADIUS
    }

    pub fn eye_height(&self) -> f32 {
        self.stance.eye_height()
    }

    /// Queue the client's desired ground stance for the next movement tick.
    /// Ladder detection has priority in the SDK; queueing keeps a simultaneous
    /// crouch/prone request from suppressing an otherwise eligible attachment.
    pub fn request_stance(&mut self, target: PlayerStance) {
        self.pending_stance = Some(target);
    }

    pub fn last_stance_change(&self) -> StanceChange {
        self.last_stance_change
    }

    fn consume_stance_request(
        &mut self,
        obstacles: &[Aabb],
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) {
        self.last_stance_change = self
            .pending_stance
            .take()
            .map_or(StanceChange::Unchanged, |target| {
                self.try_set_stance(target, obstacles, terrain, scene)
            });
    }

    /// Resize at a fixed foot position. Increasing height checks the complete
    /// destination box (all intermediate growth volumes are nested within it).
    /// Source CLIMB discards crouch/prone requests, so it remains standing.
    /// This immediate method is useful for setup and geometry tests. A running
    /// client should use `request_stance` to preserve ladder-before-stance order.
    pub fn try_set_stance(
        &mut self,
        target: PlayerStance,
        obstacles: &[Aabb],
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) -> StanceChange {
        if target == self.stance {
            return StanceChange::Unchanged;
        }
        if self.is_climbing() {
            return StanceChange::BlockedWhileClimbing;
        }
        if !self.stance.requires_growth_clearance(target) {
            self.stance = target;
            return StanceChange::Applied;
        }
        if self.stance_rise_cooldown.is_some() {
            return StanceChange::BlockedByCooldown;
        }
        // The source updates lastStance before querying height clearance.
        self.stance_rise_cooldown =
            Some((f64::from(RISE_COOLDOWN_SECONDS) / f64::from(FIXED_DT)).round() as u32);
        let mut candidate = self.clone();
        candidate.stance = target;
        let (center, half) = candidate.collision_box();
        let within_world = (0..3).all(|axis| {
            center[axis] - half[axis] >= -f64::from(POSITION_LIMITS[axis])
                && center[axis] + half[axis] <= f64::from(POSITION_LIMITS[axis])
        });
        if !within_world || !candidate.clear_of_solids(obstacles, terrain, scene) {
            return StanceChange::BlockedByGeometry;
        }
        self.stance = target;
        StanceChange::Applied
    }

    fn advance_stance_clock(&mut self) {
        if let Some(ticks) = self.stance_rise_cooldown {
            self.stance_rise_cooldown = ticks.checked_sub(1);
        }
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
        let hit = self
            .stance
            .can_enter_ladder()
            .then(|| ladder::detect_ladder(ladders, self.position, ladder_input.view_forward))
            .flatten()
            .filter(|hit| {
                let origin = [
                    f64::from(self.position[0]),
                    f64::from(self.position[1]) + f64::from(ladder::ATTACH_RAY_HEIGHT),
                    f64::from(self.position[2]),
                ];
                let displacement =
                    std::array::from_fn(|axis| f64::from(hit.point[axis]) - origin[axis]);
                solid_sweep_fraction(origin, [0.00001; 3], displacement, obstacles, Some(scene))
                    .is_none()
            });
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
                self.consume_stance_request(obstacles, Some(terrain), Some(scene));
                self.climb_normal = hit.normal;
                self.ladder_exit = None;
                self.pending_ladder_boost =
                    ladder::exit_boost(ladder_input.forward, ladder_input.view_forward);
                self.clear_jump_phase();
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
                self.advance_stance_clock();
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
                f64::from(self.position[1]) + f64::from(self.height()) * 0.5,
                f64::from(self.position[2]),
            ],
            [
                f64::from(self.half_width()),
                f64::from(self.height()) * 0.5,
                f64::from(self.half_width()),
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
        self.consume_stance_request(obstacles, terrain, scene);
        self.advance_stance_clock();
        self.clamp_for_surface(terrain);
        let direction = normalize_input(input.wish_direction);
        let speed = self.stance.speed(input.sprint);
        let boost = std::mem::take(&mut self.pending_ladder_boost);
        self.velocity[0] = direction[0] * speed + boost[0];
        self.velocity[2] = direction[1] * speed + boost[1];
        self.velocity[1] = if self.velocity[1].is_finite() {
            self.velocity[1].clamp(-TERMINAL_SPEED, TERMINAL_SPEED)
        } else {
            0.0
        };
        let grounded_support = self.grounded && self.supported(obstacles, terrain, scene);
        let jumping = input.jump && grounded_support && self.stance.can_jump();
        if jumping {
            self.ladder_exit = None;
            self.velocity[1] = JUMP_SPEED;
            self.source_jump_remaining = Some(SDK_MOVEMENT_INTERVAL);
            self.jump_takeoff_y = Some(self.position[1]);
        } else if grounded_support {
            self.clear_jump_phase();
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
        if (grounded_support || self.ladder_exit.is_some())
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
                let on_ground = grounded_support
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
        // PhysX CCT disables its step offset for upward motion, rather than
        // requiring a grounded flag. A descending jump can therefore mount a
        // nearby ledge which the native box cannot clear with its flat bottom.
        // Limit this adaptation to one own-jump landing on a real support: no
        // free-flight impulse or repeated airborne correction is introduced.
        if vertical_step.delta <= 0.0 {
            let remaining = [
                desired_horizontal[0] - (self.position[0] - previous_position[0]),
                desired_horizontal[1] - (self.position[2] - previous_position[2]),
            ];
            if let Some(mut candidate) =
                self.descending_jump_step(remaining, obstacles, terrain, scene)
            {
                candidate.velocity[0] = (candidate.position[0] - previous_position[0]) / FIXED_DT;
                candidate.velocity[2] = (candidate.position[2] - previous_position[2]) / FIXED_DT;
                *self = candidate;
            }
        }
        // Follow a descending stair only from an already grounded state. This
        // never snaps a jump or a large drop, and the complete down sweep still
        // sees any intervening platform rather than assigning a sampled height.
        if grounded_support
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
            self.clear_jump_phase();
            self.ladder_exit = None;
        }
    }

    fn descending_jump_step(
        &self,
        remaining: [f32; 2],
        obstacles: &[Aabb],
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) -> Option<Self> {
        if self.grounded
            || self.velocity[1] > 0.0
            || self.source_jump_remaining.is_none()
            || !self.stance.can_jump()
            || self.is_climbing()
            || self.ladder_exit.is_some()
        {
            return None;
        }
        let takeoff = self.jump_takeoff_y?;
        let maximum = takeoff + source_jump_apex() + STEP_OFFSET;
        let candidate =
            self.ground_step_candidate(remaining, self.position, obstacles, terrain, scene)?;
        if candidate.position[1] > maximum + CONTACT_EPSILON {
            return None;
        }
        Some(candidate)
    }

    fn clear_jump_phase(&mut self) {
        self.source_jump_remaining = None;
        self.jump_takeoff_y = None;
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
        // A maximum-height detour can hit a low overhang even when the real
        // riser and the current stance fit underneath it. First query support
        // at the requested destination to choose a smaller lift. This probe
        // is never committed: the actual up/horizontal/down path below must
        // still be swept from the original collision-free position.
        let mut support_probe = self.clone();
        support_probe.position[0] += desired[0];
        support_probe.position[2] += desired[1];
        support_probe.position[1] += STEP_OFFSET + CONTACT_EPSILON;
        let required_lift = support_probe
            .support_below(
                STEP_OFFSET + 2.0 * CONTACT_EPSILON,
                obstacles,
                terrain,
                scene,
            )
            .map(|support| support.position[1] - self.position[1])
            .filter(|rise| *rise > CONTACT_EPSILON && *rise <= STEP_OFFSET + CONTACT_EPSILON)
            .map_or(STEP_OFFSET + CONTACT_EPSILON, |rise| rise + CONTACT_EPSILON);
        let mut candidate = self.clone();
        candidate.grounded = false;
        candidate.move_axis(1, required_lift, obstacles, scene);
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
        candidate.clear_jump_phase();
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
        candidate.clear_jump_phase();
        Some(candidate)
    }

    fn clear_of_solids(
        &self,
        obstacles: &[Aabb],
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) -> bool {
        let (center, half) = self.collision_box();
        if (0..3).any(|axis| {
            !center[axis].is_finite()
                || !half[axis].is_finite()
                || center[axis] - half[axis] < -f64::from(POSITION_LIMITS[axis])
                || center[axis] + half[axis] > f64::from(POSITION_LIMITS[axis])
        }) {
            return false;
        }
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
            -f64::from(self.half_width()),
            0.0,
            -f64::from(self.half_width()),
        ];
        let max_offset = [
            f64::from(self.half_width()),
            f64::from(self.height()),
            f64::from(self.half_width()),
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
            let (center, half) = self.collision_box();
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
                normal = hit.surface_normal;
            }
        }
        self.position[axis] = target;
        if collided {
            if axis == 1 {
                self.clear_jump_phase();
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
                outward_below(f64::from(self.position[0]) - f64::from(self.half_width()))
                    .max(min[0]),
                outward_below(f64::from(self.position[2]) - f64::from(self.half_width()))
                    .max(min[1]),
            ],
            [
                outward_above(f64::from(self.position[0]) + f64::from(self.half_width()))
                    .min(max[0]),
                outward_above(f64::from(self.position[2]) + f64::from(self.half_width()))
                    .min(max[1]),
            ],
        )
    }

    fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        (
            [
                self.position[0] - self.half_width(),
                self.position[1],
                self.position[2] - self.half_width(),
            ],
            [
                self.position[0] + self.half_width(),
                self.position[1] + self.height(),
                self.position[2] + self.half_width(),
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
            let (center, half) = self.collision_box();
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
            -POSITION_LIMITS[0] + self.half_width(),
            if terrain.is_some() {
                -POSITION_LIMITS[1]
            } else {
                0.0
            },
            -POSITION_LIMITS[2] + self.half_width(),
        ];
        let mut maximum = [
            POSITION_LIMITS[0] - self.half_width(),
            POSITION_LIMITS[1] - self.height(),
            POSITION_LIMITS[2] - self.half_width(),
        ];
        if let Some(grid) = terrain {
            let (min, max) = grid.bounds();
            for (horizontal, axis) in [0, 2].into_iter().enumerate() {
                minimum[axis] = minimum[axis].max(outward_above(
                    f64::from(min[horizontal]) + f64::from(self.half_width()),
                ));
                maximum[axis] = maximum[axis].min(outward_below(
                    f64::from(max[horizontal]) - f64::from(self.half_width()),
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
                    self.clear_jump_phase();
                }
            } else if self.position[axis] > maximum[axis] {
                self.position[axis] = maximum[axis];
                self.velocity[axis] = self.velocity[axis].min(0.0);
                if axis == 1 {
                    self.clear_jump_phase();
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

/// Highest source pose for the unmodified base jump, before collisions.
fn source_jump_apex() -> f32 {
    let mut velocity = JUMP_SPEED;
    let mut height = 0.0;
    while velocity > 0.0 {
        height += velocity * SDK_MOVEMENT_INTERVAL as f32;
        velocity -= GRAVITY * SDK_MOVEMENT_INTERVAL as f32;
    }
    height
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
mod tests;
