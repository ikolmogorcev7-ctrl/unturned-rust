use super::*;
use sha2::{Digest, Sha256};
use std::fs;

#[test]
fn the_exact_map_is_negotiated_and_a_failed_transition_consumes_no_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut profile: serde_json::Value = serde_json::from_slice(&rules()).unwrap();
    profile["geometry"] = json!({"spawn":[127.,0.,1.],
        "terrain":{"origin":[0.,0.],"spacing":64.,"dimensions":[9,3],"heights":vec![0.;27]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    let source = serde_json::to_vec(&profile).unwrap();
    let key = json!({"x":35,"y":32});
    let region = serde_json::to_vec(&json!({"schema":1,"key":key,"colliders":[]})).unwrap();
    let manifest = serde_json::to_vec(&json!({"schema":1,"regions":[{"key":key,
        "sha256":Sha256::digest(&region).to_vec()}]}))
    .unwrap();
    let index = dir.path().join("index.json");
    fs::write(&index, &manifest).unwrap();
    let binding = Binding::new(&source).unwrap();
    let active = binding.start_in(&ids(), 2, Some(&index)).unwrap();
    let mut room = Room::new(active, NonZeroU64::new(2).unwrap()).unwrap();
    let other = [manifest.clone(), b" ".to_vec()].concat();
    for bad in [None, Some(other.as_slice())] {
        let mut c = Connection::new(ids()[0], Contract::from_bytes(&source, bad)).unwrap();
        assert_eq!(
            c.receive(transfer(&mut room, ids()[0], c.handshake().unwrap())),
            Change::Refused(Refusal::Regions)
        );
    }
    let peers = ids().map(|id| {
        let mut c = Connection::new(id, Contract::from_bytes(&source, Some(&manifest))).unwrap();
        assert_eq!(
            c.receive(transfer(&mut room, id, c.handshake().unwrap())),
            Change::Offered
        );
        assert!(matches!(
            c.receive(transfer(&mut room, id, c.handshake().unwrap())),
            Change::Joined { tick: 0, .. }
        ));
        c
    });
    let sim = Simulator::new(2).unwrap();
    let right = Command {
        axes: [1000, 0],
        ..neutral()
    };
    for tick in 1..=14 {
        assert_eq!(
            push(&mut room, &peers[0], tick, neutral()),
            Receipt::Accepted
        );
        assert_eq!(push(&mut room, &peers[1], tick, right), Receipt::Accepted);
        room.step(&sim).unwrap();
    }
    assert!(room.active().game().snapshot(1).unwrap().position[0] > 128.);
    let commands = [
        right,
        Command {
            axes: [-1000, 0],
            ..neutral()
        },
    ];
    for (peer, cmd) in peers.iter().zip(commands) {
        assert_eq!(push(&mut room, peer, 15, cmd), Receipt::Accepted);
    }
    let prev = frozen(&room);
    let error = room.step(&sim).unwrap_err();
    assert!(error.to_string().contains("35-32"), "{error}");
    assert_eq!(room.active().game().tick(), 14);
    assert_eq!(prev, frozen(&room));
    for (peer, cmd) in peers.iter().zip(commands) {
        assert_eq!(push(&mut room, peer, 15, cmd), Receipt::Duplicate);
        assert_eq!(push(&mut room, peer, 15, neutral()), Receipt::Conflict);
    }
    fs::write(dir.path().join("35-32.json"), region).unwrap();
    room.step(&sim).unwrap();
    let game = room.active().game();
    assert_eq!(game.tick(), 15);
    for (peer, id) in peers.iter().zip(ids()) {
        assert_eq!(room.link(id), peer.link());
    }
    assert!(game.snapshot(0).unwrap().position[0] > 127.);
    assert!(game.snapshot(1).unwrap().position[0] < 128.);
    room.step(&sim).unwrap();
    assert!(ids().into_iter().all(|id| room.link(id).is_none()));
    room.finish().unwrap();
}
