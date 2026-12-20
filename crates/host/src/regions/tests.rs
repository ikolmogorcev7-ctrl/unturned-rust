use super::*;
use crate::{checkpoint::Journal, save::Writer};
use native_engine::{
    Aabb, Simulator, World,
    inventory::actor::Scenario,
    regions::{Collider, Mask},
    simulation::Command,
};
use std::fs;

fn write_map(dir: &Path) -> PathBuf {
    let mut regions = vec![];
    for x in 29..=36 {
        let key = Key { x, y: 32 };
        let left = (f32::from(x) - 32.) * 128. + 2.;
        let r = Region {
            schema: 1,
            key,
            colliders: vec![Collider {
                id: 31,
                bounds: Aabb {
                    min: [left, 0., 0.],
                    max: [left + 1., 2., 1.],
                },
                mask: Mask::ALL,
            }],
        };
        let bytes = serde_json::to_vec(&r).unwrap();
        fs::write(dir.join(format!("{x}-32.json")), &bytes).unwrap();
        regions.push(Entry {
            key,
            sha256: Sha256::digest(&bytes).into(),
        });
    }
    let path = dir.join("index.json");
    fs::write(
        &path,
        serde_json::to_vec(&Index { schema: 1, regions }).unwrap(),
    )
    .unwrap();
    path
}
#[test]
fn cross_boundary_evict_reuse_and_shutdown_with_unread_speculation() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    let mut loader = Stream::open(&path, Obstacles::default()).unwrap();
    let w = loader.prepare([126., 0., 0.], [3., 0., 0.]).unwrap();
    assert_eq!(w.center().x, 32);
    let id = w.id(3);
    assert_eq!(loader.stats().reads, 5);
    assert_eq!(loader.prepare([128., 0., 0.], [0.; 3]).unwrap().id(2), id);
    assert_eq!(
        (
            loader.stats().reads,
            loader.stats().evictions,
            loader.stats().hits
        ),
        (6, 1, 4)
    );
    loader.prepare([129., 0., 0.], [-3., 0., 0.]).unwrap();
    loader.finish().unwrap();
    loader.finish().unwrap();
}
#[test]
fn malformed_neighbour_never_replaces_live_generation() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    let mut loader = Stream::open(&path, Obstacles::default()).unwrap();
    loader.prepare([0.; 3], [0.; 3]).unwrap();
    let target = root.path().join("35-32.json");
    let bytes = fs::read(&target).unwrap();
    fs::write(&target, b"{}").unwrap();
    assert!(loader.prepare([128., 0., 0.], [0.; 3]).is_err());
    assert_eq!(loader.prepare([0.; 3], [0.; 3]).unwrap().center().x, 32);
    assert_eq!(loader.stats().reads, 5);
    fs::write(&target, bytes).unwrap();
    assert_eq!(
        loader.prepare([128., 0., 0.], [0.; 3]).unwrap().center().x,
        33
    );
    assert_eq!(loader.stats().reads, 6);
}
#[test]
fn regional_replay_binds_index_and_preserves_a_boundary_crossing() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    let rules = include_bytes!("../../tests/fixtures/rules.json");
    let mut game = Session::new(World::demo(9, 8), &Scenario::load(rules).unwrap()).unwrap();
    let mut loader = Stream::open(&path, game.world().obstacles.clone()).unwrap();
    let mut j = Journal::new(game.world(), rules)
        .unwrap()
        .with_stream(&loader)
        .unwrap();
    let pool = Simulator::new(1).unwrap();
    for tick in 1..=64 {
        let cmd = Command {
            axes: [-1000, 0],
            ..Default::default()
        };
        j.record(cmd).unwrap();
        let tile = scene(Some(&mut loader), &game, cmd).unwrap();
        game.step(&pool, tick, cmd, &tile).unwrap();
    }
    assert!(game.snapshot().position[0] < 0.);
    assert!(loader.stats().evictions > 0);
    let save = root.path().join("game.save");
    let mut writer = Writer::default();
    j.submit(save.clone(), &mut writer).unwrap();
    writer.finish().unwrap();
    assert!(Journal::restore(&save, rules, &pool).is_err());
    let (_, restored, _) =
        Journal::restore_with_regions(&save, rules, &Simulator::new(4).unwrap(), Some(&path))
            .unwrap();
    assert_eq!(game.snapshot(), restored.snapshot());
    assert_eq!(game.world(), restored.world());
    let mut bytes = fs::read(&path).unwrap();
    bytes.push(b' ');
    fs::write(&path, bytes).unwrap();
    assert!(Journal::restore_with_regions(&save, rules, &pool, Some(&path)).is_err());
}

#[test]
fn respawn_across_regions_streams_before_the_tick_and_replays() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_map(dir.path());
    let rules =
        include_str!("../../tests/fixtures/rules.json").replace("\"food\": 3", "\"virus\": 100");
    let rules = rules.as_bytes();
    let mut game = Session::new(World::demo(9, 0), &Scenario::load(rules).unwrap()).unwrap();
    let mut loader = Stream::open(&path, game.world().obstacles.clone()).unwrap();
    let mut journal = Journal::new(game.world(), rules)
        .unwrap()
        .with_stream(&loader)
        .unwrap();
    let pool = Simulator::new(1).unwrap();
    for tick in 1..=20000 {
        let dead = game.snapshot().vitals.health == 0;
        let cmd = if dead {
            assert!(game.snapshot().position[0] < 0.);
            Command {
                respawn: true,
                ..Default::default()
            }
        } else {
            Command {
                axes: if tick <= 64 { [-1000, 0] } else { [0, 0] },
                slot: (tick == 1).then_some(2),
                primary: (61..=65).contains(&tick),
                ..Default::default()
            }
        };
        journal.record(cmd).unwrap();
        let tile = scene(Some(&mut loader), &game, cmd).unwrap();
        if dead {
            assert_eq!(tile.regions.unwrap().center().x, 32);
        }
        game.step(&pool, tick, cmd, &tile).unwrap();
        if dead {
            assert_eq!(game.snapshot().vitals.health, 100);
            let cmd = Command::default();
            journal.record(cmd).unwrap();
            game.step(
                &pool,
                tick + 1,
                cmd,
                &scene(Some(&mut loader), &game, cmd).unwrap(),
            )
            .unwrap();
            let save = dir.path().join("respawn.save");
            let mut writer = Writer::default();
            journal.submit(save.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            let (_, restored, _) = Journal::restore_with_regions(
                &save,
                rules,
                &Simulator::new(4).unwrap(),
                Some(&path),
            )
            .unwrap();
            assert_eq!(game.snapshot(), restored.snapshot());
            assert_eq!(game.world(), restored.world());
            return;
        }
    }
    panic!("expected death after infection");
}
