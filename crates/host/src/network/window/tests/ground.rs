use super::*;
use native_engine::{
    ground::{GroundAction, GroundRequest, PickupTarget},
    inventory::{
        Action, Place,
        actor::{Control, Edit},
    },
};

const CELL: Place = Place {
    page: 2,
    cell: [3, 1],
    turn: 1,
};
fn take(image: &SeatImage) -> Command {
    let revision = image.local().actor().state.gameplay_revision();
    Command {
        ground: Some(image.ground()[&1].take(revision, PickupTarget::Cell(CELL))),
        ..neutral()
    }
}

fn neighbor(q: &mut Participant, host: &mut Room, seat: usize, now: u64) {
    let frame = q.mirror().and_then(|m| m.snapshot());
    let mut packets = Vec::new();
    q.dispatch(
        now,
        |tick, local| match tick {
            25 => take(frame.as_ref().unwrap()),
            33 => Command {
                ground: Some(GroundRequest {
                    revision: local.actor().state.gameplay_revision(),
                    id: 1,
                    action: GroundAction::Drop,
                }),
                ..neutral()
            },
            _ => neutral(),
        },
        |raw| {
            packets.push(raw.to_vec());
            Ok(())
        },
    )
    .unwrap();
    for packet in packets {
        let mut answer = [0; DATAGRAM];
        let n = host
            .datagram(ids()[seat], &packet, &mut answer)
            .unwrap()
            .unwrap();
        q.receive(&answer[..n]).unwrap();
    }
    q.project().unwrap();
}

fn source() -> Vec<u8> {
    let mut p: serde_json::Value = serde_json::from_slice(&rules()).unwrap();
    p["items"] = json!([]);
    p["shortcuts"][1] = serde_json::Value::Null;
    let item = &mut p["catalog"][0];
    item["definition"] = json!({"id":13,"size":[2,1]});
    item["usable"] = json!(false);
    item.as_object_mut().unwrap().remove("action");
    item.as_object_mut().unwrap().remove("equip_ticks");
    p["spawns"] =
        json!([{"kind":13,"quality":41,"fill_percent":81,"position":[0.,0.,-1.],"yaw":0.}]);
    serde_json::to_vec(&p).unwrap()
}

#[test]
fn the_screen_may_still_show_the_drop_before_the_neighbors_pickup_and_rerelease() {
    let source = source();
    for seat in 0..2 {
        let mut play = Play::new(&source, seat, 60);
        let mut q = Participant::new(
            ids()[1 - seat],
            Arc::new(Scenario::load(&source).unwrap()),
            None,
        )
        .unwrap();
        let mut old = None;
        for now in 0..=85 {
            neighbor(&mut q, &mut play.room, 1 - seat, now);
            if now == 20 {
                old = Some(play.image());
            }
            if now == 45 {
                let earliest = old.as_ref().unwrap();
                let recent = play.image();
                assert_eq!(earliest.ground()[&1].appeared, 0);
                assert_eq!(recent.ground()[&1].appeared, 33);
                assert_eq!(
                    earliest.local().actor().state.gameplay_revision(),
                    recent.local().actor().state.gameplay_revision()
                );
                // Capturing from the latest callback instead of the frame
                // where the pointer went down would take a different drop.
                assert!(play.shared.submit(earliest, take(&recent), now).is_err());
                play.shared.submit(earliest, take(earliest), now).unwrap();
            }
            if now == 65 {
                let displayed = play.image();
                assert_eq!(displayed.local().ack, Some((50, 1, false)));
                assert!(displayed.local().actor().state.items().is_empty());
                play.submit(now, take(&displayed));
            }
            play.step(now);
        }
        let final_frame = play.image();
        let actions = play
            .sent
            .iter()
            .filter_map(|(tick, c)| c.ground.map(|g| (*tick, g.action)))
            .collect::<Vec<_>>();
        let stamp = |appeared| GroundAction::Take {
            appeared,
            target: PickupTarget::Cell(CELL),
        };
        assert_eq!(actions, [(50, stamp(0)), (70, stamp(33))]);
        assert_eq!(final_frame.local().ack, Some((70, 1, true)));
        let item = final_frame.local().actor().state.item(1).unwrap();
        assert_eq!(
            (item.place, item.quality, item.fill_percent),
            (Some(CELL), 41, 81)
        );
        assert!(final_frame.ground().is_empty());
        assert!(q.mirror().unwrap().ground().is_empty());
        q.finish().unwrap();
        play.finish();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Drop,
    Drag,
    Bind,
    Activate,
}

const ORIGINAL: Place = Place {
    page: 2,
    cell: [0, 0],
    turn: 0,
};

fn drag(revision: u64, id: u32, to: Place) -> Command {
    Command {
        inventory: Some(Edit {
            revision,
            action: Action::Move(id, to),
        }),
        ..neutral()
    }
}

impl Operation {
    fn with_revision(self, revision: u64, id: u32) -> Command {
        match self {
            Self::Drop => Command {
                ground: Some(GroundRequest {
                    revision,
                    id,
                    action: GroundAction::Drop,
                }),
                ..neutral()
            },
            Self::Drag => drag(revision, id, ORIGINAL),
            Self::Bind => Command {
                control: Some((
                    revision,
                    Control::Bind {
                        index: 0,
                        item: Some(id),
                    },
                )),
                ..neutral()
            },
            Self::Activate => Command {
                control: Some((revision, Control::Activate(id))),
                ..neutral()
            },
        }
    }

    fn check(self, image: &SeatImage, id: u32, tick: u64, applied: bool) {
        let local = image.local();
        let a = local.actor();
        match self {
            Self::Drop => {
                assert_eq!(local.ack, Some((tick, id, applied)));
                assert_eq!(image.ground().contains_key(&id), applied);
                assert_eq!(a.state.item(id).is_none(), applied);
            }
            Self::Drag => assert_eq!(
                a.state.item(id).unwrap().place,
                Some(if applied { ORIGINAL } else { CELL })
            ),
            Self::Bind => {
                let receipt = a.last_binding().unwrap();
                assert_eq!(
                    (receipt.0, receipt.1, receipt.2, receipt.3.is_none()),
                    (tick, 0, Some(id), applied)
                );
                assert_eq!(a.quick().iter().nth(2), Some(applied.then_some(id)));
            }
            Self::Activate => assert_eq!(a.selected(), applied.then_some(id)),
        }
        let edited = applied && matches!(self, Self::Drop | Self::Drag);
        assert_eq!(a.state.gameplay_revision(), 1 + u64::from(edited));
    }
}

// One displayed press A, followed by a newer received layout B.
// Using the revision of B must not silently authorize an action from A.
#[test]
fn carried_requests_are_tied_to_the_displayed_revision_but_digits_resolve_at_execution() {
    let mut unexpected = vec![];
    for seat in 0..2 {
        for op in [
            Operation::Drop,
            Operation::Drag,
            Operation::Bind,
            Operation::Activate,
        ] {
            let mut p = Play::new(&rules(), seat, 60);
            for now in 0..20 {
                p.step(now);
            }
            let a = p.image();
            let id = a.local().actor().state.items()[0].id;
            assert_eq!(
                a.local().actor().state.item(id).unwrap().place,
                Some(ORIGINAL)
            );
            assert_eq!(a.local().actor().state.gameplay_revision(), 0);
            p.submit(20, drag(0, id, CELL));
            for now in 20..40 {
                p.step(now);
            }
            let b = p.image();
            assert_eq!(b.local().actor().state.gameplay_revision(), 1);
            assert_eq!(b.local().actor().state.item(id).unwrap().place, Some(CELL));
            assert_eq!(a.local().actor().held(), b.local().actor().held());
            let request = op.with_revision(1, id);
            if p.shared.submit(&a, request, 40).is_ok() {
                for now in 40..60 {
                    p.step(now);
                }
                op.check(&p.image(), id, 45, true);
                unexpected.push((seat, op));
                p.finish();
                continue;
            }
            // An unmodified action from the old picture remains a valid
            // request. The host checks it again and rejects it as stale.
            p.shared.submit(&a, op.with_revision(0, id), 40).unwrap();
            for now in 40..60 {
                p.step(now);
            }
            op.check(&p.image(), id, 45, false);
            p.shared.submit(&b, request, 60).unwrap();
            for now in 60..80 {
                p.step(now);
            }
            op.check(&p.image(), id, 65, true);
            if op == Operation::Bind {
                assert_eq!(a.local().actor().quick().iter().nth(2), Some(None));
                p.shared
                    .submit(
                        &a,
                        Command {
                            slot: Some(2),
                            ..neutral()
                        },
                        80,
                    )
                    .unwrap();
                for now in 80..100 {
                    p.step(now);
                }
                assert_eq!(p.image().local().actor().selected(), Some(id));
            }
            let timed: Vec<_> = p
                .sent
                .iter()
                .filter(|(_, c)| c.inventory.is_some() || c.control.is_some() || c.ground.is_some())
                .map(|(tick, _)| *tick)
                .collect();
            assert_eq!(timed, [25, 45, 65]);
            p.finish();
        }
    }
    assert!(unexpected.is_empty(), "{unexpected:?}");
}
