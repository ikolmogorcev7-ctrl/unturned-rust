//! An aimed action keeps the item selected with the displayed movement.
//! Only the room can decide whether the player actually reached that pose.
use super::{Binding, Command, DATAGRAM, PlayerId, Presses, Receipt, Request, Room, Simulator};
use native_engine::{
    Obstacles,
    ground::{DropWorld, GroundAction, GroundRequest, InteractionRay, PickupTarget},
    inventory::actor::Scenario,
    simulation::{MotionInput, PredictedMotion, TurnInput},
};
use native_host::network::{Change, Correction, PanelFeed, Participant, Progress, SeatImage};
use serde_json::json;
use std::sync::Arc;

const START: u64 = 141;
const LEAD: u64 = 5;
const SAVED: u64 = 155;
const FRESH: u64 = 165;
const PITCH: i16 = -3952;
const HALF: f32 = 0.1;

fn rules() -> Vec<u8> {
    let shape = json!({"half":[HALF,HALF,HALF],"center":[0,0,0],"height":HALF,"pivot":[0,0,0]});
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false,"ground":shape}],
        "items":[],"shortcuts":[null,null,null,null,null,null,null,null],
        "spawns":[
            {"kind":13,"position":[0.,0.,-2.],"yaw":0.,"quality":51,"fill_percent":31},
            {"kind":13,"position":[0.45,0.,-2.],"yaw":0.,"quality":52,"fill_percent":32},
            {"kind":13,"position":[3.85,0.,0.],"yaw":0.,"quality":53,"fill_percent":33}
        ]
    }))
    .unwrap()
}

struct Pair {
    room: Room,
    now: u64,
    sim: Simulator,
    scenario: Arc<Scenario>,
    ids: [PlayerId; 2],
    peers: [Participant; 2],
    active: usize,
    lose: bool,
    originals: [Vec<u8>; 6],
    attempts: [usize; 6],
    accepted: [u64; 2],
}

impl Pair {
    fn new(active: usize, lose: bool) -> Self {
        let data = rules();
        let scenario = Arc::new(Scenario::load(&data).unwrap());
        let ids = [500, 101].map(|id| PlayerId::new(id).unwrap());
        let game = Binding::new(&data)
            .unwrap()
            .start_in(&ids, 2, None)
            .unwrap();
        Self {
            room: Room::new(game, 90.try_into().unwrap()).unwrap(),
            now: 0,
            sim: Simulator::new(1).unwrap(),
            ids,
            peers: ids.map(|id| Participant::new(id, scenario.clone(), None).unwrap()),
            scenario,
            active,
            lose,
            originals: Default::default(),
            attempts: [0; 6],
            accepted: [0; 2],
        }
    }

    fn image(&self, seat: usize) -> SeatImage {
        self.peers[seat].mirror().unwrap().snapshot().unwrap()
    }

    fn shown(&self) -> &PredictedMotion {
        self.peers[self.active].shown().unwrap()
    }

    // One pump before each host step. Suppress every copy by scheduled
    // turn, including retries sent after the original six polls.
    fn poll(&mut self, take: Option<GroundRequest>) -> Option<Correction> {
        let now = self.now;
        let mut sent = None;
        let mut correction = None;
        for (seat, peer) in self.peers.iter_mut().enumerate() {
            let mine = seat == self.active;
            let mut out = vec![];
            let dispatch = peer
                .dispatch(
                    now,
                    |tick, local| Command {
                        axes: if mine && (START..START + 6).contains(&tick) {
                            [1000, 0]
                        } else {
                            [0, 0]
                        },
                        pitch: PITCH,
                        ground: take.filter(|_| mine),
                        presses: Some(Presses {
                            hand: local.actor().held(),
                            ..Default::default()
                        }),
                        ..Command::default()
                    },
                    |packet| {
                        out.push(packet.to_vec());
                        Ok(())
                    },
                )
                .unwrap();
            let mut retries = 0;
            for packet in out {
                let mut expected = None;
                if let Some(Request::Play { tick, command, .. }) = Request::decode(&packet) {
                    assert_eq!(
                        (command.yaw, command.pitch, command.third_person),
                        (0, PITCH, false)
                    );
                    if mine && (START..START + 6).contains(&tick) {
                        let i = (tick - START) as usize;
                        assert_eq!(command.axes, [1000, 0]);
                        assert!(command.ground.is_none());
                        assert_eq!(now + LEAD, tick + self.attempts[i] as u64);
                        if self.attempts[i] == 0 {
                            self.originals[i] = packet.clone();
                        } else {
                            retries += 1;
                            assert_eq!(self.originals[i], packet);
                        }
                        self.attempts[i] += 1;
                        if self.lose {
                            continue;
                        }
                    } else {
                        assert_eq!(command.axes, [0, 0]);
                    }
                    assert_eq!(tick, now + LEAD);
                    if let Some(r) = command.ground {
                        assert!(mine && sent.replace(r).is_none());
                    }
                    expected = Some(tick);
                }
                let mut buf = [0; DATAGRAM];
                let n = self
                    .room
                    .datagram(self.ids[seat], &packet, &mut buf)
                    .unwrap()
                    .unwrap();
                let result = peer.receive(&buf[..n]).unwrap();
                if let Some(tick) = expected {
                    assert_eq!(
                        result,
                        Progress::Control(Change::Receipt {
                            tick,
                            result: Receipt::Accepted
                        })
                    );
                    self.accepted[seat] += 1;
                }
            }
            assert_eq!(dispatch.retries, retries);
            let projected = peer.project().unwrap();
            if mine {
                correction = projected;
            }
        }
        assert_eq!(sent, take);
        self.room.step(&self.sim).unwrap();
        self.now += 1;
        if (START..START + 6).contains(&self.now) {
            let x = if self.lose {
                0.
            } else {
                (self.now - START + 1) as f32 * 0.075
            };
            for seat in 0..2 {
                let state = self.room.active().game().snapshot(seat).unwrap();
                assert_eq!(state.tick, self.now);
                close(state.position[0], if seat == self.active { x } else { 0. });
            }
        }
        correction
    }

    fn until(&mut self, next: u64) {
        assert!(self.now <= next);
        while self.now < next {
            self.poll(None);
        }
    }

    // Poll n projects the accepted state and then advances the room to n+1.
    fn project_at(&mut self, now: u64, installed: u64) -> Correction {
        self.until(now);
        let c = self.poll(None).unwrap();
        assert_eq!(
            (c.installed, c.through, c.displayed),
            (installed, now + LEAD, now + LEAD)
        );
        assert_eq!(self.image(self.active).local().tick, installed);
        assert_eq!(self.shown().tick(), c.displayed);
        c
    }
}

fn close(got: f32, want: f32) {
    assert!((got - want).abs() < 1e-5, "{got} != {want}");
}

fn ray(pose: &PredictedMotion) -> InteractionRay {
    let cmd = pose.view();
    assert_eq!((cmd.yaw, cmd.pitch, cmd.third_person), (0, PITCH, false));
    let radians = |a: i16| (f32::from(a) * 0.01).to_radians();
    TurnInput::looking(radians(cmd.yaw), radians(cmd.pitch))
        .sight(
            pose.player(),
            pose.life(),
            cmd.shoulder,
            cmd.lean,
            DropWorld::default(),
        )
        .view
}

// The displayed eye drives both queries. Item identity and revision always
// come from the image installed in this feed, even after another projection.
fn show(
    feed: &mut PanelFeed,
    image: &SeatImage,
    pose: &PredictedMotion,
    steps: u8,
) -> Option<GroundRequest> {
    let view = ray(pose);
    let eye = view.eye;
    close(eye.x, f32::from(steps) * 0.075);
    close(eye.y, 1.75);
    close(eye.z, 0.);
    close(view.reach(), 4.);
    for (got, want) in view
        .direction
        .to_array()
        .into_iter()
        .zip([0., -0.63634753, -0.7714025])
    {
        close(got, want);
    }

    let first = feed.image().is_none();
    let panel = feed
        .present(image, Some(eye.to_array()), |_, _| true)
        .unwrap();
    assert_eq!(panel.reset, first);
    let shown = feed.image().unwrap();
    assert!(std::ptr::eq(shown.local(), image.local()));
    let revision = shown.local().actor().state.gameplay_revision();
    assert_eq!(panel.actor.state.gameplay_revision(), revision);
    let nearby: Vec<_> = panel.actor.state.ground_items().map(|i| i.id).collect();
    let bodies = feed.bodies();
    assert_eq!(bodies.values().len(), 3);
    let mut distances = [0.; 3];
    for body in bodies.values() {
        assert_eq!(shown.ground()[&body.id].appeared, 0);
        let delta = body.pivot - eye;
        let distance = delta.length();
        distances[(body.id - 1) as usize] = distance;
        assert_eq!(nearby.contains(&body.id), distance <= 4.);
        // The settled pivot is the box centre here. Bound the exact oriented
        // hit by the inscribed and circumscribed spheres, independent of yaw.
        let along = delta.dot(view.direction).clamp(0., 4.);
        let gap = (delta - view.direction * along).length();
        let hit = body.hit(eye, view.direction, view.reach());
        if gap < HALF {
            assert!(hit.is_some());
        } else if gap > HALF * 3_f32.sqrt() {
            assert!(hit.is_none());
        } else {
            // At two and four steps the sphere bound is inconclusive.
            // Project the box onto X using the first row of its rotation.
            // Yaw is zero, so the entire segment stays at the eye's X.
            assert!(matches!(steps, 2 | 4));
            let [x, y, z, w] = body.rotation.to_array();
            let half_x = HALF
                * ((1. - 2. * (y * y + z * z)).abs()
                    + (2. * (x * y - z * w)).abs()
                    + (2. * (x * z + y * w)).abs());
            assert!(delta.x.abs() > half_x);
            assert!(hit.is_none());
        }
        if steps == 3 && body.id == 3 {
            assert!(eye.distance(body.anchor) > 4.);
            assert!((3.97..3.99).contains(&distance));
        }
    }
    let inside = steps >= 3;
    assert_eq!(nearby, if inside { vec![1, 2, 3] } else { vec![1, 2] });
    if steps == 2 {
        assert!(distances[2] > 4.03);
    }
    let id = view.item(bodies.candidates(eye), None, |_, _| true);
    println!(
        "image {} shown {} eye {eye:?} distances {distances:?} nearby {nearby:?} aim {id:?}",
        shown.local().tick,
        pose.tick()
    );
    id.map(|id| shown.ground()[&id].take(revision, PickupTarget::Aim))
}

fn same_ground(before: &SeatImage, after: &SeatImage) {
    assert_eq!(before.ground(), after.ground());
    let diff = after.ground_changes_since(before).unwrap();
    assert!(diff.changed.is_empty() && diff.removed.is_empty());
}

fn choose(pair: &mut Pair, feed: &mut PanelFeed) -> (SeatImage, GroundRequest) {
    pair.until(110);
    let still = pair.image(pair.active);
    pair.project_at(138, 136);
    same_ground(&still, &pair.image(pair.active));
    let third = pair.shown().clone();
    pair.project_at(141, 140);
    let image = pair.image(pair.active);
    same_ground(&still, &image);
    let mut replay = image.local().motion();
    let first = show(feed, &image, &replay, 0).unwrap();
    assert_eq!(first.id, 1);
    assert_eq!(first.revision, [3, 0][pair.active]);
    let bodies = feed.bodies();
    for b in bodies.values() {
        println!(
            "id {} pivot {:?} rotation {:?} anchor {:?} appeared {}",
            b.id,
            b.pivot,
            b.rotation,
            b.anchor,
            image.ground()[&b.id].appeared
        );
        if b.id == 3 {
            assert!(b.pivot.distance(b.anchor) > 0.01);
            let edge = b.pivot.x - (16. - (b.pivot.y - 1.75).powi(2) - b.pivot.z.powi(2)).sqrt();
            assert!((0.19..0.21).contains(&edge));
            println!("entry at x={edge}");
        }
    }

    // Replay the original movement bytes from 140, comparing with the
    // participant's two real predictions (including the earlier one at 143).
    let flat = Obstacles::default();
    for bytes in &pair.originals {
        let Some(Request::Play { tick, command, .. }) = Request::decode(bytes) else {
            panic!("missing step")
        };
        replay
            .advance(
                tick,
                MotionInput::from_command(command).unwrap(),
                &flat,
                None,
                None,
            )
            .unwrap();
        if tick == 143 || tick == 146 {
            let actual = if tick == 143 { &third } else { pair.shown() };
            assert_eq!(replay.tick(), actual.tick());
            assert_eq!(replay.player().position, actual.player().position);
            assert_eq!(replay.view(), actual.view());
        }
    }
    assert_eq!(show(feed, &image, &third, 3), None);
    let saved = show(feed, &image, pair.shown(), 6).unwrap();
    assert_eq!(saved.id, 2);
    assert_eq!(saved.revision, first.revision);
    assert_eq!(
        saved.action,
        GroundAction::Take {
            appeared: 0,
            target: PickupTarget::Aim
        }
    );
    for _ in 0..2 {
        assert_eq!(show(feed, &image, &image.local().motion(), 0), Some(first));
    }
    (image, saved)
}

fn check_inventory(pair: &Pair, original: &SeatImage, taken: Option<u32>) {
    let game = pair.room.active().game();
    let mut remaining = original.ground().clone();
    if let Some(id) = taken {
        remaining.remove(&id).unwrap();
    }
    for (seat, id) in pair.ids.iter().copied().enumerate() {
        let got = pair.image(seat);
        let state = &game.seat_inventory(id).unwrap().state;
        let local = &got.local().actor().state;
        assert_eq!(got.local().id, id);
        assert_eq!(got.ground(), &remaining);
        assert_eq!(game.observation(id).unwrap().ground, remaining);
        let carried = taken.filter(|_| seat == pair.active);
        let rev = [3, 0][seat] + u64::from(carried.is_some());
        assert_eq!(state.gameplay_revision(), rev);
        assert_eq!(local.gameplay_revision(), rev);
        assert_eq!(state.items(), local.items());
        assert_eq!(state.items().len(), usize::from(carried.is_some()));
        if let Some(item) = carried {
            let i = state.item(item).unwrap();
            assert_eq!(
                (i.id, i.kind, i.quality, i.fill_percent),
                (item, 13, 50 + item as u8, 30 + item as u8)
            );
            assert_eq!(i.water, native_engine::life::WaterKind::Empty);
        }
        let ack = game.snapshot(seat).unwrap().ground.unwrap().last_request;
        assert_eq!(got.local().ack, ack);
        if seat != pair.active {
            assert_eq!(ack, None);
        }
    }
}

fn press(pair: &mut Pair, image: &SeatImage, tick: u64, req: GroundRequest, success: bool) {
    let seat = pair.active;
    pair.until(tick - LEAD);
    let prior = (tick == FRESH).then_some((SAVED, 2, false));
    assert_eq!(pair.image(seat).local().ack, prior);
    assert_eq!(
        req.revision,
        image.local().actor().state.gameplay_revision()
    );
    pair.poll(Some(req));
    pair.until(tick - 1);
    let result = |p: &Pair| {
        p.room
            .active()
            .game()
            .snapshot(seat)
            .unwrap()
            .ground
            .unwrap()
            .last_request
    };
    assert_eq!(result(pair), prior);
    // Cross-check the room before it can remove a hit. Scan all three
    // authoritative bodies independently of the participant's spatial index.
    let before = pair
        .room
        .active()
        .game()
        .observation(pair.ids[seat])
        .unwrap();
    let local = before.personal.install(&pair.scenario).unwrap();
    assert_eq!(local.tick, tick - 1);
    assert_eq!(&before.ground, image.ground());
    let bodies: Vec<_> = before
        .ground
        .values()
        .map(|b| b.body(local.actor().rules()).unwrap())
        .collect();
    let actual = ray(&local.motion())
        .item(&bodies, None, |_, _| true)
        .unwrap();
    assert_eq!(actual, if pair.lose { 1 } else { 2 });
    assert_eq!(actual == req.id, success);
    pair.poll(None);
    let expected = Some((tick, req.id, success));
    assert_eq!(result(pair), expected);
    if !success {
        let game = pair.room.active().game();
        assert_eq!(
            &game.observation(pair.ids[seat]).unwrap().ground,
            image.ground()
        );
        assert!(
            game.seat_inventory(pair.ids[seat])
                .unwrap()
                .state
                .items()
                .is_empty()
        );
    }
    pair.project_at(tick, tick - 1);
    assert_eq!(pair.image(seat).local().ack, prior);
    pair.poll(None);
    assert_eq!(pair.image(seat).local().ack, prior);
    pair.project_at(tick + 2, tick + 1);
    assert_eq!(pair.image(seat).local().ack, expected);
    check_inventory(pair, image, success.then_some(req.id));
    println!(
        "request {req:?} at {tick} ack {expected:?} image {}",
        tick + 1
    );
}

fn exercise(seat: usize, lose: bool) {
    let mut pair = Pair::new(seat, lose);
    let mut feed = PanelFeed::default();
    let (image, saved) = choose(&mut pair, &mut feed);
    for (now, steps, target) in [(143, 4, None), (145, 2, None), (147, 0, Some(1))] {
        let change = pair.project_at(now, now - 1);
        let [dx, dy, dz] = change.displacement.unwrap();
        close(dx, if lose { -0.15 } else { 0. });
        assert_eq!([dy, dz], [0.; 2]);
        let next = pair.image(seat);
        same_ground(&image, &next);
        let pick = show(&mut feed, &next, pair.shown(), if lose { steps } else { 6 });
        assert_eq!(pick.map(|r| r.id), if lose { target } else { Some(2) });
    }
    check_inventory(&pair, &image, None);
    // Keep the earlier ID even when the new ray points to a different box.
    press(&mut pair, &image, SAVED, saved, !lose);
    if lose {
        let current = pair.image(seat);
        same_ground(&image, &current);
        let fresh = show(&mut feed, &current, pair.shown(), 0).unwrap();
        assert_eq!(fresh.id, 1);
        assert_eq!(fresh.action, saved.action);
        press(&mut pair, &current, FRESH, fresh, true);
    }
    pair.until(171);
    check_inventory(&pair, &image, Some(if lose { 1 } else { 2 }));
    assert_eq!(pair.attempts, if lose { [6; 6] } else { [1; 6] });
    for (i, p) in pair.peers.iter_mut().enumerate() {
        let count = if i == seat && lose { 161 } else { 167 };
        assert_eq!(pair.accepted[i], count);
        let stats = p.delivery();
        assert_eq!(stats.accepted, count);
        assert_eq!((stats.late, stats.early, stats.duplicate), (0, 0, 0));
        p.finish().unwrap();
    }
    println!(
        "player {:?} loss {lose} step copies {:?} accepted {:?}",
        pair.ids[seat], pair.attempts, pair.accepted
    );
    pair.room.finish().unwrap();
}

#[test]
fn six_delivered_steps_take_only_the_predicted_target() {
    for seat in 0..2 {
        exercise(seat, false);
    }
}

#[test]
fn losing_every_step_and_retry_cannot_redirect_a_saved_press() {
    for seat in 0..2 {
        exercise(seat, true);
    }
}
