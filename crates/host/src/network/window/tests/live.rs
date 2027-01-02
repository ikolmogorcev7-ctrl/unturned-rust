//! Wall-clock evidence is deliberately kept separate from deterministic
//! delivery tests. A busy runner can delay either host or client thread.
use super::*;
use crate::network::{LocalHost, Route};
use native_engine::life::WaterKind;
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

fn connect() -> (LocalHost, [WindowLink; 2], [SocketAddr; 2]) {
    let source = rules();
    let scenario = Arc::new(Scenario::load(&source).unwrap());
    let active = Binding::new(&source)
        .unwrap()
        .start_in(&ids(), 2, None)
        .unwrap();
    let room = Room::new(active, 60.try_into().unwrap()).unwrap();
    let listen: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let sockets = ids().map(|_| UdpSocket::bind(listen).unwrap());
    let routes: [_; 2] = std::array::from_fn(|i| Route {
        player: ids()[i],
        listen,
        peer: sockets[i].local_addr().unwrap(),
    });
    let host = LocalHost::bind(room, &routes).unwrap();
    let mut slot = 0;
    let peers = sockets.map(|socket| {
        let id = ids()[slot];
        slot += 1;
        let local = LocalPlayer::connect(
            socket,
            host.local_addr(id).unwrap(),
            id,
            scenario.clone(),
            None,
        )
        .unwrap();
        WindowLink::start(local).unwrap()
    });
    (host, peers, routes.map(|r| r.peer))
}

fn delay(start: Instant, t: u64) {
    thread::sleep(clock::deadline(t).saturating_sub(start.elapsed()));
}

#[test]
#[ignore = "two live loopback connections and real 60 Hz clock"]
fn slow_display_does_not_set_the_udp_or_player_tick_rate() {
    let (mut host, clients, _) = connect();
    let sim = Simulator::new(1).unwrap();
    let mut draws = [0; 2];
    let mut observed = [0; 2];
    let mut last = [0_f32; 2];
    let start = Instant::now();
    for t in 0..195 {
        delay(start, t);
        for (seat, rate) in [8, 12].into_iter().enumerate() {
            if t * rate < draws[seat] * 60 {
                continue;
            }
            draws[seat] += 1;
            match clients[seat].status() {
                Status::Loading { .. } => assert!(t < 30),
                Status::Playing(f) => {
                    assert_eq!(f.image.local().id, ids()[seat]);
                    assert!(f.host_tick >= observed[seat]);
                    observed[seat] = f.host_tick;
                    let moving = (30..150).contains(&t);
                    let dir = if seat == 0 { 1000 } else { -1000 };
                    let cmd = Command {
                        axes: [if moving { dir } else { 0 }, 0],
                        ..neutral()
                    };
                    clients[seat].submit(&f.image, cmd).unwrap();
                }
                Status::Closed(reason) => panic!("closed {reason:?}"),
                Status::Failed(error) => panic!("{error}"),
            }
        }
        let behind = clock::due(start.elapsed(), t, 2).steps > 0;
        host.poll_before_step(behind).unwrap();
        host.step(&sim).unwrap();
        for (seat, previous) in last.iter_mut().enumerate() {
            let x = host.room().active().game().snapshot(seat).unwrap().position[0];
            if (45..145).contains(&t) {
                let distance = (x - *previous) * if seat == 0 { 1. } else { -1. };
                assert!(
                    (distance - 0.075).abs() < 0.00001,
                    "seat {seat}, t {t}, delta {distance}"
                );
            }
            *previous = x;
        }
    }
    let joining = clients.map(|link| thread::spawn(move || link.finish()));
    let until = Instant::now() + Duration::from_secs(2);
    while joining.iter().any(|j| !j.is_finished()) {
        assert!(Instant::now() < until, "disconnect took too long");
        host.poll().unwrap();
        thread::sleep(Duration::from_millis(1));
    }
    for (seat, worker) in joining.into_iter().enumerate() {
        let report = worker.join().unwrap().unwrap();
        println!(
            "slot {seat} draws {} x {} last host {} {report:?}",
            draws[seat], last[seat], observed[seat]
        );
        assert_eq!(report.end, End::Closed);
        assert!(report.polls > 170 && report.delivery.accepted > 165);
        assert!(last[seat].abs() > 8.5 && last[seat].abs() < 9.5);
        assert!(host.room().link(ids()[seat]).is_none());
    }
    host.finish().unwrap();
}

#[test]
#[ignore = "real disappearance of two loopback endpoints during play"]
fn worker_ends_without_a_closed_reply_when_no_clock_is_advancing() {
    let (mut host, clients, endpoints) = connect();
    let sim = Simulator::new(1).unwrap();
    let start = Instant::now();
    for t in 0..75 {
        delay(start, t);
        host.poll().unwrap();
        if t == 20 {
            for link in &clients {
                let Status::Playing(f) = link.status() else {
                    panic!("no initial player")
                };
                link.submit(
                    &f.image,
                    Command {
                        slot: Some(3),
                        ..neutral()
                    },
                )
                .unwrap();
            }
        }
        host.step(&sim).unwrap();
    }
    let missing = UdpSocket::bind("127.0.0.1:0").unwrap();
    let scenario = Arc::new(Scenario::load(&rules()).unwrap());
    let unavailable = WindowLink::start(
        LocalPlayer::connect(
            UdpSocket::bind("127.0.0.1:0").unwrap(),
            missing.local_addr().unwrap(),
            ids()[0],
            scenario.clone(),
            None,
        )
        .unwrap(),
    )
    .unwrap();
    let mut previous = Vec::new();
    for link in &clients {
        let Status::Playing(f) = link.status() else {
            panic!("missing frame before host silence")
        };
        let local = f.image.local();
        let id = local.actor().ready_target(&local.life).unwrap();
        assert_eq!(
            local.actor().state.item(id).unwrap().water,
            WaterKind::Salty
        );
        previous.push(f.image.clone());
        link.submit(
            &f.image,
            Command {
                axes: [1000, 0],
                primary: true,
                ..neutral()
            },
        )
        .unwrap();
    }
    // Leave the sockets alive, but no more polls from the host.
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        if clients
            .iter()
            .chain([&unavailable])
            .all(|l| matches!(l.status(), Status::Closed(End::TimedOut)))
        {
            break;
        }
        assert!(Instant::now() < until, "connection never expired");
        thread::sleep(Duration::from_millis(20));
    }
    let failed = unavailable.finish().unwrap();
    assert_eq!(failed.end, End::TimedOut);
    assert_eq!(failed.delivery, Delivery::default());
    for link in clients {
        let report = link.finish().unwrap();
        println!("clock stopped at 75, {report:?}");
        assert_eq!(report.end, End::TimedOut);
    }
    // Expire the original leases. Do not empty the incoming UDP queues:
    // old input and pulls must not initialize a new connection.
    for _ in 0..60 {
        host.step(&sim).unwrap();
    }
    let mut count = 0;
    let fresh = endpoints.map(|addr| {
        let id = ids()[count];
        count += 1;
        assert!(host.room().link(id).is_none());
        let local = LocalPlayer::connect(
            UdpSocket::bind(addr).unwrap(),
            host.local_addr(id).unwrap(),
            id,
            scenario.clone(),
            None,
        )
        .unwrap();
        WindowLink::start(local).unwrap()
    });
    let start = Instant::now();
    for t in 0..115 {
        delay(start, t);
        host.poll().unwrap();
        if t == 60 {
            for (i, link) in fresh.iter().enumerate() {
                let Status::Playing(f) = link.status() else {
                    panic!("missing state after reconnection")
                };
                assert_ne!(f.image.link(), previous[i].link());
                assert_eq!(f.image.local().id, ids()[i]);
                assert!(f.image.local().tick >= 135);
                let local = f.image.local();
                let id = previous[i].local().actor().held().unwrap();
                assert_eq!(local.actor().ready_target(&local.life), Some(id));
                assert_eq!(
                    local.actor().state.item(id).unwrap().water,
                    WaterKind::Salty
                );
                assert_eq!(
                    link.submit(&previous[i], actions::tap(true))
                        .unwrap_err()
                        .kind(),
                    io::ErrorKind::NotConnected
                );
                link.submit(
                    &f.image,
                    Command {
                        jump: true,
                        ..neutral()
                    },
                )
                .unwrap();
            }
        }
        if t == 75 {
            for link in &fresh {
                let Status::Playing(frame) = link.status() else {
                    panic!("new link closed")
                };
                link.submit(&frame.image, actions::tap(true)).unwrap();
            }
        }
        host.step(&sim).unwrap();
        for (seat, old) in previous.iter().enumerate() {
            let state = host.room().active().game().snapshot(seat).unwrap();
            assert_eq!(state.position[0], 0.);
            let id = old.local().actor().held();
            assert_eq!(state.held, id);
            if t <= 75 {
                assert_eq!(state.revision, 0);
                assert!(state.using.is_none());
            } else if t >= 95 {
                assert_eq!(state.revision, 1);
                assert_eq!(state.using, id);
            }
            if t == 80 {
                assert!(state.position[1] > 0.3);
            }
        }
    }
    for (i, link) in fresh.iter().enumerate() {
        let Status::Playing(frame) = link.status() else {
            panic!("missing final image")
        };
        let id = previous[i].local().actor().held().unwrap();
        let item = frame.image.local().actor().state.item(id).unwrap();
        assert_eq!(item.water, WaterKind::Empty);
        println!("seat {i} only the fresh tap spent {id}");
    }
    let joining = fresh.map(|link| thread::spawn(move || link.finish()));
    let until = Instant::now() + Duration::from_secs(2);
    while joining.iter().any(|j| !j.is_finished()) {
        assert!(Instant::now() < until);
        host.poll().unwrap();
        thread::sleep(Duration::from_millis(1));
    }
    for worker in joining {
        let report = worker.join().unwrap().unwrap();
        println!("reconnected on the same endpoint, {report:?}");
        assert_eq!(report.end, End::Closed);
    }
    host.finish().unwrap();
}
