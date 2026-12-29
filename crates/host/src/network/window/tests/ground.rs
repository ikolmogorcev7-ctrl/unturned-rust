use super::*;
use native_engine::{
    ground::{GroundAction, GroundRequest, PickupTarget},
    inventory::Place,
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
