use super::actions::tap;
use super::*;

#[test]
fn the_scheduled_equipment_sample_sees_both_edges_after_an_immediate_turn() {
    for seat in 0..2 {
        for primary in [false, true] {
            let (mut p, _, b) = switched(seat);
            let second = b.local().actor().held();
            let down = Command {
                primary,
                secondary: !primary,
                ..neutral()
            };
            p.shared.submit(&b, down, 115).unwrap();
            p.shared
                .submit(
                    &b,
                    Command {
                        yaw: 100,
                        axes: [1000, 0],
                        ..neutral()
                    },
                    115,
                )
                .unwrap();
            for now in 115..=120 {
                p.step(now);
                let current = p.room.active().game().snapshot(seat).unwrap();
                assert_eq!(current.held, second);
                let started = primary && now >= 119;
                assert_eq!(current.revision, u64::from(started));
                assert_eq!(current.using, if started { second } else { None });
            }
            let at = |tick| p.sent.iter().find(|(t, _)| *t == tick).unwrap().1;
            let sample = at(120);
            assert_eq!(
                sample.presses.unwrap(),
                Presses {
                    hand: second,
                    ..tap(primary).presses.unwrap()
                }
            );
            assert!(!sample.primary && !sample.secondary);
            assert_eq!((sample.yaw, sample.axes), (0, [0, 0]));
            let next = at(121);
            assert_eq!(
                next.presses.unwrap(),
                Presses {
                    hand: second,
                    ..Default::default()
                }
            );
            assert_eq!((next.yaw, next.axes), (100, [1000, 0]));
            p.finish();
        }
    }
}

#[test]
fn an_up_arriving_with_a_new_action_can_finish_an_earlier_unsent_tap() {
    let (p, a, b) = switched(0);
    for changed in [false, true] {
        let mut q = Inputs::default();
        q.submit(
            115,
            &a,
            Command {
                primary: true,
                ..neutral()
            },
        )
        .unwrap();
        q.submit(
            115,
            &a,
            Command {
                primary: true,
                slot: Some(3),
                ..neutral()
            },
        )
        .unwrap();
        let other = if changed { &b } else { &a };
        q.submit(
            116,
            other,
            Command {
                secondary: true,
                jump: true,
                yaw: 90,
                ..neutral()
            },
        )
        .unwrap();
        let old = q.next(117);
        let select = q.next(118);
        let new = q.next(119);
        assert_eq!(
            old.presses,
            Some(Presses {
                hand: a.local().actor().held(),
                ..tap(true).presses.unwrap()
            })
        );
        assert!(!old.primary && !old.secondary && !old.jump);
        assert_eq!(select.slot, Some(3));
        assert!(!select.primary && !select.secondary);
        assert_eq!(
            select.presses.unwrap(),
            Presses {
                hand: a.local().actor().held(),
                ..Default::default()
            }
        );
        assert_eq!(
            new.presses.unwrap(),
            Presses {
                hand: other.local().actor().held(),
                secondary: true,
                ..Default::default()
            }
        );
        assert!(new.jump && new.secondary && !new.primary);
        assert!(old.valid_explicit() && select.valid_explicit() && new.valid_explicit());
    }
    p.finish();
}

#[test]
fn a_full_queue_does_not_mutate_a_pending_press_on_a_failed_submission() {
    let (mut p, _, b) = switched(0);
    for n in 0..31 {
        p.shared
            .submit(
                &b,
                Command {
                    yaw: n,
                    ..tap(true)
                },
                115,
            )
            .unwrap();
    }
    p.shared
        .submit(
            &b,
            Command {
                primary: true,
                ..neutral()
            },
            115,
        )
        .unwrap();
    let another = Command {
        primary: false,
        slot: Some(3),
        ..neutral()
    };
    assert_eq!(
        p.shared.submit(&b, another, 116).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    for _ in 0..31 {
        p.shared.input.next(116);
    }
    let old = p.shared.input.next(116);
    assert!(old.primary && old.presses.unwrap().primary && !old.presses.unwrap().primary_released);
    p.shared.submit(&b, another, 117).unwrap();
    let new = p.shared.input.next(118);
    assert_eq!(new.slot, Some(3));
    assert!(new.presses.unwrap().primary_released);
    p.finish();
}

fn repressed(
    seat: usize,
    primary: bool,
    together: bool,
) -> (Command, Command, serde_json::Value, serde_json::Value) {
    let (mut p, a, b) = switched(seat);
    let hold = Command {
        primary,
        secondary: !primary,
        ..neutral()
    };
    p.shared.submit(&a, hold, 115).unwrap();
    if together {
        p.shared
            .submit(
                &b,
                Command {
                    presses: tap(primary).presses,
                    ..hold
                },
                115,
            )
            .unwrap();
    } else {
        p.shared.submit(&b, neutral(), 115).unwrap();
        p.shared.submit(&b, hold, 115).unwrap();
    }
    let buttons = |p: &Play| {
        let state = p.room.active().game().observation(ids()[seat]).unwrap();
        serde_json::to_value(state.personal).unwrap()["buttons"].clone()
    };
    for now in 115..121 {
        p.step(now);
    }
    let queued = buttons(&p);
    for now in 121..125 {
        p.step(now);
    }
    let sampled = buttons(&p);
    let at = |tick| p.sent.iter().find(|(t, _)| *t == tick).unwrap().1;
    let old = at(120);
    let new = at(121);
    assert_eq!(
        old.presses,
        Some(Presses {
            hand: a.local().actor().held(),
            ..tap(primary).presses.unwrap()
        })
    );
    assert!(!old.primary && !old.secondary);
    assert_eq!(new.presses.unwrap().hand, b.local().actor().held());
    assert_eq!((new.primary, new.secondary), (primary, !primary));
    let state = p.room.active().game().snapshot(seat).unwrap();
    assert_eq!(
        state.using,
        if primary {
            b.local().actor().held()
        } else {
            None
        }
    );
    p.finish();
    (old, new, queued, sampled)
}

#[test]
fn releasing_the_previous_hand_once_is_independent_of_event_batching() {
    let mut bad = Vec::new();
    for seat in 0..2 {
        for primary in [true, false] {
            let split = repressed(seat, primary, false);
            let one = repressed(seat, primary, true);
            assert!(split.2.get("stops").is_none());
            assert_eq!(split.3["primary_latched"], json!(primary));
            if split != one {
                bad.push((
                    seat,
                    primary,
                    one.1.presses.unwrap(),
                    one.2["stops"].clone(),
                    one.3["primary_latched"].clone(),
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn a_new_down_up_down_from_idle_keeps_its_own_release() {
    let (p, _, b) = switched(0);
    for primary in [true, false] {
        let mut q = Inputs::default();
        q.submit(
            115,
            &b,
            Command {
                primary,
                secondary: !primary,
                ..tap(primary)
            },
        )
        .unwrap();
        let cmd = q.next(115);
        let new = cmd.presses.unwrap();
        assert_eq!((cmd.primary, cmd.secondary), (primary, !primary));
        assert_eq!(
            new,
            Presses {
                hand: b.local().actor().held(),
                ..tap(primary).presses.unwrap()
            }
        );
        assert!(cmd.valid_explicit());
    }
    p.finish();
}
