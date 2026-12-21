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
    peers: Vec<Peer>,
    handle: Option<JoinHandle<io::Result<()>>>,
}

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering::Relaxed},
};
#[derive(Default)]
struct Losses {
    malformed: AtomicU64,
    input_full: AtomicU64,
    publish_busy: AtomicU64,
    send_loss: AtomicU64,
    socket_errors: AtomicU64,
}

pub struct Peer {
    losses: Arc<Losses>,
    send: Producer<Snapshot>,
    recv: Receiver<Input>,
    stop: Sender<Option<Snapshot>>,
    local: SocketAddr,
}

impl Peer {
    pub fn local_addr(&self) -> SocketAddr {
        self.local
    }
    pub fn drain(&self, tick: u64, inbox: &mut Inbox) {
        for msg in self.recv.try_iter().take(WINDOW * 2) {
            inbox.push(tick, msg);
        }
    }
    pub fn publish(&self, snapshot: &Snapshot) -> bool {
        let sent = self.send.publish(|slot| slot.clone_from(snapshot));
        if !sent {
            self.losses.publish_busy.fetch_add(1, Relaxed);
        }
        sent
    }
    pub fn report(&self, seat: usize, inbox: &Inbox) {
        eprintln!("{}", self.diagnostics(seat, inbox));
    }
    fn diagnostics(&self, seat: usize, inbox: &Inbox) -> serde_json::Value {
        let s = &self.losses;
        serde_json::json!({"event":"udp_input","seat":seat,"reception":inbox.1,
            "input_overflow":s.input_full.load(Relaxed),"malformed":s.malformed.load(Relaxed),
            "publish_busy":s.publish_busy.load(Relaxed),"send_loss":s.send_loss.load(Relaxed),
            "socket_errors":s.socket_errors.load(Relaxed),"on_missing":"neutral"})
    }
}

impl Udp {
    pub fn spawn(local: SocketAddr, peer: SocketAddr, initial: &Snapshot) -> io::Result<Self> {
        Self::group(&[(local, peer)], std::slice::from_ref(initial))
    }

    /// One runtime thread for all seats. Each connection is restricted to a
    /// distinct loopback peer and has its own bounded inbox and snapshot pair.
    pub fn group(addresses: &[(SocketAddr, SocketAddr)], initial: &[Snapshot]) -> io::Result<Self> {
        if addresses.len() != initial.len()
            || !(1..=native_engine::simulation::MAX_PLAYERS).contains(&initial.len())
        {
            return Err(io::Error::other("invalid seat count"));
        }
        let mut peers = Vec::new();
        let mut jobs = Vec::new();
        for (i, (&(local, peer), snapshot)) in addresses.iter().zip(initial).enumerate() {
            if !local.ip().is_loopback()
                || !peer.ip().is_loopback()
                || peer.port() == 0
                || addresses[..i].iter().any(|a| a.1 == peer)
                || addresses.iter().any(|a| a.0 == peer)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "distinct loopback endpoints required",
                ));
            }
            let socket = std::net::UdpSocket::bind(local)?;
            let local = socket.local_addr()?;
            socket.connect(peer)?;
            socket.set_nonblocking(true)?;
            let (send, frames) = pair([snapshot.clone(), snapshot.clone()]);
            let (input, recv) = bounded(WINDOW * 2);
            let (stop, shutdown) = bounded(1);
            let losses = Arc::new(Losses::default());
            peers.push(Peer {
                losses: losses.clone(),
                send,
                recv,
                stop,
                local,
            });
            jobs.push(serve(socket, frames, input, shutdown, losses));
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()?;
        let handle = thread::Builder::new()
            .name("local-udp".into())
            .spawn(move || {
                rt.block_on(async move {
                    let mut workers = tokio::task::JoinSet::new();
                    for job in jobs {
                        workers.spawn(job);
                    }
                    while let Some(done) = workers.join_next().await {
                        done.map_err(io::Error::other)??;
                    }
                    Ok(())
                })
            })?;
        Ok(Self {
            peers,
            handle: Some(handle),
        })
    }
    pub fn peers(&self) -> &[Peer] {
        &self.peers
    }
    pub fn local_addr(&self) -> SocketAddr {
        self.peers[0].local_addr()
    }
    pub fn drain(&self, tick: u64, inbox: &mut Inbox) {
        self.peers[0].drain(tick, inbox)
    }
    pub fn publish(&self, snapshot: &Snapshot) -> bool {
        self.peers[0].publish(snapshot)
    }
    pub fn finish(&mut self) -> io::Result<()> {
        self.stop_and_join(Vec::new())
    }
    pub fn finish_with(&mut self, last: Snapshot) -> io::Result<()> {
        self.finish_all(vec![last])
    }
    pub fn finish_all(&mut self, last: Vec<Snapshot>) -> io::Result<()> {
        if last.len() != self.peers.len() {
            return Err(io::Error::other("missing final snapshot"));
        }
        self.stop_and_join(last)
    }
    fn stop_and_join(&mut self, last: Vec<Snapshot>) -> io::Result<()> {
        if let Some(handle) = self.handle.take() {
            let mut frames = last.into_iter();
            for peer in &self.peers {
                let _ = peer.stop.try_send(frames.next());
            }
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
    shutdown: Receiver<Option<Snapshot>>,
    losses: Arc<Losses>,
) -> io::Result<()> {
    let socket = tokio::net::UdpSocket::from_std(socket)?;
    let mut incoming = [0; DATAGRAM + 1];
    let mut outgoing = [0; DATAGRAM];
    let mut timer = tokio::time::interval(Duration::from_millis(4));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        match shutdown.try_recv() {
            Ok(final_frame) => {
                // No subsequent publish is possible after stop. Honour
                // already accepted events before sending the final state.
                for _ in 0..2 {
                    let Some(n) = frames.try_read(|s| State::encode(s, &mut outgoing)) else {
                        break;
                    };
                    final_send(
                        socket.send(&outgoing[..n?]),
                        &losses,
                        Duration::from_millis(100),
                    )
                    .await?;
                }
                if let Some(frame) = final_frame {
                    let n = State::encode(&frame, &mut outgoing)?;
                    final_send(
                        socket.send(&outgoing[..n]),
                        &losses,
                        Duration::from_millis(100),
                    )
                    .await?;
                }
                return Ok(());
            }
            Err(crossbeam_channel::TryRecvError::Disconnected) => return Ok(()),
            Err(crossbeam_channel::TryRecvError::Empty) => {}
        }
        // Never allow a busy peer to monopolize shutdown or snapshot delivery.
        for _ in 0..WINDOW {
            match socket.try_recv(&mut incoming) {
                Ok(n) => {
                    if let Some(msg) = Input::decode(&incoming[..n]) {
                        if input.try_send(msg).is_err() {
                            losses.input_full.fetch_add(1, Relaxed);
                        }
                    } else {
                        losses.malformed.fetch_add(1, Relaxed);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionRefused
                    ) || e.raw_os_error() == Some(10040) =>
                {
                    losses.socket_errors.fetch_add(1, Relaxed);
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        // The channel owns two slots. Bound work even if both are
        // continuously refilled while the socket is draining.
        for _ in 0..2 {
            let Some(bytes) = frames.try_read(|s| State::encode(s, &mut outgoing)) else {
                break;
            };
            check_send(socket.try_send(&outgoing[..bytes?]), &losses)?;
        }
    }
}

async fn final_send(
    send: impl std::future::Future<Output = io::Result<usize>>,
    losses: &Losses,
    limit: Duration,
) -> io::Result<()> {
    match tokio::time::timeout(limit, send).await {
        Ok(result) => check_send(result, losses),
        Err(_) => {
            losses.send_loss.fetch_add(1, Relaxed);
            Ok(())
        }
    }
}
fn check_send(result: io::Result<usize>, losses: &Losses) -> io::Result<()> {
    match result {
        Ok(_) => Ok(()),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::ConnectionRefused
            ) =>
        {
            losses.send_loss.fetch_add(1, Relaxed);
            Ok(())
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::{life::Life, stance::PlayerStance};
    fn snapshot() -> Snapshot {
        Snapshot {
            binding: None,
            tick: 42,
            position: [0.; 3],
            velocity: [0.; 3],
            stance: PlayerStance::Stand,
            climbing: false,
            vitals: Life::default().vitals(),
            ground: None,
            held: None,
            using: None,
            gesture: None,
            revision: 0,
        }
    }
    #[test]
    fn final_timeout_counts_once_in_the_same_report_as_a_network_loss() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut endpoint = Udp::spawn(
            "127.0.0.1:0".parse().unwrap(),
            socket.local_addr().unwrap(),
            &snapshot(),
        )
        .unwrap();
        endpoint.finish().unwrap();
        let peer = &endpoint.peers()[0];
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(final_send(
            std::future::pending(),
            &peer.losses,
            Duration::ZERO,
        ))
        .unwrap();
        for _ in 0..2 {
            let report = peer.diagnostics(0, &Inbox::default());
            assert_eq!(report["send_loss"], 1);
            assert_eq!(report["socket_errors"], 0);
        }
    }
    #[test]
    fn two_accepted_updates_survive_the_final_snapshot() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut endpoint = Udp::spawn(
            "127.0.0.1:0".parse().unwrap(),
            socket.local_addr().unwrap(),
            &snapshot(),
        )
        .unwrap();
        let mut frame = snapshot();
        for tick in 43..=44 {
            frame.tick = tick;
            assert!(endpoint.publish(&frame));
        }
        frame.tick = 45;
        endpoint.finish_with(frame).unwrap();
        let mut b = [0; DATAGRAM];
        for expected in 43..=45 {
            let n = socket.recv(&mut b).unwrap();
            let doc: serde_json::Value = serde_json::from_slice(&b[..n]).unwrap();
            assert_eq!(doc["snapshot"]["tick"], expected);
        }
    }

    #[test]
    fn shutdown_sends_a_single_tick_even_before_the_first_poll() {
        for explicit in [false, true] {
            let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut last = snapshot();
            let mut endpoint = Udp::spawn(
                "127.0.0.1:0".parse().unwrap(),
                socket.local_addr().unwrap(),
                &last,
            )
            .unwrap();
            last.tick += 1;
            if explicit {
                endpoint.finish_with(last).unwrap();
            } else {
                assert!(endpoint.publish(&last));
                endpoint.finish().unwrap();
            }
            let mut b = [0; DATAGRAM];
            let (n, src) = socket.recv_from(&mut b).unwrap();
            assert_eq!(src, endpoint.local_addr());
            let v: serde_json::Value = serde_json::from_slice(&b[..n]).unwrap();
            assert_eq!(v["snapshot"]["tick"], 43);
        }
    }
    #[test]
    fn loopback_rejects_foreign_data_and_returns_a_versioned_snapshot() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let start = snapshot();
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
        assert_eq!(v["version"], crate::protocol::VERSION);
        assert_eq!(v["snapshot"]["tick"], 42);
        endpoint.finish().unwrap();
        endpoint.finish().unwrap();
    }
}
