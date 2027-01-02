use super::*;
use crate::{
    protocol::{DATAGRAM, Input},
    save::Writer,
    session_save::group::Binding,
};
use native_engine::{PlayerStance, camera::Shoulder, simulation::Presses};
use serde_json::json;

mod admission;
mod handoff;
mod sockets;
mod streaming;

pub(super) fn ids() -> [PlayerId; 2] {
    [500, 101].map(|n| PlayerId::new(n).unwrap())
}
pub(super) fn rules() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":337,"size":[2,2],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}},
            "ground":{"half":[0.05,0.05,0.05],"center":[0,0,0],"height":0.18,"pivot":[0,0,0]}}],
        "items":[{"id":2,"kind":337,"water":2,"place":{"page":2,"cell":[0,0]}}],
        "shortcuts":[null,2,null,null,null,null,null,null]
    }))
    .unwrap()
}
fn contract() -> Contract {
    Contract::from_bytes(&rules(), None)
}
fn start(n: u64) -> Room {
    let b = Binding::new(&rules()).unwrap();
    Room::new(b.start_in(&ids(), 2, None).unwrap(), n.try_into().unwrap()).unwrap()
}
// Both falls start in the same stance with the same deterministic input.
// The frozen life clocks at the two landings can therefore match exactly.
pub(super) fn high_spawn() -> Vec<u8> {
    let mut profile: serde_json::Value = serde_json::from_slice(&rules()).unwrap();
    profile["geometry"] = json!({"spawn":[0.,200.,0.],
       "terrain":{"origin":[-32.,-32.],"spacing":1.,"dimensions":[65,65],"heights":vec![0.;65*65]},
       "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    serde_json::to_vec(&profile).unwrap()
}

pub(super) fn neutral() -> Command {
    Command {
        presses: Some(Presses::default()),
        ..Command::default()
    }
}
pub(super) fn input(room: &Room, i: usize) -> Command {
    let mut request = neutral();
    request.presses.as_mut().unwrap().hand = room.active().game().snapshot(i).unwrap().held;
    request
}
fn transfer(room: &mut Room, id: PlayerId, request: Request) -> Reply {
    let mut buf = [0; DATAGRAM];
    let n = request.encode(&mut buf).unwrap();
    assert!(Input::decode(&buf[..n]).is_none());
    let req = Request::decode(&buf[..n]).unwrap();
    assert_eq!(request, req);
    let response = room.receive(id, req).unwrap();
    let n = response.encode(&mut buf).unwrap();
    assert_eq!(Reply::decode(&buf[..n]), Some(response));
    response
}
fn join(room: &mut Room, id: PlayerId) -> Connection {
    let mut c = Connection::new(id, contract()).unwrap();
    assert_eq!(
        c.receive(transfer(room, id, c.handshake().unwrap())),
        Change::Offered
    );
    assert!(c.play(1, neutral()).is_none());
    assert_eq!(
        c.receive(transfer(room, id, c.handshake().unwrap())),
        Change::Joined {
            tick: room.active().game().tick(),
            window: WINDOW as u8
        }
    );
    assert_eq!(c.link(), room.link(id));
    c
}
pub(super) fn push(room: &mut Room, c: &Connection, tick: u64, command: Command) -> Receipt {
    let link = c.link().unwrap();
    let Reply::Received {
        link: ack,
        tick: t,
        host_tick,
        result,
    } = transfer(room, link.player, c.play(tick, command).unwrap())
    else {
        panic!("missing command receipt")
    };
    assert_eq!(
        (link, tick, room.active().game().tick()),
        (ack, t, host_tick)
    );
    result
}
pub(super) fn frozen(room: &Room) -> Vec<u8> {
    serde_json::to_vec(&room.active().game().freeze().unwrap()).unwrap()
}

#[test]
fn agreement_includes_identity_control_camera_and_both_inputs() {
    let mut room = start(12);
    let [a, b] = ids();
    let old = frozen(&room);
    let wrong_bytes = [rules(), b" ".to_vec()].concat();
    let normal = contract();
    for (who, what, why) in [
        (b, normal, Refusal::Player),
        (
            a,
            Contract {
                version: 2,
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                version: 3, // Previous requests did not identify a release.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                camera: 1, // Cannot preserve the view on a commanded idle turn.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                buttons: 1, // Unconditional hand toggles and no draw-time check.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                buttons: 0,
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                tick_hz: 30,
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                state: 3, // No per-connection count for changes of controls.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                state: 4, // No appearance tick on a loose item.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                state: 5, // A replacement retained its old index and sometimes its key.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                version: 4, // No lifetime on a queued Enter.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                state: 8, // Cannot distinguish two deaths across a skipped life.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                state: 7, // Layout and last request do not describe pickup history.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                state: 6, // Only the most recent binding receipt.
                ..normal
            },
            Refusal::Format,
        ),
        (
            a,
            Contract {
                state: normal.state + 1,
                ..normal
            },
            Refusal::Format,
        ),
        (a, Contract::from_bytes(&wrong_bytes, None), Refusal::Rules),
        (
            a,
            Contract::from_bytes(&rules(), Some(b"{}")),
            Refusal::Regions,
        ),
    ] {
        let mut c = Connection::new(who, what).unwrap();
        let reply = transfer(&mut room, a, c.handshake().unwrap());
        assert_eq!(c.receive(reply), Change::Refused(why));
        assert!(c.handshake().is_none());
        assert_eq!(room.link(a), None);
        assert_eq!(old, frozen(&room));
    }
    let valid = join(&mut room, a);
    let mut other = Connection::new(a, normal).unwrap();
    assert_eq!(
        other.receive(transfer(&mut room, a, other.handshake().unwrap())),
        Change::Refused(Refusal::Busy)
    );
    assert_eq!(valid.link(), room.link(a));
    let b = Binding::new(&rules()).unwrap();
    assert!(Room::new(b.start_in(&[], 2, None).unwrap(), a).is_err());
}

#[test]
fn retries_are_idempotent_and_never_admit_gameplay_before_confirmation() {
    let mut room = start(20);
    let id = ids()[0];
    let mut c = Connection::new(id, contract()).unwrap();
    let hello = c.handshake().unwrap();
    let offer = transfer(&mut room, id, hello);
    let Reply::Offer { link, .. } = offer else {
        panic!()
    };
    assert_eq!(transfer(&mut room, id, hello), offer);
    assert_eq!(c.receive(offer), Change::Offered);
    assert_eq!(c.receive(offer), Change::Ignored);
    let first = Command {
        axes: [0, 1000],
        ..neutral()
    };
    let play = Request::Play {
        respawned_at: None,
        link,
        tick: 1,
        command: first,
    };
    assert_eq!(transfer(&mut room, id, play), Reply::Closed { link });
    let confirm = c.handshake().unwrap();
    let joined = transfer(&mut room, id, confirm);
    assert_eq!(transfer(&mut room, id, confirm), joined);
    assert_eq!(c.receive(joined), Change::Joined { tick: 0, window: 8 });
    assert_eq!(push(&mut room, &c, 1, first), Receipt::Accepted);
    assert_eq!(transfer(&mut room, id, hello), offer);
    assert_eq!(c.receive(transfer(&mut room, id, confirm)), Change::Ignored);
    assert_eq!(push(&mut room, &c, 1, first), Receipt::Duplicate);
    assert_eq!(push(&mut room, &c, 1, neutral()), Receipt::Conflict);
    assert_eq!(push(&mut room, &c, 9, neutral()), Receipt::Early);
    assert_eq!(push(&mut room, &c, 8, neutral()), Receipt::Accepted);
    assert_eq!(push(&mut room, &c, 3, neutral()), Receipt::Accepted);
    assert_eq!(push(&mut room, &c, 2, neutral()), Receipt::Accepted);
    for command in [
        Command::default(),
        Command {
            axes: [1001, 0],
            ..neutral()
        },
    ] {
        assert!(c.play(4, command).is_none());
        assert_eq!(
            transfer(
                &mut room,
                id,
                Request::Play {
                    respawned_at: None,
                    link,
                    tick: 4,
                    command
                }
            ),
            Reply::Received {
                link,
                tick: 4,
                host_tick: 0,
                result: Receipt::Invalid
            }
        );
    }
    assert_eq!(push(&mut room, &c, 4, neutral()), Receipt::Accepted);
    assert_eq!(transfer(&mut room, ids()[1], play), Reply::Closed { link });
    room.step(&Simulator::new(1).unwrap()).unwrap();
    assert!(room.active().game().snapshot(0).unwrap().position[2] < 0.);
    assert_eq!(push(&mut room, &c, 1, first), Receipt::Late);
    assert_eq!(push(&mut room, &c, 9, neutral()), Receipt::Accepted);
}

#[test]
fn timeouts_use_host_arrival_time_even_for_reordered_ticks_and_duplicate_replies() {
    let sim = Simulator::new(1).unwrap();
    for leave in [None, Some(3), Some(4)] {
        let mut room = start(4);
        let id = ids()[1];
        let mut c = join(&mut room, id);
        let initial = c.link().unwrap();
        let later = Command {
            axes: [1000, 0],
            ..neutral()
        };
        assert_eq!(push(&mut room, &c, 7, later), Receipt::Accepted);
        assert_eq!(push(&mut room, &c, 2, neutral()), Receipt::Accepted);
        for tick in 1..=4 {
            if tick == 3 {
                assert_eq!(push(&mut room, &c, 7, later), Receipt::Duplicate);
                let retry = Request::Confirm { link: initial };
                assert_eq!(
                    c.receive(transfer(&mut room, id, retry)),
                    Change::Clock { tick: 2 }
                );
                assert_eq!(c.host_tick(), Some(2));
                assert_eq!(c.receive(transfer(&mut room, id, retry)), Change::Ignored);
            }
            room.step(&sim).unwrap();
            if leave == Some(tick) {
                let goodbye = c.leave().unwrap();
                assert_eq!(c.receive(transfer(&mut room, id, goodbye)), Change::Closed);
            }
            assert_eq!(
                room.link(id).is_some(),
                tick < 4 && leave.is_none_or(|t| tick < t)
            );
        }
        let mut next = join(&mut room, id);
        assert_ne!(next.link(), Some(initial));
        assert_eq!(push(&mut room, &next, 7, neutral()), Receipt::Accepted);
        for stale in [
            Request::Confirm { link: initial },
            Request::Leave { link: initial },
            Request::Play {
                respawned_at: None,
                link: initial,
                tick: 6,
                command: later,
            },
        ] {
            assert_eq!(
                next.receive(transfer(&mut room, id, stale)),
                Change::Ignored
            );
        }
        for _ in 5..=7 {
            room.step(&sim).unwrap();
        }
        assert_eq!(room.active().game().snapshot(1).unwrap().position[0], 0.);
    }
}

#[test]
fn the_shortest_live_timeout_allows_continuous_commands_and_one_final_turn() {
    let binding = Binding::new(&rules()).unwrap();
    let active = binding.start_in(&ids(), 2, None).unwrap();
    assert!(
        matches!(Room::new(active,NonZeroU64::MIN),Err(e) if e.kind()==io::ErrorKind::InvalidInput)
    );
    let mut r = start(2);
    let peers = ids().map(|id| join(&mut r, id));
    let sim = Simulator::new(1).unwrap();
    for tick in 1..=16 {
        for c in &peers {
            assert_eq!(push(&mut r, c, tick, neutral()), Receipt::Accepted);
        }
        r.step(&sim).unwrap();
        for c in &peers {
            assert_eq!(r.link(c.link().unwrap().player), c.link());
        }
    }
    assert_eq!(push(&mut r, &peers[1], 17, neutral()), Receipt::Accepted);
    r.step(&sim).unwrap();
    assert_eq!(r.active().game().tick(), 17);
    assert_eq!(r.link(ids()[0]), None);
    assert_eq!(r.link(ids()[1]), peers[1].link());
}
