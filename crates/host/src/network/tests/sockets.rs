use super::*;
use std::{
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

fn pair() -> ([UdpSocket; 2], [Route; 2]) {
    let listen: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let sockets = ids().map(|_| UdpSocket::bind(listen).unwrap());
    let by_seat = std::array::from_fn(|i| Route {
        player: ids()[i],
        listen,
        peer: sockets[i].local_addr().unwrap(),
    });
    (sockets, by_seat)
}

fn send_bytes(host: &mut LocalHost, peer: &UdpSocket, data: &[u8]) -> Traffic {
    assert_eq!(peer.send(data).unwrap(), data.len());
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        let result = host.poll().unwrap();
        if result.received != 0 {
            return result;
        }
        assert!(Instant::now() < until, "missing loopback request");
        std::thread::yield_now();
    }
}

fn exchange(host: &mut LocalHost, peer: &UdpSocket, command: Request) -> Reply {
    let mut bytes = [0; DATAGRAM];
    let length = command.encode(&mut bytes).unwrap();
    assert_eq!(
        send_bytes(host, peer, &bytes[..length]),
        Traffic {
            received: 1,
            replies: 1,
            ..Traffic::default()
        }
    );
    let received = peer.recv(&mut bytes).unwrap();
    Reply::decode(&bytes[..received]).unwrap()
}

#[test]
fn assigned_ports_drive_only_their_own_seats_on_actual_loopback() {
    let (peers, mut routes) = pair();
    routes.reverse();
    let mut host = LocalHost::bind(start(50), &routes).unwrap();
    let mut clients = ids().map(|id| Connection::new(id, contract()).unwrap());
    for (socket, id) in peers.iter().zip(ids()) {
        socket.connect(host.local_addr(id).unwrap()).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
    }
    let before = frozen(host.room());
    let remote = clients[1].handshake().unwrap();
    let refused = exchange(&mut host, &peers[0], remote);
    assert!(matches!(
        refused,
        Reply::Refused {
            reason: Refusal::Player,
            ..
        }
    ));
    for version in [1, 2] {
        let diagnostic = serde_json::to_vec(&Input {
            version,
            tick: 1,
            command: Command::default(),
        })
        .unwrap();
        assert!(Input::decode(&diagnostic).is_some());
        assert_eq!(
            send_bytes(&mut host, &peers[0], &diagnostic),
            Traffic {
                received: 1,
                malformed: 1,
                ..Traffic::default()
            }
        );
    }
    let mut padded = serde_json::to_vec(&remote).unwrap();
    padded.resize(DATAGRAM + 1, b' ');
    assert_eq!(Request::decode(&padded[..DATAGRAM]), Some(remote));
    assert_eq!(
        send_bytes(&mut host, &peers[1], &padded),
        Traffic {
            received: 1,
            malformed: 1,
            ..Traffic::default()
        }
    );
    assert_eq!(before, frozen(host.room()));
    for (i, c) in clients.iter_mut().enumerate() {
        let socket = &peers[i];
        let hello = c.handshake().unwrap();
        let offer = exchange(&mut host, socket, hello);
        // The first offer and first confirmation reply are not delivered to the game.
        let retry = exchange(&mut host, socket, c.handshake().unwrap());
        assert_eq!(offer, retry);
        assert_eq!(c.receive(retry), Change::Offered);
        let confirm = c.handshake().unwrap();
        let joined = exchange(&mut host, socket, confirm);
        assert_eq!(joined, exchange(&mut host, socket, c.handshake().unwrap()));
        assert_eq!(
            c.receive(joined),
            Change::Joined {
                tick: 0,
                window: WINDOW as u8
            }
        );
        let movement = Command {
            axes: [if i == 0 { 1000 } else { -1000 }, 0],
            ..neutral()
        };
        for (tick, result) in [
            (2, Receipt::Accepted),
            (1, Receipt::Accepted),
            (2, Receipt::Duplicate),
        ] {
            let reply = exchange(&mut host, socket, c.play(tick, movement).unwrap());
            assert_eq!(c.receive(reply), Change::Receipt { tick, result });
        }
        assert_eq!(
            c.receive(exchange(&mut host, socket, confirm)),
            Change::Ignored
        );
    }
    assert_eq!(before, frozen(host.room()));
    let sim = Simulator::new(1).unwrap();
    for t in 1..=2 {
        host.step(&sim).unwrap();
        let game = host.room().active().game();
        assert_eq!(game.tick(), t);
        let right = game.snapshot(0).unwrap().position[0];
        let left = game.snapshot(1).unwrap().position[0];
        assert!(right > 0. && left < 0.);
        assert_eq!(right, -left);
    }
    let stale = clients[0]
        .play(
            3,
            Command {
                axes: [0, 1000],
                ..neutral()
            },
        )
        .unwrap();
    let leaving = clients[0].leave().unwrap();
    let gone = exchange(&mut host, &peers[0], leaving);
    assert_eq!(clients[0].receive(gone), Change::Closed);
    clients[0] = Connection::new(ids()[0], contract()).unwrap();
    let c = &mut clients[0];
    assert_eq!(
        c.receive(exchange(&mut host, &peers[0], c.handshake().unwrap())),
        Change::Offered
    );
    assert_eq!(
        c.receive(exchange(&mut host, &peers[0], c.handshake().unwrap())),
        Change::Joined { tick: 2, window: 8 }
    );
    for old in [stale, leaving] {
        assert_eq!(
            c.receive(exchange(&mut host, &peers[0], old)),
            Change::Ignored
        );
    }
    let fresh = c.play(3, neutral()).unwrap();
    assert_eq!(
        c.receive(exchange(&mut host, &peers[0], fresh)),
        Change::Receipt {
            tick: 3,
            result: Receipt::Accepted
        }
    );
    host.step(&sim).unwrap();
    assert_eq!(
        host.room().active().game().snapshot(0).unwrap().position[2],
        0.
    );
    assert_eq!(host.room().link(ids()[1]), clients[1].link());
    host.finish().unwrap();
}

#[test]
fn fixed_routes_must_cover_the_whole_group_with_distinct_local_endpoints() {
    let (_peers, base) = pair();
    let mut wrong = base;
    wrong[1].player = wrong[0].player;
    let mut same = base;
    same[1].peer = same[0].peer;
    let mut empty = base;
    empty[0].peer.set_port(0);
    let mut wildcard = base;
    wildcard[1].listen = "0.0.0.0:0".parse().unwrap();
    let mut mismatch = base;
    mismatch[1].listen = "[::1]:0".parse().unwrap();
    let mut crossed = base;
    crossed[1].listen = base[0].peer;
    for routes in [
        &base[..1],
        &wrong,
        &same,
        &empty,
        &wildcard,
        &mismatch,
        &crossed,
    ] {
        assert!(
            matches!(LocalHost::bind(start(50),routes),Err(err) if err.kind()==io::ErrorKind::InvalidInput)
        );
    }
}

fn read_frame(
    host: &mut LocalHost,
    peer: &UdpSocket,
    c: &mut Connection,
    m: &mut Mirror,
) -> Applied {
    let mut skipped = false;
    let mut attempts = 0;
    for _ in 0..10 {
        let batch: Vec<_> = m.missing().take(6).collect();
        for part in batch {
            let mut raw = [0; DATAGRAM];
            let n = m.pull(c, part, &mut raw).unwrap();
            assert_eq!(send_bytes(host, peer, &raw[..n]).replies, 1);
            let len = peer.recv(&mut raw).unwrap();
            assert_eq!(raw[0], b'+');
            attempts += 1;
            if !skipped && part == 1 {
                skipped = true;
                continue;
            }
            let state = m.receive(c, &raw[..len]).unwrap();
            assert_eq!(m.receive(c, &raw[..len]).unwrap(), Progress::Unchanged);
            if let Progress::Installed(app) = state {
                assert!(skipped && attempts > 2);
                return app;
            }
        }
    }
    panic!("missing local view")
}

#[test]
fn separate_udp_clients_recover_a_missing_part_and_observe_the_same_private_turns_as_the_host() {
    use native_engine::inventory::actor::Scenario;
    use std::sync::Arc;
    let sim = Simulator::new(1).unwrap();
    let (peers, routes) = pair();
    let mut host = LocalHost::bind(start(50), &routes).unwrap();
    let mut clients = ids().map(|id| Connection::new(id, contract()).unwrap());
    for ((socket, c), id) in peers.iter().zip(&mut clients).zip(ids()) {
        socket.connect(host.local_addr(id).unwrap()).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        for _ in 0..2 {
            let reply = exchange(&mut host, socket, c.handshake().unwrap());
            c.receive(reply);
        }
        assert_eq!(c.link(), host.room().link(id));
    }
    let scene = Arc::new(Scenario::load(&rules()).unwrap());
    let mut mirrors = clients
        .each_mut()
        .map(|c| Mirror::new(c, scene.clone()).unwrap());
    for t in 0..=35 {
        if t != 0 {
            for (i, c) in clients.iter_mut().enumerate() {
                let mut cmd = input(host.room(), i);
                cmd.yaw = if i == 0 { 9000 } else { -9000 };
                cmd.slot = (t == 1).then_some(3);
                if t == 30 && i == 0 {
                    let edges = cmd.presses.as_mut().unwrap();
                    edges.primary = true;
                    edges.primary_released = true;
                }
                let reply = exchange(&mut host, &peers[i], c.play(t, cmd).unwrap());
                // Both copies of the receipt can be lost. The installed
                // gameplay outcome must stand on its own.
                if t == 30 && i == 0 {
                    let _ = exchange(&mut host, &peers[i], c.play(t, cmd).unwrap());
                } else {
                    assert_eq!(
                        c.receive(reply),
                        Change::Receipt {
                            tick: t,
                            result: Receipt::Accepted
                        }
                    );
                }
            }
            host.step(&sim).unwrap();
        }
        if !matches!(t, 0 | 1 | 30 | 33 | 34 | 35) {
            continue;
        }
        for (i, m) in mirrors.iter_mut().enumerate() {
            let change = read_frame(&mut host, &peers[i], &mut clients[i], m);
            assert_eq!(change.tick, t);
            assert_eq!(change.full, t == 0);
            let here = m.local().unwrap();
            assert_eq!(here.id, ids()[i]);
            assert_eq!(here.peers[0].id, ids()[1 - i]);
            let items = here.actor().state.items();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].id, i as u32 + 2);
            let expected = host.room().active().game().snapshot(i).unwrap();
            assert_eq!(here.tick, t);
            assert_eq!(here.player.position, expected.position);
            assert_eq!(here.actor().held(), expected.held);
            assert_eq!(here.actor().state.gameplay_revision(), expected.revision);
            let started = i == 0 && t >= 34;
            assert_eq!(expected.using, started.then_some(2));
            assert_eq!(
                items[0].water == native_engine::life::WaterKind::Empty,
                started
            );
        }
    }
    host.finish().unwrap();
}
