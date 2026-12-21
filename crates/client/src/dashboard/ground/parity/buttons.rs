//! One physical press, optionally on the same tick as a number key.
//! The window observes edges. The host sees the corresponding level at each tick.
use super::*;
use native_engine::{
    ground::WaterVolume,
    inventory::{actor::Control, refill::Button},
    terrain::HeightField,
};
use winit::keyboard::KeyCode::{Digit3, Tab};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    BeforeReady,
    AtReady,
    Ready,
    Miss,
    HoldThenOpen,
    Holster,
    Reselect,
    OpenAfterPress,
    PressInMenu,
    OpenAtReady,
    OpenAfterReselect,
    CancelAtReady,
    MissThenOpen,
}

fn exercise(case: Case, button: Button, mouse_first: bool, short: bool) {
    use Case::*;
    let sim = Simulator::new(1).unwrap();
    let drinking = button == Button::Primary;
    let (sc, mut p, mut host) = setup(7, Some(if drinking { 2 } else { 0 }), false);
    let terrain = HeightField::new([-5.; 2], 1., [11; 2], vec![0.; 121]).unwrap();
    let waters = [WaterVolume {
        center: [0., 0., -1.],
        size: [4.; 3],
        water: WaterKind::Clean,
    }];
    let triangles = native_engine::collision::StaticTriangleScene::new(Vec::new()).unwrap();
    let scene = Scene {
        terrain: Some(&terrain),
        triangles: Some(&triangles),
        waters: &waters,
        ..Default::default()
    };
    p.ground.as_mut().unwrap().waters = waters.to_vec();
    let world = DropWorld {
        terrain: Some(&terrain),
        triangles: Some(&triangles),
        ..Default::default()
    };
    let mut player = Player::spawn([0.; 3]);
    let mut local_world = empty_world();
    let mut life = Life::default();
    let mut gestures = Default::default();
    p.initialize_ground(&player, world).unwrap();
    let press = match case {
        BeforeReady => 28,
        AtReady | OpenAtReady | CancelAtReady => 29,
        Miss | HoldThenOpen | MissThenOpen => 34,
        Reselect | OpenAfterReselect => 42,
        _ => 30,
    };
    let release = match case {
        Miss | HoldThenOpen | MissThenOpen if !short => 40,
        _ if short => press,
        _ => press + 1,
    };
    let reselect = matches!(case, Reselect | OpenAfterReselect);
    let mut starts = Vec::new();
    for tick in 1..=210 {
        let upward = (matches!(case, Miss | MissThenOpen) && tick == press)
            || (case == HoldThenOpen && (34..=39).contains(&tick));
        let mut cmd = Command {
            pitch: if upward { 4500 } else { -4500 },
            ..Default::default()
        };
        if tick == 1 {
            p.set_mode(Mode::Inventory);
            p.context = Some((1, [0., 0.]));
            p.key(Digit3, None, false);
            cmd.control = Some((
                0,
                Control::Bind {
                    index: 0,
                    item: Some(1),
                },
            ));
        }
        if tick == 2 {
            p.key(Tab, None, false);
        }
        if (tick == press && case == PressInMenu) || (tick == 40 && case == HoldThenOpen) {
            assert!(p.open_key(Tab));
            p.actor.buttons.release_latches();
        }
        if tick == press && mouse_first {
            p.button(button, true, &life);
        }
        if tick == 2 || tick == 30 && (case == Holster || reselect) || tick == 42 && reselect {
            assert!(p.mode == Mode::Closed && p.select_key(Digit3));
            cmd.slot = Some(2);
        }
        if tick == press && !mouse_first {
            p.button(button, true, &life);
        }
        // A short offline click has two edges inside this tick. For the
        // host it is represented by a one-tick pulse, as on the wire.
        if tick == release {
            p.button(button, false, &life);
        }
        let gameplay_press = tick == press && !matches!(case, PressInMenu | CancelAtReady);
        let held = tick > press && tick < release && p.mode == Mode::Closed;
        if gameplay_press || held {
            cmd.primary = drinking;
            cmd.secondary = !drinking;
        }
        if tick == press
            && matches!(
                case,
                OpenAfterPress | OpenAtReady | OpenAfterReselect | CancelAtReady | MissThenOpen
            )
        {
            assert!(p.open_key(Tab));
            p.actor.buttons.release_latches();
            if case == CancelAtReady {
                p.actor.buttons.cancel();
            }
        }
        p.commit_item_input(tick, life.alive(), &player, world);
        let remote = host.step(&sim, tick, cmd, &scene).unwrap();
        let input = PlayerTick {
            tick,
            input: Default::default(),
            desired: cmd.stance,
            ladder: LadderInput {
                view_forward: [0., -1.],
                forward: 0.,
            },
            direction: Vec3::new(0., if upward { 1. } else { -1. }, -1.).normalize(),
            world: &mut local_world,
            simulator: &sim,
            scene,
            attached: false,
        };
        let local = p
            .advance_player(input, &mut player, &mut life, &mut gestures, 0.)
            .unwrap()
            .hands
            .unwrap();
        assert_eq!(
            local.action.started, remote.started,
            "{case:?} {button:?} first={mouse_first} short={short} tick {tick}"
        );
        assert_eq!(local.action.outcome, remote.outcome);
        assert_eq!(local.equipment, remote.equipment);
        if remote.started {
            starts.push(tick);
        }
        compare(&p, &host);
        let snapshot = host.snapshot();
        assert_eq!(snapshot.using, p.using.as_ref().map(|action| action.id()));
        assert_eq!(snapshot.vitals, life.vitals());
        if matches!(tick, 29 | 30 | 34 | 39 | 42 | 44) {
            let bytes = serde_json::to_vec(&host.freeze()).unwrap();
            host = serde_json::from_slice::<SessionSave>(&bytes)
                .unwrap()
                .restore(&sc)
                .unwrap();
        }
    }
    let expected = match case {
        BeforeReady | Holster | PressInMenu | CancelAtReady | MissThenOpen => None,
        Miss => (!short).then_some(39),
        Reselect | OpenAfterReselect | HoldThenOpen => Some(44),
        _ => Some(34),
    };
    assert_eq!(
        starts,
        expected.into_iter().collect::<Vec<_>>(),
        "{case:?} {button:?}"
    );
    assert!(p.using.is_none());
    if case == MissThenOpen || case == Miss && short {
        assert_eq!(p.state.item(1).unwrap().water, WaterKind::Empty);
    }
    if expected.is_some() {
        assert_eq!(
            p.state.item(1).unwrap().water,
            if drinking {
                WaterKind::Empty
            } else {
                WaterKind::Clean
            }
        );
    }
}
#[test]
fn press_on_last_release_tick_follows_reselection_in_either_input_order() {
    for button in [Button::Primary, Button::Secondary] {
        for mouse_first in [true, false] {
            exercise(Case::Reselect, button, mouse_first, false);
        }
    }
}
#[test]
fn readiness_holstering_and_the_open_inventory_gate_both_buttons() {
    use Case::*;
    for case in [
        BeforeReady,
        AtReady,
        Ready,
        Holster,
        OpenAfterPress,
        PressInMenu,
    ] {
        for button in [Button::Primary, Button::Secondary] {
            exercise(case, button, true, false);
        }
    }
}

#[test]
fn same_tick_release_and_reselection_preserve_a_click_on_the_returning_item() {
    for button in [Button::Primary, Button::Secondary] {
        for mouse_first in [true, false] {
            exercise(Case::Reselect, button, mouse_first, true);
        }
    }
}

#[test]
fn a_short_click_is_sampled_only_on_its_tick_including_the_ready_boundary() {
    for button in [Button::Primary, Button::Secondary] {
        for case in [
            Case::BeforeReady,
            Case::AtReady,
            Case::Ready,
            Case::Holster,
            Case::PressInMenu,
            Case::OpenAfterPress,
        ] {
            exercise(case, button, true, true);
        }
    }
}

#[test]
fn only_a_continuing_hold_retries_a_miss_after_the_view_turns_to_water() {
    for short in [false, true] {
        exercise(Case::Miss, Button::Secondary, true, short);
    }
    exercise(Case::HoldThenOpen, Button::Secondary, true, false);
}

#[test]
fn opening_the_menu_after_a_ready_boundary_click_keeps_the_gameplay_press() {
    for button in [Button::Primary, Button::Secondary] {
        for short in [false, true] {
            exercise(Case::OpenAtReady, button, true, short);
        }
    }
}

#[test]
fn opening_the_menu_after_a_reselection_keeps_only_the_prior_click() {
    for button in [Button::Primary, Button::Secondary] {
        for short in [false, true] {
            for first in [false, true] {
                exercise(Case::OpenAfterReselect, button, first, short);
            }
        }
    }
}

#[test]
fn focus_loss_cancels_the_press_and_the_cursor_suppresses_held_retries() {
    for short in [false, true] {
        for button in [Button::Primary, Button::Secondary] {
            exercise(Case::CancelAtReady, button, true, short);
        }
        exercise(Case::MissThenOpen, Button::Secondary, true, short);
    }
}
