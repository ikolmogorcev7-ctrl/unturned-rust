//! Connected loopback UDP only. Each socket is assigned to one stable
//! player. Limit work per route so an active sender cannot starve the next.
use super::{Dispatch, Participant, Room};
use crate::protocol::{DATAGRAM, WINDOW};
use native_engine::{Simulator, simulation::PlayerId};
use native_engine::{
    inventory::actor::Scenario,
    simulation::{Command, LocalSeat},
};
use std::{
    io,
    net::{SocketAddr, UdpSocket},
};
use std::{path::Path, sync::Arc};

#[derive(Debug, Clone, Copy)]
pub struct Route {
    pub player: PlayerId,
    pub listen: SocketAddr,
    pub peer: SocketAddr,
}

pub struct LocalHost {
    room: Room,
    sockets: Vec<(PlayerId, UdpSocket)>,
    // Receive a whole UDP payload, including oversize messages on Windows.
    // Reuse a single buffer across all routes and polls.
    buffer: Box<[u8]>,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Traffic {
    pub received: usize,
    pub malformed: usize,
    pub replies: usize,
    pub lost: usize,
}

fn transient(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::Interrupted
    )
}

impl LocalHost {
    /// Routes may be supplied in any order. Shared inventory always
    /// advances in the original order of the saved group.
    pub fn bind(room: Room, routes: &[Route]) -> io::Result<Self> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected one distinct loopback route per identified seat",
            )
        };
        let ids = room.active().game().player_ids().ok_or_else(invalid)?;
        if routes.len() != ids.len() || !ids.iter().all(|id| routes.iter().any(|r| r.player == *id))
        {
            return Err(invalid());
        }
        let mut sockets = Vec::with_capacity(routes.len());
        for (i, r) in routes.iter().enumerate() {
            if !r.listen.ip().is_loopback()
                || !r.peer.ip().is_loopback()
                || r.peer.port() == 0
                || r.listen.is_ipv4() != r.peer.is_ipv4()
                || routes[..i]
                    .iter()
                    .any(|a| a.peer == r.peer || (r.listen.port() != 0 && a.listen == r.listen))
                || routes.iter().any(|a| a.listen == r.peer)
            {
                return Err(invalid());
            }
        }
        for r in routes {
            let socket = UdpSocket::bind(r.listen)?;
            let bound = socket.local_addr()?;
            if routes.iter().any(|r| r.peer == bound) {
                return Err(invalid());
            }
            socket.connect(r.peer)?;
            socket.set_nonblocking(true)?;
            sockets.push((r.player, socket));
        }
        Ok(Self {
            room,
            sockets,
            buffer: vec![0u8; usize::from(u16::MAX) + 1].into_boxed_slice(),
        })
    }
    pub fn local_addr(&self, player: PlayerId) -> io::Result<SocketAddr> {
        self.sockets
            .iter()
            .find(|r| r.0 == player)
            .ok_or_else(|| io::Error::other("missing player route"))?
            .1
            .local_addr()
    }
    /// Stop accepting packets, dropping all routes and unexecuted commands.
    /// The caller can now finish region work and save the last completed turn.
    pub fn into_active(self) -> crate::session_save::group::Active {
        self.room.active
    }
    pub fn room(&self) -> &Room {
        &self.room
    }
    pub fn step(&mut self, sim: &Simulator) -> io::Result<()> {
        self.room.step(sim)
    }
    pub fn finish(&mut self) -> io::Result<()> {
        self.room.finish()
    }

    pub fn poll(&mut self) -> io::Result<Traffic> {
        self.poll_before_step(false)
    }

    /// Set when at least one further simulation step is already due.
    /// Receipts, snapshots and the per-seat budget remain unchanged.
    pub fn poll_before_step(&mut self, catching_up: bool) -> io::Result<Traffic> {
        let mut stats = Traffic::default();
        for (id, socket) in &self.sockets {
            for _ in 0..(2 * WINDOW + 4) {
                let size = match socket.recv(&mut self.buffer) {
                    Ok(n) => n,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if transient(&e) => {
                        stats.lost += 1;
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                stats.received += 1;
                let mut out = [0u8; DATAGRAM];
                let Some(n) = self.room.datagram_before_step(
                    *id,
                    &self.buffer[..size],
                    &mut out,
                    catching_up,
                )?
                else {
                    stats.malformed += 1;
                    continue;
                };
                if send(socket, &out[..n])? {
                    stats.replies += 1;
                } else {
                    stats.lost += 1;
                }
            }
        }
        Ok(stats)
    }
}
fn send(socket: &UdpSocket, data: &[u8]) -> io::Result<bool> {
    match socket.send(data) {
        Ok(n) => Ok(n == data.len()),
        Err(e) if transient(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Window side of the same operator-assigned loopback pair. A route
/// belongs to one participant; replacing a connection discards its
/// old view, scheduled commands, in-flight packets and motion history.
pub struct LocalPlayer {
    socket: UdpSocket,
    participant: Participant,
    buffer: Box<[u8]>,
}

impl LocalPlayer {
    pub fn bind(route: Route, scenario: Arc<Scenario>, index: Option<&Path>) -> io::Result<Self> {
        if !route.listen.ip().is_loopback()
            || !route.peer.ip().is_loopback()
            || route.listen.is_ipv4() != route.peer.is_ipv4()
            || route.peer.port() == 0
            || route.listen == route.peer
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a distinct local peer",
            ));
        }
        let socket = UdpSocket::bind(route.listen)?;
        Self::connect(socket, route.peer, route.player, scenario, index)
    }

    /// The caller can reserve a local port before launching a finite
    /// host with a dynamically assigned port. No close/rebind race.
    pub fn connect(
        socket: UdpSocket,
        peer: SocketAddr,
        player: PlayerId,
        scenario: Arc<Scenario>,
        index: Option<&Path>,
    ) -> io::Result<Self> {
        let local = socket.local_addr()?;
        if !local.ip().is_loopback()
            || !peer.ip().is_loopback()
            || local.is_ipv4() != peer.is_ipv4()
            || peer.port() == 0
            || peer == local
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a distinct local peer",
            ));
        }
        socket.connect(peer)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            participant: Participant::new(player, scenario, index)?,
            buffer: vec![0u8; usize::from(u16::MAX) + 1].into_boxed_slice(),
        })
    }
    pub fn participant(&self) -> &Participant {
        &self.participant
    }
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Receive up to two host turns in one pass on a 30 Hz display.
    pub fn poll(&mut self) -> io::Result<usize> {
        let mut received = 0;
        for _ in 0..2 * (2 * WINDOW + 4) {
            let n = match self.socket.recv(&mut self.buffer) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if transient(&e) => continue,
                Err(e) => return Err(e),
            };
            self.participant.receive(&self.buffer[..n])?;
            received += 1;
        }
        Ok(received)
    }
    pub fn dispatch(
        &mut self,
        now: u64,
        next: impl FnMut(u64, &LocalSeat) -> Command,
    ) -> io::Result<Dispatch> {
        let socket = &self.socket;
        self.participant.dispatch(now, next, |packet| {
            // A transient failure leaves the normal retry path intact.
            let _ = send(socket, packet)?;
            Ok(())
        })
    }
    pub fn project(&mut self) -> io::Result<Option<super::Correction>> {
        self.participant.project()
    }
    pub fn leave(&mut self) {
        self.participant.leave();
    }
    pub fn finish(&mut self) -> io::Result<()> {
        self.participant.finish()
    }
}
