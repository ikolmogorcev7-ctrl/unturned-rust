use super::*;
use crate::{checkpoint::Journal, save::Writer};
use native_engine::{
    Aabb, Simulator, World,
    inventory::actor::Scenario,
    regions::{Collider, Mask},
    simulation::Command,
};
use std::fs;

mod group;
mod turn;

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

#[test]
fn initial_nearby_waits_for_item_support_before_first_snapshot_and_survives_reload() {
    use crate::session_save;
    use native_engine::ground::{GroundAction, GroundRequest};
    use serde_json::json;
    let sim = Simulator::new(1).unwrap();
    let mut profile: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../tests/fixtures/rules.json")).unwrap();
    profile["items"][0]["place"]["page"] = json!(8);
    profile["shortcuts"][0] = json!(null);
    profile["geometry"] = json!({"spawn":[100.,4.,100.],
        "terrain":{"origin":[90.,90.],"spacing":1.,"dimensions":[21,21],"heights":vec![4.;441]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    profile["catalog"][0]["ground"] =
        json!({"half":[0.02,0.02,0.02],"center":[0,0,0],"height":0.02,"pivot":[0,0,0]});
    let rules = serde_json::to_vec(&profile).unwrap();
    for mask in [Mask::ITEM, Mask::BODY, Mask::AIM, Mask::PLAYER] {
        let root = tempfile::tempdir().unwrap();
        let key = Key { x: 32, y: 32 };
        let area = Region {
            schema: 1,
            key,
            colliders: vec![Collider {
                id: 1,
                mask,
                bounds: Aabb {
                    min: [98., 4.83, 98.],
                    max: [102., 4.87, 102.],
                },
            }],
        };
        let bytes = serde_json::to_vec(&area).unwrap();
        let entry = Entry {
            key,
            sha256: Sha256::digest(&bytes).into(),
        };
        fs::write(root.path().join("32-32.json"), bytes).unwrap();
        let index = root.path().join("index.json");
        fs::write(
            &index,
            serde_json::to_vec(&Index {
                schema: 1,
                regions: vec![entry],
            })
            .unwrap(),
        )
        .unwrap();
        let result = session_save::open(None, false, &rules, &sim, Some(&index));
        if mask == Mask::PLAYER {
            assert!(result.is_err());
            continue;
        }
        let (mut original, mut stream) = result.unwrap();
        let y = |game: &Session| game.snapshot().ground.unwrap().sample.unwrap().base[1];
        let first = y(&original);
        assert_eq!(first > 5.5, mask == Mask::ITEM, "{first}");
        for tick in 1..=8 {
            let frame = scene(stream.as_mut(), &original, Command::default()).unwrap();
            original
                .step(&sim, tick, Command::default(), &frame)
                .unwrap();
        }
        assert!(y(&original) < first);
        let path = root.path().join("in-flight.json");
        let mut writer = Writer::default();
        session_save::submit(
            &mut writer,
            path.clone(),
            &original,
            Sha256::digest(&rules).into(),
            stream.as_ref(),
        )
        .unwrap();
        writer.finish().unwrap();
        let (mut resumed, mut second) =
            session_save::open(Some(&path), true, &rules, &sim, Some(&index)).unwrap();
        assert_eq!(original.snapshot(), resumed.snapshot());
        for tick in 9..=90 {
            for (game, loader) in [(&mut original, &mut stream), (&mut resumed, &mut second)] {
                let frame = scene(loader.as_mut(), game, Command::default()).unwrap();
                game.step(&sim, tick, Command::default(), &frame).unwrap();
            }
            assert_eq!(original.snapshot(), resumed.snapshot());
        }
        assert_eq!(y(&resumed) > 4.8, mask == Mask::ITEM);
        let pick = Command {
            ground: Some(GroundRequest {
                id: 1,
                revision: resumed.snapshot().revision,
                action: GroundAction::Nearby,
            }),
            ..Default::default()
        };
        let frame = scene(second.as_mut(), &resumed, pick).unwrap();
        let taken = resumed
            .step(&sim, 91, pick, &frame)
            .unwrap()
            .inventory
            .unwrap();
        // An AIM-only slab admits the player but occludes the drop below it.
        assert_eq!(taken.is_ok(), mask != Mask::AIM);
    }
}

#[test]
fn one_generation_deduplicates_intersections_and_keeps_stable_region_order() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    let mut stream = Stream::open(&path, Obstacles::default()).unwrap();
    let a = ([-1., 0., 0.], [0.; 3]); // 31, guard 29..=33
    let b = ([128., 0., 0.], [0.; 3]); // 33, guard 31..=35
    let c = ([512., 0., 0.], [0.; 3]); // 36, guard 34..=38
    let first = stream.prepare_players(&[b, a, b]).unwrap();
    assert_eq!(
        first.centers().keys(),
        [Key { x: 31, y: 32 }, Key { x: 33, y: 32 }]
    );
    for i in 0..7 {
        assert_eq!(
            first.id(i),
            Some(native_engine::regions::ColliderId::Regional(
                Key {
                    x: i as u8 + 29,
                    y: 32
                },
                31
            ))
        );
    }
    assert!(first.id(7).is_none());
    assert!(first.active(a.0) && first.active(b.0) && !first.active([0.; 3]));
    assert_eq!((stream.stats().reads, stream.stats().resident), (7, 7));
    stream.prepare_players(&[a, b]).unwrap();
    assert_eq!((stream.stats().reads, stream.stats().hits), (7, 0));
    let next = stream.prepare_players(&[a, c]).unwrap();
    assert!(next.active(a.0) && next.active(c.0) && !next.active(b.0));
    assert_eq!(
        (
            stream.stats().reads,
            stream.stats().hits,
            stream.stats().resident
        ),
        (8, 7, 8)
    );
    stream.prepare_players(&[b, b]).unwrap();
    assert_eq!(
        (
            stream.stats().reads,
            stream.stats().evictions,
            stream.stats().resident
        ),
        (8, 3, 5)
    );
    assert!(stream.prepare_players(&[]).is_err());
    assert!(stream.prepare_players(&[b; 9]).is_err());
    assert!(
        stream
            .prepare_players(&[b, ([f32::NAN; 3], [0.; 3])])
            .is_err()
    );
    assert!(stream.prepare_players(&[b]).unwrap().active(b.0));
    stream.finish().unwrap();
}

#[test]
fn a_bad_second_region_cannot_partially_replace_the_loaded_union() {
    let d = tempfile::tempdir().unwrap();
    let path = write_map(d.path());
    let mut stream = Stream::open(&path, Obstacles::default()).unwrap();
    let first = ([-2., 0., 0.], [0.; 3]);
    let second = ([127., 0., 0.], [0.; 3]);
    let edge = ([128., 0., 0.], [0.; 3]);
    let invalid = d.path().join("35-32.json");
    let bytes = fs::read(&invalid).unwrap();
    fs::write(&invalid, b"corrupt").unwrap();
    let loaded = stream
        .prepare_players(&[first, (second.0, [2., 0., 0.])])
        .unwrap()
        .centers();
    assert!(stream.prepare_players(&[first, edge]).is_err());
    assert_eq!(
        stream.prepare_players(&[second, first]).unwrap().centers(),
        loaded
    );
    fs::write(&invalid, &bytes).unwrap();
    assert!(
        stream
            .prepare_players(&[first, edge])
            .unwrap()
            .active(edge.0)
    );
    stream.finish().unwrap();
}

#[test]
fn eight_disjoint_players_use_eight_bounded_guards_then_release_seven() {
    let root = tempfile::tempdir().unwrap();
    let mut regions = vec![];
    let mut players = vec![];
    let seats = native_engine::simulation::MAX_PLAYERS;
    let per_player = (2 * GUARD as usize + 1).pow(2);
    for seat in 0..seats {
        let center = 4 + seat as u8 * 7;
        let p = native_engine::region_origin([center.into(), 32]).unwrap();
        players.push(([p[0] + 1., 0., p[2] + 1.], [0.; 3]));
        for x in center - GUARD..=center + GUARD {
            for y in 32 - GUARD..=32 + GUARD {
                let key = Key { x, y };
                let r = Region {
                    schema: 1,
                    key,
                    colliders: vec![],
                };
                let bytes = serde_json::to_vec(&r).unwrap();
                fs::write(root.path().join(format!("{x}-{y}.json")), &bytes).unwrap();
                regions.push(Entry {
                    key,
                    sha256: Sha256::digest(&bytes).into(),
                });
            }
        }
    }
    let path = root.path().join("index.json");
    fs::write(
        &path,
        serde_json::to_vec(&Index { schema: 1, regions }).unwrap(),
    )
    .unwrap();
    let mut stream = Stream::open(&path, Obstacles::default()).unwrap();
    let w = stream.prepare_players(&players).unwrap();
    assert!(players.iter().all(|(p, _)| w.active(*p)));
    assert_eq!(stream.stats().resident, seats * per_player);
    players.reverse();
    stream.prepare_players(&players).unwrap();
    assert_eq!(stream.stats().reads as usize, seats * per_player);
    assert_eq!(stream.stats().hits, 0);
    stream
        .prepare_players(&[players[0]; native_engine::simulation::MAX_PLAYERS])
        .unwrap();
    assert_eq!(stream.stats().resident, per_player);
    assert_eq!(stream.stats().evictions as usize, (seats - 1) * per_player);
    assert_eq!(stream.stats().hits as usize, per_player);
    stream.finish().unwrap();
}

#[test]
fn a_v3_migration_must_read_the_next_window_but_not_unloaded_cells() {
    use crate::session_save::{migrate_catalog, open, submit};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let index = write_map(dir);
    let [a, b, from, to, legacy] =
        ["rules", "extra", "v3", "extended", "commands"].map(|n| dir.join(n));
    let old = include_bytes!("../../tests/fixtures/rules.json");
    let mut profile: serde_json::Value = serde_json::from_slice(old).unwrap();
    let mut extra = profile["catalog"][0].clone();
    extra["definition"]["id"] = serde_json::json!(43);
    profile["catalog"].as_array_mut().unwrap().push(extra);
    let new = serde_json::to_vec(&profile).unwrap();
    fs::write(&a, old).unwrap();
    fs::write(&b, &new).unwrap();
    let sim = Simulator::new(1).unwrap();
    let (game, mut stream) = open(None, false, old, &sim, Some(&index)).unwrap();
    let mut writer = Writer::default();
    submit(
        &mut writer,
        from.clone(),
        &game,
        Sha256::digest(old).into(),
        stream.as_ref(),
    )
    .unwrap();
    writer.finish().unwrap();
    let source = fs::read(&from).unwrap();
    let mut log = Journal::new(game.world(), old)
        .unwrap()
        .with_stream(stream.as_ref().unwrap())
        .unwrap();
    log.record(Command::default()).unwrap();
    log.submit(legacy.clone(), &mut writer).unwrap();
    writer.finish().unwrap();
    stream.as_mut().unwrap().finish().unwrap();
    assert!(open(Some(&legacy), true, old, &sim, Some(&index)).is_ok());
    assert!(migrate_catalog(&legacy, &to, &a, &b, Some(&index)).is_err());
    assert!(!to.exists());
    let near = dir.join("32-32.json");
    let original = fs::read(&near).unwrap();
    fs::write(&near, b"unavailable").unwrap();
    // Opening the old schema is lazy. A newly published target must
    // also pass preparation for the first neutral tick.
    assert!(open(Some(&from), true, old, &sim, Some(&index)).is_ok());
    assert!(migrate_catalog(&from, &to, &a, &b, Some(&index)).is_err());
    assert!(!to.exists());
    fs::write(&near, original).unwrap();
    fs::write(dir.join("36-32.json"), b"not required here").unwrap();
    assert_eq!(
        migrate_catalog(&from, &to, &a, &b, Some(&index))
            .unwrap()
            .tick,
        0
    );
    let (mut resumed, mut stream) = open(Some(&to), true, &new, &sim, Some(&index)).unwrap();
    let tile = scene(stream.as_mut(), &resumed, Command::default()).unwrap();
    resumed.step(&sim, 1, Command::default(), &tile).unwrap();
    assert_eq!(resumed.world().tick, 1);
    assert_eq!(source, fs::read(&from).unwrap());
}
