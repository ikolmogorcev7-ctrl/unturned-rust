//! A missing sample is distinct from a request to face north and stand
//! up. Only persistent view controls live here. Actor state is still the
//! single source for the physical posture, held item and button levels.
use super::{Command, Deserialize, Presses, Roster, Serialize};
use crate::camera::Shoulder;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MissingInput {
    /// An isolated gap during a live connection keeps continuous holds.
    Gap,
    /// The transport has confirmed a departure or expired the peer.
    Disconnected,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SeatView {
    yaw: i16,
    pitch: i16,
    third_person: bool,
    shoulder: Option<Shoulder>,
    lean: Option<Shoulder>,
}

impl SeatView {
    pub(super) fn set(&mut self, cmd: &Command, look: [f32; 2]) {
        let [yaw, pitch] = look.map(SeatView::wire);
        *self = SeatView {
            yaw,
            pitch,
            third_person: cmd.third_person,
            shoulder: cmd.shoulder,
            lean: cmd.lean,
        };
    }
    pub(super) fn command(self) -> Command {
        Command {
            yaw: self.yaw,
            pitch: self.pitch,
            third_person: self.third_person,
            shoulder: self.shoulder,
            lean: self.lean,
            ..Command::default()
        }
    }
    pub(super) fn valid_at(
        self,
        player: &crate::Player,
        gestures: &crate::gestures::HeldActions,
    ) -> bool {
        // A stored view is the result after the turn, not an unrestricted
        // request. Re-applying the current limits must preserve its pitch.
        Self::valid_aim(
            self.command(),
            player.stance(),
            player.is_climbing(),
            gestures.level_view(),
        )
    }
    pub(super) fn valid_aim(
        command: Command,
        stance: crate::PlayerStance,
        climbing: bool,
        level: bool,
    ) -> bool {
        let limits = crate::simulation::TurnInput::pitch_limits(stance, climbing, level);
        command.valid() && Self::wire(command.decode(limits).pitch) == command.pitch
    }
    fn wire(rad: f32) -> i16 {
        (rad.to_degrees() * 100.).round() as i16
    }
}

impl Command {
    /// Every turn with negotiated button semantics carries explicit
    /// edges, even when both sets are empty. Respawn is a dedicated
    /// request that cannot be combined with any other control.
    pub fn valid_explicit(self) -> bool {
        use crate::ground::GroundAction;
        (self.respawn || self.presses.is_some())
            && self.valid()
            && self
                .ground
                .is_none_or(|g| matches!(g.action, GroundAction::Drop | GroundAction::Take { .. }))
    }
}

impl Roster {
    pub(super) fn commit_views(&mut self, commands: &[Command], angles: &[[f32; 2]]) {
        // A purely diagnostic session retains the exact former v5 image.
        // Allocate once, and only after the first explicit sample commits.
        if self.views.is_none() && !commands.iter().any(|c| c.presses.is_some()) {
            return;
        }
        let views = self
            .views
            .get_or_insert_with(|| vec![SeatView::default(); commands.len()]);
        for ((view, cmd), look) in views.iter_mut().zip(commands).zip(angles) {
            // A respawn is a dedicated command, without new camera input.
            if cmd.respawn {
                view.lean = None;
                continue;
            }
            view.set(cmd, *look);
        }
    }

    /// A delayed respawn can refer to a life that has already ended.
    /// Its otherwise empty controls are not a request to face a ladder,
    /// stand up or release the current hold. Validate the original batch
    /// first and keep legacy-only groups on their recorded semantics.
    pub(super) fn resolve_controls<'a>(
        &self,
        input: &'a [Command],
    ) -> std::borrow::Cow<'a, [Command]> {
        let mut output = std::borrow::Cow::Borrowed(input);
        for (i, c) in input.iter().enumerate() {
            if c.keep_pose {
                output.to_mut()[i] = self.paused_seat(i, *c).expect("preflight checked seats");
            } else if c.respawn && self.views.is_some() && self.seat_alive(i) == Some(true) {
                output.to_mut()[i] = self
                    .missing_input(i, MissingInput::Gap)
                    .expect("preflight checked seats");
            }
        }
        output
    }

    // Resolve only the persistent controls from the last committed
    // turn. Do not recover lean or a held button from a network gap.
    fn paused_seat(&self, seat: usize, cmd: Command) -> Option<Command> {
        let mut stopped = self.missing_input(seat, MissingInput::Disconnected)?;
        stopped.gesture = cmd.gesture;
        stopped.presses = cmd.presses;
        Some(stopped)
    }

    fn seat_alive(&self, seat: usize) -> Option<bool> {
        if seat == 0 {
            Some(self.game.life.alive())
        } else {
            Some(self.others.get(seat - 1)?.life.alive())
        }
    }

    /// The first connected turn can follow a checkpoint written without
    /// any explicit view samples. Repeating respawn for an already live
    /// seat has the same effect as a gap even on that first turn.
    pub fn connected_input(&self, seat: usize, received: Option<Command>) -> Option<Command> {
        if !self.complete {
            return None;
        }
        let alive = self.seat_alive(seat)?;
        if let Some(mut cmd) = received {
            if !cmd.valid_explicit() {
                return None;
            }
            if cmd.keep_pose {
                return self.paused_seat(seat, cmd);
            }
            if !cmd.respawn || !alive {
                // Execution can land in the middle of a different draw
                // than the one the player saw. Keep any unrelated movement or action.
                if cmd.slot.is_some() || cmd.control.is_some() {
                    let actor = if seat == 0 {
                        &self.game.actor
                    } else {
                        &self.others.get(seat - 1)?.actor
                    };
                    cmd.filter_selection(actor);
                }
                return Some(cmd);
            }
        }
        self.missing_input(seat, MissingInput::Gap)
    }

    /// Separate transport lifetimes without simulating an extra tick.
    /// The new occupant of this *same* identified seat can submit a fresh
    /// command on the next turn. Do not disturb a committed item operation,
    /// the saved camera, posture or any other seat.
    pub fn end_input(&mut self, player: super::PlayerId) -> Result<(), crate::inventory::Reject> {
        use crate::inventory::Reject::InvalidData;
        if !self.complete {
            return Err(InvalidData);
        }
        let seat = self
            .player_ids()
            .and_then(|ids| ids.iter().position(|&id| id == player))
            .ok_or(InvalidData)?;
        let (actor, gesture) = if seat == 0 {
            (&mut self.game.actor, &mut self.game.gestures)
        } else {
            let guest = &mut self.others[seat - 1];
            (&mut guest.actor, &mut guest.gestures)
        };
        actor.buttons.cancel();
        gesture.cancel();
        if let Some(views) = &mut self.views {
            views[seat].lean = None;
        }
        Ok(())
    }

    /// Build a stopped command for the next turn. No movement, slot,
    /// click, item, ladder, respawn or gesture selection is repeated.
    /// Legacy diagnostic drivers keep using their old neutral command.
    pub fn missing_input(&self, seat: usize, reason: MissingInput) -> Option<Command> {
        if !self.complete {
            return None;
        }
        let (actor, player) = if seat == 0 {
            (&self.game.actor, &self.game.player)
        } else {
            let guest = self.others.get(seat - 1)?;
            (&guest.actor, &guest.player)
        };
        let mut cmd = self
            .views
            .as_ref()
            .map_or_else(Command::default, |v| v[seat].command());
        cmd.stance = player.stance();
        let mut edges = Presses::default();
        match reason {
            MissingInput::Gap => {
                [cmd.primary, cmd.secondary] = actor.buttons.held_levels();
                edges.hand = actor.held();
            }
            MissingInput::Disconnected => {
                edges.cancel = true;
                cmd.lean = None;
                cmd.gesture = Some(crate::gestures::Command::Cancel);
            }
        }
        cmd.presses = Some(edges);
        Some(cmd)
    }
}
