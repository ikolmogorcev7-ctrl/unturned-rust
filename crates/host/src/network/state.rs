//! State travels only on a confirmed local route. Keep one immutable
//! response plus one acknowledged ground subset per link. The client
//! controls how many missing datagrams to ask for in one frame.
mod feedback;
pub use feedback::{Effect, Notice, Transfer};
mod motion;
mod parts;
mod replica;
mod shortcuts;
#[cfg(test)]
mod tests;
pub use replica::{
    Applied, GroundChanges, Mirror, PanelFeed, PanelHistory, PanelState, Progress, SeatImage,
};

use super::{Connection, Link, Reply, Request, Room};
use crate::protocol::DATAGRAM;
use native_engine::{
    inventory::ItemId,
    simulation::{Observation, Personal, PlayerId, Roster, VisibleItem},
};
use parts::{CHUNK, Header, MAX_BYTES, Pull};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io};

type Ground = BTreeMap<ItemId, VisibleItem>;
fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stamp {
    sequence: u64,
    digest: [u8; 32],
}
impl Stamp {
    fn of(sequence: u64, data: &[u8]) -> Self {
        Self {
            sequence,
            digest: Sha256::digest(data).into(),
        }
    }
}

/// A complete private state plus the difference between two *visible*
/// sets. A location change is sent even if gameplay revision did not move.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    base: Option<Stamp>,
    personal: Personal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    respawned_at: Option<std::num::NonZeroU64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    doses: Option<std::num::NonZeroU64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shortcuts: Option<Box<shortcuts::Changes>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effects: Option<feedback::Log>,
    changed: Vec<VisibleItem>,
    removed: Vec<ItemId>,
}
struct Pending {
    stamp: Stamp,
    tick: u64,
    bytes: Vec<u8>,
    ground: Ground,
}

#[derive(Default)]
pub(super) struct Publisher {
    stamp: Option<Stamp>,
    tick: Option<u64>,
    ground: Ground,
    next: Option<Pending>,
    vision: Option<native_engine::life::Vision>,
    doses: u64,
    shortcuts: Option<Box<shortcuts::History>>,
    proposal: Option<Box<shortcuts::Changes>>,
    effects: feedback::Log,
    // A lifetime within this link. Deliberately absent from v5 saves.
    pub(super) respawned_at: Option<std::num::NonZeroU64>,
}

fn new_dose(before: Option<native_engine::life::Vision>, now: native_engine::life::Vision) -> bool {
    now.remaining != 0 && before.is_none_or(|v| v.remaining == 0 || v.revision != now.revision)
}

impl Publisher {
    pub(super) fn committed(
        &mut self,
        game: &Roster,
        player: PlayerId,
        cmd: &native_engine::simulation::Command,
        turn: &native_engine::simulation::Events,
    ) {
        if turn.respawned {
            self.respawned_at = std::num::NonZeroU64::new(game.tick());
        }
        // A newly opening seat starts in the present. The first frozen
        // image may be unacknowledged, but newer actions already belong to it.
        if (self.tick.is_some() || self.next.is_some())
            && let Some(n) = Notice::committed(game, player, cmd, turn)
        {
            self.effects.push(n);
        }
    }

    pub(super) fn before_turn(
        &mut self,
        game: &Roster,
        player: PlayerId,
        tick: u64,
        command: &native_engine::simulation::Command,
    ) {
        use native_engine::inventory::actor::Control;
        self.proposal = match (&self.shortcuts, command.control) {
            (Some(history), Some((_, Control::Bind { index, item }))) => game
                .seat_inventory(player)
                .and_then(|actor| history.binding(actor, tick, index, item)),
            _ => None,
        };
    }

    pub(super) fn after_turn(&mut self, game: &Roster, player: PlayerId, tick: u64) {
        if let Some(changes) = self.proposal.take()
            && let Some(history) = self.shortcuts.as_deref_mut()
            && game
                .seat_inventory(player)
                .and_then(|actor| actor.last_binding())
                .is_some_and(|ack| ack.0 == tick && ack.3.is_none())
        {
            history.extend(changes);
        }
    }

    /// A dose is an active notification. Expiry is a notification too,
    /// but consumes no randomness. At most one consumable completes in a
    /// turn. The counter belongs to this connection, across any respawns.
    pub(super) fn observe(&mut self, vision: native_engine::life::Vision) {
        if new_dose(self.vision, vision) {
            self.doses = self.doses.saturating_add(1);
        }
        self.vision = Some(vision);
    }

    fn prepare(&mut self, game: &Roster, player: PlayerId) -> io::Result<()> {
        let Observation { personal, ground } = game
            .observation(player)
            .map_err(|_| invalid("could not project completed seat"))?;
        let tick = personal.tick;
        let sequence = self
            .stamp
            .map_or(0, |s| s.sequence)
            .checked_add(1)
            .ok_or_else(|| invalid("state sequence exhausted"))?;
        let image = Image {
            base: self.stamp,
            personal,
            respawned_at: self.respawned_at,
            doses: std::num::NonZeroU64::new(self.doses),
            // Installations acknowledge whole images. A retransmission
            // keeps the original bytes, even while new binds arrive.
            shortcuts: self
                .tick
                .and_then(|tick| self.shortcuts.as_ref()?.since(tick)),
            effects: self.effects.pending().cloned(),
            changed: ground
                .iter()
                .filter_map(|(id, s)| (self.ground.get(id) != Some(s)).then_some(*s))
                .collect(),
            removed: self
                .ground
                .keys()
                .filter(|id| !ground.contains_key(id))
                .copied()
                .collect(),
        };
        let bytes = image.encode(&self.ground)?;
        if bytes.len() > MAX_BYTES {
            return Err(invalid("local state exceeds delivery limit"));
        }
        let stamp = Stamp::of(sequence, &bytes);
        // This frozen picture can be displayed with or without a local
        // inventory opening. Only a later acknowledged picture can replace it.
        self.shortcuts.get_or_insert_with(Default::default).observe(
            game.seat_inventory(player)
                .ok_or_else(|| invalid("missing seat inventory"))?,
        );
        self.effects.frozen();
        self.next = Some(Pending {
            stamp,
            tick,
            bytes,
            ground,
        });
        Ok(())
    }

    fn serve(&mut self, game: &Roster, pull: Pull, out: &mut [u8; DATAGRAM]) -> io::Result<usize> {
        if self
            .next
            .as_ref()
            .is_some_and(|p| Some(p.stamp) == pull.installed)
        {
            let done = self.next.take().expect("checked above");
            self.stamp = Some(done.stamp);
            self.ground = done.ground;
            self.tick = Some(done.tick);
        }
        let link = pull.link;
        // A delayed pull never replaces the acknowledged baseline.
        if self.stamp != pull.installed || self.tick == Some(game.tick()) {
            return Reply::Current {
                link,
                tick: game.tick(),
            }
            .encode(out);
        }
        if self.next.is_none() {
            self.prepare(game, link.player)?;
        }
        let pending = self.next.as_ref().expect("prepared above");
        let count = pending.bytes.len().div_ceil(CHUNK);
        let part = if usize::from(pull.part) < count {
            pull.part
        } else {
            0
        };
        Header {
            link,
            stamp: pending.stamp,
            host_tick: game.tick(),
            size: pending.bytes.len() as u32,
            part,
        }
        .write(&pending.bytes, out)
    }
}

impl Room {
    /// Shared by the UDP driver and by deterministic delivery tests.
    /// The caller supplies the seat bound to the socket, never a packet ID.
    /// Until the first recent image or accepted input, a fresh request
    /// for part of the current transfer extends the download deadline.
    /// No pull steps the simulation or substitutes for live input.
    pub fn datagram(
        &mut self,
        route: PlayerId,
        bytes: &[u8],
        out: &mut [u8; DATAGRAM],
    ) -> io::Result<Option<usize>> {
        self.datagram_before_step(route, bytes, out, false)
    }

    /// During a burst of missed deadlines even a just-received probe can
    /// be answered with a tick that will be in the past by the next poll.
    /// Report progress without treating it as a new scheduling origin.
    pub(super) fn datagram_before_step(
        &mut self,
        route: PlayerId,
        bytes: &[u8],
        out: &mut [u8; DATAGRAM],
        catching_up: bool,
    ) -> io::Result<Option<usize>> {
        let n = if bytes.first() == Some(&b'?') {
            let Some(pull) = Pull::decode(bytes) else {
                return Ok(None);
            };
            let seat = self
                .seats
                .iter_mut()
                .find(|s| s.player == route)
                .ok_or_else(|| invalid("unknown state route"))?;
            if seat.joined != Some(pull.link) {
                Reply::Closed { link: pull.link }.encode(out)?
            } else {
                let game = self.active.game();
                let n = seat.publisher.serve(game, pull, out)?;
                if let Some(last) = seat.loading {
                    if seat
                        .publisher
                        .tick
                        .is_some_and(|t| super::prediction::ready_for_input(game.tick(), t))
                    {
                        // A recent baseline only proves progress once. With
                        // an older one, more valid parts can still be needed.
                        seat.last_progress = game.tick();
                        seat.loading = None;
                    } else if pull.installed == seat.publisher.stamp
                        && pull.request.get() > last
                        && seat
                            .publisher
                            .next
                            .as_ref()
                            .is_some_and(|p| usize::from(pull.part) * CHUNK < p.bytes.len())
                    {
                        seat.last_progress = game.tick();
                        seat.loading = Some(pull.request.get());
                    }
                }
                n
            }
        } else {
            let Some(request) = Request::decode(bytes) else {
                return Ok(None);
            };
            let reply = match self.receive(route, request)? {
                Reply::Time { link, tick, .. } if catching_up => Reply::Current { link, tick },
                other => other,
            };
            reply.encode(out)?
        };
        Ok(Some(n))
    }
}
