//! A deterministic wire for host tests. No sockets or wall clock.
#[path = "support/transit.rs"]
mod transit;

use transit::Direction::{ToClient, ToHost};
use transit::{Delivered, Direction, Transit, TransitError};

fn message(sent: u64, due: u64, seat: usize, direction: Direction, payload: u64) -> Delivered<u64> {
    Delivered {
        sent,
        due,
        seat,
        direction,
        payload,
    }
}

#[test]
fn reordered_copies_and_same_tick_reply() {
    let mut wire = Transit::new(4);
    wire.send(10, 7, ToHost, 101, &[5, 2]).unwrap();
    wire.send(10, 0, ToClient, 102, &[]).unwrap();
    wire.send(11, 0, ToHost, 103, &[1, 0]).unwrap();
    assert_eq!(wire.pending(), 4);
    assert_eq!(
        wire.drain(12).unwrap(),
        [
            message(11, 11, 0, ToHost, 103),
            message(10, 12, 7, ToHost, 101),
            message(11, 12, 0, ToHost, 103),
        ]
    );
    assert_eq!(wire.pending(), 1);
    wire.send(12, 7, ToClient, 104, &[0]).unwrap();
    assert_eq!(wire.drain(12).unwrap(), [message(12, 12, 7, ToClient, 104)]);
    assert!(wire.drain(12).unwrap().is_empty());
    assert_eq!(wire.drain(15).unwrap(), [message(10, 15, 7, ToHost, 101)]);
    assert_eq!(wire.pending(), 0);
}

#[test]
fn immediate_delivery_preserves_order_across_all_seats_and_directions() {
    let mut wire = Transit::new(16);
    let mut expected = Vec::new();
    for seat in (0..8).rev() {
        for direction in [ToClient, ToHost] {
            wire.send(0, seat, direction, 42, &[0]).unwrap();
            expected.push(message(0, 0, seat, direction, 42));
        }
    }
    assert_eq!(wire.drain(0).unwrap(), expected);
    assert!(wire.drain(1).unwrap().is_empty());
}

#[test]
fn complete_loss_needs_no_capacity_but_advances_time() {
    let mut wire = Transit::new(0);
    for now in 0..128 {
        wire.send(now, 0, ToHost, now, &[]).unwrap();
        wire.send(now, 7, ToClient, now, &[]).unwrap();
    }
    assert_eq!(wire.pending(), 0);
    assert_eq!(wire.drain(126), Err(TransitError::TimeReversed));
    assert_eq!(
        wire.send(127, 0, ToHost, 0, &[0]),
        Err(TransitError::QueueFull)
    );
    assert!(wire.drain(u64::MAX).unwrap().is_empty());
}

#[test]
fn reversed_time_and_invalid_seats_leave_clock_and_pending_messages_intact() {
    let mut wire = Transit::new(2);
    wire.send(5, 7, ToClient, 10, &[3]).unwrap();
    assert_eq!(wire.drain(4), Err(TransitError::TimeReversed));
    assert!(wire.drain(7).unwrap().is_empty());
    assert_eq!(
        wire.send(6, 0, ToHost, 11, &[]),
        Err(TransitError::TimeReversed)
    );
    assert_eq!(
        wire.send(6, 7, ToClient, 12, &[0]),
        Err(TransitError::TimeReversed)
    );
    assert_eq!(wire.drain(6), Err(TransitError::TimeReversed));
    assert_eq!(
        wire.send(9, 8, ToHost, 13, &[0]),
        Err(TransitError::InvalidSeat)
    );
    assert_eq!(
        wire.send(10, usize::MAX, ToClient, 14, &[]),
        Err(TransitError::InvalidSeat)
    );
    assert_eq!(wire.pending(), 1);
    assert_eq!(wire.drain(8).unwrap(), [message(5, 8, 7, ToClient, 10)]);
}

#[test]
fn capacity_counts_undrained_copies_even_when_due_and_is_reusable() {
    let mut wire = Transit::new(2);
    wire.send(1, 1, ToHost, 11, &[1]).unwrap();
    assert_eq!(
        wire.send(8, 2, ToClient, 12, &[0, 5]),
        Err(TransitError::QueueFull)
    );
    assert_eq!(wire.pending(), 1);
    wire.send(2, 0, ToClient, 13, &[0]).unwrap();
    wire.send(2, 1, ToHost, 14, &[]).unwrap();
    assert_eq!(
        wire.drain(2).unwrap(),
        [message(1, 2, 1, ToHost, 11), message(2, 2, 0, ToClient, 13)]
    );
    wire.send(2, 4, ToHost, 15, &[2, 2]).unwrap();
    assert_eq!(
        wire.drain(4).unwrap(),
        [message(2, 4, 4, ToHost, 15), message(2, 4, 4, ToHost, 15)]
    );
    assert!(wire.drain(u64::MAX).unwrap().is_empty());
}

#[test]
fn extreme_capacity_and_deadline_do_not_require_preallocation_or_stepping() {
    let mut wire = Transit::new(usize::MAX);
    let end = u64::MAX;
    wire.send(0, 0, ToClient, 1, &[end]).unwrap();
    assert_eq!(
        wire.send(end - 1, 0, ToHost, 2, &[1, 2]),
        Err(TransitError::DueOverflow)
    );
    assert_eq!(wire.pending(), 1);
    assert!(wire.drain(1).unwrap().is_empty());
    wire.send(end, 7, ToHost, 3, &[0]).unwrap();
    assert_eq!(
        wire.drain(end).unwrap(),
        [
            message(0, end, 0, ToClient, 1),
            message(end, end, 7, ToHost, 3)
        ]
    );
    assert_eq!(wire.pending(), 0);
}

#[test]
fn seat_reuse_keeps_old_packets_without_comparing_payloads() {
    #[derive(Clone)]
    struct Packet {
        session: u32,
        data: Vec<u8>,
    }
    let packet = |session| Packet {
        session,
        data: vec![1, 2],
    };
    let mut wire = Transit::new(3);
    wire.send(1, 3, ToHost, packet(10), &[5, 2]).unwrap();
    wire.send(2, 3, ToHost, packet(20), &[0]).unwrap();
    let mut early = wire.drain(3).unwrap();
    assert_eq!(early.len(), 2);
    assert_eq!(early[0].payload.session, 20);
    assert_eq!(early[1].payload.session, 10);
    early[1].payload.data.clear();
    let late = wire.drain(6).unwrap();
    assert_eq!(late.len(), 1);
    assert_eq!(late[0].payload.session, 10);
    assert_eq!(late[0].payload.data, [1, 2]);
}

// Independent flat schedule, expanded in groups of four sends. The first is lost.
// A stable sort by deadline retains the original enqueue order for ties.
fn reference() -> Vec<Delivered<u64>> {
    let mut expected = Vec::new();
    for group in 0..1024_u64 {
        let seat = (group % 8) as usize;
        let direction = if group % 16 < 8 { ToHost } else { ToClient };
        let first = 4 * group;
        let tick = 2 * group;
        expected.push(message(tick, tick, seat, direction, first + 1));
        let next = tick + 1;
        let due = |id| next + (id * 13) % 31;
        for (id, deadline) in [
            (first + 2, due(first + 2)),
            (first + 3, next + 31),
            (first + 3, due(first + 3)),
            (first + 3, next),
        ] {
            expected.push(message(next, deadline, seat, direction, id));
        }
    }
    expected.sort_by_key(|item| item.due);
    expected
}

#[test]
fn interleaved_stream_matches_independent_schedule_at_each_drain() {
    let expected = reference();
    assert_eq!(expected.len(), 5120);
    let mut wire = Transit::new(75);
    let mut delivered = 0;
    let mut peak = 0;
    for id in 0..4096_u64 {
        let now = id / 2;
        let seat = (id / 4 % 8) as usize;
        let direction = if id % 64 < 32 { ToHost } else { ToClient };
        let plan = [31, id * 13 % 31, 0];
        let delays = match id % 4 {
            0 => &[][..],
            1 => &plan[2..],
            2 => &plan[1..2],
            _ => &plan[..],
        };
        wire.send(now, seat, direction, id, delays).unwrap();
        peak = peak.max(wire.pending());
        if id % 34 == 1 {
            let end = expected.partition_point(|item| item.due <= now);
            assert_eq!(
                wire.drain(now).unwrap(),
                expected[delivered..end],
                "tick {now}"
            );
            delivered = end;
        }
    }
    assert_eq!(peak, 75);
    assert_eq!(wire.pending(), 48);
    assert_eq!(wire.drain(u64::MAX).unwrap(), expected[delivered..]);
    assert_eq!(wire.pending(), 0);
}
