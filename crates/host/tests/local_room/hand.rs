//! A stale tap belongs to the displayed instance, even when both kinds match.
use super::{Binding, Command, DATAGRAM, PlayerId, Presses, Receipt, Request, Room, Simulator};
use super::{ToClient, Transit, flask_source};
use native_engine::{
    inventory::{Item, Place, actor::Scenario},
    life::WaterKind,
    simulation::LocalSeat,
};
use native_host::network::{Change, Participant, Progress};
use serde_json::json;
use std::sync::Arc;

// Expected identities are for verification only. The guest gets remapped IDs.
const ITEMS: [[u32; 2]; 2] = [[2, 7], [8, 9]];
const TAP: u64 = 120;
const AGAIN: u64 = 145;
const RELEASE_PARTS: u64 = 121;
const REPLAY_PARTS: u64 = 136;

fn rules() -> Vec<u8> {
    let mut profile: serde_json::Value = serde_json::from_slice(&flask_source()).unwrap();
    profile["items"] = json!([
        {"id":2,"kind":337,"quality":51,"water":1,"place":{"page":2,"cell":[0,0]}},
        {"id":7,"kind":337,"quality":87,"water":2,"place":{"page":2,"cell":[2,0]}}
    ]);
    profile["shortcuts"] = json!([null, 2, 7, null, null, null, null, null]);
    serde_json::to_vec(&profile).unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Input {
    Tap,
    TwoTaps,
    HoldUntil(u64),
}

// Neither the host nor the expected IDs are available to the input callback.
fn command(tick: u64, local: &LocalSeat, input: Option<Input>) -> Command {
    let mut presses = Presses {
        hand: local.actor().held(),
        ..Default::default()
    };
    let mut cmd = Command::default();
    if let Some(keys) = input {
        cmd.slot = match tick {
            20 => Some(3),
            60 => Some(4),
            _ => None,
        };
        presses.primary = tick == TAP || (tick == AGAIN && matches!(keys, Input::TwoTaps));
        if let Input::HoldUntil(up) = keys {
            cmd.primary = (TAP..up).contains(&tick);
            presses.primary_released = tick == up;
        } else {
            presses.primary_released = presses.primary;
        }
    }
    cmd.presses = Some(presses);
    cmd
}

fn check_items(view: &LocalSeat, seat: usize, spent: bool) {
    let actor = view.actor();
    assert_eq!(actor.state.items().len(), 2);
    for (i, id) in ITEMS[seat].into_iter().enumerate() {
        let (water, quality) = match i {
            0 => (WaterKind::Clean, 51),
            _ if spent => (WaterKind::Empty, 100),
            _ => (WaterKind::Salty, 87),
        };
        let expected = Item {
            id,
            kind: 337,
            water,
            quality,
            fill_percent: 100,
            place: Some(Place {
                page: 2,
                cell: [2 * i as u32, 0],
                turn: 0,
            }),
        };
        assert_eq!(actor.state.item(id), Some(expected), "tick {}", view.tick);
        assert_eq!(actor.quick().iter().nth(i + 3), Some(Some(id)));
    }
}

fn local(p: &Participant) -> &LocalSeat {
    p.mirror().unwrap().local().unwrap()
}

#[derive(Default)]
struct Trace {
    releases: Vec<u64>,
    levels: Vec<u64>,
    taps: Vec<(u64, u32)>,
    first_level_on_second: Option<u64>,
    frozen: Option<u64>,
    delayed: usize,
    replayed: usize,
    using: Option<u32>,
    starts: Vec<(u64, u32)>,
    finishes: Vec<u64>,
}

impl Trace {
    // Inspect the serialized request before routing it or receiving new state.
    fn inspect(&mut self, view: &LocalSeat, active: usize, tick: u64, cmd: Command) {
        let [first, second] = ITEMS[active];
        let edges = cmd.presses.unwrap();
        assert_eq!(edges.hand, view.actor().held());
        if tick == 60 {
            assert_eq!(view.actor().ready_target(&view.life), Some(first));
        }
        if tick == 129 && self.frozen.is_some() {
            assert_eq!(view.actor().ready_target(&view.life), Some(second));
        }
        if cmd.primary {
            self.levels.push(tick);
        }
        if edges.primary_released {
            self.releases.push(tick);
        }
        if edges.primary {
            self.taps.push((tick, edges.hand.unwrap()));
            if tick == TAP && self.frozen.is_some() {
                assert_eq!(Some(view.tick), self.frozen);
                assert_eq!(view.actor().selected(), Some(second));
                assert_eq!(edges.hand, Some(first));
            } else {
                assert_eq!(view.actor().ready_target(&view.life), Some(second));
            }
        }
        if cmd.primary && edges.hand == Some(second) {
            assert_eq!(view.actor().ready_target(&view.life), Some(second));
            self.first_level_on_second.get_or_insert(tick);
        }
    }

    fn verify(&self, active: usize, keys: Input, delay: bool, action: Option<(u64, u64)>) {
        let [first, second] = ITEMS[active];
        println!(
            "seat {active} {keys:?} frozen {:?}, delayed/replayed {}/{}, taps {:?}, first level B {:?}, starts {:?}, finishes {:?}",
            self.frozen,
            self.delayed,
            self.replayed,
            self.taps,
            self.first_level_on_second,
            self.starts,
            self.finishes
        );
        assert_eq!(self.delayed > 0, delay);
        assert_eq!(self.replayed, self.delayed);
        let mut taps = vec![(TAP, if delay { first } else { second })];
        if matches!(keys, Input::TwoTaps) {
            taps.push((AGAIN, second));
        }
        assert_eq!(self.taps, taps);
        if let Input::HoldUntil(up) = keys {
            assert!(self.levels.iter().copied().eq(TAP..up));
            assert_eq!(self.releases, [up]);
            assert_eq!(
                self.first_level_on_second,
                Some(if delay { 129 } else { TAP })
            );
        } else {
            assert!(self.levels.is_empty());
            assert!(self.releases.iter().copied().eq(taps.iter().map(|t| t.0)));
        }
        assert_eq!(self.starts, action.map(|(t, _)| (t, second)).as_slice());
        assert_eq!(self.finishes, action.map(|(_, t)| t).as_slice());
    }
}

// Only called after both seats have submitted and the host has committed the tick.
fn check_authority(
    game: &native_engine::simulation::Roster,
    scenario: &Scenario,
    ids: [PlayerId; 2],
    active: usize,
    action: Option<(u64, u64)>,
    trace: &mut Trace,
) {
    let tick = game.tick();
    let [first, second] = ITEMS[active];
    let state = game.snapshot(active).unwrap();
    let neighbor = game.snapshot(1 - active).unwrap();
    assert_eq!(
        (neighbor.held, neighbor.using, neighbor.revision),
        (None, None, 0)
    );
    assert_eq!(neighbor.vitals.immunity, 100);
    let held = match tick {
        0..20 => None,
        20..72 => Some(first),
        _ => Some(second),
    };
    assert_eq!(state.held, held, "tick {tick}");
    if state.using != trace.using {
        trace.using = state.using;
        if let Some(id) = trace.using {
            trace.starts.push((tick, id));
        } else {
            trace.finishes.push(tick);
        }
    }
    let spent = action.is_some_and(|(start, _)| tick >= start);
    let finished = action.is_some_and(|(_, end)| tick >= end);
    assert_eq!(state.revision, u64::from(spent), "tick {tick}");
    assert_eq!(
        state.vitals.immunity,
        if finished { 74 } else { 100 },
        "tick {tick}"
    );
    if matches!(
        tick,
        47 | 48 | 59 | 60 | 71 | 72 | 100 | 101 | 115 | 120 | 129 | 130 | 149 | 300
    ) {
        for (seat, id) in ids.into_iter().enumerate() {
            let view = game
                .observation(id)
                .unwrap()
                .personal
                .install(scenario)
                .unwrap();
            check_items(&view, seat, seat == active && spent);
            if seat == active {
                let ready = match tick {
                    48..60 => Some(first),
                    101.. => Some(second),
                    _ => None,
                };
                assert_eq!(view.actor().ready_target(&view.life), ready, "tick {tick}");
            }
        }
    }
}

fn exercise(active: usize, keys: Input, delay: bool, action: Option<(u64, u64)>) {
    let data = rules();
    let scenario = Arc::new(Scenario::load(&data).unwrap());
    let ids = [500, 101].map(|id| PlayerId::new(id).unwrap());
    let game = Binding::new(&data)
        .unwrap()
        .start_in(&ids, 2, None)
        .unwrap();
    let mut room = Room::new(game, 90.try_into().unwrap()).unwrap();
    let mut clients = ids.map(|id| Participant::new(id, scenario.clone(), None).unwrap());
    let sim = Simulator::new(1).unwrap();
    let mut parts = Transit::<Vec<u8>>::new(256);
    let mut trace = Trace::default();
    let [first, second] = ITEMS[active];

    for now in 0..300 {
        // Only state fragments travel through Transit. Replays arrive after
        // the client has already installed a new, usable second instance.
        for packet in parts.drain(now).unwrap() {
            assert_eq!(packet.seat, active);
            let progress = clients[active].receive(&packet.payload).unwrap();
            if now == REPLAY_PARTS {
                let view = local(&clients[active]);
                assert_eq!(view.actor().held(), Some(second));
                assert!(view.tick >= RELEASE_PARTS);
                assert_eq!(progress, Progress::Unchanged);
                trace.replayed += 1;
            } else {
                assert_eq!(now, RELEASE_PARTS);
            }
        }
        for (seat, p) in clients.iter_mut().enumerate() {
            let input = (seat == active).then_some(keys);
            let block = delay && seat == active && (66..RELEASE_PARTS).contains(&now);
            let mut out = Vec::new();
            let sent = p
                .dispatch(
                    now,
                    |tick, local| command(tick, local, input),
                    |bytes| {
                        out.push(bytes.to_vec());
                        Ok(())
                    },
                )
                .unwrap();
            assert_eq!(sent.retries, 0);
            for bytes in out {
                let play = Request::decode(&bytes);
                if let Some(Request::Play { tick, command, .. }) = play {
                    assert_eq!(tick, now + 5);
                    if seat == active {
                        trace.inspect(local(p), active, tick, command);
                    }
                }
                let mut reply = [0; DATAGRAM];
                let len = room
                    .datagram(ids[seat], &bytes, &mut reply)
                    .unwrap()
                    .unwrap();
                let reply = &reply[..len];
                // Same state-part discriminator as Mirror::receive.
                if block && reply[0] == b'+' {
                    parts
                        .send(
                            now,
                            seat,
                            ToClient,
                            reply.to_vec(),
                            &[RELEASE_PARTS - now, REPLAY_PARTS - now],
                        )
                        .unwrap();
                    trace.delayed += 1;
                    continue;
                }
                let progress = p.receive(reply).unwrap();
                if let Some(Request::Play { tick, .. }) = play {
                    assert_eq!(
                        progress,
                        Progress::Control(Change::Receipt {
                            tick,
                            result: Receipt::Accepted,
                        })
                    );
                }
            }
            if delay && seat == active && now == RELEASE_PARTS {
                let view = local(p);
                assert!(view.tick > trace.frozen.unwrap() && view.tick < 72);
                assert_eq!(view.actor().held(), Some(first));
            }
            if block {
                assert_eq!(sent.inputs, 1);
                assert_eq!(p.host_tick(), Some(now));
                assert_eq!(local(p).tick, *trace.frozen.get_or_insert(local(p).tick));
            }
        }

        room.step(&sim).unwrap();
        check_authority(
            room.active().game(),
            &scenario,
            ids,
            active,
            action,
            &mut trace,
        );
    }

    assert_eq!(parts.pending(), 0);
    trace.verify(active, keys, delay, action);
    for (seat, p) in clients.iter_mut().enumerate() {
        let view = local(p);
        assert!(view.tick > 288);
        assert_eq!(view.id, ids[seat]);
        check_items(view, seat, seat == active && action.is_some());
        assert_eq!(view.actor().held(), (seat == active).then_some(second));
        assert!(view.actor().using.is_none());
        let final_state = room.active().game().snapshot(seat).unwrap();
        assert_eq!(view.life.vitals(), final_state.vitals);
        assert_eq!(view.actor().state.revision(), final_state.revision);
        p.finish().unwrap();
    }
    room.finish().unwrap();
}

// Hands sample at ceil(24 * frame / 5). A 138-tick drink lasts 29 such periods.
#[test]
fn a_delayed_tap_cannot_spend_another_flask_but_a_fresh_one_can() {
    for active in 0..2 {
        exercise(active, Input::Tap, false, Some((120, 260)));
        exercise(active, Input::Tap, true, None);
        exercise(active, Input::TwoTaps, false, Some((120, 260)));
        exercise(active, Input::TwoTaps, true, Some((149, 288)));
    }
}

#[test]
fn an_unbroken_hold_needs_the_first_equipment_sample_on_the_new_hand() {
    // The level first names the new ID at 129. Releasing it at 130
    // removes it before that equipment poll. Waiting until 131 does not.
    for active in 0..2 {
        exercise(active, Input::HoldUntil(130), false, Some((120, 260)));
        exercise(active, Input::HoldUntil(131), false, Some((120, 260)));
        exercise(active, Input::HoldUntil(130), true, None);
        exercise(active, Input::HoldUntil(131), true, Some((130, 269)));
    }
}
