//! An F press belongs to the last presentation, even when both clients have
//! already installed the result of another player's action.
use super::{Binding, Command, DATAGRAM, PlayerId, Presses, Receipt, Request, Room, Simulator};
use native_engine::{
    PlayerStance,
    ground::{DropWorld, GroundAction, GroundRequest, InteractionRay, PickupTarget},
    inventory::actor::Scenario,
    simulation::{LocalSeat, TurnInput},
};
use native_host::network::{Change, PanelFeed, Participant, Progress, SeatImage};
use serde_json::json;
use std::sync::Arc;

// Allocate the far item first so an ID-ordered scan cannot pass as nearest.
const Y: u32 = 1;
const X: u32 = 2;
const LEAD: u64 = 5;
const DROP: u64 = 180;
const OLD_F: u64 = 320;
const NEW_F: u64 = 360;

fn rules() -> Vec<u8> {
    let shape = json!({"half":[0.28,0.28,0.28],"center":[0,0,0],"height":0.28,"pivot":[0,0,0]});
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[
            {"definition":{"id":13,"size":[1,1]},"usable":false,"ground":shape},
            {"definition":{"id":45,"size":[1,1]},"usable":false,"ground":shape}
        ],
        "items":[],"shortcuts":[null,null,null,null,null,null,null,null],
        "spawns":[
            {"kind":45,"position":[0.,0.,-3.],"yaw":0.,"quality":83,"fill_percent":61},
            {"kind":13,"position":[0.,0.,-1.5],"yaw":0.,"quality":57,"fill_percent":32}
        ]
    }))
    .unwrap()
}

fn revision(seat: &LocalSeat) -> u64 {
    seat.actor().state.gameplay_revision()
}

fn show(feed: &mut PanelFeed, image: &SeatImage) {
    let panel = feed
        .present(image, None, |_, _| panic!("closed Nearby"))
        .unwrap();
    assert!(panel.actor.state.ground_items().next().is_none());
    assert_eq!(feed.bodies().values().len(), image.ground().len());
    assert!(std::ptr::eq(feed.image().unwrap().local(), image.local()));
}

fn ray(local: &LocalSeat) -> InteractionRay {
    let cmd = local.view();
    assert_eq!(local.player.stance(), PlayerStance::Prone);
    assert_eq!((cmd.yaw, cmd.pitch, cmd.third_person), (0, 0, false));
    let radians = |angle| (f32::from(angle) * 0.01).to_radians();
    TurnInput::looking(radians(cmd.yaw), radians(cmd.pitch))
        .sight(
            &local.player,
            &local.life,
            cmd.shoulder,
            cmd.lean,
            DropWorld::default(),
        )
        .view
}

// Deliberately no Participant, host, expected ID or latest LocalSeat here.
fn press(feed: &PanelFeed) -> GroundRequest {
    let shown = feed.image().unwrap();
    let view = ray(shown.local());
    let id = view
        .item(feed.bodies().candidates(view.eye), None, |_, _| true)
        .unwrap();
    shown.ground()[&id].take(revision(shown.local()), PickupTarget::Aim)
}

// Check the actual settled boxes separately from the index and selection.
fn check_ray(image: &SeatImage, near: Option<u64>) {
    let local = image.local();
    let view = ray(local);
    assert_eq!(view.eye.to_array(), [0., 0.35, 0.]);
    assert_eq!(view.direction.to_array(), [0., 0., -1.]);
    let distance = |id| {
        let body = image.ground()[&id].body(local.actor().rules()).unwrap();
        body.hit(view.eye, view.direction, view.reach()).unwrap()
    };
    let far = image.ground().contains_key(&Y).then(|| distance(Y));
    let close = near.map(|birth| {
        assert_eq!(image.ground()[&X].appeared, birth);
        distance(X)
    });
    if let (Some(x), Some(y)) = (close, far) {
        assert!(x < y && y < view.reach());
    }
    assert_eq!(image.ground().contains_key(&X), near.is_some());
    println!(
        "seat {:?} image {} hits X {close:?} Y {far:?}, X appeared {near:?}, revision {}",
        local.id,
        local.tick,
        revision(local)
    );
}

struct Pair {
    room: Room,
    ids: [PlayerId; 2],
    clients: [Participant; 2],
    sim: Simulator,
    scenario: Arc<Scenario>,
    now: u64,
}

enum Outcome<'a> {
    TakenOrDropped,
    RefusedOver(&'a SeatImage, u32, u64),
}

impl Pair {
    fn new() -> Self {
        let data = rules();
        let scenario = Arc::new(Scenario::load(&data).unwrap());
        let ids = [500, 101].map(|id| PlayerId::new(id).unwrap());
        let game = Binding::new(&data)
            .unwrap()
            .start_in(&ids, 2, None)
            .unwrap();
        Self {
            room: Room::new(game, 90.try_into().unwrap()).unwrap(),
            ids,
            clients: ids.map(|id| Participant::new(id, scenario.clone(), None).unwrap()),
            sim: Simulator::new(1).unwrap(),
            scenario,
            now: 0,
        }
    }

    fn image(&self, seat: usize) -> SeatImage {
        self.clients[seat].mirror().unwrap().snapshot().unwrap()
    }

    fn step(&mut self, action: Option<(usize, GroundRequest)>) {
        let mut sent = None;
        for (seat, client) in self.clients.iter_mut().enumerate() {
            let mut packets = Vec::new();
            let ground = action.filter(|&(who, _)| who == seat).map(|(_, r)| r);
            let dispatch = client
                .dispatch(
                    self.now,
                    |_, local| Command {
                        stance: PlayerStance::Prone,
                        presses: Some(Presses {
                            hand: local.actor().held(),
                            ..Default::default()
                        }),
                        ground,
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
                let mut reply = [0; DATAGRAM];
                let mut deliver = || {
                    let n = self
                        .room
                        .datagram(self.ids[seat], &packet, &mut reply)
                        .unwrap()
                        .unwrap();
                    client.receive(&reply[..n]).unwrap()
                };
                let result = deliver();
                if let Some(Request::Play { tick, command, .. }) = Request::decode(&packet) {
                    assert_eq!(tick, self.now + LEAD);
                    assert_eq!(command.ground, ground);
                    let receipt = |result| Progress::Control(Change::Receipt { tick, result });
                    assert_eq!(result, receipt(Receipt::Accepted));
                    if let Some(request) = command.ground {
                        assert!(sent.replace((seat, request)).is_none());
                        assert_eq!(deliver(), receipt(Receipt::Duplicate));
                    }
                }
            }
        }
        assert_eq!(sent, action);
        self.room.step(&self.sim).unwrap();
        self.now += 1;
    }

    fn until(&mut self, end: u64) {
        assert!(self.now <= end);
        while self.now < end {
            self.step(None);
        }
    }

    fn play(&mut self, seat: usize, tick: u64, request: GroundRequest, expected: Outcome<'_>) {
        self.until(tick - LEAD);
        self.step(Some((seat, request)));
        self.until(tick);
        let ack = Some((
            tick,
            request.id,
            matches!(expected, Outcome::TakenOrDropped),
        ));
        let snap = self.room.active().game().snapshot(seat).unwrap();
        assert_eq!(snap.tick, tick);
        assert_eq!(snap.ground.unwrap().last_request, ack);
        if let Outcome::RefusedOver(received, id, appeared) = expected {
            self.check_rejection(seat, received, (id, appeared));
        }
        self.until(tick + 10);
        let image = self.image(seat);
        assert!(image.local().tick >= tick);
        assert_eq!(image.local().ack, ack);
        println!(
            "seat {:?} ack {ack:?} received in image {}",
            self.ids[seat],
            image.local().tick
        );
    }

    // Measure the exact rejection turn, after committing the command. Cast
    // against every host body, independently of the client's spatial index.
    fn check_rejection(&self, seat: usize, received: &SeatImage, target: (u32, u64)) {
        let actual = self
            .room
            .active()
            .game()
            .observation(self.ids[seat])
            .unwrap();
        let local = actual.personal.install(&self.scenario).unwrap();
        assert_eq!(local.tick, OLD_F);
        assert_eq!(local.ack, Some((OLD_F, X, false)));
        assert_eq!(revision(&local), revision(received.local()));
        assert_eq!(&actual.ground, received.ground());
        let bodies: Vec<_> = actual
            .ground
            .values()
            .map(|item| item.body(local.actor().rules()).unwrap())
            .collect();
        let view = ray(&local);
        let hit = view.item(&bodies, None, |_, _| true).unwrap();
        assert_eq!((hit, actual.ground[&hit].appeared), target);
        println!("tick {} rejected X@0 over {hit}@{}", local.tick, target.1);
    }

    // Verify both private inventories, the shared ground and both received copies.
    fn check(&self, owners: [Option<usize>; 2], revisions: [u64; 2], appeared: u64) {
        for (seat, revision_wanted) in revisions.into_iter().enumerate() {
            let observed = self
                .room
                .active()
                .game()
                .observation(self.ids[seat])
                .unwrap();
            let local = observed.personal.install(&self.scenario).unwrap();
            let got = self.image(seat);
            assert_eq!(got.local().id, self.ids[seat]);
            assert_eq!(got.local().ack, local.ack);
            assert_eq!(revision(got.local()), revision_wanted);
            assert_eq!(revision(&local), revision_wanted);
            let state = &local.actor().state;
            assert_eq!(got.local().actor().state.items(), state.items());
            assert_eq!(
                state.items().len(),
                owners.iter().filter(|&&o| o == Some(seat)).count()
            );
            assert_eq!(got.ground(), &observed.ground);
            assert_eq!(
                observed.ground.len(),
                owners.iter().filter(|o| o.is_none()).count()
            );
            for (id, kind, quality, fill, birth) in [(Y, 45, 83, 61, 0), (X, 13, 57, 32, appeared)]
            {
                let owner = owners[id as usize - 1];
                let carried = state.item(id);
                assert_eq!(carried.is_some(), owner == Some(seat));
                let loose = observed.ground.get(&id);
                assert_eq!(loose.is_some(), owner.is_none());
                if let Some(item) = loose {
                    assert_eq!(item.appeared, birth);
                }
                if let Some(item) = carried.or_else(|| loose.map(|b| b.item(state.nearby().page))) {
                    assert_eq!(
                        (item.id, item.kind, item.quality, item.fill_percent),
                        (id, kind, quality, fill)
                    );
                    assert_eq!(item.water, native_engine::life::WaterKind::Empty);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum ChangeSinceShow {
    None,
    Removed,
    Returned,
    Inventory,
}

fn exercise(me: usize, change: ChangeSinceShow) {
    use Outcome::{RefusedOver, TakenOrDropped};

    let other = 1 - me;
    let mut pair = Pair::new();
    pair.until(120);
    while pair.image(me).local().tick < 120 {
        assert!(pair.now < 135);
        pair.step(None);
    }
    let first = pair.image(me);
    let mut feed = PanelFeed::default();
    show(&mut feed, &first);
    check_ray(&first, Some(0));
    let mut revisions = [0, 1].map(|s| revision(pair.image(s).local()));
    assert_eq!(revisions, [2, 0]);
    let mut owners = [None, None];
    pair.check(owners, revisions, 0);
    let mut birth = 0;
    match change {
        ChangeSinceShow::Removed | ChangeSinceShow::Returned => {
            let mut neighbor = PanelFeed::default();
            show(&mut neighbor, &pair.image(other));
            let take = press(&neighbor);
            assert_eq!(take.id, X);
            pair.play(other, 140, take, TakenOrDropped);
            owners[1] = Some(other);
            revisions[other] += 1;
            pair.check(owners, revisions, 0);
            if change == ChangeSinceShow::Returned {
                let carried = pair.image(other);
                let drop = GroundRequest {
                    id: carried.local().actor().state.items()[0].id,
                    revision: revision(carried.local()),
                    action: GroundAction::Drop,
                };
                pair.play(other, DROP, drop, TakenOrDropped);
                owners[1] = None;
                revisions[other] += 1;
                birth = DROP;
            }
        }
        ChangeSinceShow::Inventory => {
            // A separate inventory operation changes only the revision
            // relevant to X. The pictured X is still in front, with birth 0.
            let take = first.ground()[&Y].take(revision(first.local()), PickupTarget::Nearby);
            pair.play(me, 140, take, TakenOrDropped);
            owners[0] = Some(me);
            revisions[me] += 1;
        }
        ChangeSinceShow::None => {}
    }

    pair.until(OLD_F - LEAD);
    let received = pair.image(me);
    assert!(received.local().tick >= 300);
    pair.check(owners, revisions, birth);
    let near = owners[1].is_none().then_some(birth);
    check_ray(&received, near);

    // Re-present exactly the saved image, even though the mirror has advanced.
    let old = press(&feed);
    show(&mut feed, &first);
    assert_eq!(press(&feed), old);
    assert_eq!(old.id, X);
    assert_eq!(
        old.action,
        GroundAction::Take {
            appeared: 0,
            target: PickupTarget::Aim
        }
    );
    assert_eq!(old.revision, revision(first.local()));
    assert_eq!(
        old.revision != revision(received.local()),
        change == ChangeSinceShow::Inventory
    );

    if change == ChangeSinceShow::None {
        pair.play(me, OLD_F, old, TakenOrDropped);
        owners[1] = Some(me);
        revisions[me] += 1;
    } else {
        let expected = if change == ChangeSinceShow::Removed {
            Y
        } else {
            X
        };
        pair.play(me, OLD_F, old, RefusedOver(&received, expected, birth));
        // The rejected press cannot change either inventory or either drop.
        assert_eq!(pair.image(me).ground(), received.ground());
        pair.check(owners, revisions, birth);
        let fresh = pair.image(me);
        show(&mut feed, &fresh);
        let next = press(&feed);
        assert_eq!(next.id, expected);
        assert_eq!(next.revision, revisions[me]);
        assert_eq!(
            next.action,
            GroundAction::Take {
                appeared: birth,
                target: PickupTarget::Aim
            }
        );
        pair.play(me, NEW_F, next, TakenOrDropped);
        owners[expected as usize - 1] = Some(me);
        revisions[me] += 1;
    }
    pair.check(owners, revisions, birth);
    println!("seat {me} {change:?} owners [Y,X] {owners:?} revisions {revisions:?}");
    for client in &mut pair.clients {
        client.finish().unwrap();
    }
    pair.room.finish().unwrap();
}

#[test]
fn an_old_press_cannot_fall_through_to_the_far_item_or_claim_a_new_release() {
    for seat in 0..2 {
        exercise(seat, ChangeSinceShow::Removed);
        exercise(seat, ChangeSinceShow::Returned);
    }
}

#[test]
fn a_repeated_picture_keeps_the_original_revision_even_if_the_near_item_did_not_change() {
    for seat in 0..2 {
        exercise(seat, ChangeSinceShow::None);
        exercise(seat, ChangeSinceShow::Inventory);
    }
}
