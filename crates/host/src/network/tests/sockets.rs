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
