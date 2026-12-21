//! Authoritative order for an offline window, headless run or network seat.
use super::{ActionStart, GestureEvents, Hands, Movement, MovementEvents};
use crate::{
    Player, PlayerInput, PlayerStance,
    gestures::HeldActions,
    ground::{Aim, DropWorld},
    inventory::actor::TickEvents,
    ladder::{LadderInput, LadderVolume},
    life::{Environment, Life, Vision},
};
use glam::Vec3;

pub struct PlayerTick<'a> {
    pub tick: u64,
    pub input: PlayerInput,
    pub ladder: LadderInput,
    pub desired: PlayerStance,
    pub direction: Vec3,
    pub world: DropWorld<'a>,
    pub sight: DropWorld<'a>,
    pub ladders: &'a [LadderVolume],
    pub attached: bool,
    pub regions: bool,
}
pub struct TickOutcome {
    pub movement: MovementEvents,
    pub input: PlayerInput,
    pub hands: Option<TickEvents>,
    pub gestures: GestureEvents,
    pub requested: Option<PlayerStance>,
    pub before_dose: Vision,
}

impl PlayerTick<'_> {
    pub fn simulate(
        self,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        mut hands: Option<Hands<'_>>,
    ) -> TickOutcome {
        if let Some(hands) = &mut hands {
            hands.begin_tick(life);
        }
        let busy = hands.as_ref().is_some_and(|h| h.actor.hands_busy());
        let using = hands.as_ref().is_some_and(|h| h.actor.using.is_some());
        let actions = ActionStart::begin(gestures, player, life.alive(), busy, self.desired);
        let requested = actions.requested;
        let environment = Environment::from_height(player.position[1], 0.);
        let movement = Movement::begin(life, player, self.input, environment);
        if !self.attached || !life.alive() {
            movement.advance(
                player,
                self.world,
                self.ladder,
                if using { &[] } else { self.ladders },
            );
        }
        if self.world.terrain.is_none() {
            if self.regions {
                Movement::constrain_extent(player, crate::POSITION_LIMITS[0]);
            } else {
                Movement::constrain_floor(player)
            }
        }
        let input = movement.input;
        let movement = movement.finish(life, player);
        let before_dose = life.vision();
        let (hands, gestures) = if let Some(hands) = hands {
            let aim = Aim {
                world: self.sight,
                origin: Vec3::from_array(player.position) + Vec3::Y * player.eye_height(),
                direction: self.direction,
            };
            let frame = actions.commit(
                self.tick,
                hands,
                gestures,
                &movement.motion,
                life,
                Some(aim),
            );
            (Some(frame.hands), frame.gestures)
        } else {
            (
                None,
                actions.finish(gestures, &movement.motion, life, false),
            )
        };
        TickOutcome {
            movement,
            input,
            hands,
            gestures,
            requested,
            before_dose,
        }
    }
}
