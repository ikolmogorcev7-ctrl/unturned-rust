use native_engine::{
    Simulator,
    ground::{GroundAction, GroundRequest},
    inventory::Place,
    simulation::{Command, Presses, Scene, Session},
};
use native_host::{checkpoint::Journal, save::Writer};
use serde_json::json;

fn rules() -> Vec<u8> {
    let items: Vec<_> = (0..200)
        .map(|i| {
            json!({
                "kind":13,"id":i+1,"place":{"page":2,"cell":[i%16,i/16]}
            })
        })
        .collect();
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[16,16]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false,
          "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":7,"shortcuts":[null,null,null,null,null,null,null,null],"items":items,
        "spawns":[{"kind":13,"quality":47,"fill_percent":62,"yaw":0.,"position":[0.,0.3,-1.]},
                  {"kind":13,"quality":76,"fill_percent":83,"yaw":0.,"position":[1.,0.3,-1.]}]
    }))
    .unwrap()
}
fn take(session: &Session, id: u32, action: GroundAction) -> Command {
    Command {
        ground: Some(GroundRequest {
            revision: session.snapshot().revision,
            id,
            action,
        }),
        presses: Some(Presses::default()),
        ..Command::default()
    }
}
fn verify_original(game: &Session) {
    assert_eq!(
        game.snapshot().ground.unwrap().last_request,
        Some((1, 201, true))
    );
    assert_eq!(
        game.actor().state.item(201).unwrap().place,
        Some(Place {
            page: 2,
            cell: [8, 12],
            turn: 0
        })
    );
    assert!(game.actor().state.ground_item(202).is_some());
}
// An unmodified schema-3 writer on 3891480f accepted the 201st item.
// The command even had explicit button semantics, so that marker alone
// cannot distinguish a new pickup from a historical one.
#[test]
fn old_unlimited_pickup_replays_then_only_new_arrivals_obey_the_page_limit() {
    use native_engine::ground::PickupTarget;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("before");
    std::fs::write(&path, include_bytes!("fixtures/placement-v3.json")).unwrap();
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    let (mut journal, mut game) = Journal::restore(&path, &source, &sim).unwrap();
    verify_original(&game);
    let unchanged = game.actor().state.clone();
    for (tick, target) in [
        (2, PickupTarget::Nearby),
        (
            3,
            PickupTarget::Cell(Place {
                page: 2,
                cell: [15, 15],
                turn: 1,
            }),
        ),
    ] {
        let command = take(
            &game,
            202,
            GroundAction::Take {
                appeared: 0,
                target,
            },
        );
        assert!(command.valid_explicit());
        let events = game.step(&sim, tick, command, &Scene::default()).unwrap();
        assert!(matches!(
            events.inventory,
            Some(Err(native_engine::inventory::Reject::Full))
        ));
        assert!(events.pickup.is_none());
        assert_eq!(
            game.snapshot().ground.unwrap().last_request,
            Some((tick, 202, false))
        );
        assert_eq!(game.actor().state, unchanged);
        journal.record(command).unwrap();
    }
    let extended = dir.path().join("extended");
    let mut writer = Writer::default();
    journal.submit(extended.clone(), &mut writer).unwrap();
    writer.finish().unwrap();
    let (_, loaded) = Journal::restore(&extended, &source, &sim).unwrap();
    assert_eq!(game.snapshot(), loaded.snapshot());
    assert_eq!(loaded.actor().state, unchanged);
    assert_eq!(
        serde_json::to_vec(&game.freeze()).unwrap(),
        serde_json::to_vec(&loaded.freeze()).unwrap()
    );
}
