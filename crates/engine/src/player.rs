//! Standing, crouched and prone player with fixed-step, swept capsule movement.
//!
//! Baselines from U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203:
//! Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs:
//! HEIGHT_STAND=2, SPEED_STAND=4.5, SPEED_SPRINT=7, JUMP=7;
//! gravity is Physics.gravity.y * deltaTime * 3, terminal speed -100.
//! PlayerLook.cs HEIGHT_LOOK_STAND=1.75; PlayerStance.cs RADIUS=0.4.
//! See repository LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! The upright capsule has the source radius and stance heights. Bounded steps
//! and vertical ladder interaction do not claim complete Unity CCT parity;
//! terrain support uses its rendered triangles and rounded sole. Terrain motion
//! still uses bounded height adjustments rather than full terrain CCD. Skills,
//! stamina, swimming, vehicles,
//! network prediction and material-specific friction remain separate work.

#[cfg(test)]
use crate::Aabb;
use crate::{
    FIXED_DT, POSITION_LIMITS,
    collision::{Capsule, CollisionError, StaticTriangleScene, overlaps_capsule_aabb},
    ladder::{self, LadderInput, LadderVolume},
    stance::{PlayerStance, RISE_COOLDOWN_SECONDS, STANCE_RADIUS},
    terrain::HeightField,
};

mod motion;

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

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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

/// Supported local motion modes. Swimming/vehicles require separate source rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MotionMode {
    Ground,
    Climb,
    Other,
}

/// Read-only controller result and movement intent for a single fixed tick.
/// Grounded here means physical support, independent of sound surface queries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionState {
    pub position: [f32; 3],
    pub mode: MotionMode,
    pub stance: PlayerStance,
    pub requested_moving: bool,
    pub sprinting: bool,
    pub grounded: bool,
}

impl MotionState {
    pub fn blocks_lean(self) -> bool {
        self.mode == MotionMode::Climb || (self.sprinting && self.requested_moving)
    }
}

impl Player {
    /// Sample after resolving stance and movement, using the same tick's command.
    pub fn motion_state(&self, input: PlayerInput) -> MotionState {
        let climbing = self.is_climbing();
        MotionState {
            position: self.position,
            mode: if climbing {
                MotionMode::Climb
            } else {
                MotionMode::Ground
            },
            stance: self.stance(),
            requested_moving: input.wish_direction.iter().any(|v| v.abs() > 0.1),
            sprinting: input.sprint && !climbing && self.stance() == PlayerStance::Stand,
            grounded: self.grounded,
        }
    }
}

/// A stance request is separate from movement input and the actual stance.
/// Clients can retain a desired stance after a cooldown or headroom rejection.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum StanceChange {
    Unchanged,
    Applied,
    BlockedByCooldown,
    BlockedByGeometry,
    BlockedWhileClimbing,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Player {
    /// Center of the player's feet. `step` uses the prototype Y=0 floor;
    /// `step_on_terrain` uses the supplied bounded heightfield instead.
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub grounded: bool,
    /// Per-tick native landing diagnostic, separate from gameplay physics.
    last_landing_impact: Option<f32>,
    /// Per-tick ordinary movement velocity before collision response.
    last_move_vertical_velocity: Option<f32>,
    /// Time remaining at the current SDK jump velocity. Vertical motion is
    /// integrated over this piecewise source curve while collision stays 60 Hz.
    /// Walking off a ledge still uses the prototype's ordinary fixed-tick fall.
    source_jump_remaining: Option<f64>,
    jump_takeoff_y: Option<f32>,
    climbing_ladder: Option<usize>,
    climb_normal: [f32; 3],
    ladder_exit: Option<LadderExit>,
    pending_ladder_boost: [f32; 2],
    /// Part of the last air movement blocked by a surface. Only sustained
    /// input into that surface can request it again. It is not momentum.
    blocked_drive: [f32; 2],
    stance: PlayerStance,
    /// Remaining nominal 60 Hz ticks for the strict SDK .5s rising gate. At
    /// zero the gate is still closed, becoming eligible on the following tick.
    /// Shrinking does not change it; failed clearance consumes an attempt.
    stance_rise_cooldown: Option<u32>,
    pending_stance: Option<PlayerStance>,
    last_stance_change: StanceChange,
}

impl Player {
    pub(crate) fn valid_position(position: [f32; 3]) -> bool {
        position
            .into_iter()
            .zip(POSITION_LIMITS)
            .all(|(value, limit)| value.is_finite() && value.abs() <= limit)
    }
    pub(crate) fn valid_speed(component: f32) -> bool {
        component.is_finite() && component.abs() <= TERMINAL_SPEED
    }

    /// A ladder drives only a standing player along the vertical axis.
    /// Contact with a ceiling or the ground can zero the attempted drive.
    pub(crate) fn valid_climb(stance: PlayerStance, [x, y, z]: [f32; 3]) -> bool {
        stance.can_enter_ladder() && x == 0. && z == 0. && y.abs() <= ladder::CLIMB_SPEED
    }

    /// Shared by live observations and map-bound restorations. The
    /// historical unbound v3 reader has its own weaker phase contract.
    pub(crate) fn valid_climb_motion(&self) -> bool {
        !self.is_climbing()
            || (self.blocked_drive == [0.; 2] && Self::valid_climb(self.stance, self.velocity))
    }

    /// Reject impossible serialized controller phases before any integration.
    /// The two jump fields are set and cleared together by the movement code.
    pub fn valid_for_restore(&self, ladder_count: usize) -> bool {
        let bounded = Self::valid_position;
        let phase = match (self.source_jump_remaining, self.jump_takeoff_y) {
            (None, None) => true,
            (Some(dt), Some(y)) => {
                dt > 1e-12
                    && dt <= SDK_MOVEMENT_INTERVAL
                    && y.is_finite()
                    && y.abs() <= POSITION_LIMITS[1]
                    && !self.grounded
                    && !self.is_climbing()
            }
            _ => false,
        };
        phase
            && self.climbing_ladder.is_none_or(|i| i < ladder_count)
            && self.valid_ladder_phase(ladder_count)
            && bounded(self.position)
            && self
                .stance_rise_cooldown
                .is_none_or(|t| t <= Self::rise_cooldown_ticks())
            && self
                .velocity
                .iter()
                .chain(&self.blocked_drive)
                .copied()
                .all(Self::valid_speed)
            && self
                .climb_normal
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 1.001)
            && self.ladder_exit.as_ref().is_none_or(|e| {
                bounded(e.origin) && e.forward.iter().all(|v| v.is_finite() && v.abs() <= 1.001)
            })
    }
    /// PlayerMovement.cs 1116–1125. Only a climbing tick can leave the
    /// small forward impulse for the very next ordinary movement step.
    fn valid_ladder_phase(&self, ladder_count: usize) -> bool {
        let [x, z] = self.pending_ladder_boost;
        let idle = [x, z] == [0.; 2];
        if !self.is_climbing() {
            return idle && (ladder_count != 0 || self.ladder_exit.is_none());
        }
        !self.grounded
            && self.ladder_exit.is_none()
            && (idle || (x.hypot(z) - ladder::EXIT_FORWARD_BOOST).abs() <= 2. * f32::EPSILON)
    }

    fn rise_cooldown_ticks() -> u32 {
        (f64::from(RISE_COOLDOWN_SECONDS) / f64::from(FIXED_DT)).round() as u32
    }
    /// Spawns within prototype bounds. Spawn outside solid obstacles: initial
    /// penetrations are not resolved by this swept collision controller.
    pub fn spawn(position: [f32; 3]) -> Self {
        let mut player = Self {
            position,
            velocity: [0.0; 3],
            grounded: false,
            last_landing_impact: None,
            last_move_vertical_velocity: None,
            source_jump_remaining: None,
            jump_takeoff_y: None,
            climbing_ladder: None,
            climb_normal: [0.0; 3],
            ladder_exit: None,
            pending_ladder_boost: [0.0; 2],
            blocked_drive: [0.; 2],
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
            last_landing_impact: None,
            last_move_vertical_velocity: None,
            source_jump_remaining: None,
            jump_takeoff_y: None,
            climbing_ladder: None,
            climb_normal: [0.0; 3],
            ladder_exit: None,
            pending_ladder_boost: [0.0; 2],
            blocked_drive: [0.; 2],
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

    /// Native planned vertical velocity for this tick's new descending ground
    /// contact. Captured after gravity/source-jump integration, before collision
    /// can zero velocity; None on later grounded ticks or ladder attachment.
    /// This is not the exact Unity CCT velocity parameter, impact energy, surface
    /// identity, or confirmation that a source landing sound should be played.
    pub fn landing_impact(&self) -> Option<f32> {
        self.last_landing_impact
    }

    /// Native ordinary-tick vertical velocity after gravity/source-jump
    /// integration, before contacts or step/snap candidates can alter it.
    /// Available for ascent, descent and grounded movement; None before the
    /// first tick or on the active ladder path. This does not imply a landing.
    /// The native 60 Hz integrator is not exact Unity CheckedMove velocity.
    pub fn move_vertical_velocity(&self) -> Option<f32> {
        self.last_move_vertical_velocity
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

    /// Actual player shape, in world metres. The foot stays fixed on a stance
    /// change; prone height equals the diameter and therefore forms a sphere.
    pub fn collision_capsule(&self) -> Result<Capsule, CollisionError> {
        Capsule::new(
            self.position.map(f64::from),
            f64::from(self.height()),
            f64::from(self.half_width()),
        )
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
        obstacles: &(impl crate::BoxSource + ?Sized),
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
    /// destination capsule (intermediate growth volumes are nested within it).
    /// Source CLIMB discards crouch/prone requests, so it remains standing.
    /// This immediate method is useful for setup and geometry tests. A running
    /// client should use `request_stance` to preserve ladder-before-stance order.
    pub fn try_set_stance(
        &mut self,
        target: PlayerStance,
        obstacles: &(impl crate::BoxSource + ?Sized),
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
        self.stance_rise_cooldown = Some(Self::rise_cooldown_ticks());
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
    /// are not obstacles. Static AABBs retain their exact solid box geometry.
    pub fn step(&mut self, input: PlayerInput, obstacles: &(impl crate::BoxSource + ?Sized)) {
        self.last_landing_impact = None;
        self.last_move_vertical_velocity = None;
        self.clear_ladder_state();
        self.step_on_surface(input, obstacles, None, None);
    }

    /// One tick on a bounded native terrain patch, with no infinite Y=0 floor.
    /// The rounded sole is supported by the actual local heightfield triangles.
    /// Gentle slopes (up to 45 degrees) are followed while grounded; steeper
    /// ascents block horizontal movement. The patch edge is a temporary closed
    /// boundary until adjacent-region streaming exists. Height adjustments are
    /// not a full terrain sweep or a claim of SDK step/slope physics parity.
    pub fn step_on_terrain(
        &mut self,
        input: PlayerInput,
        obstacles: &(impl crate::BoxSource + ?Sized),
        terrain: &HeightField,
    ) {
        self.last_landing_impact = None;
        self.last_move_vertical_velocity = None;
        self.clear_ladder_state();
        self.step_on_surface(input, obstacles, Some(terrain), None);
    }

    /// Adds exact two-sided static mesh contact to the terrain controller.
    /// Collision uses the current capsule with a bounded 0.4m ground step. The
    /// caller must choose a spawn outside meshes.
    pub fn step_on_scene(
        &mut self,
        input: PlayerInput,
        obstacles: &(impl crate::BoxSource + ?Sized),
        terrain: &HeightField,
        scene: &StaticTriangleScene,
    ) {
        self.last_landing_impact = None;
        self.last_move_vertical_velocity = None;
        self.clear_ladder_state();
        self.step_on_surface(input, obstacles, Some(terrain), Some(scene));
    }

    pub fn is_climbing(&self) -> bool {
        self.climbing_ladder.is_some()
    }

    pub fn climbing_ladder_index(&self) -> Option<usize> {
        self.climbing_ladder
    }

    /// SDK-style yaw-ray ladder interaction, with standing capsule clearance.
    /// Volumes are interaction targets, never solid obstacles. Space, strafe and
    /// sprint do not detach or accelerate a climb. Looking away or missing the
    /// trigger at its end returns to ordinary collision-checked movement.
    pub fn step_on_scene_with_ladders(
        &mut self,
        input: PlayerInput,
        ladder_input: LadderInput,
        obstacles: &(impl crate::BoxSource + ?Sized),
        terrain: &HeightField,
        scene: &StaticTriangleScene,
        ladders: &[LadderVolume],
    ) {
        // Active attachment can return before the ordinary surface path.
        self.last_landing_impact = None;
        self.last_move_vertical_velocity = None;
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
            if already_climbing
                || (attached.clear_of_solids(obstacles, Some(terrain), Some(scene))
                    && self
                        .solid_capsule_hit(displacement, obstacles, Some(scene))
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
                self.blocked_drive = [0.; 2];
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

    pub(crate) fn cancel_climb(&mut self) {
        if self.is_climbing() {
            self.velocity = [0.; 3];
        }
        self.clear_ladder_state();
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
        obstacles: &(impl crate::BoxSource + ?Sized),
        terrain: Option<&HeightField>,
        scene: Option<&StaticTriangleScene>,
    ) {
        self.last_landing_impact = None;
        self.last_move_vertical_velocity = None;
        let was_grounded = self.grounded;
        self.consume_stance_request(obstacles, terrain, scene);
        self.advance_stance_clock();
        self.clamp_for_surface(terrain);
        let direction = normalize_input(input.wish_direction);
        let speed = self.stance.speed(input.sprint);
        let grounded_support = self.grounded && self.supported(obstacles, terrain, scene);
        let desired = direction.map(|component| component * speed);
        // The launch tick still has support. Subsequent air ticks use the
        // velocity left by the last sweep, including its wall projection.
        let horizontal = if grounded_support {
            desired
        } else {
            air_velocity(
                [self.velocity[0], self.velocity[2]],
                desired,
                self.blocked_drive,
            )
        };
        self.velocity[0] = horizontal[0];
        self.velocity[2] = horizontal[1];
        self.velocity[1] = if self.velocity[1].is_finite() {
            self.velocity[1].clamp(-TERMINAL_SPEED, TERMINAL_SPEED)
        } else {
            0.0
        };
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
        // Keep this value before move_axis, move_downward, terrain support or
        // cloned step/snap candidates can replace the movement velocity.
        let planned_vertical_velocity = self.velocity[1];
        let previous_position = self.position;
        let previous_support = terrain.and_then(|grid| self.terrain_support(grid));
        // Keep the genuine support anchor before clearing grounded for this
        // tick. A rounded foot may still be a few micrometres below its top.
        let ground_support = (grounded_support && !jumping)
            .then(|| self.support_surface_height(obstacles, scene))
            .flatten();
        // Consume before copying a candidate so stepping up cannot replay
        // the departure offset on the following tick.
        let boost = std::mem::take(&mut self.pending_ladder_boost);
        let step_start = self.clone();
        let desired_horizontal = [
            (horizontal[0] + boost[0]) * FIXED_DT,
            (horizontal[1] + boost[1]) * FIXED_DT,
        ];
        self.grounded = false;

        // CCT's upward pass precedes its side pass. A rounded lower hemisphere
        // then slides continuously around a real edge while rising: no upward
        // step-offset detour or waiting for the jump apex is needed.
        if vertical_step.peak > 0.0 {
            let available = self.jump_takeoff_y.map_or(f32::INFINITY, |takeoff| {
                (takeoff + source_jump_apex() + STEP_OFFSET - self.position[1]).max(0.0)
            });
            self.move_axis(1, vertical_step.peak.min(available), obstacles, scene);
        }
        self.move_horizontal(desired_horizontal, obstacles, scene, ground_support);
        self.blocked_drive = [
            horizontal[0] - self.velocity[0],
            horizontal[1] - self.velocity[2],
        ];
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
                        // instead of pushing the capsule through the ceiling.
                        self.position = previous_position;
                        self.velocity[0] = 0.0;
                        self.velocity[2] = 0.0;
                    }
                } else if after > self.position[1] + CONTACT_EPSILON {
                    // Airborne feet cannot enter a hillside sideways, and a
                    // sharp rise cannot teleport the player onto a cliff.
                    // The source UP pass has already happened. Reject only
                    // the sideways entry, retaining that swept vertical move.
                    self.position[0] = previous_position[0];
                    self.position[2] = previous_position[2];
                    self.velocity[0] = 0.0;
                    self.velocity[2] = 0.0;
                }
            }
        }
        // Splitting the source apex also preserves a ceiling encounter between
        // the up-pass peak and the final 60 Hz pose. Downward movement follows
        // the complete side pass and its genuine radial contact projection.
        if self.velocity[1] != 0.0 && vertical_step.delta < vertical_step.peak {
            self.move_downward(vertical_step.delta - vertical_step.peak, obstacles, scene);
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
        // nearby ledge after rounded contact sliding has consumed its movement.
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
            self.blocked_drive = [0.; 2];
            self.velocity[1] = 0.0;
            self.clear_jump_phase();
            self.ladder_exit = None;
        }
        // Always overwrite candidate-cloned metadata, including the None case.
        self.last_landing_impact =
            (!was_grounded && self.grounded && planned_vertical_velocity < 0.0)
                .then_some(planned_vertical_velocity);
        self.last_move_vertical_velocity = Some(planned_vertical_velocity);
    }

    fn descending_jump_step(
        &self,
        remaining: [f32; 2],
        obstacles: &(impl crate::BoxSource + ?Sized),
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
        if candidate.support_surface_height(obstacles, scene)?
            > f64::from(maximum + CONTACT_EPSILON)
        {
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
        obstacles: &(impl crate::BoxSource + ?Sized),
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
        candidate.move_horizontal(desired, obstacles, scene, None);
        if progress(candidate.position) <= progress(ordinary_position) + CONTACT_EPSILON {
            return None;
        }
        let mut candidate =
            candidate.support_below(lift + CONTACT_EPSILON, obstacles, terrain, scene)?;
        let rise = candidate.position[1] - self.position[1];
        if rise <= CONTACT_EPSILON
            || rise > STEP_OFFSET + CONTACT_EPSILON
            || candidate
                .support_surface_height(obstacles, scene)
                .is_some_and(|height| {
                    height - f64::from(self.position[1]) > f64::from(STEP_OFFSET + CONTACT_EPSILON)
                })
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
        obstacles: &(impl crate::BoxSource + ?Sized),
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

    /// The ray hits exactly one of the two faces of the chosen ladder.
    /// No fixed offset from its anchor is required during a transition
    /// between adjacent ladders. A blocked climber may have zero vertical
    /// velocity even though the upward input already queued an impulse.
    pub(crate) fn valid_saved_pose(
        &self,
        world: crate::ground::DropWorld<'_>,
        ladders: &[LadderVolume],
    ) -> bool {
        if let Some(i) = self.climbing_ladder {
            let Some(ladder) = ladders.get(i) else {
                return false;
            };
            let face = ladder.axes()[1];
            let mut attached = self.clone();
            attached.position = ladder.attach_position(self.climb_normal, self.position[1]);
            attached.clamp_for_surface(world.terrain);
            let at_anchor = [0, 2]
                .into_iter()
                .all(|axis| self.position[axis] == attached.position[axis]);
            let has_boost = self.pending_ladder_boost != [0.; 2];
            let vertical = self.velocity[1];
            // Both the ray and the impulse use the same normalized facing.
            // Compare in raycast precision so a grazing valid hit stays
            // negative. An impulse across or away from the face is impossible.
            let [x, z] = self.pending_ladder_boost.map(f64::from);
            let [nx, _, nz] = self.climb_normal.map(f64::from);
            if (has_boost && x * nx + z * nz >= 0.)
                || (self.climb_normal != face && self.climb_normal != face.map(|v| -v))
                || (vertical != 0. && (vertical > ladder::BOOST_SPEED) != has_boost)
                || !ladder.reachable_on_last_step(
                    self.position,
                    self.climb_normal,
                    at_anchor,
                    ladder::CLIMB_SPEED * FIXED_DT,
                )
            {
                return false;
            }
        }
        self.valid_in_scene(world)
    }

    /// Only complete maps can prove contact at the saved position. A
    /// grounded tick never keeps a vertical velocity or a wall impulse.
    /// On a ladder only the vertical, speed-limited drive is applied.
    pub(crate) fn valid_in_scene(&self, world: crate::ground::DropWorld<'_>) -> bool {
        if self.grounded
            && (self.velocity[1] != 0.
                || self.blocked_drive != [0.; 2]
                || self.ladder_exit.is_some()
                || !self.supported(world.boxes, world.terrain, world.triangles))
        {
            return false;
        }
        if !self.valid_climb_motion() {
            return false;
        }
        self.clear_of_solids(world.boxes, world.terrain, world.triangles)
    }

    pub(crate) fn clear_of_solids(
        &self,
        obstacles: &(impl crate::BoxSource + ?Sized),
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
        let Ok(capsule) = self.collision_capsule() else {
            return false;
        };
        if capsule
            .sweep_candidates(obstacles, [0.; 3])
            .any(|(_, obstacle)| overlaps_capsule_aabb(&capsule, obstacle))
            || scene.is_some_and(|mesh| mesh.first_overlap_capsule(&capsule).is_some())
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

    fn terrain_support(&self, terrain: &HeightField) -> Option<f32> {
        terrain
            .capsule_support([self.position[0], self.position[2]], self.half_width())
            .map(|support| support.height)
    }

    #[cfg(test)]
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
        obstacles: &(impl crate::BoxSource + ?Sized),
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
        self.solid_capsule_hit([0.0, -0.001, 0.0], obstacles, scene)
            .is_some_and(|hit| hit.surface_normal[1] >= WALKABLE_NORMAL_Y)
    }

    fn clamp_to_world(&mut self) {
        self.clamp_for_surface(None);
    }

    fn clamp_for_surface(&mut self, terrain: Option<&HeightField>) {
        // The capsule is checked in f64. Round the centre inward like
        // the heightfield limits, including at the top of a prone body.
        let width = f64::from(self.half_width());
        let x = outward_below(f64::from(POSITION_LIMITS[0]) - width);
        let z = outward_below(f64::from(POSITION_LIMITS[2]) - width);
        let mut minimum = [
            -x,
            if terrain.is_some() {
                -POSITION_LIMITS[1]
            } else {
                0.0
            },
            -z,
        ];
        let mut maximum = [
            x,
            outward_below(f64::from(POSITION_LIMITS[1]) - f64::from(self.height())),
            z,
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
    obstacles: &(impl crate::BoxSource + ?Sized),
    scene: Option<&StaticTriangleScene>,
) -> Option<f64> {
    let mut nearest = scene
        .and_then(|scene| scene.sweep_box(center, half, displacement))
        .map(|hit| hit.fraction);
    for (_, obstacle) in obstacles.view().sweep(center, half, displacement) {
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

// PlayerMovement.cs:1283-1304, default PlayConfigData air-strafing multipliers.
// Keep momentum in world axes. Input adds acceleration; only speed above
// the requested magnitude decays, including coasting when input is released.
fn air_velocity(current: [f32; 2], desired: [f32; 2], blocked: [f32; 2]) -> [f32; 2] {
    const ACCELERATION_RATE: f32 = 8.0;
    const DECELERATION: f32 = 2.0;
    // A held control must continue driving into a rounded edge. Rebuilding
    // from zero on every contact starves the capsule slide solver. Restore
    // at most the component still requested, never coast through a wall.
    let [mut x, mut z] = current;
    let squared = blocked[0] * blocked[0] + blocked[1] * blocked[1];
    if squared > 0. {
        let pushing = (desired[0] * blocked[0] + desired[1] * blocked[1]) / squared;
        let fraction = pushing.clamp(0., 1.);
        x += blocked[0] * fraction;
        z += blocked[1] * fraction;
    }
    let speed = x.hypot(z);
    if !speed.is_finite() {
        return [0.; 2];
    }
    let limit = desired[0]
        .hypot(desired[1])
        .max(speed - DECELERATION * FIXED_DT);
    let next = [
        x + desired[0] * (ACCELERATION_RATE * FIXED_DT),
        z + desired[1] * (ACCELERATION_RATE * FIXED_DT),
    ];
    let length = next[0].hypot(next[1]);
    if length > limit {
        next.map(|component| component * (limit / length))
    } else {
        next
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

#[cfg(test)]
mod landing_impact_tests {
    use super::*;

    fn flat_terrain() -> HeightField {
        HeightField::new([-16.0; 2], 1.0, [33, 33], vec![0.0; 33 * 33]).unwrap()
    }

    #[test]
    fn ascending_ordinary_tick_reports_velocity_without_a_landing() {
        let mut player = Player::spawn([0.0, 5.0, 0.0]);
        assert_eq!(player.move_vertical_velocity(), None);
        assert_eq!(
            Player::spawn_on_terrain([0.0, 5.0, 0.0], &flat_terrain()).move_vertical_velocity(),
            None
        );
        player.velocity[1] = 4.0;
        player.step(PlayerInput::default(), &[]);
        let expected = 4.0 - GRAVITY * FIXED_DT;
        assert!(expected > 0.0 && !player.grounded);
        assert_eq!(player.move_vertical_velocity(), Some(expected));
        assert_eq!(player.landing_impact(), None);
    }

    #[test]
    fn airborne_descent_refreshes_move_velocity_before_any_ground_contact() {
        let mut player = Player::spawn([0.0, 5.0, 0.0]);
        player.velocity[1] = -3.0;
        for _ in 0..3 {
            let expected = player.velocity[1] - GRAVITY * FIXED_DT;
            player.last_move_vertical_velocity = Some(99.0);
            player.step(PlayerInput::default(), &[]);
            assert!(!player.grounded);
            assert!(expected < 0.0);
            assert_eq!(player.move_vertical_velocity(), Some(expected));
            assert_eq!(player.landing_impact(), None);
        }
    }

    #[test]
    fn floor_contact_retains_integrated_velocity_for_exactly_one_tick() {
        let mut player = Player::spawn([0.0, 0.05, 0.0]);
        assert_eq!(player.landing_impact(), None);
        player.velocity[1] = -3.0;
        let expected = -3.0 - GRAVITY * FIXED_DT;
        player.step(PlayerInput::default(), &[]);
        assert!(player.grounded);
        assert_eq!(player.position[1], 0.0);
        assert_eq!(player.velocity[1], 0.0);
        assert_eq!(player.landing_impact(), Some(expected));
        assert_eq!(player.move_vertical_velocity(), Some(expected));
        player.step(PlayerInput::default(), &[]);
        assert_eq!(player.landing_impact(), None);
        assert_eq!(player.move_vertical_velocity(), Some(-GRAVITY * FIXED_DT));
    }

    #[test]
    fn table_contact_reports_planned_descent_even_after_solver_zeroes_velocity() {
        let table = Aabb {
            min: [-2.0, 0.0, -2.0],
            max: [2.0, 1.0, 2.0],
        };
        let mut player = Player::spawn([0.0, 1.05, 0.0]);
        player.velocity[1] = -3.0;
        player.step(PlayerInput::default(), &[table]);
        assert!(player.grounded);
        assert!((player.position[1] - 1.0).abs() < 0.001);
        assert_eq!(player.velocity[1], 0.0);
        assert_eq!(player.landing_impact(), Some(-3.0 - GRAVITY * FIXED_DT));
        assert_eq!(
            player.move_vertical_velocity(),
            Some(-3.0 - GRAVITY * FIXED_DT)
        );
    }

    #[test]
    fn free_fall_reports_only_the_actual_contact_frame() {
        let mut player = Player::spawn([0.0, 2.0, 0.0]);
        let mut landings = 0;
        for _ in 0..120 {
            let was_grounded = player.grounded;
            let expected = (player.velocity[1] - GRAVITY * FIXED_DT).max(-TERMINAL_SPEED);
            player.step(PlayerInput::default(), &[]);
            assert_eq!(player.move_vertical_velocity(), Some(expected));
            if !was_grounded && player.grounded {
                landings += 1;
                assert_eq!(player.landing_impact(), Some(expected));
            } else {
                assert_eq!(player.landing_impact(), None);
            }
        }
        assert_eq!(landings, 1);
    }

    #[test]
    fn jump_and_ascending_ceiling_contact_do_not_become_false_landings() {
        let mut jumper = Player::spawn([0.0; 3]);
        jumper.step(
            PlayerInput {
                jump: true,
                ..Default::default()
            },
            &[],
        );
        assert!(!jumper.grounded);
        assert_eq!(jumper.landing_impact(), None);
        assert!(
            jumper
                .move_vertical_velocity()
                .is_some_and(|value| value > 0.0)
        );
        let mut landings = 0;
        for _ in 0..120 {
            jumper.step(PlayerInput::default(), &[]);
            if let Some(impact) = jumper.landing_impact() {
                assert!(jumper.grounded && impact < 0.0);
                landings += 1;
            }
        }
        assert_eq!(landings, 1);

        let roof = Aabb {
            min: [-2.0, 2.1, -2.0],
            max: [2.0, 2.4, 2.0],
        };
        let mut rising = Player::spawn([0.0, 0.05, 0.0]);
        rising.velocity[1] = 4.0;
        rising.step(PlayerInput::default(), &[roof]);
        assert!(!rising.grounded);
        assert_eq!(rising.velocity[1], 0.0, "fixture must hit the ceiling");
        assert_eq!(rising.landing_impact(), None);
        assert_eq!(
            rising.move_vertical_velocity(),
            Some(4.0 - GRAVITY * FIXED_DT)
        );
    }

    #[test]
    fn terrain_and_scene_public_ticks_replace_the_previous_diagnostic() {
        let terrain = flat_terrain();
        let scene = StaticTriangleScene::new(vec![]).unwrap();
        for with_scene in [false, true] {
            let mut player = Player::spawn_on_terrain([0.0, 0.05, 0.0], &terrain);
            player.velocity[1] = -3.0;
            for tick in 0..2 {
                player.last_move_vertical_velocity = Some(99.0);
                if with_scene {
                    player.step_on_scene(PlayerInput::default(), &[], &terrain, &scene);
                } else {
                    player.step_on_terrain(PlayerInput::default(), &[], &terrain);
                }
                assert!(player.grounded);
                if tick == 0 {
                    assert_eq!(player.landing_impact(), Some(-3.0 - GRAVITY * FIXED_DT));
                    assert_eq!(
                        player.move_vertical_velocity(),
                        Some(-3.0 - GRAVITY * FIXED_DT)
                    );
                } else {
                    assert_eq!(player.landing_impact(), None);
                    assert_eq!(player.move_vertical_velocity(), Some(-GRAVITY * FIXED_DT));
                }
            }
        }
    }

    #[test]
    fn grounded_stair_descent_and_cloned_snap_candidates_are_not_new_landings() {
        let terrain = flat_terrain();
        let scene = StaticTriangleScene::new(vec![]).unwrap();
        let steps: Vec<_> = (0..4)
            .map(|index| Aabb {
                min: [index as f32 * 0.7, 0.0, -2.0],
                max: [
                    if index == 3 {
                        10.0
                    } else {
                        (index + 1) as f32 * 0.7
                    },
                    (index + 1) as f32 * 0.2,
                    2.0,
                ],
            })
            .collect();
        let mut player = Player::spawn_on_terrain([3.5, 0.8, 0.0], &terrain);
        player.step_on_scene(PlayerInput::default(), &steps, &terrain, &scene);
        assert!(player.grounded);
        // Simulate an earlier frame's diagnostic before candidate cloning.
        player.last_landing_impact = Some(-99.0);
        for _ in 0..70 {
            player.last_move_vertical_velocity = Some(99.0);
            player.step_on_scene(
                PlayerInput {
                    wish_direction: [-1.0, 0.0],
                    ..Default::default()
                },
                &steps,
                &terrain,
                &scene,
            );
            assert!(player.grounded, "fixture must follow the descending stairs");
            assert_eq!(player.landing_impact(), None);
            assert_eq!(player.move_vertical_velocity(), Some(-GRAVITY * FIXED_DT));
        }
        assert_eq!(player.position[1], 0.0);
    }

    #[test]
    fn ladder_attachment_and_early_hold_return_clear_stale_landing_metadata() {
        let terrain = flat_terrain();
        let scene = StaticTriangleScene::new(vec![]).unwrap();
        let ladders = [LadderVolume::new(
            [0.0, 4.0, 0.0],
            [0.0, 4.0, 0.0],
            [0.6, 0.05, 4.0],
            [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
        )
        .unwrap()];
        let mut player = Player::spawn_on_terrain([0.0, 0.0, 0.6], &terrain);
        for forward in [1.0, 0.0] {
            player.last_landing_impact = Some(-99.0);
            player.last_move_vertical_velocity = Some(99.0);
            player.step_on_scene_with_ladders(
                PlayerInput::default(),
                LadderInput {
                    view_forward: [0.0, -1.0],
                    forward,
                },
                &[],
                &terrain,
                &scene,
                &ladders,
            );
            assert!(player.is_climbing());
            assert_eq!(player.landing_impact(), None);
            assert_eq!(player.move_vertical_velocity(), None);
        }
        player.last_landing_impact = Some(-99.0);
        player.last_move_vertical_velocity = Some(99.0);
        player.grounded = true;
        player.position = [4.0, 0.0, 4.0];
        player.velocity = [0.0; 3];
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
        assert_eq!(player.landing_impact(), None);
        assert_eq!(player.move_vertical_velocity(), Some(-GRAVITY * FIXED_DT));
    }
}
