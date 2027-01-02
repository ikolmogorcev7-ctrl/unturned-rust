//! The same carried layout and last acknowledgement need not imply
//! the same result for a digit on a display that skipped a few turns.
use super::*;
use native_engine::inventory::{
    Action, Place,
    actor::{Control, Edit, ShortcutAddresses},
};

mod deliveries;
mod integrity;
mod menus;
mod refresh;
mod sequence;

fn source() -> Vec<u8> {
    let mut p: Value = serde_json::from_slice(&rules()).unwrap();
    p["catalog"][0]["definition"]["size"] = json!([1, 1]);
    p["items"] = json!([
        {"id":1,"kind":337,"water":2,"place":{"page":2,"cell":[0,0]}},
        {"id":2,"kind":337,"water":1,"place":{"page":2,"cell":[2,0]}},
        {"id":3,"kind":337,"water":0,"place":{"page":2,"cell":[3,0]}}
    ]);
    p["shortcuts"] = json!([1, null, null, null, null, null, null, null]);
    serde_json::to_vec(&p).unwrap()
}

fn bind_key(revision: u64, index: u8, item: Option<u32>) -> Command {
    Command {
        control: Some((revision, Control::Bind { index, item })),
        ..neutral()
    }
}

fn slide(revision: u64, id: u32, x: u32) -> Command {
    Command {
        inventory: Some(Edit {
            revision,
            action: Action::Move(
                id,
                Place {
                    page: 2,
                    cell: [x, 0],
                    turn: 0,
                },
            ),
        }),
        ..neutral()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum First {
    Clear,
    Idle,
    Refuse,
    Reassign,
}

fn route_keys(a: &Peer, first: First, reassign: bool) -> ([Command; 4], u32, u32, u32, u32, u64) {
    let old = a.m.local().unwrap().actor();
    let item = |cell| {
        old.state
            .items()
            .iter()
            .find(|it| it.place.is_some_and(|p| p.page == 2 && p.cell == [cell, 0]))
            .unwrap()
            .id
    };
    let (left, right) = (item(0), item(2));
    assert_eq!(old.quick().iter().nth(2), Some(Some(left)));
    let (moving, x, last) = if reassign {
        (right, 2, item(3))
    } else {
        (left, 0, right)
    };
    let rev = old.state.gameplay_revision();
    (
        [
            match first {
                First::Clear => bind_key(rev, 0, None),
                First::Idle => neutral(),
                First::Refuse => bind_key(rev, 0, Some(999)),
                First::Reassign => bind_key(rev, 0, Some(right)),
            },
            slide(rev, moving, 1),
            slide(rev + 1, moving, x),
            bind_key(rev + 2, 1, Some(last)),
        ],
        left,
        moving,
        x,
        last,
        rev,
    )
}

fn path(seat: usize, first: First, reassign: bool) -> (Value, Vec<u8>) {
    let source = source();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, seat);
    let sim = Simulator::new(1).unwrap();
    assert!(a.sync(&mut r).full);
    let (cmds, left, moving, x, last, rev) = route_keys(&a, first, reassign);
    for cmd in cmds {
        a.play(&mut r, cmd);
        r.step(&sim).unwrap();
    }
    let bytes = a.parts(&mut r);
    let data = unpack(&bytes);
    let joined: Vec<u8> = bytes
        .iter()
        .flat_map(|b| Header::parse(b).unwrap().1.iter().copied())
        .collect();
    // The sequence, player and link are outside the application payload.
    assert_eq!(a.parts(&mut r), bytes);
    assert_eq!(a.sync(&mut r).tick, 4);
    let after = a.m.local().unwrap().actor();
    assert_eq!(after.state.gameplay_revision(), rev + 2);
    assert_eq!(after.state.item(left).unwrap().place.unwrap().cell, [0, 0]);
    assert_eq!(
        after.state.item(moving).unwrap().place.unwrap().cell,
        [x, 0]
    );
    assert_eq!(after.quick().iter().nth(2), Some(None));
    assert_eq!(after.quick().iter().nth(3), Some(Some(last)));
    assert_eq!(
        after.last_binding(),
        Some(native_engine::simulation::BindingAck(
            4,
            1,
            Some(last),
            None
        ))
    );
    let without_results = |raw: &[u8]| {
        let mut decoded: Value = serde_json::from_slice(raw).unwrap();
        let log = decoded.as_object_mut().unwrap().remove("effects").unwrap();
        assert_eq!(
            log["entries"].as_array().unwrap().len(),
            if first == First::Idle { 3 } else { 4 }
        );
        if first == First::Refuse {
            assert_eq!(
                log["entries"][0]["effect"]["binding"]["error"],
                json!("UnknownItem")
            );
        }
        serde_json::to_vec(&decoded).unwrap()
    };
    (data["personal"].clone(), without_results(&joined))
}

#[test]
fn an_earlier_explicit_clear_survives_two_moves_and_a_later_unrelated_assignment() {
    let mut lost = Vec::new();
    for seat in 0..2 {
        let clear = path(seat, First::Clear, false);
        let idle = path(seat, First::Idle, false);
        let refused = path(seat, First::Refuse, false);
        assert_eq!(clear.0, idle.0);
        assert_eq!(idle, refused);
        if clear.1 == idle.1 {
            lost.push(seat);
        }
    }
    assert!(lost.is_empty(), "lost explicit clears on seats {lost:?}");
}

#[test]
fn the_date_of_an_explicit_edit_cannot_replace_the_cell_it_assigned() {
    let mut lost = Vec::new();
    for seat in 0..2 {
        let clear = path(seat, First::Clear, true);
        let assigned = path(seat, First::Reassign, true);
        assert_eq!(clear.0, assigned.0);
        if clear.1 == assigned.1 {
            lost.push(seat);
        }
    }
    assert!(
        lost.is_empty(),
        "lost replacement addresses on seats {lost:?}"
    );
}

#[derive(Default)]
struct Display {
    feed: PanelFeed,
    keys: ShortcutAddresses,
}
impl Display {
    fn show(&mut self, a: &Peer, tab: bool) -> [Option<u32>; 2] {
        let image = a.m.snapshot().unwrap();
        let same = self
            .feed
            .image()
            .is_some_and(|p| p.local().tick == image.local().tick);
        let state = self
            .feed
            .present(&image, None, |_, _| panic!("closed inventory"))
            .unwrap();
        let previous = self.keys;
        state.update_shortcuts(&mut self.keys);
        if same {
            assert_eq!(self.keys, previous)
        }
        if tab {
            self.keys.refresh(&state.actor, None);
        }
        let visible = self.keys.visible(&state.actor);
        [
            visible.iter().nth(2).unwrap(),
            visible.iter().nth(3).unwrap(),
        ]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Cadence {
    Every,
    SkipDraw,
    SkipWire,
    OpenHalfway,
    ClosedHalfway,
}

fn bag_source() -> Vec<u8> {
    let mut p: Value = serde_json::from_slice(&source()).unwrap();
    p["catalog"].as_array_mut().unwrap().push(json!({
        "definition":{"id":43,"size":[1,1],"storage":{"page":3,"size":[2,2]}},"usable":false
    }));
    p["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":4,"kind":43,"place":null}));
    overflow::physical(p)
}

fn carry(revision: u64, action: Action) -> Command {
    Command {
        inventory: Some(Edit { revision, action }),
        ..neutral()
    }
}

fn place_on(page: u8, x: u32) -> Place {
    Place {
        page,
        cell: [x, 0],
        turn: 0,
    }
}
