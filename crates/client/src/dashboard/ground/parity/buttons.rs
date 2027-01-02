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
        // The old diagnostic pulse does not distinguish an early release
        // from a held retry. Use physical edges for the menu boundary.
        if case == HoldThenOpen {
            cmd.presses = Some(native_engine::simulation::Presses {
                hand: p.actor.held(),
                secondary: gameplay_press,
                ..Default::default()
            });
        }
        p.commit_item_input(tick, life.alive(), &player, world);
        let remote = host.step(&sim, tick, cmd, &scene).unwrap();
        let input = PlayerTick {
            lean: None,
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
        BeforeReady | Holster | PressInMenu | CancelAtReady | MissThenOpen | HoldThenOpen => None,
        Miss => (!short).then_some(39),
        Reselect | OpenAfterReselect => Some(44),
        _ => Some(34),
    };
    assert_eq!(
        starts,
        expected.into_iter().collect::<Vec<_>>(),
        "{case:?} {button:?}"
    );
    assert!(p.using.is_none());
    if matches!(case, MissThenOpen | HoldThenOpen) || case == Miss && short {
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

#[test]
fn respawn_keeps_inventory_but_resets_the_draw_clock_before_a_fresh_click() {
    let sim = Simulator::new(1).unwrap();
    let (sc, mut p, mut host) = setup(7, Some(2), false);
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut local = empty_world();
    let sight = DropWorld::default();
    p.initialize_ground(&player, sight).unwrap();
    let mut starts = Vec::new();
    for tick in 1..=180 {
        let mut cmd = Command::default();
        match tick {
            1 => {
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
            2 => {
                p.key(Tab, None, false);
                assert!(p.select_key(Digit3));
                cmd.slot = Some(2);
            }
            13 => {
                // Both adapters start this turn from the same dead state
                // during the first draw. No extra dead tick to clear the clock.
                assert_eq!(p.actor.held(), Some(1));
                assert!(!p.actor.equip_complete);
                life.damage(100, false);
                let mut saved = serde_json::to_value(host.freeze()).unwrap();
                saved["life"] = serde_json::to_value(&life).unwrap();
                host = serde_json::from_value::<SessionSave>(saved)
                    .unwrap()
                    .restore(&sc)
                    .unwrap();
                let previous = p.state.item(1).unwrap();
                let wall = vec![native_engine::Aabb {
                    min: [-1., 0., -1.],
                    max: [1., 3., 1.],
                }];
                let blocked = DropWorld {
                    boxes: &wall,
                    ..Default::default()
                };
                let before = (player.clone(), life.clone());
                assert_eq!(
                    Session::respawn_player(
                        &mut player,
                        &mut life,
                        &mut gestures,
                        [0.; 3],
                        blocked,
                        Some(&mut p.actor)
                    ),
                    Err(Reject::InvalidData)
                );
                assert_eq!((&player, &life), (&before.0, &before.1));
                assert!(!p.actor.equip_complete);
                assert!(
                    Session::respawn_player(
                        &mut player,
                        &mut life,
                        &mut gestures,
                        [0.; 3],
                        sight,
                        Some(&mut p.actor)
                    )
                    .unwrap()
                );
                cmd.respawn = true;
                assert_eq!(p.state.item(1), Some(previous));
                assert_eq!(p.quick().key(1), Some("3"));
            }
            14 => {
                p.button(Button::Primary, true, &life);
                p.button(Button::Primary, false, &life);
                cmd.primary = true;
            }
            _ => {}
        }
        p.commit_item_input(tick, life.alive(), &player, sight);
        let remote = host.step(&sim, tick, cmd, &Scene::default()).unwrap();
        move_local(
            &mut p,
            &mut player,
            &mut life,
            &mut gestures,
            (&sim, &mut local, sight),
            tick,
            cmd,
        );
        compare(&p, &host);
        assert_eq!(
            p.actor.equip_complete,
            host.actor().equip_complete,
            "tick {tick}"
        );
        assert_eq!(p.using.as_ref().map(|u| u.id()), host.snapshot().using);
        assert_eq!(player.position, host.snapshot().position);
        assert_eq!(life.vitals(), host.snapshot().vitals);
        if remote.started {
            starts.push(tick);
        }
        if matches!(tick, 13 | 17 | 70) {
            host = host.freeze().restore(&sc).unwrap();
        }
    }
    assert_eq!(starts, [17]);
    assert!(p.using.is_none());
    assert_eq!(p.state.item(1).unwrap().water, WaterKind::Empty);
}

#[test]
fn respawn_disarms_automatic_ladders_until_next_look_on_either_side() {
    use native_engine::{collision::StaticTriangleScene, ladder::LadderVolume};
    let terrain = HeightField::new([-5.; 2], 1., [11; 2], vec![0.; 121]).unwrap();
    let triangles = StaticTriangleScene::new(vec![]).unwrap();
    let sim = Simulator::new(1).unwrap();
    let paired = [-0.65, 0.65].map(|z| {
        let ladders = [LadderVolume::new(
            [0., 4., z],
            [0., 4., z],
            [0.6, 0.05, 4.],
            [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
        )
        .unwrap()];
        let scene = Scene {
            terrain: Some(&terrain),
            triangles: Some(&triangles),
            ladders: &ladders,
            ..Default::default()
        };
        let sight = DropWorld {
            terrain: Some(&terrain),
            triangles: Some(&triangles),
            ..Default::default()
        };
        let (sc, mut p, mut host) = setup(7, Some(2), false);
        let mut offline = empty_world();
        let mut life = Life::default();
        life.damage(100, false);
        let mut saved = serde_json::to_value(host.freeze()).unwrap();
        saved["life"] = serde_json::to_value(&life).unwrap();
        host = serde_json::from_value::<SessionSave>(saved)
            .unwrap()
            .restore(&sc)
            .unwrap();
        let mut player = Player::spawn([0.; 3]);
        let mut gestures = Default::default();
        p.initialize_ground(&player, sight).unwrap();
        assert!(
            Session::respawn_player(
                &mut player,
                &mut life,
                &mut gestures,
                [0.; 3],
                sight,
                Some(&mut p.actor)
            )
            .unwrap()
        );
        [1, 2].map(|tick| {
            let cmd = if tick == 1 {
                Command {
                    respawn: true,
                    ..Default::default()
                }
            } else {
                Command {
                    yaw: 18000,
                    ..Default::default()
                }
            };
            host.step(&sim, tick, cmd, &scene).unwrap();
            let yaw = std::f32::consts::PI;
            let turn = PlayerTick {
                lean: None,
                tick,
                input: Default::default(),
                ladder: LadderInput {
                    view_forward: [yaw.sin(), -yaw.cos()],
                    forward: 0.,
                },
                desired: Default::default(),
                direction: Vec3::Z,
                scene,
                world: &mut offline,
                simulator: &sim,
                attached: false,
            }
            .for_respawn(tick == 1);
            p.advance_player(turn, &mut player, &mut life, &mut gestures, yaw)
                .unwrap();
            assert_eq!(player.position, host.snapshot().position);
            compare(&p, &host);
            (player.is_climbing(), host.snapshot().climbing)
        })
    });
    assert_eq!(
        paired,
        [
            [(false, false), (false, false)],
            [(false, false), (true, true)]
        ]
    );
}

mod edges;
mod handoff;
mod personal;
mod resume;
