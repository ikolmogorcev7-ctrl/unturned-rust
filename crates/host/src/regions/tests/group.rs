use super::*;
use crate::session_save::group::{Active, Binding};
use native_engine::{
    ground::{GroundAction, GroundRequest},
    simulation::{MAX_PLAYERS, PlayerId},
};
use serde_json::{Value, json};

fn ids(n: usize) -> Vec<PlayerId> {
    (0..n)
        .map(|i| PlayerId::new(500 - i as u64).unwrap())
        .collect()
}
fn profile(x: f32, offset: f32) -> Binding {
    let mut p: Value =
        serde_json::from_slice(include_bytes!("../../../tests/fixtures/rules.json")).unwrap();
    p["geometry"] = json!({"spawn":[127.,0.,1.],
        "terrain":{"origin":[0.,0.],"spacing":64.,"dimensions":[9,3],"heights":vec![0.;27]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    p["catalog"][0]["ground"] =
        json!({"half":[0.05,0.05,0.05],"center":[offset,0.,0.],"height":0.05,"pivot":[0.,0.,0.]});
    p["spawns"] = json!([{"kind":42,"position":[x,0.,1.],"yaw":0.,"quality":73,"fill_percent":37}]);
    p["items"] = json!([]);
    p["shortcuts"][0] = Value::Null;
    Binding::new(&serde_json::to_vec(&p).unwrap()).unwrap()
}
fn write_index(dir: &Path, mask: Mask) -> PathBuf {
    let key = Key { x: 35, y: 32 };
    let cell = Region {
        schema: 1,
        key,
        colliders: vec![Collider {
            id: 1,
            mask,
            bounds: Aabb {
                min: [384.5, 0., 0.5],
                max: [385.5, 1.5, 1.5],
            },
        }],
    };
    let data = serde_json::to_vec(&cell).unwrap();
    let regions = vec![Entry {
        key,
        sha256: Sha256::digest(&data).into(),
    }];
    fs::write(dir.join("35-32.json"), data).unwrap();
    let index = dir.join("index.json");
    fs::write(
        &index,
        serde_json::to_vec(&Index { schema: 1, regions }).unwrap(),
    )
    .unwrap();
    index
}

fn right() -> Command {
    Command {
        axes: [1000, 0],
        ..Default::default()
    }
}
fn state(g: &Active) -> Value {
    serde_json::to_value(g.game().freeze().unwrap()).unwrap()
}
fn resume(g: &Active, b: &Binding, index: &Path, slot: &Path) -> Active {
    let mut w = Writer::default();
    g.submit(b, &mut w, slot.to_owned()).unwrap();
    w.finish().unwrap();
    let saved = b.open_in(slot, Some(index)).unwrap();
    assert_eq!(state(g), state(&saved));
    assert!(b.open(slot).is_err());
    saved
}

#[test]
fn collider_center_gates_the_same_body_after_open_on_either_side_of_a_seam() {
    let sim = Simulator::new(1).unwrap();
    for (x, offset, visible) in [(256.05, -0.25, true), (255.95, 0.25, false)] {
        let dir = tempfile::tempdir().unwrap();
        let index = write_index(dir.path(), Mask::ITEM);
        let b = profile(x, offset);
        let mut game = b.start_in(&ids(2), 2, Some(&index)).unwrap();
        let mut replay = resume(&game, &b, &index, &dir.path().join("start"));
        let initial = state(&game);
        let spawn = &initial["game"]["physics"]["pending"][0]["fall"];
        let initial_y = spawn["center"][1].as_f64().unwrap();
        assert_eq!(spawn["anchor"][0].as_f64().unwrap() < 256., !visible);
        assert_eq!(spawn["center"][0].as_f64().unwrap() < 256., visible);
        for t in 1..=16 {
            for g in [&mut game, &mut replay] {
                g.step(&sim, t, &[Command::default(), right()]).unwrap();
            }
            let image = state(&game);
            assert_eq!(image, state(&replay));
            let physics = &image["game"]["physics"];
            let falling = visible || t >= 15;
            let phase = if falling { "active" } else { "pending" };
            assert_eq!(physics[phase][0]["id"], 1);
            let center = &physics[phase][0]["fall"]["center"];
            assert_eq!(center[0].as_f64().unwrap() < 256., visible);
            assert_eq!(center[1].as_f64().unwrap() < initial_y, falling);
            if t == 1 || t == 14 || t == 15 {
                replay = resume(&game, &b, &index, &dir.path().join(t.to_string()));
            }
        }
        game.finish().unwrap();
        replay.finish().unwrap();
    }
}

#[test]
fn a_new_guard_cell_is_checked_before_any_seat_changes_and_on_reopen() {
    let sim = Simulator::new(1).unwrap();
    let b = profile(385., 0.);
    for mask in [Mask::ITEM, Mask::PLAYER] {
        let dir = tempfile::tempdir().unwrap();
        let index = write_index(dir.path(), mask);
        let mut game = b.start_in(&ids(2), 2, Some(&index)).unwrap();
        let cmd = [Command::default(), right()];
        for t in 1..=13 {
            game.step(&sim, t, &cmd).unwrap();
        }
        let old = dir.path().join("old");
        let mut resumed = resume(&game, &b, &index, &old);
        let bytes = fs::read(&old).unwrap();
        for g in [&mut game, &mut resumed] {
            assert!(g.game().snapshot(1).unwrap().position[0] < 128.);
            g.step(&sim, 14, &cmd).unwrap();
            assert!(g.game().snapshot(1).unwrap().position[0] >= 128.);
        }
        let at_guard = state(&game);
        assert_eq!(state(&resumed), at_guard);
        assert_eq!(at_guard["game"]["physics"]["pending"][0]["id"], 1);
        let slot = dir.path().join("guard");
        if mask == Mask::ITEM {
            for g in [&mut game, &mut resumed] {
                assert!(g.step(&sim, 15, &[right(), right()]).is_err());
                assert_eq!(at_guard, state(g));
            }
            let mut writer = Writer::default();
            game.submit(&b, &mut writer, slot.clone()).unwrap();
            assert!(writer.finish().is_err());
            assert!(!slot.exists());
            assert_eq!(bytes, fs::read(&old).unwrap());
            assert_eq!(b.open_in(&old, Some(&index)).unwrap().game().tick(), 13);
        } else {
            resumed = resume(&game, &b, &index, &slot);
            let mut tick = 14;
            while game.game().snapshot(1).unwrap().position[0] < 256. {
                tick += 1;
                assert!(tick < 1750);
                for g in [&mut game, &mut resumed] {
                    g.step(&sim, tick, &cmd).unwrap();
                }
            }
            assert_eq!(state(&game), state(&resumed));
            assert_eq!(state(&game)["game"]["physics"]["pending"][0]["id"], 1);
            resumed = resume(&game, &b, &index, &dir.path().join("before"));
            for g in [&mut game, &mut resumed] {
                g.step(&sim, tick + 1, &cmd).unwrap();
            }
            assert_eq!(state(&game), state(&resumed));
            assert_eq!(state(&game)["game"]["physics"]["active"][0]["id"], 1);
            resumed = resume(&game, &b, &index, &dir.path().join("after"));
            for n in tick + 2..=tick + 180 {
                for g in [&mut game, &mut resumed] {
                    g.step(&sim, n, &cmd).unwrap();
                }
            }
            assert_eq!(state(&game), state(&resumed));
            assert_eq!(state(&game)["game"]["physics"]["sleeping"][0]["id"], 1);
        }
        game.finish().unwrap();
        resumed.finish().unwrap();
    }
}

fn request(g: &Active, seat: usize, action: GroundAction) -> Command {
    let revision = g.game().snapshot(seat).unwrap().revision;
    Command {
        ground: Some(GroundRequest {
            id: 1,
            action,
            revision,
        }),
        ..Default::default()
    }
}

#[test]
fn a_transfer_across_adjacent_cells_preserves_one_global_instance() {
    let dir = tempfile::tempdir().unwrap();
    let index = write_index(dir.path(), Mask::PLAYER);
    let b = profile(130., 0.);
    let original = fs::read(&index).unwrap();
    let data = dir.path().join("35-32.json");
    let cell = fs::read(&data).unwrap();
    let mut baseline = None;
    for workers in [1, 2, 4, 8] {
        let sim = Simulator::new(workers).unwrap();
        let mut game = b
            .start_in(&ids(MAX_PLAYERS), MAX_PLAYERS, Some(&index))
            .unwrap();
        let mut replay = resume(
            &game,
            &b,
            &index,
            &dir.path().join(format!("{workers}-start")),
        );
        let last = MAX_PLAYERS - 1;
        for t in 1..=245 {
            let mut cmds = [Command::default(); MAX_PLAYERS];
            if t <= 32 {
                cmds[last] = right();
            }
            if (121..=152).contains(&t) {
                cmds[last] = Command {
                    axes: [-1000, 0],
                    ..Default::default()
                };
            }
            let action = match t {
                100 => Some((last, GroundAction::Nearby)),
                165 => Some((last, GroundAction::Drop)),
                241 => Some((0, GroundAction::Nearby)),
                _ => None,
            };
            if let Some((seat, act)) = action {
                cmds[seat] = request(&game, seat, act);
            }
            for g in [&mut game, &mut replay] {
                g.step(&sim, t, &cmds).unwrap();
            }
            if let Some((seat, _)) = action {
                let ground = game.game().snapshot(seat).unwrap().ground.unwrap();
                assert_eq!(ground.last_request, Some((t, 1, true)));
            }
            if matches!(t, 14 | 15 | 99 | 100 | 140 | 152 | 165 | 166 | 241 | 245) {
                let image = state(&game);
                assert_eq!(image, state(&replay), "tick {t}");
                let guest = (100..165).contains(&t);
                let stored = if guest {
                    &image["guests"][last - 1]["kit"]["items"]
                } else if t >= 241 {
                    &image["game"]["kit"]["items"]
                } else {
                    &image["game"]["kit"]["distant"]
                };
                assert_eq!(stored.as_array().unwrap().len(), 1, "tick {t}");
                assert_eq!(stored[0]["id"], 1);
                assert_eq!(stored[0]["quality"], 73);
                assert_eq!(stored[0]["fill_percent"], 37);
                assert_eq!(image["game"]["kit"]["next_id"], 2);
                replay = resume(
                    &game,
                    &b,
                    &index,
                    &dir.path().join(format!("{workers}-{t}")),
                );
            }
        }
        let result = state(&replay);
        assert_eq!(&result, baseline.get_or_insert_with(|| result.clone()));
        game.finish().unwrap();
        replay.finish().unwrap();
    }
    assert_eq!(fs::read(&index).unwrap(), original);
    assert_eq!(fs::read(&data).unwrap(), cell);
}

#[test]
fn the_background_publisher_rechecks_current_region_bytes_before_replacing_a_slot() {
    let dir = tempfile::tempdir().unwrap();
    let index = write_index(dir.path(), Mask::PLAYER);
    let cell = dir.path().join("35-32.json");
    let b = profile(385., 0.);
    let sim = Simulator::new(1).unwrap();
    let mut game = b.start_in(&ids(2), 2, Some(&index)).unwrap();
    let slot = dir.path().join("last");
    let cmds = [Command::default(), right()];
    for t in 1..=15 {
        game.step(&sim, t, &cmds).unwrap();
    }
    let mut w = Writer::default();
    game.submit(&b, &mut w, slot.clone()).unwrap();
    w.finish().unwrap();
    let safe = fs::read(&slot).unwrap();
    assert!(
        b.submit(&mut w, dir.path().join("stripped"), game.game())
            .is_err()
    );
    game.step(&sim, 16, &cmds).unwrap();
    for input in [&index, &cell] {
        let bytes = fs::read(input).unwrap();
        let mut wrong = bytes.clone();
        wrong.push(b' ');
        fs::write(input, wrong).unwrap();
        assert!(b.open_in(&slot, Some(&index)).is_err());
        game.submit(&b, &mut w, slot.clone()).unwrap();
        assert!(w.finish().is_err());
        assert_eq!(fs::read(&slot).unwrap(), safe);
        fs::write(input, bytes).unwrap();
    }
    game.submit(&b, &mut w, slot.clone()).unwrap();
    w.finish().unwrap();
    assert_eq!(b.open_in(&slot, Some(&index)).unwrap().game().tick(), 16);
    game.finish().unwrap();
}

#[test]
fn revisiting_an_evicted_cell_keeps_the_drop_at_its_new_location() {
    let dir = tempfile::tempdir().unwrap();
    // Cell 35 lies outside both guards at the home position. Its single
    // CAMERA-only volume must not alter player, ray or ITEM resolution.
    let index = write_index(dir.path(), Mask::CAMERA);
    let cell = dir.path().join("35-32.json");
    let bytes = fs::read(&cell).unwrap();
    let b = profile(385., 0.);
    let sim = Simulator::new(1).unwrap();
    let position = |g: &Active| g.game().snapshot(1).unwrap().position[0];
    let pose = |g: &Active| {
        let ground = g.game().snapshot(1).unwrap().ground.unwrap();
        assert_eq!(ground.count, 1);
        let sample = ground.sample.unwrap();
        assert_eq!(
            (sample.id, sample.kind, sample.quality, sample.fill_percent),
            (1, 42, 73, 37)
        );
        sample.base
    };
    let step = |g: &mut Active, cmd: Command| {
        assert!(g.game().tick() < 13000);
        g.step(&sim, g.game().tick() + 1, &[Command::default(), cmd])
            .unwrap();
    };
    let interact = |g: &mut Active, act, ok| {
        let command = request(g, 1, act);
        step(g, command);
        let ground = g.game().snapshot(1).unwrap().ground.unwrap();
        assert_eq!(ground.last_request, Some((g.game().tick(), 1, ok)));
    };
    let mut game = b.start_in(&ids(2), 2, Some(&index)).unwrap();
    while position(&game) < 385. {
        step(&mut game, right());
    }
    assert!((pose(&game)[0] - 385.).abs() < 0.5);
    interact(&mut game, GroundAction::Nearby, true);
    while position(&game) < 392. {
        step(&mut game, right());
    }
    interact(&mut game, GroundAction::Drop, true);
    let left = Command {
        axes: [-1000, 0],
        ..Default::default()
    };
    while position(&game) >= 127.1 {
        step(&mut game, left);
    }
    assert_eq!(game.game().snapshot(0).unwrap().position[0], 127.);
    let moved = pose(&game);
    assert!((391.5..393.).contains(&moved[0]));
    let image = state(&game);
    assert_eq!(image["game"]["physics"]["sleeping"][0]["id"], 1);
    // Saving and resuming need no file from cell 35. Both the continuous
    // and reopened run must actually read it again when the guard returns.
    fs::write(&cell, b"unavailable").unwrap();
    let mut replay = resume(&game, &b, &index, &dir.path().join("away"));
    for g in [&mut game, &mut replay] {
        while position(g) < 128. {
            step(g, right());
        }
        let before = state(g);
        assert!(
            g.step(&sim, g.game().tick() + 1, &[right(), right()])
                .is_err()
        );
        assert_eq!(state(g), before);
    }
    fs::write(&cell, &bytes).unwrap();
    while position(&game) < 385. {
        for g in [&mut game, &mut replay] {
            step(g, right());
        }
    }
    assert_eq!(state(&game), state(&replay));
    for g in [&mut game, &mut replay] {
        assert_eq!(pose(g), moved);
        interact(g, GroundAction::Nearby, false);
        assert_eq!(pose(g), moved);
        while position(g) < 392. {
            step(g, right());
        }
        interact(g, GroundAction::Nearby, true);
        assert_eq!(g.game().snapshot(0).unwrap().ground.unwrap().count, 0);
    }
    assert_eq!(state(&game), state(&replay));
    let end = resume(&replay, &b, &index, &dir.path().join("returned"));
    let image = state(&end);
    assert_eq!(image["game"]["kit"]["next_id"], 2);
    let items = image["guests"][0]["kit"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], 1);
    assert_eq!(items[0]["quality"], 73);
    assert_eq!(items[0]["fill_percent"], 37);
    for phase in ["sleeping", "active", "pending"] {
        assert_eq!(image["game"]["physics"][phase], json!([]));
    }
    assert_eq!(fs::read(&cell).unwrap(), bytes);
}
