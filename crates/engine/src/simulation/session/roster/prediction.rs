//! Replay only the player's movement between authoritative snapshots.
//! Selection, one-shot item actions, sound, gestures, manual ladder
//! interactions and respawn are resolved exclusively by the live seat.
use super::{observation::LocalSeat, *};
use crate::{
    Obstacles,
    camera::Shoulder,
    gestures::HeldActions,
    regions::{Mask, Window},
    simulation::{geometry::Map, tick::MotionTurn},
};

/// A movement sample has no item, button or gesture field to replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MotionInput {
    keep_pose: bool,
    axes: [i16; 2],
    yaw: i16,
    pitch: i16,
    stance: PlayerStance,
    sprint: bool,
    jump: bool,
    third_person: bool,
    shoulder: Option<Shoulder>,
    lean: Option<Shoulder>,
}
impl MotionInput {
    pub fn from_command(c: Command) -> Result<Option<Self>, Reject> {
        if !c.valid_explicit() {
            return Err(Reject::InvalidData);
        }
        Ok((!c.respawn).then_some(Self {
            keep_pose: c.keep_pose,
            axes: c.axes,
            yaw: c.yaw,
            pitch: c.pitch,
            stance: c.stance,
            sprint: c.sprint,
            jump: c.jump,
            third_person: c.third_person,
            shoulder: c.shoulder,
            lean: c.lean,
        }))
    }
    fn command(self) -> Command {
        Command {
            axes: self.axes,
            yaw: self.yaw,
            pitch: self.pitch,
            stance: self.stance,
            sprint: self.sprint,
            jump: self.jump,
            third_person: self.third_person,
            shoulder: self.shoulder,
            lean: self.lean,
            ..Command::default()
        }
    }
}

#[derive(Clone, Copy)]
enum OnFinish {
    Transfer,
    Drink(crate::life::Effect),
    // A meal or treatment can fail to return a container or change
    // selection. Only the authoritative inventory can resolve it.
    AwaitInventory,
}

/// Isolated movement state. Timers, velocity, stance transitions and
/// stamina are copied at the same tick, never patched into a later pose.
#[derive(Clone)]
pub struct PredictedMotion {
    tick: u64,
    player: Player,
    life: Life,
    view: SeatView,
    gestures: HeldActions,
    busy: bool,
    using: Option<(u64, OnFinish)>,
    waiting: bool,
}
impl LocalSeat {
    pub fn motion(&self) -> PredictedMotion {
        PredictedMotion {
            tick: self.tick,
            player: self.player.clone(),
            life: self.life.clone(),
            view: self.orientation(),
            gestures: self.gestures.clone(),
            busy: self.actor().hands_busy(),
            waiting: false,
            using: self.actor().using.as_ref().map(|u| {
                use crate::inventory::use_action::Completion;
                (
                    u.finish_frame(),
                    match u.completion() {
                        Completion::Drink(effect) => OnFinish::Drink(*effect),
                        Completion::Transfer => OnFinish::Transfer,
                        Completion::Consume(..) => OnFinish::AwaitInventory,
                    },
                )
            }),
        }
    }
}

impl PredictedMotion {
    pub fn waiting_for_inventory(&self) -> bool {
        self.waiting
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
    pub fn player(&self) -> &Player {
        &self.player
    }
    pub fn life(&self) -> &Life {
        &self.life
    }
    pub fn view(&self) -> Command {
        self.view.command()
    }

    /// Apply exactly the next turn. A gap does not repeat movement or a
    /// jump. Keep the actual stance and the latest constrained angles.
    pub fn advance(
        &mut self,
        tick: u64,
        sample: Option<MotionInput>,
        base: &Obstacles,
        map: Option<&Map>,
        region: Option<&Window>,
    ) -> Result<(), Reject> {
        if self.waiting
            || tick == u64::MAX
            || self.tick.checked_add(1) != Some(tick)
            || region.is_some_and(|w| !w.matches(base) || !w.active(self.player.position))
        {
            return Err(Reject::InvalidData);
        }
        let cmd = match sample {
            Some(input) if !input.keep_pose => input.command(),
            rest => Command {
                stance: self.player.stance(),
                // A received pause releases lean. An actual gap retains it.
                lean: if rest.is_some() {
                    None
                } else {
                    self.view.command().lean
                },
                ..self.view.command()
            },
        };
        let turn = cmd.input(&self.player, &self.gestures);
        let movement = region.map(|w| w.query(Mask::PLAYER));
        let geometry = DropWorld {
            boxes: movement
                .as_ref()
                .map_or(base as &dyn crate::BoxSource, |q| q),
            terrain: map.map(|m| &m.terrain),
            triangles: map.map(|m| &m.triangles),
        };
        let ladders = map
            .filter(|_| self.using.is_none())
            .map_or(&[][..], |m| m.ladders.as_slice());
        let (actions, _, moved) = MotionTurn {
            world: geometry,
            regional: region.is_some(),
            desired: cmd.stance,
            input: turn.movement,
            ladder: turn.ladder,
            attached: false,
            ladders,
        }
        .run(
            &mut self.player,
            &mut self.life,
            &mut self.gestures,
            self.busy,
        );
        // A live action blocks automatic entry during its last movement
        // turn. The prepared drink effect belongs only to this private
        // motion copy. Never issue an item, consume one or emit an event.
        if !self.life.alive() {
            self.using = None;
        } else if let Some((frame, finish)) = self.using
            && crate::inventory::use_action::Use::reached(&self.life, frame)
        {
            match finish {
                OnFinish::Transfer => {}
                OnFinish::Drink(effect) => self.life.apply(effect),
                OnFinish::AwaitInventory => self.waiting = true,
            }
            self.using = None;
        }
        let _ = actions.finish(&mut self.gestures, &moved.motion, &self.life, self.busy);
        let [lo, hi] = TurnInput::pitch_limits(
            self.player.stance(),
            self.player.is_climbing(),
            self.gestures.level_view(),
        );
        self.view.set(&cmd, [turn.yaw, turn.pitch.clamp(lo, hi)]);
        self.tick = tick;
        Ok(())
    }
}

impl Roster {
    /// A v5 without authored terrain may carry its own static boxes.
    /// This state still supports observation. The rule bytes alone do
    /// not let a client reconstruct that particular floor.
    pub fn motion_uses_profile_geometry(&self) -> bool {
        let base = &self.game.world.obstacles;
        match &self.game.map {
            Some(scene) => &scene.boxes == base,
            None => base.is_empty(),
        }
    }
}
