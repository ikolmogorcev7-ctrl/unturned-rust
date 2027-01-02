//! Destination and revision come from the last installed image. No
//! projected source coordinates or ground authority are supplied.
use super::*;
use native_engine::{ground::PickupTarget, inventory::Place};

const RIGHT: Place = Place {
    page: 2,
    cell: [3, 1],
    turn: 1,
};

fn request(peer: &Peer, id: u32, target: PickupTarget) -> Command {
    let shown = peer.m.local().unwrap().actor();
    let mut c = neutral();
    c.presses.as_mut().unwrap().hand = shown.held();
    c.ground = Some(peer.m.ground()[&id].take(shown.state.gameplay_revision(), target));
    c
}

fn drop_item(peer: &Peer, id: u32) -> Command {
    let shown = peer.m.local().unwrap().actor();
    let mut c = neutral();
    c.presses.as_mut().unwrap().hand = shown.held();
    c.ground = Some(GroundRequest {
        id,
        revision: shown.state.gameplay_revision(),
        action: GroundAction::Drop,
    });
    c
}

fn long_item(count: usize) -> Vec<u8> {
    let mut source: Value = serde_json::from_slice(&scene(count)).unwrap();
    source["catalog"][1]["definition"]["size"] = json!([2, 1]);
    source["spawns"][0]["quality"] = json!(41);
    source["spawns"][0]["fill_percent"] = json!(81);
    serde_json::to_vec(&source).unwrap()
}

fn run_claim(seat: usize, action: PickupTarget) -> Place {
    let source = long_item(1);
    let mut r = room(&source, 60);
    let sim = Simulator::new(1).unwrap();
    let mut player = Peer::join(&mut r, &source, seat);
    let mut observer = Peer::join(&mut r, &source, 1 - seat);
    assert_eq!(player.sync(&mut r).changed, [1]);
    assert_eq!(observer.sync(&mut r).changed, [1]);
    let take = request(&player, 1, action);
    let revision = take.ground.unwrap().revision;
    let packet = player.c.play(1, take).unwrap();
    // Two copies before execution, and another after installation.
    let mut encoded = [0; DATAGRAM];
    let len = packet.encode(&mut encoded).unwrap();
    assert!(len <= DATAGRAM);
    let packet = &encoded[..len];
    assert_eq!(
        Request::decode(packet),
        Some(player.c.play(1, take).unwrap())
    );
    for _ in 0..2 {
        let reply = route(&mut r, player.id, packet);
        player.receive(&reply);
    }
    r.step(&sim).unwrap();
    assert_eq!(player.sync(&mut r).removed, [1]);
    assert_eq!(observer.sync(&mut r).removed, [1]);
    let receipt = route(&mut r, player.id, packet);
    player.receive(&receipt);
    r.step(&sim).unwrap();
    assert!(player.sync(&mut r).removed.is_empty());
    assert!(observer.sync(&mut r).removed.is_empty());
    let mine = player.m.local().unwrap();
    assert_eq!(mine.ack, Some((1, 1, true)));
    assert_eq!(mine.actor().state.gameplay_revision(), revision + 1);
    assert_eq!(mine.actor().state.items().len(), 1);
    let received = mine.actor().state.item(1).unwrap();
    assert_eq!(
        (received.kind, received.quality, received.fill_percent),
        (13, 41, 81)
    );
    let other = observer.m.local().unwrap();
    assert!(other.actor().state.items().is_empty());
    assert_eq!(other.ack, None);
    assert!(player.m.ground().is_empty() && observer.m.ground().is_empty());
    let place = received.place.unwrap();
    r.finish().unwrap();
    place
}

#[test]
fn the_portrait_still_chooses_the_first_free_position() {
    for seat in 0..2 {
        assert_eq!(
            run_claim(seat, PickupTarget::Nearby),
            Place {
                page: 2,
                cell: [0, 0],
                turn: 0
            }
        );
    }
}
#[test]
fn the_host_uses_the_requested_cell_and_turn_for_both_seats() {
    for seat in 0..2 {
        assert_eq!(run_claim(seat, PickupTarget::Cell(RIGHT)), RIGHT);
    }
}

#[test]
fn no_fallback_if_the_exact_place_is_full_inactive_or_out_of_bounds() {
    let source = long_item(2);
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, seat);
        let mut b = Peer::join(&mut r, &source, 1 - seat);
        a.sync(&mut r);
        b.sync(&mut r);
        let outdated = request(
            &a,
            2,
            PickupTarget::Cell(Place {
                page: 2,
                cell: [0, 0],
                turn: 0,
            }),
        );
        let take = request(&a, 1, PickupTarget::Cell(RIGHT));
        a.play(&mut r, take);
        r.step(&sim).unwrap();
        assert_eq!(a.sync(&mut r).removed, [1]);
        assert_eq!(b.sync(&mut r).removed, [1]);
        let old = a.m.local().unwrap().actor().state.items().to_vec();
        let revision = a.m.local().unwrap().actor().state.gameplay_revision();
        for cmd in [
            outdated,
            request(&a, 2, PickupTarget::Cell(RIGHT)),
            request(
                &a,
                2,
                PickupTarget::Cell(Place {
                    page: 2,
                    cell: [2, 2],
                    turn: 0,
                }),
            ),
            request(
                &a,
                2,
                PickupTarget::Cell(Place {
                    page: 5,
                    cell: [0, 0],
                    turn: 0,
                }),
            ),
            request(
                &a,
                2,
                PickupTarget::Cell(Place {
                    page: 1,
                    cell: [0, 0],
                    turn: 0,
                }),
            ),
            request(
                &a,
                2,
                PickupTarget::Cell(Place {
                    page: 2,
                    cell: [4, 0],
                    turn: 0,
                }),
            ),
            request(
                &a,
                2,
                PickupTarget::Cell(Place {
                    page: 2,
                    cell: [0, u32::MAX],
                    turn: 1,
                }),
            ),
        ] {
            a.play(&mut r, cmd);
            r.step(&sim).unwrap();
            assert!(a.sync(&mut r).removed.is_empty());
            assert!(b.sync(&mut r).removed.is_empty());
            let actual = a.m.local().unwrap();
            assert_eq!(actual.ack, Some((actual.tick, 2, false)));
            assert_eq!(actual.actor().state.items(), old);
            assert_eq!(actual.actor().state.gameplay_revision(), revision);
            assert!(a.m.ground().contains_key(&2));
            assert!(b.m.ground().contains_key(&2));
        }
        let edge = Place {
            page: 2,
            cell: [4, 0],
            turn: 3,
        };
        let retry = request(&a, 2, PickupTarget::Cell(edge));
        a.play(&mut r, retry);
        r.step(&sim).unwrap();
        assert_eq!(a.sync(&mut r).removed, [2]);
        assert_eq!(b.sync(&mut r).removed, [2]);
        let mine = a.m.local().unwrap();
        assert_eq!(mine.actor().state.item(2).unwrap().place, Some(edge));
        assert_eq!(mine.actor().state.gameplay_revision(), revision + 1);
        assert!(b.m.local().unwrap().actor().state.items().is_empty());
        r.finish().unwrap();
    }
}

#[test]
fn a_claim_by_the_other_seat_wins_even_while_the_destination_is_free() {
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let source = long_item(1);
        let mut r = room(&source, 60);
        let mut slow = Peer::join(&mut r, &source, seat);
        let mut first = Peer::join(&mut r, &source, 1 - seat);
        slow.sync(&mut r);
        first.sync(&mut r);
        let old = request(&slow, 1, PickupTarget::Cell(RIGHT));
        let grab = request(&first, 1, PickupTarget::Nearby);
        // The slow client submitted its drag first. Its turn is later.
        assert_eq!(push(&mut r, &slow.c, 2, old), Receipt::Accepted);
        first.play(&mut r, grab);
        r.step(&sim).unwrap();
        r.step(&sim).unwrap();
        assert_eq!(slow.sync(&mut r).removed, [1]);
        assert_eq!(first.sync(&mut r).removed, [1]);
        let refused = slow.m.local().unwrap();
        assert_eq!(refused.ack, Some((2, 1, false)));
        assert!(refused.actor().state.items().is_empty());
        assert_eq!(
            refused.actor().state.gameplay_revision(),
            old.ground.unwrap().revision
        );
        let winner = first.m.local().unwrap();
        assert_eq!(winner.ack, Some((1, 1, true)));
        assert_eq!(winner.actor().state.items().len(), 1);
        assert_eq!(
            winner.actor().state.item(1).unwrap().place.unwrap().cell,
            [0, 0]
        );
        r.finish().unwrap();
    }
}

#[test]
fn an_exact_destination_needs_personal_reach_at_the_turn_of_execution() {
    let sim = Simulator::new(1).unwrap();
    for blocked in [false, true] {
        let mut profile: Value = serde_json::from_slice(&long_item(1)).unwrap();
        let boxes = if blocked {
            json!([[[-1., 0., -1.25], [1., 2., -1.]]])
        } else {
            json!([])
        };
        profile["geometry"] = json!({"spawn":[0.,0.,0.],
            "terrain":{"origin":[-16.,-16.],"spacing":8.,"dimensions":[5,5],"heights":vec![0.;25]},
            "box_colliders":boxes,"triangle_colliders":[],"ladders":[]});
        profile["spawns"][0]["position"] = if blocked {
            json!([0., 0.2, -2.])
        } else {
            json!([0., 0.2, -10.])
        };
        let source = serde_json::to_vec(&profile).unwrap();
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, 0);
        assert_eq!(a.sync(&mut r).changed, [1]);
        let take = request(&a, 1, PickupTarget::Cell(RIGHT));
        a.play(&mut r, take);
        r.step(&sim).unwrap();
        assert!(a.sync(&mut r).removed.is_empty());
        let local = a.m.local().unwrap();
        assert_eq!(local.ack, Some((1, 1, false)));
        assert!(local.actor().state.items().is_empty());
        assert!(a.m.ground().contains_key(&1));
        r.finish().unwrap();
    }
}

#[test]
fn only_personal_destinations_on_the_negotiated_path_can_be_named() {
    let source = long_item(1);
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    a.sync(&mut r);
    let take = request(&a, 1, PickupTarget::Cell(RIGHT));
    for cmd in [
        Command {
            presses: None,
            ..take
        },
        Command {
            slot: Some(3),
            ..take
        },
        Command {
            ground: Some(GroundRequest {
                id: 0,
                ..take.ground.unwrap()
            }),
            ..take
        },
        request(&a, 1, PickupTarget::Cell(Place { page: 7, ..RIGHT })),
        request(&a, 1, PickupTarget::Cell(Place { page: 8, ..RIGHT })),
        request(&a, 1, PickupTarget::Cell(Place { page: 255, ..RIGHT })),
        request(&a, 1, PickupTarget::Cell(Place { turn: 4, ..RIGHT })),
    ] {
        assert!(!cmd.valid());
        assert!(a.c.play(1, cmd).is_none());
    }
    assert!(a.c.play(1, take).is_some());
    for action in [GroundAction::Pick, GroundAction::Nearby] {
        let legacy = Command {
            ground: Some(GroundRequest {
                action,
                ..take.ground.unwrap()
            }),
            ..take
        };
        assert!(legacy.valid_single());
        assert!(!legacy.valid_explicit());
        assert!(a.c.play(1, legacy).is_none());
    }
    r.finish().unwrap();
}

mod display;
mod history;
mod physical;
mod release;

mod contents;
