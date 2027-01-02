use super::*;
use crate::{
    network::{
        Change, Contract, Receipt,
        tests::{frozen, ids, input, neutral, push, rules},
    },
    session_save::group::Binding,
};
use native_engine::{
    PlayerStance, Simulator,
    camera::Shoulder,
    ground::{GroundAction, GroundRequest},
    inventory::actor::Scenario,
    simulation::Command,
};
use serde_json::{Value, json};
use std::sync::Arc;

mod falling;
mod feedback;
mod loading;
mod motion;
mod overflow;
mod participant;
mod placement;
mod prediction;
mod regions;
mod validation;
mod vision;

fn scene(count: usize) -> Vec<u8> {
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    profile["items"] = json!([]);
    profile["shortcuts"][1] = Value::Null;
    profile["catalog"].as_array_mut().unwrap().push(json!({
        "definition":{"id":13,"size":[1,1]},"usable":false,
        "ground":{"half":[0.18,0.18,0.18],"center":[0,0,0],"height":0.18,"pivot":[0,0,0]}
    }));
    profile["spawns"] = Value::Array(
        (0..count)
            .map(|i| {
                json!({
                    "kind":13,"position":[(i%100)as f32,0.,-1.-(i/100)as f32],"yaw":0.,
                    "quality":47,"fill_percent":62
                })
            })
            .collect(),
    );
    serde_json::to_vec(&profile).unwrap()
}
fn room(source: &[u8], timeout: u64) -> Room {
    let b = Binding::new(source).unwrap();
    Room::new(
        b.start_in(&ids(), 2, None).unwrap(),
        timeout.try_into().unwrap(),
    )
    .unwrap()
}
fn route(r: &mut Room, id: PlayerId, bytes: &[u8]) -> Vec<u8> {
    let mut out = [0; DATAGRAM];
    let len = r.datagram(id, bytes, &mut out).unwrap().unwrap();
    out[..len].to_vec()
}
fn message(r: &mut Room, id: PlayerId, req: Request) -> Vec<u8> {
    let mut buf = [0; DATAGRAM];
    let len = req.encode(&mut buf).unwrap();
    route(r, id, &buf[..len])
}

struct Peer {
    c: Connection,
    m: Mirror,
    id: PlayerId,
}

impl Peer {
    fn join(r: &mut Room, source: &[u8], seat: usize) -> Self {
        Self::join_in(r, source, seat, None)
    }
    fn join_in(r: &mut Room, source: &[u8], seat: usize, index: Option<&[u8]>) -> Self {
        let id = ids()[seat];
        let mut c = Connection::new(id, Contract::from_bytes(source, index)).unwrap();
        let reply = message(r, id, c.handshake().unwrap());
        assert_eq!(c.receive(Reply::decode(&reply).unwrap()), Change::Offered);
        let reply = message(r, id, c.handshake().unwrap());
        assert!(matches!(
            c.receive(Reply::decode(&reply).unwrap()),
            Change::Joined { .. }
        ));
        assert_eq!(c.host_tick(), Some(r.active().game().tick()));
        let m = Mirror::new(&mut c, Arc::new(Scenario::load(source).unwrap())).unwrap();
        Self { c, m, id }
    }
    fn request(&mut self, part: u16) -> Vec<u8> {
        let mut out = [0; DATAGRAM];
        let n = self.m.pull(&self.c, part, &mut out).unwrap();
        out[..n].to_vec()
    }
    fn pull(&mut self, r: &mut Room, part: u16) -> Vec<u8> {
        route(r, self.id, &self.request(part))
    }
    fn receive(&mut self, data: &[u8]) -> Progress {
        self.m.receive(&mut self.c, data).unwrap()
    }
    fn parts(&mut self, r: &mut Room) -> Vec<Vec<u8>> {
        let first = self.pull(r, 0);
        let (header, _) = Header::parse(&first).unwrap();
        assert_eq!(header.part, 0);
        assert!(header.count() > 1);
        let mut result = vec![first];
        for i in 1..header.count() {
            let bytes = self.pull(r, i);
            assert_eq!(
                Header::parse(&bytes).unwrap().0,
                Header { part: i, ..header }
            );
            result.push(bytes);
        }
        result
    }
    fn installed(&mut self, data: &[u8]) -> Applied {
        let Progress::Installed(app) = self.receive(data) else {
            panic!("missing state")
        };
        app
    }
    fn sync(&mut self, r: &mut Room) -> Applied {
        let parts = self.parts(r);
        for b in &parts[1..] {
            assert_eq!(self.receive(b), Progress::Unchanged);
        }
        let update = self.installed(&parts[0]);
        let local = self.m.local().unwrap();
        let expected = r.active().game().observation(self.id).unwrap();
        assert_eq!(local.tick, expected.personal.tick);
        assert_eq!(self.m.ground(), &expected.ground);
        update
    }
    fn play(&self, r: &mut Room, cmd: Command) {
        let t = r.active().game().tick() + 1;
        assert_eq!(push(r, &self.c, t, cmd), Receipt::Accepted);
    }
}

fn unpack(parts: &[Vec<u8>]) -> Value {
    let joined: Vec<_> = parts
        .iter()
        .flat_map(|b| Header::parse(b).unwrap().1.iter().copied())
        .collect();
    serde_json::from_slice(&joined).unwrap()
}

fn pick(r: &Room, seat: usize, id: u32, action: GroundAction) -> Command {
    // Infrastructure tests may inspect the room. Window tests only
    // use VisibleItem::take on the frame available to the player.
    let action = if action == GroundAction::Nearby {
        let seen = r.active().game().observation(ids()[seat]).unwrap();
        GroundAction::Take {
            appeared: seen.ground.get(&id).map_or(0, |x| x.appeared),
            target: native_engine::ground::PickupTarget::Nearby,
        }
    } else {
        action
    };
    let revision = r.active().game().snapshot(seat).unwrap().revision;
    Command {
        ground: Some(GroundRequest {
            revision,
            id,
            action,
        }),
        ..input(r, seat)
    }
}

#[test]
fn old_parts_cannot_roll_back_a_transfer_or_move_the_acknowledged_baseline() {
    let source = scene(1);
    let mut r = room(&source, 60);
    let sim = Simulator::new(1).unwrap();
    let mut a = Peer::join(&mut r, &source, 0);
    let mut b = Peer::join(&mut r, &source, 1);
    let pristine = frozen(&r);
    let stale = a.request(0);
    let initial = a.parts(&mut r);
    let last = initial.len() - 1;
    let missing = last - 1;
    for i in (0..=last).rev().filter(|&i| i != missing).chain([last]) {
        assert_eq!(a.receive(&initial[i]), Progress::Unchanged);
        assert!(a.m.local().is_none() && a.m.ground().is_empty());
    }
    assert_eq!(a.m.missing().collect::<Vec<_>>(), [missing as u16]);
    assert!(r.seats[0].publisher.stamp.is_none());
    assert_eq!(b.sync(&mut r).changed, [1]);
    assert!(pristine == frozen(&r));
    let take = pick(&r, 0, 1, GroundAction::Nearby);
    a.play(&mut r, take);
    r.step(&sim).unwrap();
    assert_eq!(b.sync(&mut r).removed, [1]);
    let drop = pick(&r, 0, 1, GroundAction::Drop);
    let reply = message(&mut r, a.id, a.c.play(2, drop).unwrap());
    assert_eq!(
        a.receive(&reply),
        Progress::Control(Change::Receipt {
            tick: 2,
            result: Receipt::Accepted
        })
    );
    assert_eq!(a.c.host_tick(), Some(1));
    let retransmit = a.pull(&mut r, missing as u16);
    let (before, old_bytes) = Header::parse(&initial[missing]).unwrap();
    let (after, new_bytes) = Header::parse(&retransmit).unwrap();
    assert_eq!(
        Header {
            host_tick: 1,
            ..before
        },
        after
    );
    assert_eq!(new_bytes, old_bytes);
    assert_eq!(
        a.installed(&retransmit),
        Applied {
            tick: 0,
            full: true,
            changed: vec![1],
            removed: vec![]
        }
    );
    assert_eq!(a.c.host_tick(), Some(1));
    assert_ne!(a.m.ground()[&1].pose.base, a.m.ground()[&1].anchor);
    // Drop the reply to the first full acknowledgement. Replaying all the
    // old pieces does not lose the stamp that the next pull will repeat.
    let ack = a.request(0);
    let lost = route(&mut r, a.id, &ack);
    for p in &initial {
        assert_eq!(a.receive(p), Progress::Unchanged);
    }
    let again = a.request(0);
    assert_eq!(
        Pull::decode(&ack).unwrap().installed,
        Pull::decode(&again).unwrap().installed
    );
    assert_eq!(route(&mut r, a.id, &again), lost);
    let outdated = route(&mut r, a.id, &stale);
    assert!(matches!(
        Reply::decode(&outdated),
        Some(Reply::Current { tick: 1, .. })
    ));
    let delta = a.parts(&mut r);
    assert_eq!(delta[0], lost);
    for p in &delta[1..] {
        assert_eq!(a.receive(p), Progress::Unchanged);
    }
    r.step(&sim).unwrap();
    assert_eq!(b.sync(&mut r).changed, [1]);
    assert_eq!(a.m.local().unwrap().tick, 0);
    assert!(a.m.ground().contains_key(&1));
    assert_eq!(
        a.installed(&delta[0]),
        Applied {
            tick: 1,
            full: false,
            changed: vec![],
            removed: vec![1]
        }
    );
    let owned = a.m.local().unwrap();
    assert_eq!(owned.ack, Some((1, 1, true)));
    let item = owned.actor().state.item(1).unwrap();
    assert_eq!((item.kind, item.quality, item.fill_percent), (13, 47, 62));
    assert!(a.m.ground().is_empty());
    assert_eq!(
        a.sync(&mut r),
        Applied {
            tick: 2,
            full: false,
            changed: vec![1],
            removed: vec![]
        }
    );
    assert!(a.m.local().unwrap().actor().state.item(1).is_none());
    let take = pick(&r, 1, 1, GroundAction::Nearby);
    b.play(&mut r, take);
    r.step(&sim).unwrap();
    for peer in [&mut a, &mut b] {
        assert_eq!(peer.sync(&mut r).removed, [1]);
        assert!(peer.m.ground().is_empty());
        assert_eq!(
            peer.m.local().unwrap().actor().state.item(1).is_some(),
            peer.id == ids()[1]
        );
    }
    for p in &delta {
        assert_eq!(a.receive(p), Progress::Unchanged);
    }
    assert_eq!(a.m.local().unwrap().tick, 3);
}

#[test]
fn leaving_retries_until_closed_and_a_new_link_starts_empty_even_at_the_same_tick() {
    let source = scene(2);
    let mut r = room(&source, 40);
    let mut old = Peer::join(&mut r, &source, 0);
    let id = old.id;
    let attach = |c: &mut Connection| Mirror::new(c, Arc::new(Scenario::load(&source).unwrap()));
    let parts = old.parts(&mut r);
    assert_eq!(old.receive(&parts[0]), Progress::Unchanged);
    assert!(attach(&mut old.c).is_err());
    // Already installed part zero into the pending assembly. A duplicate
    // of it must not count towards completion.
    assert_eq!(old.receive(&parts[0]), Progress::Unchanged);
    for part in &parts[1..parts.len() - 1] {
        assert_eq!(old.receive(part), Progress::Unchanged);
        assert!(old.m.local().is_none());
    }
    let installed = old.installed(parts.last().unwrap());
    assert_eq!(
        (installed.tick, installed.full, installed.changed),
        (0, true, vec![1, 2])
    );
    let ack = old.request(0);
    let current = route(&mut r, id, &ack);
    assert!(matches!(
        Reply::decode(&current),
        Some(Reply::Current { tick: 0, .. })
    ));
    assert!(attach(&mut old.c).is_err());
    let before = old.c.link().unwrap();
    let bye = old.c.leave().unwrap();
    let lost = message(&mut r, id, bye);
    assert_eq!(old.receive(&parts[1]), Progress::Unchanged);
    assert!(old.m.pull(&old.c, 0, &mut [0; DATAGRAM]).is_err());
    let mut new = Peer::join(&mut r, &source, 0);
    let start = new.parts(&mut r);
    let after = new.c.link().unwrap();
    assert_ne!(before, after);
    assert_eq!(
        Header::parse(&start[0]).unwrap().0.stamp,
        Header::parse(&parts[0]).unwrap().0.stamp
    );
    let closed = message(&mut r, id, old.c.handshake().unwrap());
    assert_eq!(lost, closed);
    assert_eq!(old.receive(&closed), Progress::Control(Change::Closed));
    assert!(old.c.handshake().is_none());
    assert_eq!(old.receive(&closed), Progress::Unchanged);
    assert_eq!(r.link(id), Some(after));
    assert_eq!(new.receive(&closed), Progress::Control(Change::Ignored));
    let mut other = [0; DATAGRAM];
    let len = Reply::Closed { link: after }.encode(&mut other).unwrap();
    assert_eq!(
        old.m.receive(&mut new.c, &other[..len]).unwrap(),
        Progress::Unchanged
    );
    assert_eq!(new.c.link(), Some(after));
    for part in &start[1..] {
        assert_eq!(new.receive(part), Progress::Unchanged);
    }
    assert_eq!(new.receive(&parts[0]), Progress::Unchanged);
    assert!(new.m.local().is_none() && new.m.ground().is_empty());
    assert_eq!(route(&mut r, id, &ack), closed);
    assert!(r.seats[0].publisher.stamp.is_none());
    assert_eq!(
        new.installed(&start[0]),
        Applied {
            tick: 0,
            full: true,
            changed: vec![1, 2],
            removed: vec![]
        }
    );
    assert_eq!(new.c.link(), Some(after));
}

#[test]
fn leaving_clears_the_public_lean_on_the_next_snapshot_and_never_exposes_a_private_kit() {
    let source = rules();
    let mut r = room(&source, 40);
    let sim = Simulator::new(1).unwrap();
    let mut a = Peer::join(&mut r, &source, 0);
    let mut b = Peer::join(&mut r, &source, 1);
    b.play(
        &mut r,
        Command {
            lean: Some(Shoulder::Left),
            slot: Some(3),
            ..neutral()
        },
    );
    r.step(&sim).unwrap();
    let parts = a.parts(&mut r);
    let image = unpack(&parts);
    let guest = image["personal"]["peers"][0].as_object().unwrap();
    let mut keys = guest.keys().map(String::as_str).collect::<Vec<_>>();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "alive",
            "climbing",
            "feet",
            "gesture",
            "held_kind",
            "id",
            "lean",
            "pitch",
            "stance",
            "velocity",
            "yaw"
        ]
    );
    assert_eq!(guest["id"], json!(101));
    assert_eq!(
        image["personal"]["kit"]["items"].as_array().unwrap().len(),
        1
    );
    assert_eq!(image["personal"]["kit"]["items"][0]["id"], json!(2));
    assert_eq!(a.sync(&mut r).tick, 1);
    assert_eq!(a.m.local().unwrap().peers[0].lean, Some(Shoulder::Left));
    let leave = b.c.leave().unwrap();
    let _ = message(&mut r, b.id, leave);
    let mut fresh = Peer::join(&mut r, &source, 1);
    assert_eq!(fresh.sync(&mut r).tick, 1);
    assert!(fresh.m.local().unwrap().view().lean.is_none());
    let reply = a.pull(&mut r, 0);
    assert!(matches!(
        Reply::decode(&reply),
        Some(Reply::Current { tick: 1, .. })
    ));
    assert_eq!(a.m.local().unwrap().peers[0].lean, Some(Shoulder::Left));
    r.step(&sim).unwrap();
    let change = a.sync(&mut r);
    assert_eq!(
        change,
        Applied {
            tick: 2,
            full: false,
            changed: vec![],
            removed: vec![]
        }
    );
    assert!(a.m.local().unwrap().peers[0].lean.is_none());
}
