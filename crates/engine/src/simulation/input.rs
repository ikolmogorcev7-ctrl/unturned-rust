//! One conversion from local axes and look angles to world-space input.
//! Device bindings and wire units have already been decoded by the caller.
use super::{ItemSession, reach::Reach};
use crate::{
    Player, PlayerInput, ground::InteractionRay, inventory::actor::Actor, ladder::LadderInput,
};
use glam::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct TurnInput {
    pub movement: PlayerInput,
    pub ladder: LadderInput,
    pub direction: Vec3,
    pub yaw: f32,
}

impl TurnInput {
    /// Evaluate before changing stance, equipment or held gestures. Keeping a
    /// small distance from vertical also preserves the window camera basis.
    pub fn pitch_limits(stance: crate::PlayerStance, climbing: bool, level: bool) -> [f32; 2] {
        const MAX_PITCH: f32 = 1.569;
        if level {
            [0., 0.]
        } else if climbing {
            [
                crate::ladder::MIN_CLIMB_PITCH,
                crate::ladder::MAX_CLIMB_PITCH,
            ]
        } else {
            let [lo, hi] = stance.pitch_limits_radians();
            [lo.max(-MAX_PITCH), hi.min(MAX_PITCH)]
        }
    }

    /// Same continuous view for hover, movement-free input and activation.
    pub fn looking(yaw: f32, pitch: f32) -> Self {
        Self::from_axes(yaw, pitch, [0.; 2], false, false)
    }

    /// Angles are radians, axes are [right, forward] in controller space.
    /// The player controller normalizes diagonals after rotation.
    pub fn from_axes(
        yaw: f32,
        pitch: f32,
        [right, forward]: [f32; 2],
        sprint: bool,
        jump: bool,
    ) -> Self {
        let (s, c) = yaw.sin_cos();
        let (up, horizontal) = pitch.sin_cos();
        Self {
            movement: PlayerInput {
                wish_direction: [right * c + forward * s, right * s - forward * c],
                sprint,
                jump,
            },
            ladder: LadderInput {
                view_forward: [s, -c],
                forward,
            },
            direction: Vec3::new(s * horizontal, up, -c * horizontal),
            yaw,
        }
    }

    /// The saved target supplies only an index. Both drivers recast from
    /// the pre-movement player and the same direction as a pickup request.
    pub fn enter_ladder(
        self,
        player: &mut Player,
        third_person: bool,
        index: usize,
        reach: &Reach<'_>,
        items: Option<&ItemSession>,
    ) -> Option<f32> {
        let view = InteractionRay::from_player(player, self.direction, third_person);
        let candidates = items.into_iter().flat_map(|g| g.candidates(view.eye));
        reach.activate(player, view, index, self.ladder.forward, candidates)
    }
}

/// A queued inventory command takes the interaction slot even on rejection.
/// The wire rejects incompatible pairs before this point. The window keeps
/// the first inventory request and drains any competing focus release.
#[derive(Clone, Copy, Debug)]
pub struct TurnActions {
    active: bool,
    interaction: bool,
}

impl TurnActions {
    pub fn new(
        alive: bool,
        respawned: bool,
        inventory_request: bool,
        actor: Option<&Actor>,
    ) -> Self {
        let active = alive && !respawned;
        Self {
            active,
            interaction: active && !inventory_request && actor.is_none_or(|a| a.using.is_none()),
        }
    }
    pub fn active(self) -> bool {
        self.active
    }
    pub fn can_interact(self) -> bool {
        self.interaction
    }
}
