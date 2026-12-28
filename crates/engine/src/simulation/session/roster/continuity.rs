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
    fn command(self) -> Command {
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
        let command = self.command();
        command.valid() && Self::wire(command.input(player, gestures).pitch) == self.pitch
    }
    fn wire(rad: f32) -> i16 {
        (rad.to_degrees() * 100.).round() as i16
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
            let [yaw, pitch] = look.map(SeatView::wire);
            *view = SeatView {
                yaw,
                pitch,
                third_person: cmd.third_person,
                shoulder: cmd.shoulder,
                lean: cmd.lean,
            };
        }
    }

    /// A delayed respawn can refer to a life that has already ended.
    /// Its otherwise empty controls are not a request to face a ladder,
    /// stand up or release the current hold. Validate the original batch
    /// first and keep legacy-only groups on their recorded semantics.
    pub(super) fn resolve_respawns<'a>(
        &self,
        input: &'a [Command],
    ) -> std::borrow::Cow<'a, [Command]> {
        let mut output = std::borrow::Cow::Borrowed(input);
        if self.views.is_some() {
            for (i, c) in input.iter().enumerate() {
                if c.respawn
                    && (if i == 0 {
                        self.game.life.alive()
                    } else {
                        self.others[i - 1].life.alive()
                    })
                {
                    output.to_mut()[i] = self
                        .missing_input(i, MissingInput::Gap)
                        .expect("preflight checked seats");
                }
            }
        }
        output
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
