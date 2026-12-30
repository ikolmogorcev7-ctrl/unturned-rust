use native_engine::{
    Simulator, World,
    ground::{GroundAction, GroundRequest},
    inventory::actor::Scenario,
    simulation::{Command, Scene, Session},
};
use native_host::{checkpoint::Journal, save::Writer};
use serde_json::json;

fn rules(x: f32) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":11,
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":7,"shortcuts":[null,null,null,null,null,null,null,null],"items":[],
        "spawns":[{"kind":13,"quality":47,"fill_percent":62,"yaw":0.,"position":[x,1.13,-2.]}]
    })).unwrap()
}

fn run(x: f32) -> (Journal, Session, Command) {
    let rules = rules(x);
    let mut world = World::demo(42, 0);
    world.obstacles.clear();
    let sim = Simulator::new(1).unwrap();
    for _ in 0..17 {
        sim.step(&mut world);
    }
    let session = Session::new(world, &Scenario::load(&rules).unwrap()).unwrap();
    let journal = Journal::new(session.world(), &rules).unwrap();
    let pick = Command {
        third_person: true,
        ground: Some(GroundRequest {
            revision: session.snapshot().revision,
            id: 1,
            action: GroundAction::Pick,
        }),
        ..Default::default()
    };
    (journal, session, pick)
}

// These two files were written by the unmodified schema-2 writer on
// d1a5a6e6 (same writer as 0435b53a). The world starts at 17, not at zero. In the second fixture the
// old command misses and the identical live command acquires the item.
// The RLE journal must carry the transition even inside one command run.
#[test]
fn same_request_across_a_legacy_camera_boundary() {
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for (x, fixture) in [
        (0_f32, include_bytes!("fixtures/eyes-hit.json").as_slice()),
        (0.928, include_bytes!("fixtures/eyes-miss.json").as_slice()),
    ] {
        let rules = rules(x);
        let path = dir.path().join(format!("v2-{x}"));
        std::fs::write(&path, fixture).unwrap();
        let (mut journal, mut game) = Journal::restore(&path, &rules, &sim).unwrap();
        let (_, mut live, command) = run(x);
        assert_eq!(
            game.snapshot().ground.unwrap().last_request,
            Some((18, 1, x == 0.))
        );
        let first = live.step(&sim, 18, command, &Scene::default()).unwrap();
        assert_eq!(first.pickup.is_some(), x != 0.);
        let second = game.step(&sim, 19, command, &Scene::default()).unwrap();
        assert_eq!(second.pickup.is_some(), x != 0.);
        journal.record(command).unwrap();
        let path = dir.path().join(format!("extended-{x}"));
        let mut writer = Writer::default();
        journal.submit(path.clone(), &mut writer).unwrap();
        writer.finish().unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let hdr = &value["journal"];
        assert_eq!(hdr["schema"], 5);
        assert_eq!(hdr["release_ticks"], 1);
        assert_eq!(hdr["order_ticks"], 1);
        assert_eq!(hdr["eyes_ticks"], 1);
        assert_eq!(hdr["runs"].as_array().unwrap().len(), 1);
        assert_eq!(hdr["runs"][0]["count"], 2);
        let (_, loaded) = Journal::restore(&path, &rules, &sim).unwrap();
        assert_eq!(game.snapshot(), loaded.snapshot());
        assert_eq!(
            serde_json::to_vec(&game.freeze()).unwrap(),
            serde_json::to_vec(&loaded.freeze()).unwrap()
        );
        let item = loaded.actor().state.item(1).unwrap();
        assert_eq!((item.kind, item.quality, item.fill_percent), (13, 47, 62));
    }
}
