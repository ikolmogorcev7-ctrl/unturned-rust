//! Logical inputs when the cursor closes or Vision remaps a held button.
//! SDK c8f74c43 PlayerEquipment.cs:2631–2663,2902–2912,3089–3164,3324–3352.
use super::super::completed::gameplay;
use super::*;
use crate::vision::VisionInput;
use native_engine::{
    Aabb,
    inventory::{equipment::Change, use_action::Outcome},
    life::Consumable,
    simulation::{CompletedSeat, Presses, TurnInput},
};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trace {
    Recapture,
    UpInBag,
    NoGrab,
    Resize,
    MissingStart,
    Release,
    Tap,
    Expiry,
    Remap,
    Pending,
    Unheld,
}
use Trace::*;

// One bit per logical button. A Stop is independent of the final level.
const PRIMARY: u8 = 1;
const SECONDARY: u8 = 2;
const BOTH: u8 = PRIMARY | SECONDARY;

fn pair_bits(mask: u8) -> [bool; 2] {
    [mask & PRIMARY != 0, mask & SECONDARY != 0]
}

fn opposite(button: Button) -> Button {
    match button {
        Button::Primary => Button::Secondary,
        Button::Secondary => Button::Primary,
    }
}

impl Trace {
    fn bag(self) -> bool {
        matches!(self, Recapture | UpInBag | NoGrab | Resize | MissingStart)
    }

    // Final level, Start, Stop. Always send explicit edges, even when empty.
    // The host never sees presses made under the inventory cursor.
    fn command(self, tick: u64, action: u8) -> Command {
        let other = BOTH ^ action;
        let (level, start, stop) = match (self, tick) {
            (Recapture | Release, 35) => (action, action, 0),
            (MissingStart, 35) => (action, 0, 0),
            (Recapture | Release | MissingStart | Remap, 36) => (0, 0, action),
            (Tap, 35) => (0, action, action),
            (Expiry, 62) | (Remap, 33) => (other, other, 0),
            (Expiry, 63) | (Remap, 34) => (other, 0, 0),
            (Expiry, 64) | (Remap, 35) => (action, action, other),
            (Expiry, 65) => (0, 0, action),
            (Pending, 35) => (action, action, 0),
            (Pending, 36) => (other, other, action),
            (Pending, 37) => (0, 0, other),
            _ => (0, 0, 0),
        };
        let cancel = matches!(self, NoGrab | Resize) && tick == 35;
        let [primary, secondary] = pair_bits(level);
        let [primary_released, secondary_released] = pair_bits(stop);
        Command {
            primary,
            secondary,
            presses: Some(Presses {
                hand: (tick > 2 && !cancel).then_some(1),
                primary: start & PRIMARY != 0,
                secondary: start & SECONDARY != 0,
                primary_released,
                secondary_released,
                cancel,
            }),
            control: (tick == 1).then_some((
                0,
                Control::Bind {
                    index: 0,
                    item: Some(1),
                },
            )),
            slot: (tick == 2).then_some(2),
            ..Default::default()
        }
    }

    fn input(self, p: &mut Panel, life: &Life, tick: u64, action: Button, swapped: bool) {
        let other = opposite(action);
        match tick {
            1 => {
                p.set_mode(Mode::Inventory);
                p.context = Some((1, [0., 0.]));
                p.key(Digit3, None, false);
            }
            2 => {
                p.key(Tab, None, false);
                assert!(p.mode == Mode::Closed && p.select_key(Digit3));
            }
            33 if self.bag() => {
                assert!(p.open_key(Tab) && p.mode == Mode::Inventory);
                p.actor.buttons.release_latches();
            }
            34 if self.bag() => {
                assert_eq!(p.use_target(life), None);
                p.button(action, true, life);
            }
            35 if self.bag() => {
                if self == UpInBag {
                    p.button(action, false, life);
                }
                // Inject the result of the OS grab. No window, no recapture
                // attempt on the NoGrab path (dashboard/input.rs:351–359).
                if self == Resize {
                    p.set_mode(Mode::Closed);
                } else {
                    p.key(Tab, None, false);
                }
                assert!(p.mode == Mode::Closed);
                if matches!(self, NoGrab | Resize) {
                    p.actor.buttons.cancel();
                } else {
                    let target = p.use_target(life);
                    assert_eq!(target, Some(1));
                    p.actor.buttons.sample(target, life);
                }
            }
            35 if matches!(self, Tap | Release | Pending) => {
                p.button(action, true, life);
                if self == Tap {
                    p.button(action, false, life);
                }
            }
            36 if matches!(self, Recapture | MissingStart | Release | Remap) => {
                p.button(action, false, life);
            }
            62 | 65 if self == Expiry => {
                assert_eq!(swapped, tick == 62);
                p.button(if swapped { other } else { action }, tick == 62, life);
            }
            33 if self == Remap => p.button(other, true, life),
            _ if matches!((self, tick), (Remap, 35) | (Pending | Unheld, 36)) => {
                let target = p.use_target(life);
                assert_eq!(target, Some(1));
                p.actor.buttons.swap_held(target, life);
            }
            37 if self == Pending => p.button(other, false, life),
            _ => {}
        }
    }

    // Inspect each completed seat independently. After a vision change the
    // panel has already remapped its levels, while the host will receive the
    // edges with the next command. Do not mask the differing buttons.
    fn buttons(self, tick: u64, action: u8, panel: bool) -> Value {
        let other = BOTH ^ action;
        let latch = other & PRIMARY; // Only an empty primary attempt latches.
        let prior = if panel { 0 } else { other };
        let old_latch = prior & PRIMARY;
        let queued = if self == MissingStart && !panel {
            0
        } else {
            action
        };
        // held, pending, stop, latched
        let (held, pending, stops, latched) = match (self, tick) {
            (_, 34) if self.bag() && panel => (action, 0, 0, 0),
            (UpInBag, 35..=38) if panel => (0, 0, action, 0),
            (Recapture | MissingStart | Release, 35) => (action, queued, 0, 0),
            (Recapture | MissingStart | Release, 36..=38) => (0, queued, action, 0),
            (Tap, 35..=38) => (0, action, action, 0),
            (Expiry, 62) | (Remap, 33) => (other, other, 0, 0),
            (Expiry, 63) if panel => (action, action, 0, 0),
            (Expiry, 63) | (Remap, 34) => (other, 0, 0, latch),
            (Expiry, 64) | (Remap, 35) => (action, action, prior, old_latch),
            (Expiry, 65..=67) | (Remap, 36..=38) => (0, action, prior | action, old_latch),
            (Pending, 35) => (action, action, 0, 0),
            (Pending, 36) if panel => (other, other, 0, 0),
            (Pending, 36) => (other, BOTH, action, 0),
            (Pending, 37..=38) if panel => (0, other, other, 0),
            (Pending, 37..=38) => (0, BOTH, BOTH, 0),
            _ => (0, 0, 0, 0),
        };
        let mut state = json!({
            "held":held & PRIMARY != 0,
            "secondary_held":held & SECONDARY != 0,
            "pending":(pending & PRIMARY != 0).then_some(1),
            "secondary_pending":(pending & SECONDARY != 0).then_some(1),
            "primary_latched":latched & PRIMARY != 0,
            "secondary_latched":latched & SECONDARY != 0,
        });
        if stops != 0 {
            state["stops"] = json!(pair_bits(stops));
        }
        state
    }

    fn should_start(self, panel: bool) -> bool {
        match self {
            UpInBag | NoGrab | Resize | Unheld => false,
            MissingStart => panel,
            // On this base swap_held drops the old pending press. SDK
            // CaptureAttackInputs retains it, as does the explicit command.
            Pending => !panel,
            _ => true,
        }
    }
}

fn compare(trace: Trace, action: Button) {
    let sim = Simulator::new(1).unwrap();
    let drink = action == Button::Primary;
    let mask = if drink { PRIMARY } else { SECONDARY };
    let initial = if drink {
        WaterKind::Salty
    } else {
        WaterKind::Empty
    };
    let result = if drink {
        WaterKind::Empty
    } else {
        WaterKind::Clean
    };
    let (profile, mut p, _) = setup(7, Some(initial.into()), false);
    let mut world = empty_world();
    let mut scene = Scene::default();
    let waters = [WaterVolume {
        center: [0., 1.75, -2.],
        size: [0.08; 3],
        water: WaterKind::Clean,
    }];
    if !drink {
        world.obstacles.push(Aabb {
            min: [-2., 0., -2.05],
            max: [2., 2.5, -2.],
        });
        scene.waters = &waters;
        p.ground.as_mut().unwrap().waters = waters.to_vec();
    }
    let mut host = Session::new(world.clone(), &profile).unwrap();
    let mut player = Player::spawn([0.; 3]);
    let mut life = Life::default();
    let mut gestures = Default::default();
    let mut vision = VisionInput::new(Some(0));
    if trace == Expiry {
        life.consume(
            Consumable {
                vision: 1,
                ..Default::default()
            },
            100,
        );
        vision = (0..100)
            .find_map(|seed| {
                let mut input = VisionInput::new(Some(seed));
                input.update(life.vision()).then_some(input)
            })
            .unwrap();
        // Install the same initial dose in the independent host, before
        // binding or equipping anything. Never copy a panel button state.
        let seat = host.completed();
        host = CompletedSeat::offline(
            seat.world(),
            seat.player(),
            &life,
            seat.gestures(),
            seat.actor(),
            seat.ground(),
        )
        .unwrap()
        .freeze()
        .restore(&profile)
        .unwrap();
    }
    p.initialize_ground(
        &player,
        DropWorld {
            boxes: &world.obstacles,
            ..Default::default()
        },
    )
    .unwrap();
    let start = if trace == Expiry { 68 } else { 39 };
    let finish = match (trace == Expiry, drink) {
        (false, true) => 178,
        (false, false) => 120,
        (true, true) => 207,
        (true, false) => 149,
    };
    let look = TurnInput::looking(0., 0.);
    let mut counts = [0; 2];
    for tick in 1..=216 {
        let raw = trace.command(tick, mask);
        let command: Command = serde_json::from_slice(&serde_json::to_vec(&raw).unwrap()).unwrap();
        assert_eq!(command, raw);
        trace.input(&mut p, &life, tick, action, vision.controls.swap);
        p.commit_item_input(
            tick,
            life.alive(),
            &player,
            DropWorld {
                boxes: &world.obstacles,
                ..Default::default()
            },
        );
        let hands = p
            .simulate_player(
                PlayerTick {
                    tick,
                    input: look.movement,
                    desired: Default::default(),
                    ladder: look.ladder,
                    direction: look.direction,
                    lean: None,
                    world: &mut world,
                    simulator: &sim,
                    scene,
                    attached: false,
                },
                &mut player,
                &mut life,
                &mut gestures,
                0.,
                &mut vision,
            )
            .unwrap()
            .hands
            .unwrap();
        let event = host.step(&sim, tick, command, &scene).unwrap();
        assert_eq!(vision.controls.swap, trace == Expiry && tick < 63);
        if tick == start {
            for (panel, change) in [(true, hands.equipment), (false, event.equipment)] {
                assert_eq!(
                    change,
                    if trace.should_start(panel) {
                        Change::Apply
                    } else {
                        Change::Unchanged
                    },
                    "{trace:?} {action:?} at {tick} panel={panel}"
                );
            }
        } else {
            assert_eq!(hands.equipment, event.equipment);
        }
        assert_eq!(hands.action.water, hands.action.started.then_some(result));
        let local = p.completed(&world, &player, &life, &gestures).unwrap();
        let mut states = [gameplay(local), gameplay(host.completed())];
        for (index, (seat, started, outcome)) in [
            (local, hands.action.started, hands.action.outcome),
            (host.completed(), event.started, event.outcome),
        ]
        .into_iter()
        .enumerate()
        {
            let panel = index == 0;
            let info = || format!("{trace:?} {action:?} tick {tick} panel={panel}");
            let enabled = trace.should_start(panel);
            let used = enabled && tick >= start;
            assert_eq!(started, enabled && tick == start, "{}", info());
            counts[index] += u32::from(started);
            let expected = if enabled && tick == finish {
                Outcome::Finished
            } else {
                Outcome::Waiting
            };
            assert_eq!(outcome, expected, "{}", info());
            let actor = &seat.actor().inventory;
            assert_eq!(seat.life().input_frame(), tick * 5 / 24, "{}", info());
            assert_eq!(actor.selected(), (tick >= 2).then_some(1), "{}", info());
            assert_eq!(actor.held(), (tick >= 2).then_some(1), "{}", info());
            assert_eq!(
                actor.ready_target(seat.life()),
                (tick >= 29).then_some(1),
                "{}",
                info()
            );
            assert_eq!(
                actor.using.as_ref().map(|u| u.id()),
                (used && tick < finish).then_some(1),
                "{}",
                info()
            );
            let item = actor.state.item(1).unwrap();
            assert_eq!(
                (
                    item.water,
                    item.quality,
                    item.fill_percent,
                    actor.state.gameplay_revision()
                ),
                if used {
                    (result, 100, 37, 1)
                } else {
                    (initial, 73, 37, 0)
                },
                "{}",
                info()
            );
            assert_eq!(
                seat.life().vitals().immunity,
                if drink && enabled && tick >= finish {
                    74
                } else {
                    100
                },
                "{}",
                info()
            );
            let buttons = &mut states[index]["buttons"];
            let clock = buttons.as_object_mut().unwrap().remove("clock").unwrap();
            assert_eq!(*buttons, trace.buttons(tick, mask, panel), "{}", info());
            *buttons = clock;
        }
        if tick < start || trace.should_start(true) == trace.should_start(false) {
            assert_eq!(states[0], states[1], "{trace:?} {action:?} tick {tick}");
        }
    }
    assert_eq!(
        counts,
        [true, false].map(|panel| u32::from(trace.should_start(panel)))
    );
}

#[test]
fn closing_the_bag_samples_a_hold_only_on_recapture() {
    for action in [Button::Primary, Button::Secondary] {
        for trace in [
            Recapture,
            UpInBag,
            NoGrab,
            Resize,
            MissingStart,
            Release,
            Tap,
        ] {
            compare(trace, action);
        }
    }
}

#[test]
fn vision_expiry_remaps_one_held_button_after_the_tick_63_poll() {
    for action in [Button::Primary, Button::Secondary] {
        compare(Expiry, action);
    }
}

#[test]
fn forced_remap_between_polls_needs_a_hold() {
    for action in [Button::Primary, Button::Secondary] {
        compare(Unheld, action);
        compare(Remap, action);
    }
}

#[test]
fn forced_remap_drops_pending_drink_on_panel_but_host_keeps_it() {
    compare(Pending, Button::Primary);
}

#[test]
fn forced_remap_drops_pending_fill_on_panel_but_host_keeps_it() {
    compare(Pending, Button::Secondary);
}
