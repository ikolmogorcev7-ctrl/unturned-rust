//! Explicit input during a switch between instances of the same flask.
//! U3 SDK c8f74c43 PlayerEquipment.cs:1630–1631,3127–3163.
use super::super::completed::gameplay;
use super::*;
use native_engine::{
    Aabb,
    inventory::{ItemId, actor::Actor, use_action::Outcome},
    simulation::{BindingAck, Command, Presses, TurnInput},
};
use winit::keyboard::KeyCode::Digit4;

// The old hand releases over 12 ticks. Both draws (40, 42) start in
// input period 8. Six periods later the new hand is ready at the end of
// tick 68. The next 80 ms sample (period 15) processes accepted presses.
const READY: u64 = 68;
const START: u64 = 72;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    Tap,
    HoldUntil(u64),
    Stale,
    Fresh(u64),
    EmptyFirst,
}

#[derive(Clone, Copy, Debug)]
struct Handoff {
    button: Button,
    switch: u64,
    mouse_first: bool,
    input: Input,
}

impl Handoff {
    fn contents(self) -> [WaterKind; 2] {
        use WaterKind::{Clean, Empty, Salty};
        match (self.button, self.input) {
            (Button::Primary, _) => [Clean, Salty],
            (Button::Secondary, Input::EmptyFirst) => [Empty, Salty],
            (Button::Secondary, _) => [Salty, Empty],
        }
    }

    fn hand_after(self, tick: u64) -> Option<ItemId> {
        (tick >= 3).then_some(if tick < self.switch + 12 { 1 } else { 2 })
    }

    fn accepted(self) -> Option<u64> {
        match self.input {
            Input::HoldUntil(up) if up > READY => Some(READY),
            Input::Fresh(t) if t >= READY => Some(t),
            _ => None,
        }
    }

    fn finish(self) -> u64 {
        match self.button {
            Button::Primary => 212,
            Button::Secondary => 154,
        }
    }

    // Before the slot change, hand is the actual instance, not the next
    // selection. Script both edges and final levels without reading the UI.
    fn command(self, tick: u64) -> Command {
        let stale = self.input == Input::Stale && tick == READY + 1;
        let tap = self.input == Input::Fresh(tick) || stale;
        let press = tick == self.switch || tap;
        let up = match self.input {
            Input::HoldUntil(t) => t,
            _ => self.switch,
        };
        let down = (self.switch..up).contains(&tick);
        let release = tick == up || tap;
        let primary = self.button == Button::Primary;
        Command {
            primary: primary && down,
            secondary: !primary && down,
            presses: Some(Presses {
                hand: if stale {
                    Some(1)
                } else {
                    self.hand_after(tick - 1)
                },
                primary: primary && press,
                secondary: !primary && press,
                primary_released: primary && release,
                secondary_released: !primary && release,
                cancel: false,
            }),
            control: match tick {
                1 | 2 => Some((
                    0,
                    Control::Bind {
                        index: (tick - 1) as u8,
                        item: Some(tick as ItemId),
                    },
                )),
                _ => None,
            },
            slot: match tick {
                3 => Some(2),
                _ if tick == self.switch => Some(3),
                _ => None,
            },
            ..Default::default()
        }
    }

    fn panel_input(self, panel: &mut Panel, life: &Life, tick: u64) {
        let tap = |panel: &mut Panel| {
            panel.button(self.button, true, life);
            panel.button(self.button, false, life);
        };
        match tick {
            1 | 2 => {
                if tick == 1 {
                    panel.set_mode(Mode::Inventory);
                }
                panel.context = Some((tick as ItemId, [0., 0.]));
                panel.key(if tick == 1 { Digit3 } else { Digit4 }, None, false);
            }
            3 => {
                panel.key(Tab, None, false);
                assert!(panel.mode == Mode::Closed && panel.select_key(Digit3));
            }
            _ if tick == self.switch => {
                let switch = |panel: &mut Panel| {
                    if tick == 28 {
                        // This existing trace injects a resolved slot change
                        // before the first hand is ready. Keep exercising the
                        // forced transition and both click orders. An actual
                        // digit at 28 or 29 is tested separately in digits.
                        use crate::dashboard::{PendingItem, item_input::Digit};
                        assert!(!panel.can_request_equip());
                        panel.queue_item(PendingItem::Slot(Digit::Assigned(3)));
                    } else {
                        assert!(panel.select_key(Digit4));
                    }
                };
                if !self.mouse_first {
                    switch(panel);
                }
                if matches!(self.input, Input::HoldUntil(_)) {
                    panel.button(self.button, true, life);
                } else {
                    tap(panel);
                }
                if self.mouse_first {
                    switch(panel);
                }
            }
            _ if self.input == Input::HoldUntil(tick) => panel.button(self.button, false, life),
            _ if self.input == Input::Fresh(tick) => tap(panel),
            // The late command for the old hand has no local counterpart.
            _ => {}
        }
    }
}

fn pair(case: Handoff) -> (Scenario, Panel) {
    let [first, second] = case.contents();
    let data = json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":22,"size":[1,1],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}},
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":7,"spawns":[],"shortcuts":[null,null,null,null,null,null,null,null],
        "items":[
            {"id":1,"kind":22,"water":first,"quality":73,"fill_percent":37,"place":{"page":2,"cell":[0,0]}},
            {"id":2,"kind":22,"water":second,"quality":41,"fill_percent":81,"place":{"page":2,"cell":[1,0]}}
        ]
    });
    let profile = Scenario::load_detailed(&serde_json::to_vec(&data).unwrap()).unwrap();
    // Reuse the empty ground and UI fixtures under the same numeric rule.
    let (_, mut panel, _) = setup(7, Some(first.into()), false);
    assert_eq!(profile.rules().get(22), panel.actor.rules().get(22));
    panel.actor = profile.spawn().unwrap().into();
    panel.layout.rebuild(&panel.actor.state);
    (profile, panel)
}

fn check_inventory(case: Handoff, tick: u64, actor: &Actor, life: &Life) {
    let selected = (tick >= 3).then_some(if tick < case.switch { 1 } else { 2 });
    assert_eq!(
        actor.held(),
        case.hand_after(tick),
        "{case:?} hand at {tick}"
    );
    assert_eq!(actor.selected(), selected, "{case:?} slot at {tick}");
    let ready = if tick >= READY {
        Some(2)
    } else {
        (tick >= 29 && tick < case.switch).then_some(1)
    };
    assert_eq!(actor.ready_target(life), ready, "{case:?} ready at {tick}");
    let used = case.accepted().is_some() && tick >= START;
    let active = (used && tick < case.finish()).then_some(2);
    assert_eq!(
        actor.using.as_ref().map(|u| u.id()),
        active,
        "{case:?} use at {tick}"
    );
    let [old, new] = case.contents();
    let result = if case.button == Button::Primary {
        WaterKind::Empty
    } else {
        WaterKind::Clean
    };
    let expected = [
        (1, 73, 37, old),
        (
            2,
            if used { 100 } else { 41 },
            81,
            if used { result } else { new },
        ),
    ];
    for (id, quality, fill, water) in expected {
        let item = actor.state.item(id).unwrap();
        assert_eq!(
            (
                item.id,
                item.kind,
                item.quality,
                item.fill_percent,
                item.water
            ),
            (id, 22, quality, fill, water),
            "{case:?} item {id} at {tick}"
        );
    }
    assert_eq!(actor.state.gameplay_revision(), u64::from(used));
}

fn exercise_pair(case: Handoff) {
    let sim = Simulator::new(1).unwrap();
    let (profile, mut panel) = pair(case);
    let mut local = empty_world();
    local.obstacles.push(Aabb {
        min: [-2., 0., -2.05],
        max: [2., 2.5, -2.],
    });
    let mut direct = Session::new(local.clone(), &profile).unwrap();
    let mut replay = Session::new(local.clone(), &profile).unwrap();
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
    let look = TurnInput::looking(0., 0.);
    panel
        .initialize_ground(
            &player,
            DropWorld {
                boxes: &local.obstacles,
                ..Default::default()
            },
        )
        .unwrap();
    let mut starts = 0;
    for tick in 1..=216 {
        let cmd = case.command(tick);
        let wire: Command = serde_json::from_slice(&serde_json::to_vec(&cmd).unwrap()).unwrap();
        assert_eq!(wire, cmd);
        let previous = case.hand_after(tick - 1);
        assert_eq!(panel.actor.held(), previous);
        case.panel_input(&mut panel, &life, tick);
        panel.commit_item_input(
            tick,
            life.alive(),
            &player,
            DropWorld {
                boxes: &local.obstacles,
                ..Default::default()
            },
        );
        let input = PlayerTick {
            tick,
            input: look.movement,
            desired: Default::default(),
            ladder: look.ladder,
            direction: look.direction,
            lean: None,
            world: &mut local,
            simulator: &sim,
            scene,
            attached: false,
        };
        let hands = panel
            .advance_player(input, &mut player, &mut life, &mut gestures, 0.)
            .unwrap()
            .hands
            .unwrap();
        let plain = direct.step(&sim, tick, cmd, &scene).unwrap();
        let decoded = replay.step(&sim, tick, wire, &scene).unwrap();
        assert_eq!(hands.previous_hand, previous, "{case:?} at {tick}");
        let start = case.accepted().is_some() && tick == START;
        let finish = case.accepted().is_some() && tick == case.finish();
        let outcome = if finish {
            Outcome::Finished
        } else {
            Outcome::Waiting
        };
        assert_eq!(hands.action.started, start, "{case:?} at {tick}");
        assert_eq!(hands.action.outcome, outcome, "{case:?} at {tick}");
        starts += u32::from(hands.action.started);
        let binding = (tick <= 2).then_some(BindingAck(
            tick,
            (tick - 1) as u8,
            Some(tick as ItemId),
            None,
        ));
        for event in [plain, decoded] {
            assert_eq!(event.binding, binding, "{case:?} at {tick}");
            assert_eq!(event.equipment, hands.equipment, "{case:?} at {tick}");
            assert_eq!(event.started, start, "{case:?} at {tick}");
            assert_eq!(event.outcome, outcome, "{case:?} at {tick}");
        }

        check_inventory(case, tick, &panel.actor.inventory, &life);
        let left = gameplay(panel.completed(&local, &player, &life, &gestures).unwrap());
        for host in [&direct, &replay] {
            check_inventory(case, tick, host.actor(), host.completed().life());
            assert_eq!(left, gameplay(host.completed()), "{case:?} at {tick}");
        }
        for (field, button) in [
            ("pending", Button::Primary),
            ("secondary_pending", Button::Secondary),
        ] {
            let pending =
                case.button == button && tick < START && case.accepted().is_some_and(|t| t <= tick);
            assert_eq!(
                left["buttons"].get(field),
                Some(&json!(pending.then_some(2))),
                "{case:?} at {tick}"
            );
        }

        // Keep the other two drivers uninterrupted across each checkpoint.
        if tick == case.switch
            || tick == case.switch + 12
            || matches!(tick, 67..=69 | START)
            || tick == case.finish()
        {
            let bytes = serde_json::to_vec(&replay.freeze()).unwrap();
            replay = serde_json::from_slice::<SessionSave>(&bytes)
                .unwrap()
                .restore(&profile)
                .unwrap();
            assert_eq!(
                serde_json::to_vec(&replay.freeze()).unwrap(),
                bytes,
                "{case:?} at {tick}"
            );
        }
    }
    assert_eq!(starts, u32::from(case.accepted().is_some()), "{case:?}");
}

#[test]
fn old_tap_and_continuous_hold_across_a_number_key_in_both_orders() {
    for button in [Button::Primary, Button::Secondary] {
        for switch in [28, 30] {
            for mouse_first in [false, true] {
                let case = Handoff {
                    button,
                    switch,
                    mouse_first,
                    input: Input::Tap,
                };
                exercise_pair(case);
                exercise_pair(Handoff {
                    input: Input::HoldUntil(73),
                    ..case
                });
                if button == Button::Secondary {
                    // The old instance itself would be fillable before switching.
                    exercise_pair(Handoff {
                        input: Input::EmptyFirst,
                        ..case
                    });
                }
            }
        }
    }
}

#[test]
fn old_hand_and_new_presses_on_either_side_of_readiness() {
    use Input::{Fresh, HoldUntil, Stale};
    for button in [Button::Primary, Button::Secondary] {
        for input in [
            Stale,
            Fresh(67),
            Fresh(68),
            Fresh(69),
            HoldUntil(68),
            HoldUntil(69),
        ] {
            exercise_pair(Handoff {
                button,
                switch: 30,
                mouse_first: false,
                input,
            });
        }
    }
}

mod digits;
