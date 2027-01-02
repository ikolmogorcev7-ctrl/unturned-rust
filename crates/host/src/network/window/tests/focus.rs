use super::*;
use native_engine::{PlayerStance, camera::Shoulder, gestures::Command::Select};

fn rest() -> Vec<u8> {
    let mut profile: serde_json::Value = serde_json::from_slice(&rules()).unwrap();
    profile["gestures"] = json!([{"id":"rest","hold":{"stance":"crouch"}},{"id":"stay","hold":{"stance":"stand","level_view":true}}]);
    serde_json::to_vec(&profile).unwrap()
}

fn pose(cmd: Command) -> (i16, i16, bool, Option<Shoulder>) {
    (cmd.yaw, cmd.pitch, cmd.third_person, cmd.shoulder)
}

#[test]
fn focus_loss_never_rewinds_a_scheduled_view_or_commits_an_unscheduled_one() {
    for seat in 0..2 {
        let (mut p, _, b) = switched(seat);
        let turn = Command {
            yaw: 9000,
            pitch: 1000,
            third_person: true,
            shoulder: Some(Shoulder::Left),
            lean: Some(Shoulder::Right),
            stance: PlayerStance::Crouch,
            ..neutral()
        };
        p.shared.submit(&b, turn, 115).unwrap();
        p.step(115);
        assert!(
            p.sent
                .iter()
                .any(|&(n, c)| n == 120 && pose(c) == pose(turn))
        );
        // A more recent turn and key have not yet been assigned a date.
        p.shared
            .submit(
                &b,
                Command {
                    yaw: -7700,
                    jump: true,
                    ..turn
                },
                116,
            )
            .unwrap();
        p.shared.input.cancel(116);
        for now in 116..155 {
            p.step(now);
            let predicted = p.peer.shown().expect("flat map supports prediction");
            assert!(predicted.tick() >= 121);
            assert_eq!(pose(predicted.view()), pose(turn));
            assert_eq!(predicted.view().lean, None);
            assert_eq!(predicted.player().stance(), PlayerStance::Crouch);
            assert_eq!(p.corrections, Corrections::default());
            let host = p.room.active().game().snapshot(seat).unwrap();
            let local = p
                .room
                .active()
                .game()
                .observation(ids()[seat])
                .unwrap()
                .personal;
            let current = serde_json::to_value(local).unwrap()["view"].clone();
            if host.tick >= 120 {
                assert_eq!(current["yaw"], 9000, "host tick {}", host.tick);
                assert_eq!(current["pitch"], 1000);
                assert_eq!(current["third_person"], true);
                assert_eq!(current["shoulder"], json!(Shoulder::Left));
                assert_eq!(host.stance, PlayerStance::Crouch);
                assert_eq!(host.position, [0.; 3]);
                if host.tick > 120 {
                    assert!(current["lean"].is_null());
                }
            }
        }
        let c = p
            .sent
            .iter()
            .filter(|(_, cmd)| cmd.presses.is_some_and(|e| e.cancel))
            .map(|(tick, _)| *tick)
            .collect::<Vec<_>>();
        assert_eq!(c, [121]);
        assert_eq!(pose(p.image().local().view()), pose(turn));
        p.finish();
    }
}

#[test]
fn focus_loss_stops_a_held_gesture_but_silent_presentation_does_not() {
    for seat in 0..2 {
        let mut p = Play::new(&rest(), seat, 60);
        let pose = [PlayerStance::Crouch, PlayerStance::Stand][seat];
        for now in 0..90 {
            if now == 15 {
                p.submit(
                    now,
                    Command {
                        stance: pose,
                        yaw: 300,
                        gesture: Some(Select(seat)),
                        ..neutral()
                    },
                );
            }
            if now == 65 {
                p.shared.input.cancel(65);
            }
            p.step(now);
            if now >= 33 {
                let state = p.room.active().game().snapshot(seat).unwrap();
                assert_eq!(
                    state.gesture,
                    (state.tick < 70).then_some(seat as u8),
                    "seat {seat} tick {}",
                    state.tick
                );
                assert_eq!(state.stance, pose);
            }
        }
        p.finish();
    }
}

#[test]
fn losing_focus_before_the_first_assignment_preserves_a_restored_view() {
    for seat in 0..2 {
        let mut p = Play::new(&rules(), seat, 60);
        let prior = Command {
            stance: PlayerStance::Crouch,
            yaw: 3300,
            pitch: -1500,
            ..neutral()
        };
        for now in 0..45 {
            if now == 20 {
                p.submit(now, prior);
            }
            p.step(now);
        }
        let shown = p.image();
        assert_eq!(pose(shown.local().view()), pose(prior));
        assert_eq!(shown.local().player.stance(), PlayerStance::Crouch);
        p.shared.input = Inputs::default();
        p.shared
            .submit(
                &shown,
                Command {
                    jump: true,
                    yaw: -2200,
                    ..neutral()
                },
                45,
            )
            .unwrap();
        p.shared.input.cancel(45);
        for now in 45..75 {
            p.step(now);
            assert_eq!(pose(p.image().local().view()), pose(prior));
            assert_eq!(p.image().local().player.stance(), PlayerStance::Crouch);
        }
        assert!(!p.sent.iter().any(|(_, cmd)| cmd.jump));
        p.finish();
    }
}

#[test]
fn a_delivered_pause_a_gap_and_explicit_cancellation_differ_before_a_pending_drink() {
    enum Mode {
        Gap,
        Pause,
        Cancel,
    }
    for seat in 0..2 {
        for mode in [Mode::Gap, Mode::Pause, Mode::Cancel] {
            let (mut p, _, shown) = switched(seat);
            let held = shown.local().actor().held().unwrap();
            p.step(115);
            p.submit(
                116,
                Command {
                    primary: true,
                    ..neutral()
                },
            );
            p.step(116);
            // The held button was accepted for 121. Before the
            // equipment sample at 125, vary only the request for 122.
            p.shared.input = Inputs::default();
            match mode {
                Mode::Gap => p.skip = Some(122),
                Mode::Pause => {}
                Mode::Cancel => p.shared.input.cancel(117),
            }
            for now in 117..=124 {
                p.step(now);
                if matches!(now, 120 | 121) {
                    let state = p.room.active().game().observation(ids()[seat]).unwrap();
                    let b = &serde_json::to_value(state.personal).unwrap()["buttons"];
                    let still_held = now == 120 || matches!(mode, Mode::Gap);
                    let pending = now == 120 || !matches!(mode, Mode::Cancel);
                    assert_eq!(b["held"], still_held);
                    assert_eq!(b["pending"], json!(pending.then_some(held)));
                }
            }
            let state = p.room.active().game().snapshot(seat).unwrap();
            assert_eq!(state.tick, 125);
            let started = !matches!(mode, Mode::Cancel);
            assert_eq!(state.using, started.then_some(held));
            assert_eq!(state.revision, u64::from(started));
            p.finish();
        }
    }
}

#[test]
fn only_the_two_idle_commands_can_request_the_existing_pose() {
    for cancel in [false, true] {
        let c = Command::pause_input(cancel);
        assert!(c.valid_explicit() && !c.valid_single());
        assert_eq!(
            serde_json::from_slice::<Command>(&serde_json::to_vec(&c).unwrap()).unwrap(),
            c
        );
        for bad in [
            Command { presses: None, ..c },
            Command { yaw: 1, ..c },
            Command { jump: true, ..c },
            Command {
                stance: PlayerStance::Crouch,
                ..c
            },
            Command { slot: Some(2), ..c },
            Command {
                gesture: Some(Select(0)),
                ..c
            },
            Command {
                gesture: Command::pause_input(!cancel).gesture,
                ..c
            },
            Command { primary: true, ..c },
            Command { axes: [0, 1], ..c },
        ] {
            assert!(!bad.valid() && !bad.valid_explicit());
        }
    }
    let old = serde_json::to_value(Command::default()).unwrap();
    assert!(old.get("keep_pose").is_none());
}
