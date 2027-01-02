//! A receipt for an input, an installed state and a presentation have different dates.
use super::{Binding, Command, DATAGRAM, PlayerId, Presses, Receipt, Request, Room, Simulator};
use native_engine::{
    PlayerStance,
    ground::{GroundRequest, PickupTarget},
    inventory::{Reject, actor::Scenario},
    life::WaterKind,
    simulation::{LocalSeat, VisibleItem},
};
use native_host::network::{
    Applied, Change, Effect, Notice, PanelFeed, Participant, Progress, SeatImage, Transfer,
};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

// Same prone sight line as aim.rs. The far item has the smaller ID.
const X: u32 = 2;
const Y: u32 = 1;
const FIRST: u64 = 140;
const SECOND: u64 = 160;
const INITIAL: [u64; 2] = [2, 0];
type Ack = (u64, u32, bool);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Continuous,
    SkipDisplay,
    DelayParts,
    LoseConfirmation,
    Rejoin,
}

fn rules(mode: Mode) -> Vec<u8> {
    let shape = json!({"half":[0.28,0.28,0.28],"center":[0,0,0],"height":0.28,"pivot":[0,0,0]});
    let mut near = json!({"definition":{"id":13,"size":[1,1]},"usable":false});
    if mode == Mode::Rejoin {
        let flask: serde_json::Value = serde_json::from_slice(&super::flask_source()).unwrap();
        near = flask["catalog"][0].clone();
    }
    near["ground"] = shape.clone();
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[near,{"definition":{"id":45,"size":[1,1]},"usable":false,"ground":shape}],
        "items":[],"shortcuts":[null,null,null,null,null,null,null,null],
        "spawns":[
            {"kind":45,"position":[0.,0.,-3.],"yaw":0.,"quality":83,"fill_percent":61},
            {"kind":near["definition"]["id"],"position":[0.,0.,-1.5],"yaw":0.,"quality":57,"fill_percent":32}
        ]
    })).unwrap()
}

fn present(feed: &mut PanelFeed, image: &SeatImage, reset: bool) -> (Option<Ack>, Vec<Notice>) {
    let panel = feed
        .present(image, None, |_, _| panic!("closed Nearby"))
        .unwrap();
    assert_eq!(panel.reset, reset);
    let shown = feed.image().unwrap();
    assert!(std::ptr::eq(shown.local(), image.local()));
    assert_eq!(
        panel.actor.state.items(),
        image.local().actor().state.items()
    );
    assert_eq!(feed.bodies().values().len(), image.ground().len());
    assert_eq!((panel.missed(), panel.suppressed()), (0, 0));
    (shown.local().ack, panel.notices().copied().collect())
}

fn verify_items(
    local: &LocalSeat,
    ground: &BTreeMap<u32, VisibleItem>,
    seat: usize,
    active: usize,
    count: usize,
    mode: Mode,
) {
    let state = &local.actor().state;
    let held = if active == seat { count } else { 0 };
    assert_eq!(state.gameplay_revision(), INITIAL[seat] + held as u64);
    assert_eq!(state.items().len(), held);
    assert_eq!(ground.len(), 2 - count);
    let near = if mode == Mode::Rejoin { 337 } else { 13 };
    for (i, (id, kind, quality, fill, z)) in [(X, near, 57, 32, -1.5), (Y, 45, 83, 61, -3.)]
        .into_iter()
        .enumerate()
    {
        let carried = state.item(id);
        assert_eq!(carried.is_some(), i < held);
        let loose = ground.get(&id);
        assert_eq!(loose.is_some(), i >= count);
        if let Some(item) = loose {
            assert_eq!(item.appeared, 0);
            assert_eq!(item.anchor, [0., 0., z]);
            assert_ne!(item.pose.base, item.anchor);
        }
        if let Some(item) = carried.or_else(|| loose.map(|b| b.item(state.nearby().page))) {
            assert_eq!(
                (item.id, item.kind, item.quality, item.fill_percent),
                (id, kind, quality, fill)
            );
            assert_eq!(item.water, WaterKind::Empty);
        }
    }
}

fn reply(room: &mut Room, id: PlayerId, request: &[u8]) -> Vec<u8> {
    let mut out = [0; DATAGRAM];
    let len = room.datagram(id, request, &mut out).unwrap().unwrap();
    out[..len].to_vec()
}

// Only alter traffic for the acting player. Always deliver command receipts.
#[derive(Default)]
struct Delay {
    held: Vec<(u64, Vec<u8>)>,
    pull: Vec<u8>,
    lost: usize,
}

impl Delay {
    fn before(
        &mut self,
        now: u64,
        mode: Mode,
        client: &mut Participant,
        room: &mut Room,
        id: PlayerId,
    ) {
        if mode == Mode::LoseConfirmation && now == 164 {
            // The request acknowledging the installed 140 never reached Room.
            // A duplicate pull for the preceding part still gets a real reply.
            let old = reply(room, id, &self.pull);
            assert_eq!(old[0], b'+');
            assert_eq!(client.receive(&old).unwrap(), Progress::Unchanged);
        }
        let (release, schedule) = match mode {
            Mode::DelayParts => (166, 130..166),
            Mode::LoseConfirmation => (165, 141..162),
            _ => return,
        };
        if now == release {
            assert_eq!(
                self.held.iter().map(|p| p.0).collect::<Vec<_>>(),
                schedule.step_by(3).collect::<Vec<_>>()
            );
            for (_, part) in &self.held {
                assert_eq!(client.receive(part).unwrap(), Progress::Unchanged);
            }
        }
        if now == 170 {
            let n = client.delivery().installed;
            for (_, part) in self.held.drain(..) {
                assert_eq!(client.receive(&part).unwrap(), Progress::Unchanged);
            }
            assert_eq!(client.delivery().installed, n);
        }
    }

    fn hold(&mut self, mode: Mode, now: u64, packet: &[u8], part: &[u8]) -> bool {
        let stop = match mode {
            Mode::DelayParts => (130..166).contains(&now),
            Mode::LoseConfirmation => {
                (141..162).contains(&now) && (now != 141 || self.pull.is_empty())
            }
            _ => false,
        };
        if stop {
            assert_eq!((packet[0], part[0]), (b'?', b'+'));
            if self.pull.is_empty() {
                self.pull = packet.to_vec();
            }
            self.held.push((now, part.to_vec()));
        }
        stop
    }
}

struct Pair {
    ids: [PlayerId; 2],
    room: Room,
    clients: [Participant; 2],
    scenario: Arc<Scenario>,
    delay: Delay,
    active: usize,
    mode: Mode,
}

impl Pair {
    fn new(active: usize, mode: Mode) -> Self {
        let data = rules(mode);
        let scenario = Arc::new(Scenario::load(&data).unwrap());
        let ids = [500, 101].map(|id| PlayerId::new(id).unwrap());
        let game = Binding::new(&data)
            .unwrap()
            .start_in(&ids, 2, None)
            .unwrap();
        Self {
            ids,
            room: Room::new(game, 90.try_into().unwrap()).unwrap(),
            clients: ids.map(|id| Participant::new(id, scenario.clone(), None).unwrap()),
            scenario,
            delay: Delay::default(),
            active,
            mode,
        }
    }

    fn image(&self, seat: usize) -> SeatImage {
        self.clients[seat].mirror().unwrap().snapshot().unwrap()
    }

    fn exchange(&mut self, now: u64, action: Option<GroundRequest>) -> Option<Applied> {
        let mut installed = None;
        let mut sent = None;
        for (seat, client) in self.clients.iter_mut().enumerate() {
            let id = self.ids[seat];
            let mode = if seat == self.active {
                self.mode
            } else {
                Mode::Continuous
            };
            self.delay.before(now, mode, client, &mut self.room, id);
            if mode == Mode::Rejoin {
                if now == 150 {
                    client.leave();
                } else if now == 151 {
                    assert!(client.closed());
                    client.finish().unwrap();
                    *client = Participant::new(id, self.scenario.clone(), None).unwrap();
                }
            }
            let mut packets = vec![];
            let dispatch = client
                .dispatch(
                    now,
                    |_, local| Command {
                        stance: PlayerStance::Prone,
                        presses: Some(Presses {
                            hand: local.actor().held(),
                            ..Default::default()
                        }),
                        ground: action.filter(|_| seat == self.active),
                        ..Command::default()
                    },
                    |bytes| {
                        packets.push(bytes.to_vec());
                        Ok(())
                    },
                )
                .unwrap();
            assert_eq!(dispatch.retries, 0);
            for packet in packets {
                if mode == Mode::LoseConfirmation && now == 163 && packet[0] == b'?' {
                    self.delay.lost += 1;
                    continue;
                }
                let bytes = reply(&mut self.room, id, &packet);
                if bytes[0] == b'+' && self.delay.hold(mode, now, &packet, &bytes) {
                    continue;
                }
                let update = client.receive(&bytes).unwrap();
                if let Some(Request::Play { tick, command, .. }) = Request::decode(&packet) {
                    let receipt = |result| Progress::Control(Change::Receipt { tick, result });
                    assert_eq!(update, receipt(Receipt::Accepted));
                    if let Some(req) = command.ground {
                        assert_eq!((seat, tick), (self.active, now + 5));
                        assert!(sent.replace(req).is_none());
                        let repeat = reply(&mut self.room, id, &packet);
                        assert_eq!(
                            client.receive(&repeat).unwrap(),
                            receipt(Receipt::Duplicate)
                        );
                    }
                } else if let Progress::Installed(s) = update {
                    assert_eq!(client.receive(&bytes).unwrap(), Progress::Unchanged);
                    if seat == self.active {
                        assert!(installed.replace(s).is_none());
                    }
                }
            }
        }
        if self.mode == Mode::LoseConfirmation && (141..162).contains(&now) {
            let mirror = self.clients[self.active].mirror().unwrap();
            assert_eq!(mirror.local().unwrap().tick, 138);
            assert!(mirror.missing().eq([1])); // Part zero arrived. Only one hole remains.
        }
        assert_eq!(sent, action);
        installed
    }

    // Independent host oracle. Read the actual body before removal, then
    // verify both owners and the game result after executing this turn.
    fn verify_host(&self, tick: u64, count: usize, last: Option<Ack>) {
        let game = self.room.active().game();
        for (seat, id) in self.ids.into_iter().enumerate() {
            let view = game.observation(id).unwrap();
            let local = view.personal.install(&self.scenario).unwrap();
            assert_eq!(local.tick, tick);
            let ack = game.snapshot(seat).unwrap().ground.unwrap().last_request;
            assert_eq!(ack, last.filter(|_| seat == self.active));
            assert_eq!(local.ack, ack);
            assert_eq!(local.id, id);
            verify_items(&local, &view.ground, seat, self.active, count, self.mode);
            if seat == self.active && last.is_none_or(|a| a.0 != tick) {
                for (id, body) in view.ground {
                    println!(
                        "before {} id {id}@{} anchor {:?} base {:?}",
                        tick + 1,
                        body.appeared,
                        body.anchor,
                        body.pose.base
                    );
                }
            }
        }
    }
}

#[derive(Default)]
struct Trace {
    feed: PanelFeed,
    requests: Option<(GroundRequest, GroundRequest)>,
    installs: Vec<(u64, u64)>,
    results: Vec<(u64, Ack)>,
    shown: Vec<(u64, Ack)>,
    delivered: Vec<(u64, Notice)>,
    removed: Vec<(u64, Vec<u32>)>,
}

// A persistent last_request can repeat across many images. Log changes
// separately at reception and presentation, never infer them from removals.
fn record(list: &mut Vec<(u64, Ack)>, now: u64, result: Option<Ack>) {
    if let Some(ack) = result
        && list.last().map(|p| p.1) != Some(ack)
    {
        list.push((now, ack));
    }
}

impl Trace {
    fn observe(&mut self, pair: &Pair, now: u64, s: Applied, first_ack: Ack, second_ack: Ack) {
        let active = pair.active;
        let mode = pair.mode;
        let second = second_ack.0;
        let second_id = second_ack.1;
        let image = pair.image(active);
        let local = image.local();
        assert_eq!(local.tick, s.tick);
        self.installs.push((now, s.tick));
        if !s.removed.is_empty() {
            self.removed.push((s.tick, s.removed));
        }
        let expected = if s.tick >= second {
            Some(second_ack)
        } else if s.tick >= FIRST {
            Some(first_ack)
        } else {
            None
        };
        assert_eq!(local.ack, expected);
        let carried = usize::from(s.tick >= FIRST) + usize::from(s.tick >= second && second_ack.2);
        verify_items(local, image.ground(), active, active, carried, mode);
        record(&mut self.results, now, local.ack);
        let fresh = mode == Mode::Rejoin && now == 154;
        assert_eq!(s.full, fresh);
        if fresh {
            assert_ne!(self.feed.image().unwrap().link(), image.link());
            assert!(matches!(
                self.feed.present(&image, None, |_, _| unreachable!()),
                Err(Reject::Stale)
            ));
            self.feed = PanelFeed::default();
            assert_eq!(local.ack, Some(first_ack));
            assert_eq!(s.changed, [Y]);
        }
        if now == 129 {
            assert_eq!(s.tick, 128);
            assert_eq!(local.ack, None);
        }
        if mode != Mode::SkipDisplay || now == 129 || now >= 169 {
            if mode == Mode::SkipDisplay && now == 169 {
                let delta = image.ground_changes_since(self.feed.image().unwrap());
                if second_id == Y {
                    assert!(delta.is_none()); // Two edits, must rebuild from ground().
                } else {
                    assert_eq!(delta.unwrap().removed, [X]);
                }
            }
            let (shown, effects) = present(&mut self.feed, &image, now == 129 || fresh);
            // A repeated picture and the original full picture at rejoin
            // never turn a previously obtained item into a new action.
            if fresh || now == 129 {
                assert!(effects.is_empty());
            }
            self.delivered
                .extend(effects.into_iter().map(|event| (now, event)));
            assert_eq!(present(&mut self.feed, &image, false), (shown, vec![]));
            record(&mut self.shown, now, shown);
            let frame = self.feed.image().unwrap();
            let revision = frame.local().actor().state.gameplay_revision();
            if now == 129 {
                // Pre-script R+1 even for the refused second X.
                // A stale screen or delivery receipt cannot supply it.
                self.requests = Some((
                    frame.ground()[&X].take(revision, PickupTarget::Aim),
                    frame.ground()[&second_id].take(revision + 1, PickupTarget::Aim),
                ));
            }
            if fresh {
                // Start from the new connection's own complete baseline.
                self.requests.as_mut().unwrap().1 =
                    frame.ground()[&Y].take(revision, PickupTarget::Aim);
            }
        } else {
            assert_eq!(self.feed.image().unwrap().local().tick, 128);
        }
    }

    fn check(&self, mode: Mode, first: Ack, second: Ack) {
        let regular = |start, end| (start..=end).step_by(2).map(|t| (t + 1, t));
        let mut dates = Vec::new();
        let mut results = vec![(141, first), (161, second)];
        let mut removals = vec![(FIRST, vec![X])];
        let last = match mode {
            Mode::DelayParts => {
                // Both commands completed before even the pre-pickup
                // baseline arrived. No intermediate ack is available.
                dates.extend([(129, 128), (166, 130)]);
                dates.extend(regular(167, 171));
                results = vec![(168, second)];
                removals = vec![(167, if second.2 { vec![Y, X] } else { vec![X] })];
                167
            }
            Mode::LoseConfirmation => {
                dates.extend(regular(128, 138));
                dates.push((162, 140));
                dates.extend(regular(166, 170));
                results = vec![(162, first), (167, second)];
                166
            }
            Mode::Rejoin => {
                dates.extend(regular(128, 148));
                dates.extend(regular(153, 191));
                results = vec![(141, first), (182, second)];
                181
            }
            Mode::Continuous | Mode::SkipDisplay => {
                dates.extend(regular(128, 170));
                SECOND
            }
        };
        if second.2 && mode != Mode::DelayParts {
            removals.push((last, vec![Y]));
        }
        // Last-request still reports the final outcome. The separate
        // history reaches even a slow display, including a refused second X.
        let expected = [first, second]
            .into_iter()
            .enumerate()
            .map(|(i, (tick, id, ok))| {
                let now = match mode {
                    Mode::SkipDisplay => 169,
                    Mode::DelayParts => 168,
                    _ => results[i].0,
                };
                let result = if ok {
                    let (kind, z) = if id == X {
                        (if mode == Mode::Rejoin { 337 } else { 13 }, -1.5)
                    } else {
                        (45, -3.)
                    };
                    Transfer::Pickup {
                        kind,
                        appeared: 0,
                        anchor: [0., 0., z],
                        gesture: mode != Mode::Rejoin,
                        worn: false,
                    }
                } else {
                    Transfer::Rejected(Reject::UnknownItem)
                };
                (
                    now,
                    Notice {
                        tick,
                        effect: Effect::Ground { id, result },
                    },
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(self.delivered, expected, "{mode:?}");
        assert_eq!(self.installs, dates);
        assert_eq!(self.removed, removals);
        assert_eq!(self.results, results);
        if mode == Mode::SkipDisplay {
            assert_eq!(self.shown, [(169, second)]);
        } else {
            assert_eq!(self.shown, results);
        }
    }
}

fn exercise(active: usize, second_id: u32, mode: Mode) {
    let mut pair = Pair::new(active, mode);
    let sim = Simulator::new(1).unwrap();
    let mut trace = Trace::default();
    let second = if mode == Mode::Rejoin { 180 } else { SECOND };
    let first_ack = (FIRST, X, true);
    let second_ack = (second, second_id, second_id == Y);
    let mut count = 0;
    let mut last = None;
    for now in 0..=second + 12 {
        let action = match now + 5 {
            FIRST => Some(trace.requests.unwrap().0),
            t if t == second => Some(trace.requests.unwrap().1),
            _ => None,
        };
        let installed = pair.exchange(now, action);
        if let Some(s) = installed.filter(|_| now >= 129) {
            trace.observe(&pair, now, s, first_ack, second_ack);
        }
        let tick = now + 1;
        if tick == FIRST || tick == second {
            pair.verify_host(now, count, last);
        }
        pair.room.step(&sim).unwrap();
        if tick == FIRST || tick == second {
            let expected = if tick == FIRST { first_ack } else { second_ack };
            count += usize::from(expected.2);
            last = Some(expected);
            pair.verify_host(tick, count, last);
        }
    }
    println!(
        "results {:?} {mode:?} {:?}",
        pair.ids[active], trace.delivered
    );
    println!(
        "player {:?} {mode:?} host {first_ack:?} {second_ack:?} received {:?} shown {:?} removed {:?}",
        pair.ids[active], trace.results, trace.shown, trace.removed
    );
    trace.check(mode, first_ack, second_ack);
    assert!(pair.delay.held.is_empty());
    assert_eq!(pair.delay.lost, usize::from(mode == Mode::LoseConfirmation));
    assert_eq!(trace.feed.image().unwrap().local().ack, Some(second_ack));
    for seat in 0..2 {
        let end = pair.image(seat);
        assert!(end.local().tick >= second);
        assert_eq!(end.local().ack, last.filter(|_| seat == active));
        verify_items(end.local(), end.ground(), seat, active, count, mode);
        pair.clients[seat].finish().unwrap();
    }
    pair.room.finish().unwrap();
}

#[test]
fn delayed_parts_leave_only_the_last_result_in_ack_but_deliver_both_actions_once() {
    for active in 0..2 {
        for second in [X, Y] {
            for mode in [Mode::Continuous, Mode::SkipDisplay, Mode::DelayParts] {
                exercise(active, second, mode);
            }
        }
    }
}

#[test]
fn losing_the_pull_confirming_a_complete_image_does_not_install_it_twice() {
    for active in 0..2 {
        for second in [X, Y] {
            exercise(active, second, Mode::LoseConfirmation);
        }
    }
}

#[test]
fn joining_with_a_flask_repeats_an_old_ack_before_a_new_pickup() {
    for active in 0..2 {
        exercise(active, Y, Mode::Rejoin);
    }
}
