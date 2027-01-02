//! Fixed order shared by the client and a standalone host. No callbacks
//! into rendering, animation or audio. Time advances only on a simulation tick.
use crate::{
    Player, PlayerInput,
    ground::DropWorld,
    ladder::{LadderInput, LadderVolume},
    life::{Environment, Life},
    player::MotionState,
};

#[derive(Debug, Clone, Copy)]
pub struct Movement {
    pub input: PlayerInput,
    grounded: bool,
    climbing: bool,
    alive: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct MovementEvents {
    pub jumped: bool,
    pub fractured: bool,
    pub motion: MotionState,
}

/// The caller supplies its trusted spawn, never a position from a client packet.
/// Keep inventory, terrain and the simulation clock intact.
pub fn respawn(
    player: &mut Player,
    life: &mut Life,
    spawn: [f32; 3],
    terrain: Option<&crate::terrain::HeightField>,
) -> bool {
    respawn_in(
        player,
        life,
        spawn,
        DropWorld {
            terrain,
            ..Default::default()
        },
    )
    .unwrap_or(false)
}

pub fn respawn_in(
    player: &mut Player,
    life: &mut Life,
    spawn: [f32; 3],
    world: DropWorld<'_>,
) -> Result<bool, crate::inventory::Reject> {
    if life.alive() || !spawn.into_iter().all(f32::is_finite) {
        return Ok(false);
    }
    *player = respawn_position(spawn, world)?;
    *life = Life::default();
    Ok(true)
}

fn respawn_position(
    spawn: [f32; 3],
    world: DropWorld<'_>,
) -> Result<Player, crate::inventory::Reject> {
    let next = match world.terrain {
        Some(ground) => Player::spawn_on_terrain(spawn, ground),
        None => Player::spawn(spawn),
    };
    geometry::validate_spawn(&next, world.boxes, world.triangles)
        .map_err(|_| crate::inventory::Reject::InvalidData)?;
    Ok(next)
}

impl Movement {
    pub fn begin(
        life: &mut Life,
        player: &Player,
        input: PlayerInput,
        environment: Environment,
    ) -> Self {
        Self {
            input: life.begin_tick(input, environment),
            grounded: player.grounded,
            climbing: player.is_climbing(),
            alive: life.alive(),
        }
    }

    /// A successful manual ladder approach already moved this tick.
    pub fn advance(
        &self,
        player: &mut Player,
        world: DropWorld<'_>,
        ladder: LadderInput,
        ladders: &[LadderVolume],
    ) {
        // The separate ladder input must respect the same life gate as walking.
        // Detach and discard the old climb impulse before applying gravity.
        let (ladder, ladders) = if self.alive {
            (ladder, ladders)
        } else {
            player.cancel_climb();
            (LadderInput::default(), &[][..])
        };
        if let (Some(terrain), Some(triangles)) = (world.terrain, world.triangles) {
            player.step_on_scene_with_ladders(
                self.input,
                ladder,
                world.boxes,
                terrain,
                triangles,
                ladders,
            );
        } else {
            player.step(self.input, world.boxes);
        }
    }

    /// Only the standalone demo uses these finite edges. A regional floor
    /// spans the world and authored ground has its own bounds.
    const FLOOR_EDGE: f32 = 31.;
    pub fn constrain_floor(player: &mut Player) {
        Self::constrain_extent(player, Self::FLOOR_EDGE);
    }

    fn on_demo_floor(player: &Player) -> bool {
        player.position[1] >= 0.
            && [0, 2]
                .into_iter()
                .all(|i| player.position[i].abs() <= Self::FLOOR_EDGE)
    }

    pub(super) fn constrain_extent(player: &mut Player, edge: f32) {
        for axis in [0, 2] {
            let bounded = player.position[axis].clamp(-edge, edge);
            if bounded != player.position[axis] {
                player.velocity[axis] = 0.;
            }
            player.position[axis] = bounded;
        }
    }

    pub fn finish(self, life: &mut Life, player: &Player) -> MovementEvents {
        let on_ladder = self.climbing || player.is_climbing();
        let jumped = self.input.jump
            && !on_ladder
            && self.grounded
            && !player.grounded
            && player.velocity[1] > 0.;
        let motion = player.motion_state(self.input);
        let fractured = life.finish_tick(
            motion.sprinting && motion.requested_moving,
            jumped,
            if on_ladder {
                None
            } else {
                player.landing_impact()
            },
        );
        MovementEvents {
            jumped,
            fractured,
            motion,
        }
    }
}

mod input;
pub mod reach;
pub use input::{AimInput, TurnActions, TurnInput};
mod tick;
pub use tick::{PlayerTick, TickOutcome};
mod actions;
pub mod clock;
pub mod geometry;
pub mod vision;
pub use actions::{ActionEvents, ActionStart, GestureEvent, GestureEvents, Hands, InventoryPlayer};
mod session;
pub use session::{
    BindingAck, Command, CommittedInput, CompletedSeat, Events, OfflineSeat, PreparedSession,
    Presses, Scene, Session, SessionSave, Snapshot,
    items::{
        BodyUpdate, GridCommand, GroundTick, ItemCommand, ItemEvents, ItemSession, ItemView, Pickup,
    },
    roster::observation::{
        Avatar, LocalSeat, Observation, Personal, VisibleItem,
        possible_instance as possible_observed_item,
    },
    roster::prediction::{MotionInput, PredictedMotion},
    roster::{MAX_PLAYERS, MissingInput, PlayerId, PreparedRoster, Roster, RosterSave},
};
