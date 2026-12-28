//! Replay the physical edges, including edges between two consecutive
//! ticks. The window and host see independent actors on the same scene.
use super::super::completed::gameplay;
use super::*;
use native_engine::{Aabb, simulation::TurnInput};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trace {
    AcrossReady,
    EarlyRelease,
    Hold,
    ReleaseAfterMiss,
    ReleaseBeforeFrame,
    TapTwice,
    ReleasePress,
    TapAfterMiss,
    Reselect,
    Release,
    LoseFocus,
    CancelDuringUse,
    Stale,
    StopTap,
    StopOnFrame,
    StopBefore,
    StopAcross,
    StopHold,
    StopAfter,
    StopSame,
    DoubleEdge,
    OneDown,
    DownUpDown,
    SplitDown,
}

impl Trace {
    fn events(self, tick: u64) -> &'static [bool] {
        use Trace::*;
        match (self, tick) {
            (StopBefore | StopAcross, 33) => &[true],
            (StopBefore | StopAcross, 145) => &[false],
            (StopBefore, 148) => &[true, false],
            (StopAcross, 149) => &[true],
            (StopAcross, 150) => &[false],
            (StopOnFrame, 33) => &[true],
            (StopOnFrame, 145) => &[false],
            (StopOnFrame, 149) => &[true, false],
            (OneDown | SplitDown, 31) | (SplitDown, 33) => &[true],
            (SplitDown, 32) => &[false],
            (DownUpDown, 31) => &[true, false, true],
            (OneDown | SplitDown | DownUpDown, 121) => &[false],
            (StopTap | StopHold | StopAfter | StopSame | DoubleEdge, 33) => &[true],
            (StopTap | StopHold | StopAfter, 145) => &[false],
            (StopTap | StopHold, 146) => &[true],
            (StopTap, 147) => &[false],
            (StopSame, 146) => &[false, true],
            (StopAfter, 150) => &[true, false],
            (StopHold | StopSame, 155) => &[false],
            (DoubleEdge, 146) => &[false],
            (DoubleEdge, 147) => &[true, false, true],
            (DoubleEdge, 155) => &[false],
            (AcrossReady | EarlyRelease, 28) => &[true],
            (AcrossReady, 31) | (EarlyRelease, 29) => &[false],
            (Release | LoseFocus | CancelDuringUse, 30) => &[true],
            (Release, 31) => &[false],
            (Hold | ReleasePress | ReleaseAfterMiss | ReleaseBeforeFrame, 33) => &[true],
            (Hold, 40) | (ReleaseAfterMiss, 35) | (ReleaseBeforeFrame, 38) | (ReleasePress, 35) => {
                &[false]
            }
            (ReleasePress, 34) => &[false, true],
            (TapTwice, 33 | 34) | (TapAfterMiss, 34 | 35) | (Reselect, 42) => &[true, false],
            _ => &[],
        }
    }
}

fn compare_trace(trace: Trace, button: Button, mouse_first: bool) {
    let sim = Simulator::new(1).unwrap();
    let primary = button == Button::Primary;
    let two = matches!(trace, Trace::OneDown | Trace::SplitDown | Trace::DownUpDown);
    let stop = matches!(
        trace,
        Trace::StopTap
            | Trace::StopOnFrame
            | Trace::StopBefore
            | Trace::StopAcross
            | Trace::StopHold
            | Trace::StopAfter
            | Trace::StopSame
            | Trace::DoubleEdge
    );
    let (profile, mut panel, _) =
        setup(7, Some(if primary && !stop && !two { 2 } else { 0 }), false);
    let mut local = empty_world();
    local.obstacles.push(Aabb {
        min: [-2., 0., -2.05],
        max: [2., 2.5, -2.],
    });
    let mut host = Session::new(local.clone(), &profile).unwrap();
    let waters = [WaterVolume {
        center: [0., 1.75, -2.],
        size: [0.08; 3],
        water: WaterKind::Clean,
    }];
    let scene = Scene {
        waters: &waters,
        ..Default::default()
    };
    panel.ground.as_mut().unwrap().waters = waters.to_vec();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    panel
        .initialize_ground(
            &player,
            DropWorld {
                boxes: &local.obstacles,
                ..Default::default()
            },
        )
        .unwrap();
    let mut down = false;
    let (mut client_starts, mut host_starts) = (Vec::new(), Vec::new());
    let mut difference = None;
    for tick in 1..=if stop || two { 340 } else { 210 } {
        let mut command = Command {
            yaw: if tick == 34
                && matches!(
                    trace,
                    Trace::Hold
                        | Trace::ReleaseAfterMiss
                        | Trace::ReleaseBeforeFrame
                        | Trace::TapTwice
                        | Trace::ReleasePress
                        | Trace::TapAfterMiss
                ) {
                18000
            } else {
                0
            },
            ..Default::default()
        };
        if tick == 1 {
            panel.set_mode(Mode::Inventory);
            panel.context = Some((1, [0., 0.]));
            panel.key(Digit3, None, false);
            command.control = Some((
                0,
                Control::Bind {
                    index: 0,
                    item: Some(1),
                },
            ));
        }
        if tick == 2 {
            panel.key(Tab, None, false);
        }
        let edges = trace.events(tick);
        let press = edges.contains(&true);
        let hand = panel.actor.held();
        for first in [true, false] {
            if mouse_first == first {
                for &edge in edges {
                    assert_ne!(edge, down);
                    panel.button(button, edge, &life);
                    down = edge;
                }
            }
            if first && (tick == 2 || trace == Trace::Reselect && matches!(tick, 30 | 42)) {
                assert!(panel.select_key(Digit3));
                command.slot = Some(2);
            }
        }
        let stale = trace == Trace::Stale && tick == 30;
        let cancel = matches!(
            (trace, tick),
            (Trace::LoseFocus, 31) | (Trace::CancelDuringUse, 35)
        );
        if cancel {
            panel.actor.buttons.cancel();
            down = false;
        }
        if press {
            assert_eq!(hand, Some(1));
        }
        command.primary = primary && (down || stale);
        command.secondary = !primary && (down || stale);
        command.presses = Some(native_engine::simulation::Presses {
            hand: if stale {
                Some(999)
            } else if cancel {
                None
            } else {
                hand
            },
            cancel,
            primary: primary && (press || stale),
            secondary: !primary && (press || stale),
            primary_released: primary && edges.contains(&false),
            secondary_released: !primary && edges.contains(&false),
        });
        // An empty primary press succeeds without starting a drink. Keep
        // holding it while the other button fills the flask at frame 8.
        if (stop && tick == 38) || (two && tick == 33) {
            panel.button(Button::Secondary, true, &life);
            panel.button(Button::Secondary, false, &life);
            command.presses.as_mut().unwrap().secondary = true;
        }
        panel.commit_item_input(
            tick,
            life.alive(),
            &player,
            DropWorld {
                boxes: &local.obstacles,
                ..Default::default()
            },
        );
        let command =
            serde_json::from_slice::<Command>(&serde_json::to_vec(&command).unwrap()).unwrap();
        let remote = host.step(&sim, tick, command, &scene).unwrap();
        let look = TurnInput::looking((f32::from(command.yaw) * 0.01).to_radians(), 0.);
        let reply = panel
            .advance_player(
                PlayerTick {
                    tick,
                    input: look.movement,
                    desired: command.stance,
                    ladder: look.ladder,
                    direction: look.direction,
                    lean: None,
                    world: &mut local,
                    simulator: &sim,
                    scene,
                    attached: false,
                },
                &mut player,
                &mut life,
                &mut gestures,
                0.,
            )
            .unwrap()
            .hands
            .unwrap();
        if reply.action.started {
            client_starts.push(tick);
        }
        if remote.started {
            host_starts.push(tick);
        }
        let left = gameplay(panel.completed(&local, &player, &life, &gestures).unwrap());
        let right = gameplay(host.completed());
        if matches!(trace, Trace::AcrossReady | Trace::EarlyRelease) && matches!(tick, 28..=31) {
            let want = json!((trace == Trace::AcrossReady && tick >= 29).then_some(1));
            let field = if primary {
                "pending"
            } else {
                "secondary_pending"
            };
            for state in [&left, &right] {
                assert_eq!(state["buttons"].get(field), Some(&want), "{trace:?} {tick}");
            }
        }
        if !primary
            && matches!(tick, 34 | 35 | 38)
            && matches!(
                trace,
                Trace::ReleaseAfterMiss
                    | Trace::ReleaseBeforeFrame
                    | Trace::TapTwice
                    | Trace::ReleasePress
                    | Trace::Hold
                    | Trace::TapAfterMiss
            )
        {
            let pending = json!((trace == Trace::TapAfterMiss && tick >= 35).then_some(1));
            for state in [&left, &right] {
                assert_eq!(
                    state["buttons"].get("secondary_pending"),
                    Some(&pending),
                    "{trace:?} {tick}"
                );
            }
        }
        if two && tick == 34 {
            for state in [&left, &right] {
                assert_eq!(
                    state["buttons"]["primary_latched"],
                    trace == Trace::OneDown,
                    "{trace:?}"
                );
                assert_eq!(state["buttons"]["secondary_latched"], false);
            }
        }
        if stop && matches!(tick, 34 | 39 | 144) {
            for state in [&left, &right] {
                assert_eq!(
                    state["buttons"]["primary_latched"], true,
                    "{trace:?} {tick}"
                );
            }
            if tick == 144 {
                assert!(panel.using.is_none());
                assert_eq!(panel.state.item(1).unwrap().water, WaterKind::Clean);
            }
        }
        if stop && tick == 149 {
            for state in [&left, &right] {
                assert_eq!(
                    state["buttons"].get("pending"),
                    Some(&json!(null)),
                    "{trace:?}"
                );
                assert_eq!(state["buttons"]["primary_latched"], false);
            }
        }
        if difference.is_none()
            && (left != right
                || remote.outcome != reply.action.outcome
                || remote.equipment != reply.equipment)
        {
            difference = Some((tick, left["buttons"].clone(), right["buttons"].clone()));
        }
        if matches!(
            tick,
            28 | 29 | 30 | 31 | 33 | 34 | 32 | 35 | 38 | 39 | 42 | 44 | 116 | 120 | 144..=150 | 154
        ) {
            let bytes = serde_json::to_vec(&host.freeze()).unwrap();
            host = serde_json::from_slice::<SessionSave>(&bytes)
                .unwrap()
                .restore(&profile)
                .unwrap();
            assert_eq!(serde_json::to_vec(&host.freeze()).unwrap(), bytes);
        }
    }
    let expected = match trace {
        Trace::OneDown => vec![34],
        Trace::SplitDown | Trace::DownUpDown => vec![34, 120],
        Trace::StopTap | Trace::StopOnFrame | Trace::StopBefore | Trace::StopAcross => vec![39],
        Trace::StopAfter | Trace::StopHold | Trace::StopSame | Trace::DoubleEdge => vec![39, 154],
        Trace::Reselect => vec![44],
        Trace::Stale | Trace::LoseFocus => vec![],
        Trace::AcrossReady | Trace::Release | Trace::CancelDuringUse => vec![34],
        Trace::EarlyRelease => vec![],
        _ if primary => vec![34],
        Trace::Hold | Trace::TapAfterMiss => vec![39],
        Trace::ReleaseAfterMiss
        | Trace::ReleaseBeforeFrame
        | Trace::TapTwice
        | Trace::ReleasePress => vec![],
    };
    assert_eq!(client_starts, expected, "panel {trace:?} {button:?}");
    assert_eq!(host_starts, expected, "host {trace:?} {button:?}");
    assert_eq!(difference, None, "{trace:?} {button:?}");
    assert!(panel.using.is_none());
}

#[test]
fn adjacent_secondary_taps_do_not_repeat_a_miss_on_a_later_target() {
    compare_trace(Trace::TapTwice, Button::Secondary, true);
}
#[test]
fn releasing_and_pressing_again_differs_from_a_hold_with_the_same_levels() {
    compare_trace(Trace::Hold, Button::Secondary, true);
    compare_trace(Trace::ReleasePress, Button::Secondary, true);
}
#[test]
fn releasing_on_the_tick_after_a_miss_cannot_queue_a_refill() {
    compare_trace(Trace::ReleaseAfterMiss, Button::Secondary, true);
}
#[test]
fn releasing_just_before_the_next_sample_cannot_queue_a_refill() {
    compare_trace(Trace::ReleaseBeforeFrame, Button::Secondary, true);
}
#[test]
fn a_fresh_press_after_a_miss_can_still_queue_the_next_refill() {
    compare_trace(Trace::TapAfterMiss, Button::Secondary, true);
}
#[test]
fn primary_edges_rearm_without_a_second_effect_during_a_drink() {
    for trace in [
        Trace::Hold,
        Trace::TapTwice,
        Trace::ReleasePress,
        Trace::TapAfterMiss,
    ] {
        compare_trace(trace, Button::Primary, true);
    }
}
#[test]
fn the_first_held_sample_after_drawing_is_distinct_from_a_retry() {
    for button in [Button::Primary, Button::Secondary] {
        for trace in [Trace::AcrossReady, Trace::EarlyRelease] {
            compare_trace(trace, button, true);
        }
    }
}
#[test]
fn a_delivered_focus_loss_cancels_pending_but_not_started_use() {
    for button in [Button::Primary, Button::Secondary] {
        for trace in [Trace::Release, Trace::CancelDuringUse, Trace::LoseFocus] {
            compare_trace(trace, button, true);
        }
    }
}
#[test]
fn a_short_press_with_the_slot_in_either_order_is_bound_to_the_same_hand() {
    for button in [Button::Primary, Button::Secondary] {
        for first in [true, false] {
            compare_trace(Trace::Reselect, button, first);
        }
    }
}

#[test]
fn the_wrong_hand_cannot_start_use_or_leave_a_pending_click() {
    for button in [Button::Primary, Button::Secondary] {
        compare_trace(Trace::Stale, button, true);
    }
}

#[test]
fn an_accepted_primary_is_stopped_after_processing_new_presses_in_the_same_frame() {
    compare_trace(Trace::StopTap, Button::Primary, true);
}
#[test]
fn a_new_hold_after_stopping_can_start_one_frame_later() {
    compare_trace(Trace::StopHold, Button::Primary, true);
    compare_trace(Trace::StopSame, Button::Primary, true);
    compare_trace(Trace::DoubleEdge, Button::Primary, true);
}
#[test]
fn a_fresh_press_after_the_stop_frame_can_drink() {
    compare_trace(Trace::StopAfter, Button::Primary, true);
}

#[test]
fn start_and_stop_survive_two_down_edges_with_one_final_high_level() {
    compare_trace(Trace::OneDown, Button::Primary, true);
    compare_trace(Trace::DownUpDown, Button::Primary, true);
    compare_trace(Trace::SplitDown, Button::Primary, true);
}

#[test]
fn an_edge_on_the_stop_frame_cannot_reappear_as_an_extra_click() {
    for trace in [Trace::StopBefore, Trace::StopOnFrame, Trace::StopAcross] {
        compare_trace(trace, Button::Primary, true);
    }
}
