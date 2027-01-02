//! Authoritative order for an offline window, headless run or network seat.
use super::{
    ActionStart, GestureEvents, GroundTick, Hands, Movement, MovementEvents, Scene, Session,
};
use crate::{
    Player, PlayerInput, PlayerStance, Simulator, World,
    gestures::HeldActions,
    ground::{Aim, DropWorld},
    inventory::{Reject, actor::TickEvents},
    ladder::LadderInput,
    life::{Environment, Life, Vision},
};
use glam::Vec3;

pub struct PlayerTick<'a> {
    pub tick: u64,
    pub input: PlayerInput,
    pub ladder: LadderInput,
    pub desired: PlayerStance,
    pub direction: Vec3,
    /// Held for this tick only. In particular this is not the selected
    /// shoulder in third person.
    pub lean: Option<crate::camera::Shoulder>,
    pub world: &'a mut World,
    pub simulator: &'a Simulator,
    pub scene: Scene<'a>,
    pub attached: bool,
}

impl PlayerTick<'_> {
    /// Called only if the held item actually asks for a source. The
    /// three-metre ray starts at the player's aim after movement, even
    /// when a shoulder camera is selected.
    fn refill(
        &self,
        player: &Player,
        blocks_lean: bool,
        waters: &[crate::ground::WaterVolume],
    ) -> Option<crate::inventory::refill::Hit<'static>> {
        if waters.is_empty() {
            return None;
        }
        let (origin, direction) = if let Some(side) = self.lean.filter(|_| !blocks_lean) {
            let lens = self
                .scene
                .regions
                .map(|w| w.query(crate::regions::Mask::CAMERA));
            let [x, z] = self.ladder.view_forward;
            let ray = crate::camera::first_person(
                player,
                self.direction,
                Vec3::new(-z, 0., x),
                Some(side),
                self.scene.geometry(self.world, lens.as_ref()),
            )
            .personal;
            (ray.eye, ray.direction)
        } else {
            (crate::ground::InteractionRay::eyes(player), self.direction)
        };
        let aim_query = self
            .scene
            .regions
            .map(|w| w.query(crate::regions::Mask::AIM));
        Aim {
            world: self.scene.geometry(self.world, aim_query.as_ref()),
            origin,
            direction,
        }
        .hit(waters)
    }

    /// A successful respawn is an exclusive turn. In particular a neutral
    /// command still has a forward vector, which can auto-attach a ladder.
    /// Keep the camera and the original scene intact for the next turn.
    #[must_use]
    pub fn for_respawn(mut self, respawned: bool) -> Self {
        if respawned {
            self.input = PlayerInput::default();
            self.desired = PlayerStance::Stand;
            self.ladder = LadderInput::default();
            self.direction = Vec3::NEG_Z;
            self.lean = None;
            self.attached = false;
            self.scene.ladders = &[];
        }
        self
    }
}

/// Shared motion phase. No controller, audio, inventory edits or tick of
/// the shared world is reachable while resimulating a local movement.
pub(super) struct MotionTurn<'a> {
    pub world: DropWorld<'a>,
    pub regional: bool,
    pub desired: PlayerStance,
    pub input: PlayerInput,
    pub ladder: LadderInput,
    pub attached: bool,
    pub ladders: &'a [crate::ladder::LadderVolume],
}
impl MotionTurn<'_> {
    pub fn run(
        self,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        busy: bool,
    ) -> (ActionStart, PlayerInput, MovementEvents) {
        let world = self.world;
        let actions = ActionStart::begin(gestures, player, life.alive(), busy, self.desired);
        let environment = Environment::from_height(player.position[1], 0.);
        let movement = Movement::begin(life, player, self.input, environment);
        if !self.attached || !life.alive() {
            movement.advance(player, world, self.ladder, self.ladders);
        }
        if world.terrain.is_none() {
            if self.regional {
                Movement::constrain_extent(player, crate::POSITION_LIMITS[0]);
            } else {
                Movement::constrain_floor(player)
            }
        }
        let input = movement.input;
        let movement = movement.finish(life, player);
        (actions, input, movement)
    }
}

pub struct TickOutcome {
    pub movement: MovementEvents,
    pub input: PlayerInput,
    pub hands: Option<TickEvents>,
    pub gestures: GestureEvents,
    pub requested: Option<PlayerStance>,
    pub before_dose: Vision,
}

impl Scene<'_> {
    pub(super) fn ready_for(&self, world: &World, feet: [f32; 3]) -> bool {
        self.triangles.is_some() == self.terrain.is_some()
            && self
                .regions
                .is_none_or(|window| window.active(feet) && window.matches(&world.obstacles))
    }

    /// Physical movement, aiming and falling items share geometry but may
    /// see distinct regional obstacles.
    pub(super) fn geometry<'a>(
        &'a self,
        world: &'a World,
        query: Option<&'a crate::regions::Query<'_>>,
    ) -> DropWorld<'a> {
        DropWorld {
            boxes: query.map_or(&world.obstacles as &dyn crate::BoxSource, |q| q),
            terrain: self.terrain,
            triangles: self.triangles,
        }
    }

    pub(super) fn finish_world(&self, sim: &Simulator, world: &mut World) {
        if let Some(window) = self.regions {
            sim.step_active(world, window)
        } else {
            sim.step(world)
        }
    }
}

impl Session {
    /// Complete a single player's turn, loose items and world before
    /// returning to presentation. The clock comes from the borrowed world.
    pub fn advance_player(
        step: PlayerTick<'_>,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        hands: Option<Hands<'_>>,
        ground: Option<GroundTick<'_>>,
    ) -> Result<TickOutcome, Reject> {
        if !step.scene.ready_for(step.world, player.position) {
            return Err(Reject::InvalidData);
        }
        Self::advance_seat(step, player, life, gestures, hands, ground, true)
    }

    // Only the roster driver can defer the shared world until its last seat.
    pub(super) fn advance_seat(
        step: PlayerTick<'_>,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        mut hands: Option<Hands<'_>>,
        ground: Option<GroundTick<'_>>,
        single: bool,
    ) -> Result<TickOutcome, Reject> {
        if step.world.checked_end_tick(1) != Ok(step.tick) || ground.is_some() && hands.is_none() {
            return Err(Reject::InvalidData);
        }
        let movement_query = step
            .scene
            .regions
            .map(|w| w.query(crate::regions::Mask::PLAYER));
        let world = step.scene.geometry(step.world, movement_query.as_ref());
        if let Some(hands) = &mut hands {
            hands.begin_tick(life);
        }
        let busy = hands.as_ref().is_some_and(|h| h.actor.hands_busy());
        let using = hands.as_ref().is_some_and(|h| h.actor.using.is_some());
        let (actions, input, movement) = MotionTurn {
            world,
            regional: step.scene.regions.is_some(),
            desired: step.desired,
            input: step.input,
            ladder: step.ladder,
            attached: step.attached,
            ladders: if using { &[] } else { step.scene.ladders },
        }
        .run(player, life, gestures, busy);
        let requested = actions.requested;
        let before_dose = life.vision();
        let (hands, gestures) = if let Some(hands) = &mut hands {
            let frame = actions.commit(
                step.tick,
                hands,
                gestures,
                &movement.motion,
                life,
                |waters| step.refill(player, movement.motion.blocks_lean(), waters),
            );
            if let Some(drops) = ground {
                let item_query = step
                    .scene
                    .regions
                    .map(|w| w.query(crate::regions::Mask::ITEM));
                drops.finish(
                    step.tick,
                    hands.actor,
                    player.position.into(),
                    step.simulator,
                    step.scene.geometry(step.world, item_query.as_ref()),
                    step.scene.regions,
                )?;
            }
            (Some(frame.hands), frame.gestures)
        } else {
            (
                None,
                actions.finish(gestures, &movement.motion, life, false),
            )
        };
        if single {
            step.scene.finish_world(step.simulator, step.world);
        }
        Ok(TickOutcome {
            movement,
            input,
            hands,
            gestures,
            requested,
            before_dose,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_clock_rejects_repeated_skipped_and_reserved_ticks_before_movement() {
        let simulator = Simulator::new(1).unwrap();
        let mut world = World::demo(7, 4);
        world.obstacles.clear();
        let mut player = Player::spawn([0.; 3]);
        let mut life = Life::default();
        let mut gestures = HeldActions::default();
        for (now, next) in [
            (137, 137),
            (137, 139),
            (u64::MAX - 1, u64::MAX),
            (u64::MAX - 2, u64::MAX - 1),
        ] {
            world.tick = now;
            let before = world.clone();
            let step = Session::advance_player(
                PlayerTick {
                    lean: None,
                    tick: next,
                    input: PlayerInput {
                        wish_direction: [0., -1.],
                        ..Default::default()
                    },
                    desired: PlayerStance::Stand,
                    ladder: Default::default(),
                    direction: Vec3::NEG_Z,
                    world: &mut world,
                    simulator: &simulator,
                    scene: Scene::default(),
                    attached: false,
                },
                &mut player,
                &mut life,
                &mut gestures,
                None,
                None,
            );
            if next == u64::MAX - 1 {
                step.unwrap();
                assert_eq!(world.tick, next);
                assert!(player.position[2] < 0.);
            } else {
                assert!(matches!(step, Err(Reject::InvalidData)));
                assert_eq!(world, before);
                assert_eq!(player, Player::spawn([0.; 3]));
                assert_eq!(life, Life::default());
            }
        }
    }
}
