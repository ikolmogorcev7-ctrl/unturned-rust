//! One attempt at opening a local seat. Retry the *same* handshake on
//! packet loss. A new attempt uses a new Connection, even at the same port.
use super::{Contract, Link, Receipt, Refusal, Reply, Request, wire::fresh_number};
use native_engine::simulation::{Command, PlayerId};
use std::{io, num::NonZeroU64};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Joining,
    Confirming(Link),
    Joined(Link),
    Leaving(Link),
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Offered,
    Clock { tick: u64 },
    Time { sample: u64, tick: u64 },
    Joined { tick: u64, window: u8 },
    Refused(Refusal),
    Receipt { tick: u64, result: Receipt },
    Closed,
    Ignored,
}

pub struct Connection {
    player: PlayerId,
    attempt: NonZeroU64,
    contract: Contract,
    phase: Phase,
    host_tick: Option<u64>,
    pub(super) joined_at: Option<u64>,
    mirror_claimed: bool,
    // Move only after a complete image was installed. Receiving a part
    // or a command receipt cannot make Enter target a different life.
    pub(super) respawned_at: Option<NonZeroU64>,
    profile_motion: bool,
}

impl Connection {
    /// Observation remains available when this host has an additional
    /// saved obstacle set that was not part of the shared profile.
    pub fn supports_prediction(&self) -> bool {
        self.link().is_some() && self.profile_motion
    }
    pub(super) fn region_digest(&self) -> Option<[u8; 32]> {
        self.contract.regions
    }
    pub(super) fn claim_mirror(&mut self, source: Option<[u8; 32]>) -> io::Result<Link> {
        let link = self
            .link()
            .ok_or_else(|| io::Error::other("state before joining"))?;
        if self.mirror_claimed {
            return Err(io::Error::other(
                "state already attached, rejoin to replace it",
            ));
        }
        if source != Some(self.contract.rules) {
            return Err(io::Error::other("wrong client rules for state"));
        }
        self.mirror_claimed = true;
        Ok(link)
    }
    pub(super) fn owns(&self, link: Link) -> bool {
        matches!(self.phase, Phase::Joined(live)|Phase::Leaving(live) if live==link)
    }
    pub(super) fn observe_tick(&mut self, tick: u64) {
        self.host_tick = self.host_tick.max(Some(tick));
    }
    pub fn new(player: PlayerId, contract: Contract) -> io::Result<Self> {
        Ok(Self {
            player,
            attempt: fresh_number()?,
            contract,
            phase: Phase::Joining,
            host_tick: None,
            joined_at: None,
            mirror_claimed: false,
            respawned_at: None,
            profile_motion: false,
        })
    }

    /// The caller sets its own retry interval. No changes to the game
    /// clock and no extra input are implied by a handshake retry.
    pub fn handshake(&self) -> Option<Request> {
        Some(match self.phase {
            Phase::Joining => Request::Join {
                player: self.player,
                attempt: self.attempt,
                contract: self.contract,
            },
            Phase::Confirming(link) => Request::Confirm { link },
            Phase::Leaving(link) => Request::Leave { link },
            Phase::Joined(_) | Phase::Closed => return None,
        })
    }

    pub fn link(&self) -> Option<Link> {
        if let Phase::Joined(link) = self.phase {
            Some(link)
        } else {
            None
        }
    }

    /// Highest host tick reported for the current link. This is a lower
    /// bound on the server clock. It never advances on an input tick alone.
    pub fn host_tick(&self) -> Option<u64> {
        self.link().and(self.host_tick)
    }

    pub fn play(&self, tick: u64, command: Command) -> Option<Request> {
        if tick == 0 || !command.valid_explicit() {
            return None;
        }
        Some(Request::Play {
            link: self.link()?,
            tick,
            respawned_at: if command.respawn {
                self.respawned_at
            } else {
                None
            },
            command,
        })
    }

    pub fn leave(&mut self) -> Option<Request> {
        self.phase = match self.phase {
            Phase::Joining | Phase::Closed => Phase::Closed,
            Phase::Confirming(link) | Phase::Joined(link) | Phase::Leaving(link) => {
                Phase::Leaving(link)
            }
        };
        self.handshake()
    }

    pub(super) fn expire(&mut self) {
        self.phase = Phase::Closed;
    }

    pub fn receive(&mut self, reply: Reply) -> Change {
        match (self.phase, reply) {
            (Phase::Joining, Reply::Offer { link, contract })
                if link.player == self.player
                    && link.attempt == self.attempt
                    && contract == self.contract =>
            {
                self.phase = Phase::Confirming(link);
                Change::Offered
            }
            (
                Phase::Joining,
                Reply::Refused {
                    player,
                    attempt,
                    reason,
                },
            ) if player == self.player && attempt == self.attempt => {
                if reason != Refusal::Busy {
                    self.phase = Phase::Closed;
                }
                Change::Refused(reason)
            }
            (Phase::Joined(expected), Reply::Time { link, sample, tick }) if expected == link => {
                self.observe_tick(tick);
                Change::Time { sample, tick }
            }
            (Phase::Joined(expected), Reply::Current { link, tick })
                if expected == link && Some(tick) > self.host_tick =>
            {
                self.observe_tick(tick);
                Change::Clock { tick }
            }
            (
                Phase::Confirming(expected),
                Reply::Joined {
                    link,
                    tick,
                    window,
                    profile_motion,
                },
            ) if expected == link && usize::from(window) == crate::protocol::WINDOW => {
                self.profile_motion = profile_motion;
                self.phase = Phase::Joined(link);
                self.joined_at = Some(tick);
                self.host_tick = Some(tick);
                Change::Joined { tick, window }
            }
            (
                Phase::Joined(expected),
                Reply::Joined {
                    link,
                    tick,
                    window,
                    profile_motion,
                },
            ) if expected == link
                && usize::from(window) == crate::protocol::WINDOW
                && self.profile_motion == profile_motion
                && Some(tick) > self.host_tick =>
            {
                self.host_tick = Some(tick);
                Change::Clock { tick }
            }
            (
                Phase::Joined(expected),
                Reply::Received {
                    link,
                    tick,
                    host_tick,
                    result,
                },
            ) if expected == link => {
                self.observe_tick(host_tick);
                Change::Receipt { tick, result }
            }
            (
                Phase::Joined(expected) | Phase::Confirming(expected) | Phase::Leaving(expected),
                Reply::Closed { link },
            ) if expected == link => {
                self.phase = Phase::Closed;
                Change::Closed
            }
            _ => Change::Ignored,
        }
    }
}
