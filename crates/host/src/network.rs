//! Negotiated local play. Ownership is the operator's fixed mapping from
//! connected loopback endpoints to stable IDs. The packet never chooses
//! which seat the transport delivers to. Diagnostic v1/v2 stay separate.
mod state;
#[cfg(test)]
mod tests;
mod wire;
pub use state::{
    Applied, Effect, GroundChanges, Mirror, Notice, PanelFeed, PanelHistory, PanelState, Progress,
    SeatImage, Transfer,
};
pub use wire::{Contract, Link, Receipt, Refusal, Reply, Request, VERSION};
mod client;
mod participant;
pub use participant::{Delivery, Dispatch, Participant};
mod prediction;
pub use client::{Change, Connection};
pub use prediction::{Correction, Prediction};
mod local;
pub mod window;
pub use local::{LocalHost, LocalPlayer, Route, Traffic};

use crate::{
    protocol::{Admission, Schedule, WINDOW},
    session_save::group::Active,
};
use native_engine::{
    Simulator,
    simulation::{Command, MAX_PLAYERS, MissingInput, PlayerId},
};
use std::{io, num::NonZeroU64};

struct Seat {
    player: PlayerId,
    /// Candidates own no input and do not reserve a seat. Keep the
    /// newest WINDOW attempts for at most a timeout, without refreshing
    /// their deadlines on duplicates. First matching confirmation wins.
    offers: std::collections::VecDeque<(Link, u64)>,
    joined: Option<Link>,
    /// Host clock, deliberately independent of the order of future ticks.
    last_progress: u64,
    queue: Schedule<(Command, Option<NonZeroU64>)>,
    publisher: state::Publisher,
    /// Only during the initial download. Neither an established
    /// gameplay command stream nor a held button can be kept alive by pulls.
    loading: Option<u64>,
}

impl Seat {
    fn new(player: PlayerId) -> Self {
        Self {
            player,
            offers: std::collections::VecDeque::new(),
            joined: None,
            last_progress: 0,
            queue: Schedule::default(),
            publisher: state::Publisher::default(),
            loading: Some(0),
        }
    }
    fn close(&mut self, active: &mut Active) -> io::Result<()> {
        if self.joined.is_some() {
            active.end_input(self.player)?;
        }
        *self = Self::new(self.player);
        Ok(())
    }
    fn command(
        &mut self,
        now: u64,
        tick: u64,
        command: Command,
        respawned_at: Option<NonZeroU64>,
    ) -> Receipt {
        if !command.valid_explicit()
            || respawned_at.is_some_and(|t| !command.respawn || t.get() > now)
        {
            return Receipt::Invalid;
        }
        match self.queue.push(now, tick, (command, respawned_at)) {
            Admission::Stored => {
                self.loading = None;
                self.last_progress = now;
                Receipt::Accepted
            }
            Admission::Repeat => Receipt::Duplicate,
            Admission::Occupied => Receipt::Conflict,
            Admission::Early => Receipt::Early,
            Admission::Late => Receipt::Late,
        }
    }
}

/// One group and its transport lifetimes. Saving the group never saves
/// endpoint addresses, future messages, connection numbers or deadlines.
pub struct Room {
    active: Active,
    contract: Contract,
    boot: NonZeroU64,
    generation: u64,
    timeout: NonZeroU64,
    seats: Vec<Seat>,
}

impl Room {
    /// Start a fresh transport epoch, including when restoring a v5 file.
    /// No old device is connected. Keep accepted item operations running.
    pub fn new(mut active: Active, timeout: NonZeroU64) -> io::Result<Self> {
        // An arrival is observed between completed turns. With one tick
        // every productive peer would expire immediately after that turn.
        if timeout.get() < 2 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "local timeout needs at least two ticks",
            ));
        }
        let boot = wire::fresh_number()?;
        let game = active.game();
        let contract = Contract::new(
            game.rules_sha256()
                .ok_or_else(|| io::Error::other("missing rules identity"))?,
            active.region_digest(),
        );
        let seats = game
            .player_ids()
            .ok_or_else(|| io::Error::other("local play requires identified seats"))?
            .iter()
            .copied()
            .map(Seat::new)
            .collect::<Vec<_>>();
        for seat in &seats {
            active.end_input(seat.player)?;
        }
        Ok(Self {
            active,
            contract,
            boot,
            generation: 0,
            timeout,
            seats,
        })
    }
    pub fn active(&self) -> &Active {
        &self.active
    }
    pub fn finish(&mut self) -> io::Result<()> {
        self.active.finish()
    }
    pub fn link(&self, player: PlayerId) -> Option<Link> {
        self.seats.iter().find(|s| s.player == player)?.joined
    }

    /// The caller obtains route from the configured socket, never from a
    /// request. An accepted command is queued, not a promise of gameplay success.
    pub fn receive(&mut self, route: PlayerId, request: Request) -> io::Result<Reply> {
        let now = self.active.game().tick();
        let seat = self
            .seats
            .iter_mut()
            .find(|s| s.player == route)
            .ok_or_else(|| io::Error::other("unknown local route"))?;
        Ok(match request {
            Request::Join {
                player,
                attempt,
                contract,
            } => {
                let refuse = |reason| Reply::Refused {
                    player,
                    attempt,
                    reason,
                };
                if player != route {
                    return Ok(refuse(Refusal::Player));
                }
                if let Some(reason) = self.contract.mismatch(contract) {
                    return Ok(refuse(reason));
                }
                let link = if let Some(link) = seat.joined {
                    if link.attempt != attempt {
                        return Ok(refuse(Refusal::Busy));
                    }
                    link
                } else if let Some((link, _)) =
                    seat.offers.iter().find(|(link, _)| link.attempt == attempt)
                {
                    *link
                } else {
                    let generation = self
                        .generation
                        .checked_add(1)
                        .and_then(NonZeroU64::new)
                        .ok_or_else(|| io::Error::other("connection numbers exhausted"))?;
                    self.generation = generation.get();
                    let link = Link {
                        player,
                        attempt,
                        boot: self.boot,
                        generation,
                    };
                    if seat.offers.len() == WINDOW {
                        seat.offers.pop_front();
                    }
                    seat.offers.push_back((link, now));
                    link
                };
                Reply::Offer {
                    link,
                    contract: self.contract,
                }
            }
            Request::Confirm { link } => {
                if seat.offers.iter().any(|(pending, _)| *pending == link) {
                    let vision = self
                        .active
                        .game()
                        .seat_vision(route)
                        .ok_or_else(|| io::Error::other("missing owner for local input"))?;
                    seat.publisher.observe(vision);
                    seat.offers.clear();
                    seat.joined = Some(link);
                    seat.last_progress = now;
                }
                if seat.joined == Some(link) {
                    Reply::Joined {
                        link,
                        tick: now,
                        window: WINDOW as u8,
                        profile_motion: self.active.game().motion_uses_profile_geometry(),
                    }
                } else {
                    Reply::Closed { link }
                }
            }
            Request::Probe { link, sample } => {
                if seat.joined == Some(link) {
                    Reply::Time {
                        link,
                        sample,
                        tick: now,
                    }
                } else {
                    Reply::Closed { link }
                }
            }
            Request::Play {
                link,
                tick,
                respawned_at,
                command,
            } => {
                if seat.joined != Some(link) {
                    return Ok(Reply::Closed { link });
                }
                Reply::Received {
                    link,
                    tick,
                    host_tick: now,
                    result: seat.command(now, tick, command, respawned_at),
                }
            }
            Request::Leave { link } => {
                if seat.joined == Some(link) {
                    seat.close(&mut self.active)?;
                } else {
                    seat.offers.retain(|(pending, _)| *pending != link);
                }
                Reply::Closed { link }
            }
        })
    }

    /// Remove inputs only after the whole turn commits. In particular a
    /// failed region read can be retried without losing any seat's input.
    pub fn step(&mut self, sim: &Simulator) -> io::Result<()> {
        let game = self.active.game();
        let tick = game.checked_end_tick(1).map_err(io::Error::other)?;
        let mut batch = [Command::default(); MAX_PLAYERS];
        for (i, s) in self.seats.iter_mut().enumerate() {
            batch[i] = if s.joined.is_some() {
                // A normal receipt only reserves a turn. In the meantime
                // the same player may already have respawned and died
                // again. Consume that earlier Enter as a gap.
                let current = s.queue.at(tick).and_then(|(cmd, at)| {
                    (!cmd.respawn || at == s.publisher.respawned_at).then_some(cmd)
                });
                game.connected_input(i, current)
            } else {
                game.missing_input(i, MissingInput::Disconnected)
            }
            .ok_or_else(|| io::Error::other("incomplete group before network step"))?;
            s.publisher.before_turn(game, s.player, tick, &batch[i]);
        }
        let events = self
            .active
            .step_with_events(sim, tick, &batch[..self.seats.len()])?;
        for (i, s) in self.seats.iter_mut().enumerate() {
            s.queue.take(tick);
            if s.joined.is_some() {
                // No update during a failed attempt or a duplicate Confirm.
                s.publisher.after_turn(self.active.game(), s.player, tick);
                s.publisher.committed(
                    self.active.game(),
                    s.player,
                    &batch[i],
                    events[i].as_ref().expect("completed seat"),
                );
                s.publisher.observe(
                    self.active
                        .game()
                        .seat_vision(s.player)
                        .expect("committed roster retains each assigned seat"),
                );
            }
            // The final tick is playable. Expire input after that tick
            // commits and before accepting another turn.
            if s.joined.is_some() && tick - s.last_progress >= self.timeout.get() {
                s.close(&mut self.active)?;
            } else {
                while s
                    .offers
                    .front()
                    .is_some_and(|(_, at)| tick - at >= self.timeout.get())
                {
                    s.offers.pop_front();
                }
            }
        }
        Ok(())
    }
}
