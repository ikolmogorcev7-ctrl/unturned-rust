//! Exercise the real serializers and the same host as the UDP adapter.
//! Time here is controlled by the test. No wall clock or window is involved.
#[path = "support/transit.rs"]
mod transit;
use native_engine::{
    Simulator,
    simulation::{Command, PlayerId, Presses},
};
use native_host::{
    network::{Change, Connection, Contract, Receipt, Reply, Request, Room},
    protocol::DATAGRAM,
    session_save::group::Binding,
};
use transit::{
    Direction::{ToClient, ToHost},
    Transit,
};

fn command(i: usize, tick: u64) -> Command {
    let mut presses = Presses::default();
    if tick == 30 {
        presses.primary = true;
        presses.primary_released = true;
        presses.hand = Some(i as u32 + 2);
    }
    Command {
        slot: (tick == 1).then_some(3),
        axes: if (8..=20).contains(&tick) || tick == 45 {
            [if i.is_multiple_of(2) { 1000 } else { -1000 }, 0]
        } else {
            [0, 0]
        },
        presses: Some(presses),
        ..Default::default()
    }
}
fn encode(r: Request) -> Vec<u8> {
    let mut bytes = [0; DATAGRAM];
    let len = r.encode(&mut bytes).unwrap();
    bytes[..len].to_vec()
}

#[test]
fn reordered_datagrams_equal_direct_play_on_two_and_eight_seats() {
    let source = flask_source();
    let b = Binding::new(&source).unwrap();
    let sim = Simulator::new(2).unwrap();
    const END: u64 = 180;
    for n in [2, 8] {
        let ids = (0..n)
            .map(|i| PlayerId::new(500 - i as u64 * 3).unwrap())
            .collect::<Vec<_>>();
        let mut reference = b.start(&ids, n).unwrap();
        let mut room =
            Room::new(b.start_in(&ids, n, None).unwrap(), 10.try_into().unwrap()).unwrap();
        let mut clients = ids
            .iter()
            .map(|&id| {
                let mut c = Connection::new(id, Contract::from_bytes(&source, None)).unwrap();
                for _ in 0..2 {
                    let request = c.handshake().unwrap();
                    c.receive(room.receive(id, request).unwrap());
                }
                assert_eq!(c.link().unwrap().player, id);
                c
            })
            .collect::<Vec<_>>();
        let mut network = Transit::new(256);
        let mut copies = 0;
        let mut late = 0;
        let mut pressed = 0;
        // The first two commands are already staged. Send later commands
        // three steps ahead. The third copy of some commands arrives late.
        for (i, c) in clients.iter().enumerate() {
            for t in 1..=2 {
                let m = encode(c.play(t, command(i, t)).unwrap());
                network.send(0, i, ToHost, m, &[0]).unwrap();
            }
        }
        for now in 0..=END + 7 {
            let target = now + 3;
            if target <= END {
                for (i, c) in clients.iter().enumerate() {
                    let delays: &[u64] = match target {
                        30 | 45 => &[],
                        _ if target.is_multiple_of(3) => &[2, 2, 5],
                        _ if target % 3 == 1 => &[0],
                        _ => &[1],
                    };
                    let r = encode(c.play(target, command(i, target)).unwrap());
                    network.send(now, i, ToHost, r, delays).unwrap();
                    if now == 29 {
                        // The first tap was lost. This resend arrives twice
                        // before the deadline. The receipt is then lost.
                        let retry = encode(c.play(30, command(i, 30)).unwrap());
                        network.send(now, i, ToHost, retry, &[0, 0, 3]).unwrap();
                    }
                }
            }
            for d in network.drain(now).unwrap() {
                let i = d.seat;
                match d.direction {
                    ToHost => {
                        let cmd = Request::decode(&d.payload).unwrap();
                        let reply = room.receive(ids[i], cmd).unwrap();
                        let Reply::Received { result, tick, .. } = reply else {
                            panic!("route closed")
                        };
                        match result {
                            Receipt::Accepted => pressed += usize::from(tick == 30),
                            Receipt::Late => late += 1,
                            Receipt::Duplicate => copies += 1,
                            other => panic!("unexpected {other:?}"),
                        }
                        let mut buf = [0; DATAGRAM];
                        let len = reply.encode(&mut buf).unwrap();
                        let delays: &[u64] = if tick == 30 && now == 29 {
                            &[]
                        } else if tick.is_multiple_of(2) {
                            &[3, 1]
                        } else {
                            &[1]
                        };
                        network
                            .send(now, i, ToClient, buf[..len].to_vec(), delays)
                            .unwrap();
                    }
                    ToClient => {
                        let clock = clients[i].host_tick();
                        let ack = Reply::decode(&d.payload).unwrap();
                        assert!(matches!(clients[i].receive(ack), Change::Receipt { .. }));
                        assert!(
                            clients[i].host_tick() >= clock && clients[i].host_tick() <= Some(now)
                        );
                    }
                }
            }
            if now >= END {
                continue;
            }
            let tick = now + 1;
            // Deliberately lose *all* copies of one movement. The result
            // must match no axes and must not retry the earlier click.
            let expected = (0..n)
                .map(|i| {
                    let mut c = command(i, tick);
                    if tick == 45 {
                        c.axes = [0, 0];
                    }
                    c
                })
                .collect::<Vec<_>>();
            reference.step(&sim, tick, &expected).unwrap();
            room.step(&sim).unwrap();
            let game = room.active().game();
            let bytes = |r: &native_engine::simulation::Roster| {
                serde_json::to_vec(&r.freeze().unwrap()).unwrap()
            };
            assert!(bytes(&reference) == bytes(game), "diverged at {tick}/{n}");
            for i in 0..n {
                let s = game.snapshot(i).unwrap();
                assert_eq!(s.using, (34..173).contains(&tick).then_some(2 + i as u32));
                assert_eq!(s.revision, u64::from(tick >= 34));
            }
        }
        assert_eq!(network.pending(), 0);
        assert_eq!(pressed, n);
        assert_eq!((copies, late), (n * 59, n * 59));
    }
}

#[path = "local_room/aim.rs"]
mod aim;
#[path = "local_room/events.rs"]
mod events;
#[path = "local_room/hand.rs"]
mod hand;
#[path = "local_room/predicted.rs"]
mod predicted;
#[path = "local_room/process.rs"]
mod process;
#[path = "local_room/views.rs"]
mod views;

fn flask_source() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":337,"size":[2,2],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}},
            "ground":{"half":[0.05,0.05,0.05],"center":[0,0,0],"height":0.18,"pivot":[0,0,0]}}],
        "items":[{"id":2,"kind":337,"water":2,"place":{"page":2,"cell":[0,0]}}],
        "shortcuts":[null,2,null,null,null,null,null,null]
    }))
    .unwrap()
}
