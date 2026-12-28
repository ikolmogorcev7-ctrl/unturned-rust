//! Exercise exactly the same islands as the offline scene, this time
//! through regional v5 restoration and with an independent second seat.
use super::*;
use crate::session_save::group::{Active, Binding as Group};
use native_engine::{
    Aabb, RegionCoordinate,
    regions::{Collider, Mask, Region},
    simulation::PlayerId,
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const END: [u64; 8] = [0, 1, 50, 65, 180, 600, 3600, 4200];
fn seats() -> [PlayerId; 2] {
    [500, 101].map(|i| PlayerId::new(i).unwrap())
}
fn index(dir: &Path, solids: Vec<Collider>) -> PathBuf {
    let mut entries = vec![];
    if !solids.is_empty() {
        let key = RegionCoordinate { x: 32, y: 31 };
        let raw = serde_json::to_vec(&Region {
            key,
            schema: 1,
            colliders: solids,
        })
        .unwrap();
        std::fs::write(dir.join("32-31.json"), &raw).unwrap();
        entries.push(json!({"key":key,"sha256":Sha256::digest(&raw).to_vec()}));
    }
    let file = dir.join("index.json");
    std::fs::write(
        &file,
        serde_json::to_vec(&json!({"schema":1,"regions":entries})).unwrap(),
    )
    .unwrap();
    file
}
fn snapshot(g: &Active) -> Vec<u8> {
    serde_json::to_vec(&g.game().freeze().unwrap()).unwrap()
}
fn resume(g: &Active, b: &Group, idx: &Path, path: &Path) -> std::io::Result<Active> {
    let mut writer = Writer::default();
    g.submit(b, &mut writer, path.to_owned())?;
    writer.finish()?;
    let reopened = b.open_in(path, Some(idx))?;
    assert_eq!(snapshot(g), snapshot(&reopened));
    Ok(reopened)
}
fn invalid() -> Vec<u8> {
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["spawns"][0]["position"] = json!([7., 4., -2.]);
    serde_json::to_vec(&p).unwrap()
}
fn sample(g: &Active) -> [f32; 3] {
    let ground = g.game().snapshot(0).unwrap().ground.unwrap();
    let item = ground.sample.unwrap();
    assert_eq!(
        (
            ground.count,
            item.id,
            item.kind,
            item.quality,
            item.fill_percent
        ),
        (1, 3, 337, 73, 37)
    );
    item.base
}
#[test]
fn an_unlandable_spawn_in_a_loaded_region_fails_before_the_first_tick() {
    let sim = Simulator::new(1).unwrap();
    let b = Group::new(&invalid()).unwrap();
    assert!(b.start(&seats(), 2).is_err());
    let mut results = vec![];
    for mask in [None, Some(Mask::PLAYER), Some(Mask::ITEM)] {
        let dir = tempfile::tempdir().unwrap();
        let idx = index(
            dir.path(),
            mask.map(|mask| Collider {
                id: 1,
                mask,
                bounds: Aabb {
                    min: [5., -9., -6.],
                    max: [16., -8., 0.],
                },
            })
            .into_iter()
            .collect(),
        );
        if let Ok(mut game) = b.start_in(&seats(), 2, Some(&idx)) {
            let mut trace = vec![];
            for end in END {
                for t in game.game().tick() + 1..=end {
                    game.step(&sim, t, &[Command::default(); 2]).unwrap();
                }
                let slot = dir.path().join(end.to_string());
                let written = resume(&game, &b, &idx, &slot).is_ok();
                let y = sample(&game)[1];
                trace.push((end, y, written));
            }
            eprintln!("{mask:?} {trace:?}");
            results.push((mask, trace));
        }
    }
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].0, Some(Mask::ITEM));
    assert!(results[0].1.iter().all(|t| t.2));
    assert!((-8.0..-7.8).contains(&results[0].1.last().unwrap().1));
}
#[test]
fn a_loaded_island_preserves_both_sliding_and_the_lower_landing() {
    let sim = Simulator::new(1).unwrap();
    let mut problems = vec![];
    for case in [Platform::Slope, Platform::Edge, Platform::Lower] {
        let dir = tempfile::tempdir().unwrap();
        let idx = index(dir.path(), vec![]);
        let b = Group::new(&platform(case)).unwrap();
        let mut game = b.start_in(&seats(), 2, Some(&idx)).unwrap();
        let mut replay: Option<Active> = None;
        let mut trace = vec![];
        for end in END {
            for t in game.game().tick() + 1..=end {
                game.step(&sim, t, &[Command::default(); 2]).unwrap();
                if let Some(copy) = &mut replay {
                    copy.step(&sim, t, &[Command::default(); 2]).unwrap();
                    if (49..=68).contains(&t) {
                        assert_eq!(snapshot(&game), snapshot(copy));
                    }
                }
            }
            if let Some(copy) = &replay {
                assert_eq!(snapshot(&game), snapshot(copy));
            }
            let slot = dir.path().join(end.to_string());
            replay = resume(&game, &b, &idx, &slot).ok();
            let y = sample(&game)[1];
            trace.push((end, y, replay.is_some()));
        }
        let [x, y, _] = sample(&game);
        let landed = if case == Platform::Lower {
            x > 5. && (-8.0..-7.8).contains(&y)
        } else {
            x < 4. && (4.0..4.2).contains(&y)
        };
        if !landed || trace.iter().any(|e| !e.2) {
            problems.push((case, trace))
        } else if case != Platform::Lower {
            reclaim(replay.unwrap(), &sim);
        }
    }
    assert!(problems.is_empty(), "lost or unsavable items {problems:?}");
}
fn reclaim(mut loaded: Active, sim: &Simulator) {
    let tick = loaded.game().tick() + 1;
    let revision = loaded.game().snapshot(1).unwrap().revision;
    let pick = Command {
        ground: Some(GroundRequest {
            id: 3,
            action: GroundAction::Nearby,
            revision,
        }),
        ..Default::default()
    };
    loaded.step(sim, tick, &[Command::default(), pick]).unwrap();
    let ground = loaded.game().snapshot(1).unwrap().ground.unwrap();
    assert_eq!(ground.last_request, Some((tick, 3, true)));
    assert_eq!(ground.count, 0);
}

#[test]
fn the_return_site_requires_room_for_the_player_and_a_clear_pickup_ray() {
    let sim = Simulator::new(1).unwrap();
    let b = Group::new(&platform(Platform::Slope)).unwrap();
    for mask in [Mask::CAMERA, Mask::PLAYER, Mask::AIM, Mask::ITEM] {
        let dir = tempfile::tempdir().unwrap();
        let lower = Collider {
            id: 1,
            mask,
            bounds: Aabb {
                min: [5., -9., -6.],
                max: [16., -8., 0.],
            },
        };
        let blocked = Collider {
            id: 2,
            mask,
            bounds: if mask == Mask::AIM {
                Aabb {
                    min: [3.25, 4.4, -4.],
                    max: [4., 4.5, 0.],
                }
            } else {
                Aabb {
                    min: [3.25, 4., -4.],
                    max: [4., 8., 0.],
                }
            },
        };
        let idx = index(dir.path(), vec![lower, blocked]);
        let mut game = b.start_in(&seats(), 2, Some(&idx)).unwrap();
        let mut tick = None;
        for t in 1..=600 {
            game.step(&sim, t, &[Command::default(); 2]).unwrap();
            if sample(&game)[0] < 4. && tick.is_none() {
                tick = Some(t)
            }
        }
        let copy = resume(&game, &b, &idx, &dir.path().join("slot")).unwrap();
        let [x, y, _] = sample(&copy);
        if mask == Mask::ITEM {
            assert_eq!(tick, None);
            assert!(x > 5. && (-8.0..-7.8).contains(&y));
        } else {
            // Neither the player-only nor the aim-only box below is support.
            assert_eq!(tick, Some(65));
            if mask == Mask::CAMERA {
                assert!(x > 3.7);
            } else {
                assert!(x < 3.25, "{mask:?} {x}");
            }
            reclaim(copy, &sim);
        }
    }
}
