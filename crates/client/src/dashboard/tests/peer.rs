//! Drive the same local game link as the window without a socket or render loop.
//! The caller decides which turns to receive and which images to display.
use native_engine::{
    Simulator,
    inventory::actor::Scenario,
    simulation::{Command, PlayerId, Presses},
};
use native_host::{
    network::{Change, Connection, Contract, Mirror, Progress, Receipt, Reply, Room, SeatImage},
    protocol::DATAGRAM,
    session_save::group::Binding,
};
use std::sync::Arc;

struct Endpoint {
    connection: Connection,
    mirror: Mirror,
}

pub(crate) struct Pair {
    room: Room,
    sim: Simulator,
    endpoints: [Endpoint; 2],
}

impl Pair {
    pub fn new(source: &[u8]) -> Self {
        let ids = [500, 101].map(|n| PlayerId::new(n).unwrap());
        let game = Binding::new(source)
            .unwrap()
            .start_in(&ids, 2, None)
            .unwrap();
        let mut room = Room::new(game, 600.try_into().unwrap()).unwrap();
        let rules = Arc::new(Scenario::load(source).unwrap());
        let endpoints = ids.map(|id| {
            let mut connection = Connection::new(id, Contract::from_bytes(source, None)).unwrap();
            let reply = room.receive(id, connection.handshake().unwrap()).unwrap();
            assert_eq!(connection.receive(reply), Change::Offered);
            let reply = room.receive(id, connection.handshake().unwrap()).unwrap();
            assert!(matches!(connection.receive(reply), Change::Joined { .. }));
            let mirror = Mirror::new(&mut connection, rules.clone()).unwrap();
            Endpoint { connection, mirror }
        });
        Self {
            room,
            endpoints,
            sim: Simulator::new(1).unwrap(),
        }
    }

    pub fn play(&mut self, seat: usize, cmd: Command) {
        let client = &self.endpoints[seat].connection;
        let id = client.link().unwrap().player;
        let at = self.room.active().game().tick() + 1;
        let req = client.play(at, cmd).unwrap();
        let reply = self.room.receive(id, req).unwrap();
        assert!(
            matches!(reply, Reply::Received { tick, result: Receipt::Accepted, .. } if tick == at)
        );
    }

    pub fn step(&mut self) {
        self.room.step(&self.sim).unwrap();
    }

    pub fn receive(&mut self, seat: usize) -> SeatImage {
        let Endpoint { connection, mirror } = &mut self.endpoints[seat];
        let id = connection.link().unwrap().player;
        let mut request = [0; DATAGRAM];
        let mut response = [0; DATAGRAM];
        for _ in 0..=u16::MAX {
            let part = mirror.missing().next().unwrap();
            let n = mirror.pull(connection, part, &mut request).unwrap();
            let n = self
                .room
                .datagram(id, &request[..n], &mut response)
                .unwrap()
                .unwrap();
            match mirror.receive(connection, &response[..n]).unwrap() {
                Progress::Unchanged => {}
                Progress::Control(_) => panic!("missing requested state"),
                Progress::Installed(_) => {
                    let picture = mirror.snapshot().unwrap();
                    assert_eq!(picture.local().tick, self.room.active().game().tick());
                    return picture;
                }
            }
        }
        panic!("no complete picture")
    }
}

pub(crate) fn neutral() -> Command {
    Command {
        presses: Some(Presses::default()),
        ..Command::default()
    }
}
