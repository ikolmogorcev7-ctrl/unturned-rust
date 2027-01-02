//! One conversion from local axes and look angles to world-space input.
//! Device bindings and wire units have already been decoded by the caller.
mod angles;
use super::{ItemSession, reach::Reach};
use crate::{
    Player, PlayerInput,
    camera::{self, Shoulder, Sight},
    ground::{DropWorld, InteractionRay},
    inventory::actor::Actor,
    ladder::LadderInput,
    life::Life,
};
use glam::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct TurnInput {
    pub movement: PlayerInput,
    pub ladder: LadderInput,
    pub direction: Vec3,
    pub yaw: f32,
    pub pitch: f32,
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
            pitch,
        }
    }

    /// Input suitable for recasting against whichever player is executing
    /// the request. A cached camera origin cannot be supplied by a caller.
    pub fn aiming<'a>(
        self,
        life: &Life,
        shoulder: Option<Shoulder>,
        held: Option<Shoulder>,
        camera: DropWorld<'a>,
    ) -> AimInput<'a> {
        AimInput {
            input: Self {
                movement: life.allowed_input(self.movement),
                ..self
            },
            shoulder,
            held,
            camera,
            historical: None,
        }
    }

    /// Read-only sampling for a settled on-foot view.
    pub fn sight(
        self,
        player: &Player,
        life: &Life,
        shoulder: Option<Shoulder>,
        held: Option<Shoulder>,
        camera: DropWorld<'_>,
    ) -> Sight {
        self.aiming(life, shoulder, held, camera).sight(player)
    }
}

/// A direction and controls, without an origin. Only the journal can
/// enable the former eyes-only behaviour. The camera and target masks
/// are independent in regional scenes.
#[derive(Clone, Copy)]
pub struct AimInput<'a> {
    input: TurnInput,
    shoulder: Option<Shoulder>,
    held: Option<Shoulder>,
    camera: DropWorld<'a>,
    historical: Option<bool>,
}

impl AimInput<'_> {
    pub(super) fn recorded(mut self, third_person: bool) -> Self {
        self.historical = Some(third_person);
        self
    }

    pub(super) fn forward(self) -> f32 {
        self.input.ladder.forward
    }

    fn first(self, player: &Player) -> Sight {
        let held = self
            .held
            .filter(|_| !player.motion_state(self.input.movement).blocks_lean());
        let yaw = self.input.yaw;
        camera::first_person(
            player,
            self.input.direction,
            Vec3::new(yaw.cos(), 0., yaw.sin()),
            held,
            self.camera,
        )
    }

    fn third(self, player: &Player, side: Shoulder) -> InteractionRay {
        let origin =
            Vec3::from_array(player.position) + Vec3::Y * camera::pivot_height(player.stance());
        let boom = camera::Boom::new(self.input.yaw, self.input.pitch, side.side());
        let free = camera::safe_distance(
            origin,
            boom.direction,
            camera::BOOM_LENGTH,
            self.camera.boxes,
            self.camera.triangles,
            self.camera.terrain,
        );
        InteractionRay {
            eye: origin + boom.direction * free,
            direction: boom.look,
            third_person: true,
        }
    }

    /// An aimed pickup in third person does not need a personal aim sweep.
    pub(super) fn view(self, player: &Player) -> InteractionRay {
        if let (None, Some(side)) = (self.historical, self.shoulder) {
            self.third(player, side)
        } else {
            self.sight(player).view
        }
    }

    pub fn sight(self, player: &Player) -> Sight {
        if let Some(third) = self.historical {
            return Sight::from_eyes(player, self.input.direction, third);
        }
        let mut first = self.first(player);
        if let Some(side) = self.shoulder {
            first.view = self.third(player, side);
        }
        first
    }

    /// The saved target supplies only an index. Both drivers recast from
    /// the pre-movement player and the same direction as a pickup request.
    pub fn enter_ladder(
        self,
        player: &mut Player,
        index: usize,
        reach: &Reach<'_>,
        items: Option<&ItemSession>,
    ) -> Option<f32> {
        reach.activate(player, self, index, |eye| {
            items.into_iter().flat_map(move |g| g.candidates(eye))
        })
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
