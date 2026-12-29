use super::*;

#[derive(Clone, Copy, Debug)]
enum Loss {
    Leave,
    Timeout,
    Offer,
}

#[test]
fn old_join_copies_never_reserve_a_vacant_seat_or_displace_the_next_offer() {
    let sim = Simulator::new(1).unwrap();
    let [id, other] = ids();
    for loss in [Loss::Leave, Loss::Timeout, Loss::Offer] {
        let mut room = start(5);
        let mut prior = Connection::new(id, contract()).unwrap();
        let hello = prior.handshake().unwrap();
        let offer = transfer(&mut room, id, hello);
        if matches!(loss, Loss::Offer) {
            // Closed before delivery. The host cannot know this yet.
            assert_eq!(prior.leave(), None);
        } else {
            assert_eq!(prior.receive(offer), Change::Offered);
            assert!(matches!(
                prior.receive(transfer(&mut room, id, prior.handshake().unwrap())),
                Change::Joined { .. }
            ));
            if matches!(loss, Loss::Leave) {
                let bye = prior.leave().unwrap();
                assert_eq!(prior.receive(transfer(&mut room, id, bye)), Change::Closed);
            } else {
                for _ in 0..5 {
                    room.step(&sim).unwrap();
                }
            }
        }
        let neighbor = join(&mut room, other);
        let now = room.active().game().tick();
        let walk = Command {
            axes: [1000, 0],
            ..neutral()
        };
        assert_eq!(push(&mut room, &neighbor, now + 1, walk), Receipt::Accepted);
        let before = frozen(&room);
        assert!(room.link(id).is_none());
        let again = transfer(&mut room, id, hello);
        let Reply::Offer { link: stale, .. } = again else {
            panic!("pending invitation expected")
        };
        if !matches!(loss, Loss::Offer) {
            assert_ne!(again, offer);
        }
        let mut fresh = Connection::new(id, contract()).unwrap();
        let valid = fresh.handshake().unwrap();
        let accepted = transfer(&mut room, id, valid);
        assert_eq!(fresh.receive(accepted), Change::Offered, "{loss:?}");
        assert_eq!(transfer(&mut room, id, hello), again);
        assert_eq!(transfer(&mut room, id, valid), accepted);
        let confirm = fresh.handshake().unwrap();
        assert_eq!(
            fresh.receive(transfer(&mut room, id, confirm)),
            Change::Joined {
                tick: now,
                window: WINDOW as u8
            }
        );
        assert_ne!(fresh.link(), Some(stale));
        assert_eq!(
            transfer(&mut room, id, Request::Confirm { link: stale }),
            Reply::Closed { link: stale }
        );
        assert!(matches!(
            transfer(&mut room, id, hello),
            Reply::Refused {
                reason: Refusal::Busy,
                ..
            }
        ));
        assert_eq!(room.link(id), fresh.link());
        assert_eq!(room.link(other), neighbor.link());
        assert_eq!(before, frozen(&room));
        assert_eq!(
            push(&mut room, &neighbor, now + 1, walk),
            Receipt::Duplicate
        );
        room.step(&sim).unwrap();
        assert!(room.active().game().snapshot(1).unwrap().position[0] > 0.);
    }
}

#[test]
fn old_unconfirmed_offers_expire_individually_and_are_bounded_by_the_input_window() {
    let sim = Simulator::new(1).unwrap();
    let id = ids()[1];
    let mut room = start(4);
    let mut first = Connection::new(id, contract()).unwrap();
    let old = first.handshake().unwrap();
    let first_offer = transfer(&mut room, id, old);
    assert_eq!(first.receive(first_offer), Change::Offered);
    for _ in 0..3 {
        room.step(&sim).unwrap();
    }
    assert_eq!(transfer(&mut room, id, old), first_offer);
    let mut later = Connection::new(id, contract()).unwrap();
    assert_eq!(
        later.receive(transfer(&mut room, id, later.handshake().unwrap())),
        Change::Offered
    );
    room.step(&sim).unwrap();
    assert_eq!(
        first.receive(transfer(&mut room, id, first.handshake().unwrap())),
        Change::Closed
    );
    assert_eq!(
        later.receive(transfer(&mut room, id, later.handshake().unwrap())),
        Change::Joined {
            tick: 4,
            window: WINDOW as u8
        }
    );
    let mut room = start(4);
    let mut pending = (0..=WINDOW)
        .map(|_| {
            let mut c = Connection::new(id, contract()).unwrap();
            assert_eq!(
                c.receive(transfer(&mut room, id, c.handshake().unwrap())),
                Change::Offered
            );
            c
        })
        .collect::<Vec<_>>();
    let expired = pending[0].handshake().unwrap();
    assert_eq!(
        pending[0].receive(transfer(&mut room, id, expired)),
        Change::Closed
    );
    let second = pending[1].handshake().unwrap();
    assert_eq!(
        pending[1].receive(transfer(&mut room, id, second)),
        Change::Joined {
            tick: 0,
            window: WINDOW as u8
        }
    );
    for c in pending.iter_mut().skip(2) {
        assert_eq!(
            c.receive(transfer(&mut room, id, c.handshake().unwrap())),
            Change::Closed
        );
    }
}

#[test]
fn delayed_handshake_and_receipts_advance_a_monotone_host_clock() {
    let id = ids()[0];
    let mut room = start(40);
    let mut c = Connection::new(id, contract()).unwrap();
    let sim = Simulator::new(1).unwrap();
    assert_eq!(c.host_tick(), None);
    assert_eq!(
        c.receive(transfer(&mut room, id, c.handshake().unwrap())),
        Change::Offered
    );
    let confirm = c.handshake().unwrap();
    let old = transfer(&mut room, id, confirm);
    for _ in 0..10 {
        room.step(&sim).unwrap();
    }
    let retry = transfer(&mut room, id, confirm);
    assert_eq!(
        c.receive(old),
        Change::Joined {
            tick: 0,
            window: WINDOW as u8
        }
    );
    assert_eq!(c.host_tick(), Some(0));
    let late = transfer(&mut room, id, c.play(1, neutral()).unwrap());
    assert_eq!(
        c.receive(late),
        Change::Receipt {
            tick: 1,
            result: Receipt::Late
        }
    );
    assert_eq!(c.host_tick(), Some(10));
    assert_eq!(c.receive(retry), Change::Ignored);
    let walk = Command {
        axes: [1000, 0],
        ..neutral()
    };
    let forward = c.play(c.host_tick().unwrap() + 1, walk).unwrap();
    let queued = transfer(&mut room, id, forward);
    room.step(&sim).unwrap();
    let after = room.active().game().snapshot(0).unwrap().position;
    assert!(after[0] > 0.);
    // The original command was committed even though its reply was lost.
    assert_eq!(
        c.receive(transfer(&mut room, id, forward)),
        Change::Receipt {
            tick: 11,
            result: Receipt::Late
        }
    );
    assert_eq!(c.host_tick(), Some(11));
    assert_eq!(
        c.receive(queued),
        Change::Receipt {
            tick: 11,
            result: Receipt::Accepted
        }
    );
    assert_eq!(c.receive(old), Change::Ignored);
    assert_eq!(c.host_tick(), Some(11));
    room.step(&sim).unwrap();
    assert_eq!(room.active().game().snapshot(0).unwrap().position, after);
    assert_eq!(
        c.receive(transfer(&mut room, id, confirm)),
        Change::Clock { tick: 12 }
    );
    assert_eq!(c.host_tick(), Some(12));
    let bye = c.leave().unwrap();
    assert_eq!(c.host_tick(), None);
    assert_eq!(c.receive(transfer(&mut room, id, bye)), Change::Closed);
    assert_eq!(c.receive(retry), Change::Ignored);
    assert_eq!(c.host_tick(), None);
}
