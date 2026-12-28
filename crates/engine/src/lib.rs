//! Native CPU foundation. Region math is derived from the U3 SDK; see LICENSE.txt.
//! The demo physics are new implementation work, not a claim of Unturned parity.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::fmt;

pub mod animation_clip;
pub mod animation_curve;
pub mod camera;
pub mod collision;
pub mod gestures;
pub mod ground;
pub mod inventory;
pub mod ladder;
pub mod life;
pub mod motion_audio;
pub mod player;
pub mod quests;
pub mod random;
pub mod regions;
pub mod rig;
pub mod simulation;
pub mod stance;
pub mod terrain;
pub mod workers;
pub use collision::{BoxSource, BoxView, Capsule, CollisionError, Obstacles};
pub use player::{
    PLAYER_EYE_HEIGHT, PLAYER_HALF_WIDTH, PLAYER_HEIGHT, Player, PlayerInput, StanceChange,
};
pub use stance::PlayerStance;
pub use workers::Workers;

pub const WORLD_SIZE: u8 = 64;
pub const REGION_SIZE: f32 = 128.0;
pub const FIXED_HZ: u32 = 60;
pub const FIXED_DT: f32 = 1.0 / FIXED_HZ as f32;
pub const BODY_HALF_SIZE: f32 = 0.5;
/// Prototype state limits. Positions use the SDK's maximum world bounds;
/// speed components are capped to keep all integration arithmetic finite.
pub const POSITION_LIMITS: [f32; 3] = [4095.9, 1023.9, 4095.9];
pub const MAX_SPEED_COMPONENT: f32 = 10_000.0;
const SAVE_VERSION: u32 = 1;

/// U3 region `y` is the horizontal world Z axis, not world height.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionCoordinate {
    pub x: u8,
    pub y: u8,
}

/// Mirrors Regions.tryGetCoordinate, including the SDK's f32 rounding at +4096.
/// Height does not affect a region. The negative edge is included; +4096 excluded.
/// Very close to +4096, f32 addition can round the returned component to 64,
/// exactly as in the SDK. Use `region_in_range` before indexing a 64x64 array.
pub fn try_region_coordinate(position: [f32; 3]) -> Option<RegionCoordinate> {
    let [x, _, z] = position;
    if (-4096.0..4096.0).contains(&x) && (-4096.0..4096.0).contains(&z) {
        Some(RegionCoordinate {
            x: ((x + 4096.0) / REGION_SIZE) as u8,
            y: ((z + 4096.0) / REGION_SIZE) as u8,
        })
    } else {
        None
    }
}

pub fn region_in_range([x, y]: [i32; 2]) -> bool {
    (0..i32::from(WORLD_SIZE)).contains(&x) && (0..i32::from(WORLD_SIZE)).contains(&y)
}

/// Mirrors the SDK's floor conversion outside the grid. Non-finite/overflowing
/// inputs are rejected rather than relying on an undefined float-to-int result.
pub fn unsafe_region_coordinate([x, _, z]: [f32; 3]) -> Option<[i32; 2]> {
    let coordinates = [
        ((x + 4096.0) / REGION_SIZE).floor(),
        ((z + 4096.0) / REGION_SIZE).floor(),
    ];
    if coordinates.iter().any(|v| {
        !v.is_finite() || f64::from(*v) < f64::from(i32::MIN) || f64::from(*v) > f64::from(i32::MAX)
    }) {
        return None;
    }
    Some([coordinates[0] as i32, coordinates[1] as i32])
}

/// The returned point is the lower corner, not the center, of the region.
pub fn region_origin(coordinates: [i32; 2]) -> Option<[f32; 3]> {
    region_in_range(coordinates).then(|| {
        [
            coordinates[0] as f32 * REGION_SIZE - 4096.0,
            0.0,
            coordinates[1] as f32 * REGION_SIZE - 4096.0,
        ]
    })
}

/// SDK behavior: the bounding square of the circle is included, not a circle
/// intersection test. The result order is X outer, Z inner, clipped to 64x64.
pub fn regions_in_radius(center: [f32; 3], radius: f32) -> Vec<RegionCoordinate> {
    if !radius.is_finite() || radius < 0.0 {
        return Vec::new();
    }
    let Some(min) = unsafe_region_coordinate([center[0] - radius, 0.0, center[2] - radius]) else {
        return Vec::new();
    };
    let Some(max) = unsafe_region_coordinate([center[0] + radius, 0.0, center[2] + radius]) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for x in min[0].max(0)..=max[0].min(i32::from(WORLD_SIZE) - 1) {
        for y in min[1].max(0)..=max[1].min(i32::from(WORLD_SIZE) - 1) {
            result.push(RegionCoordinate {
                x: x as u8,
                y: y as u8,
            });
        }
    }
    result
}

/// Same bounds and tolerance as Regions.clampPositionIntoBounds.
pub fn clamp_position(position: &mut [f32; 3]) -> bool {
    let mut modified = false;
    for (coordinate, maximum) in position.iter_mut().zip(POSITION_LIMITS) {
        if *coordinate < -maximum {
            *coordinate = -maximum;
            modified = true;
        } else if *coordinate > maximum {
            *coordinate = maximum;
            modified = true;
        }
    }
    modified
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    /// Cube center in world meters; each cube is one meter across.
    pub position: [f32; 3],
    pub velocity: [f32; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    pub version: u32,
    pub tick: u64,
    pub bodies: Vec<Body>,
    pub obstacles: Obstacles,
}

#[derive(Debug)]
pub enum WorldError {
    Json(serde_json::Error),
    Invalid(&'static str),
}

impl fmt::Display for WorldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(f, "world JSON: {error}"),
            Self::Invalid(message) => write!(f, "invalid world: {message}"),
        }
    }
}

impl std::error::Error for WorldError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Invalid(_) => None,
        }
    }
}

impl World {
    /// u64::MAX is reserved and never a valid completed step.
    pub fn checked_end_tick(&self, steps: u64) -> Result<u64, &'static str> {
        self.tick
            .checked_add(steps)
            .filter(|&v| v < u64::MAX)
            .ok_or("requested simulation would overflow the tick counter")
    }

    /// Deterministic generated test scene; this is not an imported original map.
    pub fn demo(seed: u64, count: usize) -> Self {
        let side = ((count as f64).sqrt().ceil() as usize).max(1);
        // Normal scenes have 1.5m spacing. Very large generated QA scenes are
        // packed more tightly so their positions still fit the bounded world.
        let spacing = 1.5_f32.min((2.0 * (POSITION_LIMITS[0] - 1.0)) / side as f32);
        let center = (side - 1) as f32 * spacing * 0.5;
        // A fixed integer generator avoids thread-order-dependent RNG state.
        let mut state = seed;
        let mut random = || {
            state = state.wrapping_add(0x9e3779b97f4a7c15);
            let mut value = state;
            value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
            let bits = (value ^ (value >> 31)) >> 40;
            bits as f32 / (1_u32 << 24) as f32
        };
        let bodies = (0..count)
            .map(|index| Body {
                position: [
                    (index % side) as f32 * spacing - center,
                    2.0 + random() * 8.0,
                    (index / side) as f32 * spacing - center,
                ],
                velocity: [random() - 0.5, 0.0, random() - 0.5],
            })
            .collect();
        Self {
            version: SAVE_VERSION,
            tick: 0,
            bodies,
            obstacles: Obstacles::default(),
        }
    }

    pub fn validate(&self) -> Result<(), WorldError> {
        if self.version != SAVE_VERSION {
            return Err(WorldError::Invalid("unsupported save version"));
        }
        if self.tick == u64::MAX {
            return Err(WorldError::Invalid("tick counter is exhausted"));
        }
        if self.bodies.iter().any(|body| {
            (0..3).any(|axis| {
                !body.position[axis].is_finite()
                    || body.position[axis].abs() > POSITION_LIMITS[axis]
                    || !body.velocity[axis].is_finite()
                    || body.velocity[axis].abs() > MAX_SPEED_COMPONENT
            })
        }) {
            return Err(WorldError::Invalid(
                "body position or speed exceeds prototype limits",
            ));
        }
        if !self.obstacles.view().within_world() {
            return Err(WorldError::Invalid(
                "obstacle bounds must be increasing and within prototype limits",
            ));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, WorldError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(WorldError::Json)
    }

    pub fn from_json(json: &str) -> Result<Self, WorldError> {
        let world: Self = serde_json::from_str(json).map_err(WorldError::Json)?;
        world.validate()?;
        Ok(world)
    }

    /// Stable FNV-1a over the complete state, with explicit little-endian bytes.
    /// Useful for regression comparisons, not a cryptographic digest.
    pub fn checksum(&self) -> u64 {
        let mut hash = 0xcbf29ce484222325_u64;
        let mut feed = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
        };
        feed(&self.version.to_le_bytes());
        feed(&self.tick.to_le_bytes());
        feed(&(self.bodies.len() as u64).to_le_bytes());
        for body in &self.bodies {
            for value in body.position.iter().chain(&body.velocity) {
                feed(&value.to_bits().to_le_bytes());
            }
        }
        feed(&(self.obstacles.len() as u64).to_le_bytes());
        for obstacle in &self.obstacles {
            for value in obstacle.min.iter().chain(&obstacle.max) {
                feed(&value.to_bits().to_le_bytes());
            }
        }
        hash
    }
}

pub struct Simulator {
    pool: Workers,
}

impl Simulator {
    /// Each simulator owns its OS worker pool; it does not use Rayon global state.
    pub fn new(workers: usize) -> Result<Self, rayon::ThreadPoolBuildError> {
        Ok(Self {
            pool: Workers::new(workers)?,
        })
    }

    pub fn workers(&self) -> usize {
        self.pool.count()
    }

    /// Reuse these workers for the next independent phase after simulation.
    pub fn executor(&self) -> &Workers {
        &self.pool
    }

    /// Exactly one 60 Hz simulation tick. Bodies do not collide with each other.
    /// Static obstacle resolution is swept along one axis at a time (X,Y,Z).
    /// Validated states remain bounded. At the final representable valid tick,
    /// simulation stops; loads with an exhausted counter are rejected.
    pub fn step(&self, world: &mut World) {
        // Imported maps currently have no demo bodies. Avoid waking a pool
        // for an empty slice or a small, obstacle-free batch (CPU probe).
        if Self::inline_step(world) {
            Self::step_serial(world);
            return;
        }
        if world.tick >= u64::MAX - 1 {
            return;
        }
        let boxes = world.obstacles.view();
        self.pool.install(|| {
            world.bodies.par_iter_mut().for_each(|body| {
                integrate_body(body, boxes);
            });
        });
        world.tick = world.tick.saturating_add(1);
    }

    /// The player cell runs every tick. Its guard regions are collision
    /// guards only. Distant demo bodies keep their last committed state.
    pub(crate) fn step_active(&self, world: &mut World, window: &regions::Window) {
        let source = window.query(regions::Mask::BODY);
        let boxes = source.view();
        let advance = |body: &mut Body| {
            if window.active(body.position) {
                integrate_body(body, boxes);
            }
        };
        self.pool
            .for_each_indexed(&mut world.bodies, 65, 1, |_, body| advance(body));
        world.tick += 1;
    }

    /// Also used by scaling probes to distinguish a configured pool from
    /// a tick that actually dispatched work to it.
    pub fn inline_step(world: &World) -> bool {
        world.bodies.is_empty() || (world.bodies.len() <= 64 && world.obstacles.is_empty())
    }

    /// Scheduling reference without constructing or entering a Rayon pool.
    /// Uses the same per-body arithmetic as `step`, in stable slice order.
    /// This checks parallel execution against serial execution; it is not an
    /// independent reference implementation of the physics rules themselves.
    pub fn step_serial(world: &mut World) {
        if world.tick >= u64::MAX - 1 {
            return;
        }
        for body in &mut world.bodies {
            integrate_body(body, world.obstacles.as_slice().view());
        }
        world.tick = world.tick.saturating_add(1);
    }
}

/// Shared arithmetic kernel; no scheduler state, allocation or global RNG.
pub fn integrate_body(body: &mut Body, boxes: BoxView<'_>) {
    body.velocity[1] -= 9.81 * FIXED_DT;
    for (axis, limit) in POSITION_LIMITS.into_iter().enumerate() {
        body.velocity[axis] = body.velocity[axis].clamp(-MAX_SPEED_COMPONENT, MAX_SPEED_COMPONENT);
        let delta = body.velocity[axis] * FIXED_DT;
        let mut movement = delta;
        let [u, v] = [[1, 2], [0, 2], [0, 1]][axis];
        let leading_max = body.position[axis] + BODY_HALF_SIZE;
        let leading_min = body.position[axis] - BODY_HALF_SIZE;
        let resolve = |obstacle: &Aabb| {
            let overlaps = |other: usize| {
                body.position[other] + BODY_HALF_SIZE > obstacle.min[other]
                    && body.position[other] - BODY_HALF_SIZE < obstacle.max[other]
            };
            if overlaps(u) && overlaps(v) {
                if delta > 0.0 && leading_max <= obstacle.min[axis] {
                    movement = movement.min(obstacle.min[axis] - leading_max);
                } else if delta < 0.0 && leading_min >= obstacle.max[axis] {
                    movement = movement.max(obstacle.max[axis] - leading_min);
                }
            }
        };
        boxes.resolve(body.position, axis, delta, resolve);
        body.position[axis] += movement;
        if movement != delta {
            body.velocity[axis] = 0.0;
        }
        if body.position[axis] < -limit {
            body.position[axis] = -limit;
            body.velocity[axis] = body.velocity[axis].max(0.0);
        } else if body.position[axis] > limit {
            body.position[axis] = limit;
            body.velocity[axis] = body.velocity[axis].min(0.0);
        }
    }
    if body.position[1] < BODY_HALF_SIZE {
        body.position[1] = BODY_HALF_SIZE;
        body.velocity[1] = body.velocity[1].max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdk_region_grid_has_correct_axes_and_half_open_edges() {
        assert_eq!(
            try_region_coordinate([-4096.0, 9000.0, -4096.0]),
            Some(RegionCoordinate { x: 0, y: 0 })
        );
        assert_eq!(
            try_region_coordinate([0.0, -9999.0, 128.0]),
            Some(RegionCoordinate { x: 32, y: 33 })
        );
        assert_eq!(
            try_region_coordinate([4095.0, 0.0, 4095.0]),
            Some(RegionCoordinate { x: 63, y: 63 })
        );
        for position in [
            [4096.0, 0.0, 0.0],
            [-4096.5, 0.0, 0.0],
            [0.0, 0.0, 4096.0],
            [f32::NAN, 0.0, 0.0],
            [0.0, 0.0, f32::INFINITY],
        ] {
            assert_eq!(try_region_coordinate(position), None);
        }
    }

    #[test]
    fn sdk_positive_edge_rounding_is_preserved_and_exposed() {
        let immediately_below_max = f32::from_bits(4096.0_f32.to_bits() - 1);
        let region = try_region_coordinate([immediately_below_max, 0.0, 0.0]).unwrap();
        assert_eq!(region.x, 64);
        assert!(!region_in_range([i32::from(region.x), i32::from(region.y)]));
    }

    #[test]
    fn unsafe_coordinates_use_floor_outside_the_grid() {
        assert_eq!(
            unsafe_region_coordinate([-4096.5, 0.0, 4096.0]),
            Some([-1, 64])
        );
        assert_eq!(unsafe_region_coordinate([f32::MAX, 0.0, 0.0]), None);
        assert_eq!(region_origin([0, 63]), Some([-4096.0, 0.0, 3968.0]));
        assert_eq!(region_origin([-1, 0]), None);
        assert_eq!(region_origin([64, 0]), None);
    }

    #[test]
    fn all_sdk_region_origins_round_trip() {
        for x in 0..64 {
            for y in 0..64 {
                let origin = region_origin([x, y]).unwrap();
                assert_eq!(
                    try_region_coordinate(origin),
                    Some(RegionCoordinate {
                        x: x as u8,
                        y: y as u8
                    })
                );
            }
        }
    }

    #[test]
    fn radius_includes_bounding_square_and_clips_at_edges() {
        assert_eq!(
            regions_in_radius([0.0, 0.0, 0.0], 1.0),
            vec![
                RegionCoordinate { x: 31, y: 31 },
                RegionCoordinate { x: 31, y: 32 },
                RegionCoordinate { x: 32, y: 31 },
                RegionCoordinate { x: 32, y: 32 }
            ]
        );
        assert_eq!(
            regions_in_radius([-4096.0, 0.0, -4096.0], 64.0),
            vec![RegionCoordinate { x: 0, y: 0 }]
        );
        assert!(regions_in_radius([-9000.0, 0.0, 0.0], 1.0).is_empty());
        assert!(regions_in_radius([0.0, 0.0, 0.0], -1.0).is_empty());
    }

    #[test]
    fn clamp_matches_sdk_tolerance() {
        let mut point = [-5000.0, 2000.0, 5000.0];
        assert!(clamp_position(&mut point));
        assert_eq!(point, [-4095.9, 1023.9, 4095.9]);
        assert!(!clamp_position(&mut point));
        assert!(try_region_coordinate(point).is_some());
        let mut nonfinite = [f32::NAN, 0.0, 0.0];
        assert!(!clamp_position(&mut nonfinite));
        assert!(nonfinite[0].is_nan());
    }

    #[test]
    fn simulation_is_bit_identical_with_one_or_four_workers() {
        let mut serial = World::demo(42, 4096);
        let mut parallel = serial.clone();
        let one = Simulator::new(1).unwrap();
        let four = Simulator::new(4).unwrap();
        for _ in 0..180 {
            one.step(&mut serial);
            four.step(&mut parallel);
        }
        assert_eq!(serial, parallel);
        assert_eq!(serial.checksum(), parallel.checksum());
        assert_eq!(parallel.tick, 180);
        assert!(
            parallel
                .bodies
                .iter()
                .all(|body| body.position[1] == BODY_HALF_SIZE && body.velocity[1] == 0.0)
        );
    }

    #[test]
    fn small_batch_dispatch_preserves_serial_state_and_tick_bounds() {
        for workers in [1, 2, 4, 8] {
            let sim = Simulator::new(workers).unwrap();
            for count in [0, 1, 64, 65] {
                let mut world = World::demo(42, count);
                assert_eq!(Simulator::inline_step(&world), count <= 64);
                let mut reference = world.clone();
                for _ in 0..12 {
                    sim.step(&mut world);
                    Simulator::step_serial(&mut reference);
                    assert_eq!(world, reference);
                }
                world.obstacles.push(Aabb {
                    min: [-1.; 3],
                    max: [1.; 3],
                });
                assert_eq!(Simulator::inline_step(&world), count == 0);
                world.tick = u64::MAX - 1;
                let end = world.clone();
                sim.step(&mut world);
                assert_eq!(world, end);
            }
        }
    }

    #[test]
    fn pool_uses_distinct_os_threads() {
        // broadcast runs once on every worker; the barrier would deadlock if
        // these tasks were actually executed serially on one OS thread.
        let simulator = Simulator::new(4).unwrap();
        let barrier = std::sync::Barrier::new(4);
        let threads = simulator.pool.broadcast(|_| {
            barrier.wait();
            std::thread::current().id()
        });
        let unique: std::collections::HashSet<_> = threads.into_iter().collect();
        assert_eq!(unique.len(), 4);
        assert_eq!(simulator.workers(), 4);
    }

    #[test]
    fn floor_catches_fast_falling_body() {
        let mut world = World::demo(0, 1);
        world.bodies[0].position = [0.0, 2.0, 0.0];
        world.bodies[0].velocity = [0.0, -10000.0, 0.0];
        Simulator::new(1).unwrap().step(&mut world);
        assert_eq!(world.bodies[0].position[1], BODY_HALF_SIZE);
        assert_eq!(world.bodies[0].velocity[1], 0.0);
    }

    #[test]
    fn swept_static_box_prevents_tunneling_and_allows_sliding() {
        let mut world = World::demo(0, 1);
        world.bodies[0].position = [-3.0, 2.0, 0.0];
        world.bodies[0].velocity = [1000.0, 0.0, 2.0];
        world.obstacles.push(Aabb {
            min: [0.0, 0.0, -10.0],
            max: [1.0, 10.0, 10.0],
        });
        Simulator::new(2).unwrap().step(&mut world);
        assert_eq!(world.bodies[0].position[0], -BODY_HALF_SIZE);
        assert_eq!(world.bodies[0].velocity[0], 0.0);
        assert!(world.bodies[0].position[2] > 0.0);
    }

    #[test]
    fn save_round_trip_and_resume_preserves_simulation() {
        let mut world = World::demo(123, 32);
        let simulator = Simulator::new(2).unwrap();
        for _ in 0..10 {
            simulator.step(&mut world);
        }
        let mut restored = World::from_json(&world.to_json().unwrap()).unwrap();
        assert_eq!(world, restored);
        simulator.step(&mut world);
        simulator.step(&mut restored);
        assert_eq!(world.checksum(), restored.checksum());
    }

    #[test]
    fn save_rejects_bad_schema_nonfinite_numbers_and_bad_boxes() {
        let mut world = World::demo(0, 1);
        world.version = 2;
        assert!(world.to_json().is_err());
        assert!(World::from_json(r#"{"version":2,"tick":0,"bodies":[],"obstacles":[]}"#).is_err());
        assert!(
            World::from_json(r#"{"version":1,"tick":0,"bodies":[],"obstacles":[],"typo":1}"#)
                .is_err()
        );
        world.version = 1;
        world.bodies[0].position[0] = f32::NAN;
        assert!(world.to_json().is_err());
        world.bodies.clear();
        world.obstacles.push(Aabb {
            min: [0.0; 3],
            max: [0.0; 3],
        });
        assert!(world.validate().is_err());
    }

    #[test]
    fn empty_world_and_seed_zero_are_valid() {
        let mut world = World::demo(0, 0);
        Simulator::new(1).unwrap().step(&mut world);
        assert_eq!(world.tick, 1);
        assert!(world.validate().is_ok());
        assert_ne!(World::demo(0, 1), World::demo(1, 1));
    }

    #[test]
    fn default_demo_grid_is_centered_on_the_visible_ground() {
        let world = World::demo(42, 64);
        assert_eq!(world.bodies[0].position[0], -5.25);
        assert_eq!(world.bodies[0].position[2], -5.25);
        assert_eq!(world.bodies[63].position[0], 5.25);
        assert_eq!(world.bodies[63].position[2], 5.25);
        assert_eq!(
            world.bodies[1].position[0] - world.bodies[0].position[0],
            1.5
        );
        assert!(world.validate().is_ok());
    }

    #[test]
    fn extreme_finite_loaded_numbers_and_exhausted_ticks_are_rejected() {
        let mut world = World::demo(0, 1);
        world.bodies[0].position[0] = f32::MAX;
        assert!(world.validate().is_err());
        world.bodies[0].position[0] = 0.0;
        world.bodies[0].velocity[0] = f32::MAX;
        assert!(world.validate().is_err());
        world.bodies[0].velocity[0] = 0.0;
        world.obstacles.push(Aabb {
            min: [0.0; 3],
            max: [f32::MAX; 3],
        });
        assert!(world.validate().is_err());
        assert!(
            World::from_json(
                r#"{"version":1,"tick":18446744073709551615,"bodies":[],"obstacles":[]}"#
            )
            .is_err()
        );
        assert!(World::from_json(r#"{"version":1,"tick":0,"bodies":[{"position":[0,1,0],"velocity":[3.4028235e38,0,0]}],"obstacles":[]}"#).is_err());
    }

    #[test]
    fn bounded_state_stays_finite_and_valid_at_maximum_speed() {
        let simulator = Simulator::new(2).unwrap();
        let mut world = World::demo(0, 2);
        world.bodies[0].position = POSITION_LIMITS;
        world.bodies[0].velocity = [MAX_SPEED_COMPONENT; 3];
        world.bodies[1].position = [-POSITION_LIMITS[0], POSITION_LIMITS[1], -POSITION_LIMITS[2]];
        world.bodies[1].velocity = [-MAX_SPEED_COMPONENT; 3];
        assert!(world.validate().is_ok());
        for _ in 0..120 {
            simulator.step(&mut world);
            assert!(world.validate().is_ok());
        }
        world.tick = u64::MAX - 1;
        let previous = world.clone();
        simulator.step(&mut world);
        assert_eq!(world, previous);
        assert!(world.validate().is_ok());
        world.tick = u64::MAX;
        simulator.step(&mut world);
        assert_eq!(world.tick, u64::MAX);
    }
}
