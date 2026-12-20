//! Local development transport. A connected UDP socket accepts one explicit
//! loopback peer only. Internet service and authentication are out of scope.
use crate::{
    exchange::{Consumer, Producer, pair},
    protocol::{DATAGRAM, Inbox, Input, State, WINDOW},
};
use crossbeam_channel::{Receiver, Sender, bounded};
use native_engine::simulation::Snapshot;
use std::{
    io,
    net::SocketAddr,
    thread::{self, JoinHandle},
    time::Duration,
};

pub struct Udp {
    send: Producer<Snapshot>,
    recv: Receiver<Input>,
    stop: Sender<()>,
    handle: Option<JoinHandle<io::Result<()>>>,
    local: SocketAddr,
}

impl Udp {
    pub fn spawn(local: SocketAddr, peer: SocketAddr, initial: &Snapshot) -> io::Result<Self> {
        if !local.ip().is_loopback() || !peer.ip().is_loopback() || peer.port() == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "both UDP endpoints must be loopback, peer port must be set",
            ));
        }
        let socket = std::net::UdpSocket::bind(local)?;
        let local = socket.local_addr()?;
        socket.connect(peer)?;
        socket.set_nonblocking(true)?;
        let (send, frames) = pair([initial.clone(), initial.clone()]);
        let (input, recv) = bounded(WINDOW * 2);
        let (stop, shutdown) = bounded(1);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        let handle = thread::Builder::new()
            .name("local-udp".into())
            .spawn(move || rt.block_on(serve(socket, frames, input, shutdown)))?;
        Ok(Self {
            send,
            recv,
            stop,
            handle: Some(handle),
            local,
        })
    }
    pub fn local_addr(&self) -> SocketAddr {
        self.local
    }
    pub fn drain(&self, tick: u64, inbox: &mut Inbox) {
        for msg in self.recv.try_iter().take(WINDOW * 2) {
            inbox.push(tick, msg);
        }
    }
    pub fn publish(&self, snapshot: &Snapshot) -> bool {
        self.send.publish(|slot| slot.clone_from(snapshot))
    }
    pub fn finish(&mut self) -> io::Result<()> {
        if let Some(handle) = self.handle.take() {
            let _ = self.stop.try_send(());
            handle
                .join()
                .map_err(|_| io::Error::other("UDP worker failed"))??;
        }
        Ok(())
    }
}
impl Drop for Udp {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

async fn serve(
    socket: std::net::UdpSocket,
    frames: Consumer<Snapshot>,
    input: Sender<Input>,
    shutdown: Receiver<()>,
) -> io::Result<()> {
    let socket = tokio::net::UdpSocket::from_std(socket)?;
    let mut incoming = [0; DATAGRAM + 1];
    let mut outgoing = [0; DATAGRAM];
    let mut timer = tokio::time::interval(Duration::from_millis(4));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        if !matches!(
            shutdown.try_recv(),
            Err(crossbeam_channel::TryRecvError::Empty)
        ) {
            return Ok(());
        }
        // Never allow a busy peer to monopolize shutdown or snapshot delivery.
        for _ in 0..WINDOW {
            match socket.try_recv(&mut incoming) {
                Ok(n) => {
                    if let Some(msg) = Input::decode(&incoming[..n]) {
                        let _ = input.try_send(msg);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionRefused
                    ) || e.raw_os_error() == Some(10040) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        if let Some(bytes) = frames.latest(|s| State::encode(s, &mut outgoing)) {
            match socket.try_send(&outgoing[..bytes?]) {
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::ConnectionRefused
                    ) => {}
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::{life::Life, stance::PlayerStance};
    #[test]
    fn loopback_rejects_foreign_data_and_returns_a_versioned_snapshot() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let start = Snapshot {
            tick: 42,
            position: [0.; 3],
            velocity: [0.; 3],
            stance: PlayerStance::Stand,
            climbing: false,
            vitals: Life::default().vitals(),
            held: None,
            using: None,
            gesture: None,
            revision: 0,
        };
        let address = "127.0.0.1:0".parse().unwrap();
        assert!(
            Udp::spawn(
                "0.0.0.0:0".parse().unwrap(),
                socket.local_addr().unwrap(),
                &start
            )
            .is_err()
        );
        let mut endpoint = Udp::spawn(address, socket.local_addr().unwrap(), &start).unwrap();
        socket.connect(endpoint.local_addr()).unwrap();
        socket.send(&[0; DATAGRAM + 32]).unwrap();
        socket
            .send(br#"{"version":1,"tick":43,"command":{"jump":true}}"#)
            .unwrap();
        let mut q = Inbox::default();
        let stop = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            endpoint.drain(42, &mut q);
            if q.take(43).jump {
                break;
            }
            assert!(std::time::Instant::now() < stop);
            thread::sleep(Duration::from_millis(2));
        }
        assert!(endpoint.publish(&start));
        let mut b = [0; DATAGRAM];
        let n = socket.recv(&mut b).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&b[..n]).unwrap();
        assert_eq!(v["version"], 1);
        assert_eq!(v["snapshot"]["tick"], 42);
        endpoint.finish().unwrap();
        endpoint.finish().unwrap();
    }
}
