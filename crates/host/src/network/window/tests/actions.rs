use super::*;
mod ladder;

pub(super) fn tap(primary: bool) -> Command {
    Command {
        presses: Some(Presses {
            primary,
            primary_released: primary,
            secondary: !primary,
            secondary_released: !primary,
            ..Default::default()
        }),
        ..neutral()
    }
}

#[test]
fn opposite_buttons_on_two_presented_hands_cannot_share_the_new_id() {
    for seat in 0..2 {
        let (mut p, a, b) = switched(seat);
        let id_a = a.local().actor().held();
        let id_b = b.local().actor().held();
        for first in [true, false] {
            p.shared.submit(&a, tap(first), 115).unwrap();
            p.shared.submit(&b, tap(!first), 115).unwrap();
            let x = p.shared.input.next(115);
            let y = p.shared.input.next(115);
            for (cmd, id, button) in [(x, id_a, first), (y, id_b, !first)] {
                assert!(cmd.valid_explicit());
                let e = cmd.presses.unwrap();
                assert_eq!((e.hand, e.primary, e.secondary), (id, button, !button));
                assert_eq!(
                    (e.primary_released, e.secondary_released),
                    (button, !button)
                );
                assert!(!cmd.primary && !cmd.secondary);
            }
            let held = p.shared.input.next(116).presses.unwrap();
            assert_eq!(
                held,
                Presses {
                    hand: id_b,
                    ..Default::default()
                }
            );
        }
        let wrong = Command {
            presses: Some(Presses {
                hand: id_b,
                ..Default::default()
            }),
            ..tap(true)
        };
        assert_eq!(
            p.shared.submit(&a, wrong, 116).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(p.shared.submit(&a, Command::default(), 116).is_err());
        p.finish();
    }
}

#[test]
fn uninterrupted_levels_follow_displayed_equipment_without_a_second_down() {
    let (mut p, a, b) = switched(0);
    let primary = Command {
        primary: true,
        ..neutral()
    };
    for (now, frame) in [(115, &a), (116, &a), (117, &b), (118, &b)] {
        p.shared.submit(frame, primary, now).unwrap();
        let cmd = p.shared.input.next(now);
        let e = cmd.presses.unwrap();
        assert!(cmd.primary);
        assert_eq!(e.hand, frame.local().actor().held());
        assert_eq!(e.primary, now == 115);
        assert!(!e.primary_released);
    }
    // A logical transition (swap or cursor) changes mapping even if the
    // physical button has not generated a second operating-system event.
    p.shared
        .submit(
            &b,
            Command {
                secondary: true,
                ..neutral()
            },
            119,
        )
        .unwrap();
    let mapped = p.shared.input.next(119);
    let edges = mapped.presses.unwrap();
    assert!(edges.primary_released && edges.secondary && !edges.secondary_released);
    assert!(mapped.secondary && !mapped.primary);
    p.shared.submit(&b, neutral(), 120).unwrap();
    let stop = p.shared.input.next(120);
    assert!(stop.presses.unwrap().secondary_released);
    assert!(!stop.secondary && !stop.primary);
    p.shared.submit(&b, primary, 121).unwrap();
    let resume = p.shared.input.next(121);
    assert!(resume.presses.unwrap().primary && resume.primary);
    p.finish();
}

#[test]
fn explicit_focus_loss_clears_the_pending_queue_but_an_ordinary_release_does_not() {
    let (mut p, _, b) = switched(0);
    let jump = Command {
        jump: true,
        ..tap(true)
    };
    p.shared.submit(&b, jump, 115).unwrap();
    p.shared.submit(&b, neutral(), 115).unwrap();
    let click = p.shared.input.next(115);
    assert!(click.jump && click.presses.unwrap().primary);
    p.shared.submit(&b, jump, 116).unwrap();
    p.shared
        .submit(
            &b,
            Command {
                slot: Some(3),
                ..neutral()
            },
            116,
        )
        .unwrap();
    p.shared.input.cancel(116);
    p.shared.submit(&b, tap(false), 116).unwrap();
    let cancel = p.shared.input.next(116);
    assert!(cancel.valid_explicit() && cancel.presses.unwrap().cancel);
    assert!(!cancel.jump && cancel.slot.is_none());
    let next = p.shared.input.next(117);
    assert!(next.presses.unwrap().secondary && !next.presses.unwrap().primary);
    assert!(next.slot.is_none() && !next.jump);
    let old = Command {
        axes: [1000, 0],
        primary: true,
        ..neutral()
    };
    p.shared.submit(&b, old, 118).unwrap();
    for now in 118..148 {
        let cmd = p.shared.input.next(now);
        assert_eq!(cmd.axes, [1000, 0]);
        assert!(cmd.primary);
    }
    let off = p.shared.input.next(148);
    assert!(off.valid_explicit() && !off.primary && !off.presses.unwrap().cancel);
    let idle = p.shared.input.next(149);
    assert!(!idle.primary && !idle.presses.unwrap().cancel);
    assert_eq!(idle.axes, [0, 0]);
    p.finish();
}

#[test]
fn pending_actions_are_bounded_and_can_retry_without_evicting_an_older_one() {
    let (mut p, _, b) = switched(1);
    let which = |n: usize| Command {
        yaw: n as i16,
        ..tap(true)
    };
    for n in 0..32 {
        p.shared.submit(&b, which(n), 115).unwrap();
    }
    let expected = which(32);
    let failed = p.shared.submit(&b, expected, 115).unwrap_err();
    assert_eq!(failed.kind(), io::ErrorKind::WouldBlock);
    assert_eq!(p.shared.input.next(115).yaw, 0);
    p.shared.submit(&b, expected, 116).unwrap();
    for n in 1..=32 {
        assert_eq!(p.shared.input.next(116).yaw, n);
    }
    let last = p.shared.input.next(117);
    assert_eq!(last.yaw, 32);
    assert!(!last.presses.unwrap().primary);
    p.finish();
}

#[test]
fn a_new_attempt_rejects_the_former_frame_even_for_the_same_seat_and_tick() {
    let (old, _, a) = switched(1);
    let (mut p, _, b) = switched(1);
    assert_eq!(
        (a.local().id, a.local().tick),
        (b.local().id, b.local().tick)
    );
    assert_ne!(a.link(), b.link());
    assert_eq!(
        p.shared.submit(&a, tap(true), 115).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    assert!(!p.shared.input.next(115).presses.unwrap().primary);
    p.shared.submit(&b, tap(true), 115).unwrap();
    assert!(p.shared.input.next(115).presses.unwrap().primary);
    p.shared.stop = true;
    assert_eq!(
        p.shared.submit(&b, tap(true), 116).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    old.finish();
    p.finish();
}

#[test]
fn view_or_axis_changes_cannot_stretch_a_click_without_a_scheduled_date() {
    let (mut p, _, b) = switched(0);
    let mut now = 115;
    for primary in [true, false] {
        for (yaw, axes) in [(100, [0, 0]), (0, [-1000, 0]), (-17900, [0, 1000])] {
            let down = Command {
                primary,
                secondary: !primary,
                jump: true,
                ..neutral()
            };
            let up = Command {
                axes,
                yaw,
                ..neutral()
            };
            p.shared.submit(&b, down, now).unwrap();
            p.shared.submit(&b, up, now + 1).unwrap();
            // No date was assigned while both edges arrived. Keep
            // the tap even when the latest direction is different.
            let first = p.shared.input.next(now + 2);
            let e = first.presses.unwrap();
            assert!(first.jump && !first.primary && !first.secondary);
            assert_eq!(first.yaw, 0);
            assert_eq!((e.primary, e.primary_released), (primary, primary));
            assert_eq!((e.secondary, e.secondary_released), (!primary, !primary));
            let next = p.shared.input.next(now + 3);
            assert_eq!((next.yaw, next.axes), (yaw, axes));
            assert_eq!(
                next.presses.unwrap(),
                Presses {
                    hand: b.local().actor().held(),
                    ..Default::default()
                }
            );
            assert!(!next.jump);
            now += 4;
        }
    }
    p.finish();
}

#[test]
fn steady_holds_expire_before_new_ui_or_connection_work_but_taps_do_not() {
    let (mut p, _, b) = switched(0);
    for new_ui in [true, false] {
        let mut input = Inputs::default();
        input
            .submit(
                115,
                &b,
                Command {
                    axes: [0, 1000],
                    sprint: true,
                    primary: true,
                    jump: true,
                    ..neutral()
                },
            )
            .unwrap();
        if new_ui {
            input.submit(146, &b, neutral()).unwrap();
        }
        let sent = input.next(146);
        let e = sent.presses.unwrap();
        assert!(sent.jump && e.primary && e.primary_released);
        assert!(sent.valid_explicit() && !sent.sprint && !sent.primary);
        assert_eq!(sent.axes, [0, 0]);
        for now in 147..150 {
            let next = input.next(now);
            assert_eq!(next.axes, [0, 0]);
            assert!(!next.jump && !next.primary && !next.presses.unwrap().primary);
        }
    }
    for n in 0..32 {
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
    let mut clicks = vec![];
    for t in 115..=150 {
        let cmd = p.shared.input.next(t);
        if cmd.presses.unwrap().primary {
            clicks.push(cmd.yaw);
        }
    }
    assert_eq!(clicks, (0..32).collect::<Vec<_>>());
    p.finish();
}

#[test]
fn a_holster_names_a_ready_instance_in_the_presented_frame_and_at_execution() {
    use native_engine::inventory::actor::Control;
    let request = |shown: &SeatImage, id| Command {
        control: Some((
            shown.local().actor().state.gameplay_revision(),
            Control::Holster(id),
        )),
        ..neutral()
    };
    let mut unexpected = vec![];
    for seat in 0..2 {
        let (mut p, a, b) = switched(seat);
        let id_a = a.local().actor().holster_target().unwrap();
        let id_b = b.local().actor().holster_target().unwrap();
        assert_ne!(id_a, id_b);
        assert_eq!(
            a.local().actor().state.gameplay_revision(),
            b.local().actor().state.gameplay_revision()
        );
        if p.shared.submit(&a, request(&b, id_b), 115).is_ok() {
            for now in 115..135 {
                p.step(now);
            }
            assert_eq!(p.image().local().actor().selected(), None);
            unexpected.push((seat, "other hand"));
        } else {
            // The request originally issued on A is preserved verbatim.
            // B is already selected on the host when it arrives.
            p.shared.submit(&a, request(&a, id_a), 115).unwrap();
            for now in 115..135 {
                p.step(now);
            }
            assert_eq!(p.image().local().actor().holster_target(), Some(id_b));
            p.shared.submit(&b, request(&b, id_b), 135).unwrap();
            for now in 135..160 {
                p.step(now);
            }
            assert_eq!(p.image().local().actor().held(), None);
            let sent: Vec<_> = p
                .sent
                .iter()
                .filter_map(|(t, c)| c.control.map(|(_, action)| (*t, action)))
                .collect();
            assert_eq!(
                sent,
                [(120, Control::Holster(id_a)), (140, Control::Holster(id_b))]
            );
        }
        p.finish();

        let mut p = Play::new(&flasks(), seat, 60);
        for now in 0..35 {
            if now == 15 {
                p.submit(
                    now,
                    Command {
                        slot: Some(3),
                        ..neutral()
                    },
                );
            }
            p.step(now);
        }
        let drawing = p.image();
        assert_eq!(drawing.local().actor().held(), Some(id_a));
        assert_eq!(drawing.local().actor().holster_target(), None);
        for now in 35..55 {
            p.step(now);
        }
        assert_eq!(p.image().local().actor().holster_target(), Some(id_a));
        if p.shared
            .submit(&drawing, request(&drawing, id_a), 55)
            .is_ok()
        {
            for now in 55..75 {
                p.step(now);
            }
            assert_eq!(p.image().local().actor().selected(), None);
            unexpected.push((seat, "not ready on screen"));
        } else {
            for now in 55..75 {
                p.step(now);
            }
            assert_eq!(p.image().local().actor().holster_target(), Some(id_a));
            assert!(p.sent.iter().all(|(_, c)| c.control.is_none()));
        }
        p.finish();
    }
    assert!(unexpected.is_empty(), "{unexpected:?}");
}
