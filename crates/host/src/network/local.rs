//! Connected loopback UDP only. Each socket is assigned to one stable
//! player. Limit work per route so an active sender cannot starve the next.
use super::{Reply, Request, Room};
use crate::protocol::{DATAGRAM, WINDOW};
use native_engine::{Simulator, simulation::PlayerId};
use std::{
    io,
    net::{SocketAddr, UdpSocket},
};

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
                let Some(request) = Request::decode(&self.buffer[..size]) else {
                    stats.malformed += 1;
                    continue;
                };
                let response = self.room.receive(*id, request)?;
                if send(socket, response)? {
                    stats.replies += 1;
                } else {
                    stats.lost += 1;
                }
            }
        }
        Ok(stats)
    }
}
fn send(socket: &UdpSocket, response: Reply) -> io::Result<bool> {
    let mut out = [0u8; DATAGRAM];
    let length = response.encode(&mut out)?;
    match socket.send(&out[..length]) {
        Ok(n) => Ok(n == length),
        Err(e) if transient(&e) => Ok(false),
        Err(e) => Err(e),
    }
}
