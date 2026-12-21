//! Authoritative order for an offline window, headless run or network seat.
use super::{ActionStart, GestureEvents, GroundTick, Hands, Movement, MovementEvents, Session};
use crate::{
    Player, PlayerInput, PlayerStance,
    gestures::HeldActions,
    ground::{Aim, DropWorld},
    inventory::{Reject, actor::TickEvents},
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

impl Session {
    /// Advance the borrowed seat and its loose items before presentation.
    /// A roster with several seats supplies its own shared ground phase once.
    pub fn advance_player(
        step: PlayerTick<'_>,
        player: &mut Player,
        life: &mut Life,
        gestures: &mut HeldActions,
        mut hands: Option<Hands<'_>>,
        ground: Option<GroundTick<'_>>,
    ) -> Result<TickOutcome, Reject> {
        if ground.is_some() && hands.is_none() {
            return Err(Reject::InvalidData);
        }
        if let Some(hands) = &mut hands {
            hands.begin_tick(life);
        }
        let busy = hands.as_ref().is_some_and(|h| h.actor.hands_busy());
        let using = hands.as_ref().is_some_and(|h| h.actor.using.is_some());
        let actions = ActionStart::begin(gestures, player, life.alive(), busy, step.desired);
        let requested = actions.requested;
        let environment = Environment::from_height(player.position[1], 0.);
        let movement = Movement::begin(life, player, step.input, environment);
        if !step.attached || !life.alive() {
            movement.advance(
                player,
                step.world,
                step.ladder,
                if using { &[] } else { step.ladders },
            );
        }
        if step.world.terrain.is_none() {
            if step.regions {
                Movement::constrain_extent(player, crate::POSITION_LIMITS[0]);
            } else {
                Movement::constrain_floor(player)
            }
        }
        let input = movement.input;
        let movement = movement.finish(life, player);
        let before_dose = life.vision();
        let (hands, gestures) = if let Some(hands) = &mut hands {
            let aim = Aim {
                world: step.sight,
                origin: Vec3::from_array(player.position) + Vec3::Y * player.eye_height(),
                direction: step.direction,
            };
            let frame = actions.commit(
                step.tick,
                hands,
                gestures,
                &movement.motion,
                life,
                Some(aim),
            );
            if let Some(drops) = ground {
                drops.finish(hands.actor, player.position.into())?;
            }
            (Some(frame.hands), frame.gestures)
        } else {
            (
                None,
                actions.finish(gestures, &movement.motion, life, false),
            )
        };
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
