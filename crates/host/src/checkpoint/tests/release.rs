//! One repeated input may span the cutoff. The age of the historical
//! prefix is relative to the starting world, not the global tick.
use super::*;
use native_engine::ground::{GroundAction, GroundRequest, PickupTarget};

const RULES:&[u8]=br#"{"schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[1,3]},"catalog":[{"definition":{"id":13,"size":[2,2]},"usable":false,"ground":{"half":[0.18,0.18,0.18],"center":[0,0,0],"height":0.18,"pivot":[0,0,0]}}],"loot_seed":7,"spawns":[{"kind":13,"quality":47,"fill_percent":62,"yaw":0.0,"position":[0.0,1.0,-2.0]}],"items":[],"shortcuts":[null,null,null,null,null,null,null,null]}"#;

fn input(revision: u64, action: GroundAction) -> Command {
    Command {
        ground: Some(GroundRequest {
            id: 1,
            revision,
            action,
        }),
        ..Command::default()
    }
}

fn write(root: &Path, j: Journal, name: &str) -> PathBuf {
    let path = root.join(name);
    let mut writer = Writer::default();
    j.submit(path.clone(), &mut writer).unwrap();
    writer.finish().unwrap();
    path
}

fn assert_dropped(game: &Session, when: u64, accepted: bool) {
    let state = game.snapshot();
    let item = game.actor().state.ground_item(1).unwrap();
    assert_eq!(state.revision, 3);
    let summary = state.ground.as_ref().unwrap();
    assert_eq!(summary.count, 1);
    assert_eq!(summary.last_request, Some((state.tick, 1, accepted)));
    assert_eq!((item.kind, item.quality, item.fill_percent), (13, 47, 62));
    assert!(game.actor().state.item(1).is_none());
    let body = game.completed().ground().unwrap().get(1).unwrap();
    assert_eq!(
        body.take(3, PickupTarget::Aim).action,
        GroundAction::Take {
            appeared: when,
            target: PickupTarget::Aim
        }
    );
    assert!(body.anchor.z < -0.374);
}

#[test]
fn dropping_a_wide_item_at_the_v4_boundary_uses_the_old_result_only_in_the_prefix() {
    let mut world = World::demo(7, 0);
    world.obstacles.clear();
    world.tick = 17;
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let pick = input(1, GroundAction::Pick);
    let request = input(2, GroundAction::Drop);
    let mut j = Journal::new(&world, RULES).unwrap();
    assert_eq!(j.schema, 5);
    j.schema = 4;
    j.record(pick).unwrap();
    j.record(request).unwrap();
    let old = write(dir.path(), j, "old");
    let bytes = std::fs::read(&old).unwrap();
    // A real two-command prefix recorded before world-space releases.
    assert_eq!(
        bytes,
        include_bytes!("../../../tests/fixtures/release-v4.json")
    );
    assert_eq!(bytes.len(), 641);
    assert_eq!(
        format!("{:x}", Sha256::digest(&bytes)),
        "779854d537e1d3826f2a30889bdcef4345c3585ab5b7c9797e5224e4364aaeb4"
    );
    assert_eq!(
        format!("{:x}", Sha256::digest(RULES)),
        "e7b763621256925becac1b24c3dce67c973ebf8e97dbc30bc6404abdd089e026"
    );
    let (mut prefix, mut live) = Journal::restore(&old, RULES, &sim).unwrap();
    assert_eq!((prefix.release_ticks, prefix.ticks), (Some(2), 2));
    assert_eq!(live.snapshot().revision, 2);
    assert_eq!(
        live.snapshot().ground.unwrap().last_request,
        Some((19, 1, false))
    );
    assert!(live.actor().state.item(1).is_some());
    assert!(live.actor().state.ground_item(1).is_none());
    for tick in 20..=21 {
        let accepted = tick == 20;
        prefix.record(request).unwrap();
        assert_eq!(prefix.runs.len(), 2);
        assert_eq!(prefix.runs[1].count, u32::try_from(tick - 18).unwrap());
        live.step(&sim, tick, request, &Scene::default()).unwrap();
        assert_dropped(&live, 20, accepted);
        let path = write(dir.path(), prefix, &format!("continued-{tick}"));
        let (next, resumed) = Journal::restore(&path, RULES, &sim).unwrap();
        assert_eq!((next.release_ticks, next.ticks), (Some(2), tick - 17));
        assert_dropped(&resumed, 20, accepted);
        assert_eq!(live.snapshot(), resumed.snapshot());
        assert_eq!(
            serde_json::to_vec(&live.freeze()).unwrap(),
            serde_json::to_vec(&resumed.freeze()).unwrap()
        );
        prefix = next;
    }
    assert_eq!(std::fs::read(old).unwrap(), bytes);
    let mut standalone = Journal::new(&world, RULES).unwrap();
    standalone.record(pick).unwrap();
    standalone.record(request).unwrap();
    let (_, fresh) = Journal::restore(&write(dir.path(), standalone, "new"), RULES, &sim).unwrap();
    assert_dropped(&fresh, 19, true);
}

#[test]
fn the_grid_limit_survives_all_earlier_journals_but_not_the_first_live_command() {
    let sim = Simulator::new(1).unwrap();
    let mut world = World::demo(7, 0);
    world.obstacles.clear();
    let f = input(1, GroundAction::Pick);
    let drop = input(2, GroundAction::Drop);
    let dir = tempfile::tempdir().unwrap();
    for schema in 1..=4 {
        let mut j = Journal::new(&world, RULES).unwrap();
        j.schema = schema;
        j.record(f).unwrap();
        j.record(drop).unwrap();
        let old = write(dir.path(), j, &format!("old-{schema}"));
        let (mut prefix, mut live) = Journal::restore(&old, RULES, &sim).unwrap();
        assert_eq!(prefix.release_ticks, Some(2));
        assert_eq!(live.snapshot().revision, 2);
        assert!(live.actor().state.item(1).is_some());
        assert_eq!(
            live.snapshot().ground.unwrap().last_request,
            Some((2, 1, false))
        );
        live.step(&sim, 3, drop, &Scene::default()).unwrap();
        assert_dropped(&live, 3, true);
        prefix.record(drop).unwrap();
        let next = write(dir.path(), prefix, &format!("after-{schema}"));
        let (again, replayed) = Journal::restore(&next, RULES, &sim).unwrap();
        assert_eq!(
            (again.release_ticks, again.runs.len(), again.runs[1].count),
            (Some(2), 2, 2)
        );
        assert_eq!(live.snapshot(), replayed.snapshot());
        assert_dropped(&replayed, 3, true);
    }
}

#[test]
fn schema_four_preserves_named_equipment_and_store_only() {
    use native_engine::inventory::{
        Action, Place,
        actor::{Control, Edit},
    };
    let source = include_bytes!("../../../tests/fixtures/rules.json");
    let sim = Simulator::new(1).unwrap();
    let mut world = World::demo(42, 0);
    world.obstacles.clear();
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::new(&world, source).unwrap();
    journal.schema = 4;
    let named = |cmd| Command {
        control: Some((0, cmd)),
        ..Command::default()
    };
    let store = Command {
        store_only: true,
        inventory: Some(Edit {
            revision: 0,
            action: Action::Move(
                1,
                Place {
                    page: 1,
                    cell: [0, 0],
                    turn: 0,
                },
            ),
        }),
        ..Command::default()
    };
    let mut live = Session::new(
        world,
        &native_engine::inventory::actor::Scenario::load(source).unwrap(),
    )
    .unwrap();
    for tick in 1..=34 {
        let cmd = match tick {
            1 | 15 => named(Control::Draw(1)),
            2 => named(Control::CancelDraw(1)),
            33 => named(Control::Holster(1)),
            34 => store,
            _ => Command::default(),
        };
        journal.record(cmd).unwrap();
        live.step(&sim, tick, cmd, &Scene::default()).unwrap();
        if tick == 1 {
            assert_eq!(live.actor().selected(), Some(1));
        }
        if tick == 2 || tick == 33 {
            assert_eq!(live.actor().selected(), None);
        }
        if tick == 32 {
            assert_eq!(live.actor().holster_target(), Some(1));
        }
    }
    let old = write(dir.path(), journal, "equipment-v4");
    let (current, replayed) = Journal::restore(&old, source, &sim).unwrap();
    assert_eq!(
        (current.release_ticks, current.order_ticks),
        (Some(34), None)
    );
    assert_eq!(replayed.snapshot(), live.snapshot());
    assert_eq!(
        serde_json::to_vec(&live.freeze()).unwrap(),
        serde_json::to_vec(&replayed.freeze()).unwrap()
    );
}
