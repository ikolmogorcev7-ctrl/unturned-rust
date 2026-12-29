use super::*;
use native_engine::{
    Simulator,
    ground::{GroundAction, GroundRequest},
    inventory::actor::Control,
    simulation::{BindingAck, Command},
};
use serde_json::{Value, json};
use std::fs;

mod allocation;
mod buttons;
mod loss;
mod observations;

fn ids() -> [PlayerId; 2] {
    [500, 101].map(|i| PlayerId::new(i).unwrap())
}
fn rules() -> Vec<u8> {
    let mut p = super::super::tests::flask_profile();
    p["catalog"][0]["ground"] =
        json!({"half":[0.05,0.05,0.05],"center":[0,0,0],"height":0.18,"pivot":[0,0,0]});
    serde_json::to_vec(&p).unwrap()
}
fn store(binding: &Binding, path: &Path, r: &Roster) {
    let mut w = Writer::default();
    binding.submit(&mut w, path.to_owned(), r).unwrap();
    w.finish().unwrap();
}
fn move_item(game: &Roster, seat: usize, id: u32, action: GroundAction) -> Command {
    Command {
        ground: Some(GroundRequest {
            id,
            action,
            revision: game.snapshot(seat).unwrap().revision,
        }),
        ..Default::default()
    }
}

#[test]
fn shared_slot_continues_one_use_and_a_transfer_across_multiple_restarts() {
    let b = Binding::new(&rules()).unwrap();
    let d = tempfile::tempdir().unwrap();
    let sim = Simulator::new(1).unwrap();
    let other = Simulator::new(4).unwrap();
    let mut r = b.start(&ids(), 2).unwrap();
    let mut loaded = b.start(&ids(), 2).unwrap();
    for tick in 1..=242 {
        let mut c = [Command::default(); 2];
        c[1].slot = (tick == 1).then_some(3);
        c[1].primary = tick == 30;
        if tick == 2 {
            c[0] = move_item(&r, 0, 2, GroundAction::Drop);
        }
        if tick == 209 {
            c[1] = move_item(&r, 1, 2, GroundAction::Nearby);
        }
        if tick == 210 {
            c[1].control = Some((
                r.snapshot(1).unwrap().revision,
                Control::Bind {
                    index: 5,
                    item: Some(2),
                },
            ));
        }
        r.step(&sim, tick, &c).unwrap();
        loaded.step(&other, tick, &c).unwrap();
        if [2, 30, 35, 180, 209, 210, 242].contains(&tick) {
            let path = d.path().join(tick.to_string());
            store(&b, &path, &loaded);
            let image: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let state = &image["session"]["state"];
            assert_eq!(image["session"]["schema"], 5);
            assert_eq!(state["game"]["world"]["tick"], tick);
            assert_eq!(state["first"], 500);
            assert_eq!(state["guests"][0]["id"], 101);
            assert!(state["game"]["kit"]["items"].as_array().unwrap().is_empty());
            let guest = &state["guests"][0]["kit"];
            assert_eq!(guest["items"][0]["id"], 3);
            assert_eq!(guest["items"][0]["water"], if tick >= 35 { 0 } else { 2 });
            assert_eq!(guest["using"].is_object(), tick == 35);
            assert_eq!(
                guest["items"].as_array().unwrap().len(),
                if tick < 209 { 1 } else { 2 }
            );
            assert_eq!(
                state["game"]["kit"]["distant"].as_array().unwrap().len(),
                usize::from(tick < 209)
            );
            if tick >= 209 {
                assert_eq!(guest["items"][1]["id"], 2);
                assert_eq!(guest["items"][1]["water"], 2);
            }
            loaded = b.open(&path).unwrap();
            assert_eq!(loaded.player_ids(), Some(ids().as_slice()));
        }
        for i in 0..2 {
            assert_eq!(r.snapshot(i), loaded.snapshot(i), "tick {tick}, seat {i}");
        }
        if tick >= 210 {
            assert_eq!(
                loaded.snapshot(1).unwrap().binding,
                Some(BindingAck(210, 5, Some(2), None))
            );
        }
        assert_eq!(
            serde_json::to_vec(&r.freeze().unwrap()).unwrap(),
            serde_json::to_vec(&loaded.freeze().unwrap()).unwrap(),
            "tick {tick}"
        );
    }
}

#[test]
fn checked_group_file_rejects_identity_cross_ownership_and_independent_cursors() {
    let d = tempfile::tempdir().unwrap();
    let orig = d.path().join("good");
    let path = d.path().join("edited");
    let b = Binding::new(&rules()).unwrap();
    let r = b.start(&ids(), 2).unwrap();
    store(&b, &orig, &r);
    let initial = fs::read(&orig).unwrap();
    let decoded: Value = serde_json::from_slice(&initial).unwrap();
    fs::write(&path, &initial[..initial.len() / 2]).unwrap();
    assert!(b.open(&path).is_err());
    let mut corrupt = decoded.clone();
    corrupt["sha256"] = json!("0".repeat(64));
    fs::write(&path, serde_json::to_vec(&corrupt).unwrap()).unwrap();
    assert!(b.open(&path).is_err());
    let mut other = rules();
    other.push(b' ');
    assert!(Binding::new(&other).unwrap().open(&orig).is_err());
    let mut same_item = decoded["session"]["state"]["guests"][0]["kit"].clone();
    same_item["items"][0]["id"] = json!(2);
    same_item["quick"]["items"][1] = json!(2);
    for (field, v) in [
        ("/guests/0/id", json!(500)),
        ("/guests", json!([])),
        ("/guests/0/kit", same_item),
        ("/guests/0/kit/next_id", json!(88)),
        ("/guests/0/ack", json!([1, 3, true])),
        ("/guests/0/ack", json!([0, 3, true])),
        ("/game/ack", json!([0, 2, true])),
        ("/game/kit/binding", json!([0, 3, 2, null])),
        ("/guests/0/kit/binding", json!([0, 3, 3, null])),
        ("/guests/0/kit/quick/items/1", json!(2)),
        ("/guests/0/player/position", json!([0, -3, 0])),
        ("/guests/0/life/frame", json!(2)),
        (
            "/guests/0/kit/distant",
            json!([{"id":1,"kind":337,"place":{"page":8,"cell":[0,0]}}]),
        ),
    ] {
        let mut value = decoded["session"].clone();
        *value["state"].pointer_mut(field).unwrap() = v;
        let session: Image = serde_json::from_value(value).unwrap();
        let data = File {
            sha256: save::digest(&session).unwrap(),
            session,
        };
        fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        assert!(b.open(&path).is_err(), "{field}");
    }
    assert_eq!(fs::read(&orig).unwrap(), initial);
    assert_eq!(b.open(&orig).unwrap().tick(), 0);
}

#[test]
fn transient_or_ambiguous_seats_cannot_publish() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("new");
    let b = Binding::new(&rules()).unwrap();
    assert!(b.start(&ids()[..1], 2).is_err());
    assert!(b.start(&[ids()[0]; 2], 2).is_err());
    let ephemeral = b.start(&[], 2).unwrap();
    assert!(
        b.submit(&mut Writer::default(), path.clone(), &ephemeral)
            .is_err()
    );
    assert!(!path.exists());
    let r = b.start(&ids(), 2).unwrap();
    fs::write(&path, b"existing").unwrap();
    let mut w = Writer::default();
    b.submit(&mut w, path.clone(), &r).unwrap();
    assert!(w.finish().is_err());
    assert_eq!(fs::read(path).unwrap(), b"existing");
}

#[test]
fn a_rejected_staged_checkpoint_leaves_its_predecessor_and_allows_restart() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("slot");
    let binding = Binding::new(&rules()).unwrap();
    let mut group = binding.start(&ids(), 2).unwrap();
    store(&binding, &path, &group);
    let initial = fs::read(&path).unwrap();
    let resume_writer = || {
        let mut plan = crate::outputs::Plan::default();
        plan.check(Some(&path), Some(&path), &[]).unwrap();
        Writer::from_plan(plan)
    };
    let mut writer = resume_writer();
    // Fault injected after a complete write, before the final rename.
    // The bad state has a fresh checksum, so the real decoder must reject it.
    let mut bad: Value = serde_json::from_slice(&initial).unwrap();
    bad["session"]["state"]["guests"][0]["id"] = json!(500);
    let session: Image = serde_json::from_value(bad["session"].take()).unwrap();
    let archive = File {
        sha256: save::digest(&session).unwrap(),
        session,
    };
    let reader = binding.clone();
    let dest = path.clone();
    writer
        .job(move |slot| {
            save::save_checked(slot, &dest, archive, |bytes| {
                reader.restore(serde_json::from_reader(bytes)?).map(drop)
            })
        })
        .unwrap();
    assert!(
        writer
            .finish()
            .unwrap_err()
            .to_string()
            .contains("invalid group state")
    );
    assert_eq!(fs::read(&path).unwrap(), initial);
    assert_eq!(binding.open(&path).unwrap().tick(), 0);
    let mut one = writer;
    let mut stale = resume_writer();
    // Independently fail before the second writer has published anything.
    stale
        .job(|_| Err(io::Error::other("disk error before publication")))
        .unwrap();
    assert!(
        stale
            .finish()
            .unwrap_err()
            .to_string()
            .contains("disk error")
    );
    let sim = Simulator::new(1).unwrap();
    group.step(&sim, 1, &[Command::default(); 2]).unwrap();
    binding.submit(&mut one, path.clone(), &group).unwrap();
    one.finish().unwrap();
    let committed = fs::read(&path).unwrap();
    assert_ne!(committed, initial);
    group.step(&sim, 2, &[Command::default(); 2]).unwrap();
    binding.submit(&mut stale, path.clone(), &group).unwrap();
    assert!(
        stale
            .finish()
            .unwrap_err()
            .to_string()
            .contains("slot changed")
    );
    assert_eq!(fs::read(&path).unwrap(), committed);
    let mut current = binding.open(&path).unwrap();
    assert_eq!(current.tick(), 1);
    current.step(&sim, 2, &[Command::default(); 2]).unwrap();
    assert_eq!(
        serde_json::to_vec(&current.freeze().unwrap()).unwrap(),
        serde_json::to_vec(&group.freeze().unwrap()).unwrap()
    );
}

#[test]
fn refusals_for_unknown_instances_survive_but_cannot_become_successful_receipts() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("slot");
    let b = Binding::new(&rules()).unwrap();
    let mut group = b.start(&ids(), 2).unwrap();
    let sim = Simulator::new(1).unwrap();
    group
        .step(
            &sim,
            1,
            &[
                move_item(&group, 0, 999, GroundAction::Nearby),
                move_item(&group, 1, 998, GroundAction::Nearby),
            ],
        )
        .unwrap();
    let bind = |i: usize, id| Command {
        control: Some((
            group.snapshot(i).unwrap().revision,
            Control::Bind {
                index: 3,
                item: Some(id),
            },
        )),
        ..Default::default()
    };
    let c = [bind(0, 999), bind(1, 998)];
    group.step(&sim, 2, &c).unwrap();
    store(&b, &path, &group);
    let restored = b.open(&path).unwrap();
    for i in [0, 1] {
        let snap = restored.snapshot(i).unwrap();
        assert_eq!(snap, group.snapshot(i).unwrap());
        assert_eq!(
            snap.ground.unwrap().last_request,
            Some((1, 999 - i as u32, false))
        );
        assert_eq!(
            snap.binding,
            Some(BindingAck(
                2,
                3,
                Some(999 - i as u32),
                Some(native_engine::inventory::Reject::UnknownItem)
            ))
        );
    }
    let raw: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    for seat in ["/game", "/guests/0"] {
        for (field, change) in [
            ("/ack/2", json!(true)),
            ("/ack/1", json!(0)),
            ("/kit/binding/3", Value::Null),
        ] {
            let mut session = raw["session"].clone();
            *session["state"]
                .pointer_mut(&format!("{seat}{field}"))
                .unwrap() = change;
            let session: Image = serde_json::from_value(session).unwrap();
            let bad = File {
                sha256: save::digest(&session).unwrap(),
                session,
            };
            assert!(b.restore(bad).is_err(), "{seat}{field}");
        }
    }
}

#[test]
fn the_writer_requires_the_exact_rules_that_started_or_restored_every_player() {
    let dir = tempfile::tempdir().unwrap();
    let same = Binding::new(&rules()).unwrap();
    let start = same.start(&ids(), 2).unwrap();
    let a = dir.path().join("a");
    store(&Binding::new(&rules()).unwrap(), &a, &start);
    let initial = fs::read(&a).unwrap();
    let loaded = same.open(&a).unwrap();
    let mut changed: Value = serde_json::from_slice(&rules()).unwrap();
    changed["catalog"][0]["equip_ticks"] = json!(31);
    let mut other_bytes = rules();
    other_bytes.push(b' ');
    let mut accepted = Vec::new();
    for (name, bytes) in [
        ("spaces", other_bytes),
        ("equip", serde_json::to_vec(&changed).unwrap()),
    ] {
        let other = Binding::new(&bytes).unwrap();
        assert!(other.open(&a).is_err());
        let next = Scenario::load(&bytes).unwrap();
        if let Ok(rebound) = start.freeze().unwrap().restore(&next) {
            let path = dir.path().join(format!("{name}-rebound"));
            let mut writer = Writer::default();
            let saved = other
                .submit(&mut writer, path.clone(), &rebound)
                .and_then(|()| writer.finish());
            accepted.push((name, "rebound", saved.is_ok() && other.open(&path).is_ok()));
        }
        for (stage, roster) in [("start", &start), ("resume", &loaded)] {
            let path = dir.path().join(format!("{name}-{stage}"));
            let mut writer = Writer::default();
            let saved = other
                .submit(&mut writer, path.clone(), roster)
                .and_then(|()| writer.finish());
            if saved.is_ok() || path.exists() {
                accepted.push((name, stage, other.open(&path).is_ok()));
            }
        }
    }
    assert_eq!(fs::read(a).unwrap(), initial);
    assert!(
        accepted.is_empty(),
        "foreign submissions and opens {accepted:?}"
    );
}

#[test]
fn rotating_sample_changes_and_successful_receipts_only_name_issued_instances() {
    let temp = tempfile::tempdir().unwrap();
    let b = Binding::new(&rules()).unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut g = b.start(&ids(), 2).unwrap();
    let mut failures = Vec::new();
    for tick in 0..=7 {
        if tick > 0 {
            let mut c = [Command::default(); 2];
            if tick == 2 {
                c[0] = move_item(&g, 0, 2, GroundAction::Drop);
            }
            if tick == 3 {
                c[1] = move_item(&g, 1, 2, GroundAction::Nearby);
            }
            g.step(&sim, tick, &c).unwrap();
        }
        let path = temp.path().join(format!("valid-{tick}"));
        store(&b, &path, &g);
        let before = fs::read(&path).unwrap();
        let base: Value = serde_json::from_slice(&before).unwrap();
        let resumed = b.open(&path).unwrap();
        let ground = resumed.snapshot(0).unwrap().ground;
        assert_eq!(
            ground.as_ref().map_or(0, |g| g.count),
            usize::from(tick == 2)
        );
        assert_eq!(
            ground
                .as_ref()
                .and_then(|g| g.sample.as_ref())
                .map(|s| s.id),
            (tick == 2).then_some(2)
        );
        if (3..=5).contains(&tick) {
            assert_eq!(ground.unwrap().change, Some((2, None)));
        }
        let mut cases = Vec::new();
        if tick == 0 {
            cases.extend([
                ("/game/changed_id", json!(2)),
                ("/game/recent", json!([[2, 2]])),
            ]);
        }
        if tick == 1 {
            for id in [999, 1] {
                cases.extend([
                    ("/game/changed_id", json!(id)),
                    ("/game/recent", json!([[id, 3]])),
                    ("/game/cursor", json!(id)),
                    ("/game/ack", json!([1, id, true])),
                    ("/guests/0/ack", json!([1, id, true])),
                    ("/game/kit/binding", json!([1, 3, id, null])),
                    ("/guests/0/kit/binding", json!([1, 3, id, null])),
                ]);
            }
            cases.extend([("/game/changed_id", json!(0)), ("/game/cursor", json!(2))]);
        }
        if tick == 2 {
            cases.extend([
                ("/game/cursor", json!(0)),
                ("/game/cursor", json!(3)),
                ("/game/cursor", json!(999)),
            ]);
        }
        for (field, v) in cases {
            let mut value = base["session"].clone();
            *value["state"].pointer_mut(field).unwrap() = v.clone();
            let (opened, published) = probe_image(&b, value);
            let opened = opened.is_ok();
            if opened || published {
                failures.push(format!(
                    "t{tick} {field}={v} read={opened} published={published}"
                ));
            }
        }
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    assert!(failures.is_empty(), "unexpected successes {failures:#?}");
}

#[test]
fn the_demo_floor_applies_before_a_ground_request_for_every_player() {
    let dir = tempfile::tempdir().unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    profile["spawns"] =
        json!([{"kind":337,"position":[100.,0.,0.],"yaw":0.,"quality":73,"fill_percent":37}]);
    let b = Binding::new(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let mut game = b.start(&ids(), 2).unwrap();
    game.step(&sim, 1, &[Command::default(); 2]).unwrap();
    let path = dir.path().join("valid");
    store(&b, &path, &game);
    let initial = fs::read(&path).unwrap();
    let raw: Value = serde_json::from_slice(&initial).unwrap();
    let mut faults = Vec::new();
    for seat in [0, 1] {
        let field = if seat == 0 {
            "/game/player/position"
        } else {
            "/guests/0/player/position"
        };
        for (i, pos) in [
            [100., 0., 0.],
            [0., 0., -100.],
            [31., 0., 0.],
            [0., 0., -31.],
            [-31., 0., 31.],
        ]
        .into_iter()
        .enumerate()
        {
            let mut session = raw["session"].clone();
            *session["state"].pointer_mut(field).unwrap() = json!(pos);
            let (opened, published) = probe_image(&b, session);
            if i >= 2 {
                let mut allowed = opened.unwrap();
                assert!(published);
                allowed.step(&sim, 2, &[Command::default(); 2]).unwrap();
                assert_eq!(allowed.snapshot(seat).unwrap().position, pos);
            } else if opened.is_ok() || published {
                let mut detail = String::new();
                if let Ok(mut invalid) = opened {
                    let mut c = [Command::default(); 2];
                    if i == 0 {
                        c[seat] = move_item(&invalid, seat, 3, GroundAction::Nearby);
                    }
                    invalid.step(&sim, 2, &c).unwrap();
                    let s = invalid.snapshot(seat).unwrap();
                    detail = format!(
                        "position {:?}, ack {:?}",
                        s.position,
                        s.ground.and_then(|g| g.last_request)
                    );
                }
                faults.push(format!("seat {seat} {pos:?} wrote={published} {detail}"));
            }
        }
    }
    assert_eq!(initial, fs::read(path).unwrap());
    profile["geometry"] = json!({"spawn":[100.,0.,0.],
        "terrain":{"origin":[96.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![0.;81]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    let map = Binding::new(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let mut players = map.start(&ids(), 2).unwrap();
    players.step(&sim, 1, &[Command::default(); 2]).unwrap();
    let file = dir.path().join("terrain");
    store(&map, &file, &players);
    let loaded = map.open(&file).unwrap();
    for seat in [0, 1] {
        assert_eq!(loaded.snapshot(seat).unwrap().position[0], 100.);
    }
    assert!(
        faults.is_empty(),
        "wrong demo coordinates accepted {faults:#?}"
    );
}

// Use the same typed bytes for the normal reader and the writer's
// last check. This exercises the decoder, not just the checksum guard.
fn probe_image(binding: &Binding, value: Value) -> (io::Result<Roster>, bool) {
    let temp = tempfile::tempdir().unwrap();
    let session: Image = serde_json::from_value(value).unwrap();
    let archive = File {
        sha256: save::digest(&session).unwrap(),
        session,
    };
    let src = temp.path().join("input");
    fs::write(&src, serde_json::to_vec(&archive).unwrap()).unwrap();
    let opened = binding.open(&src);
    let output = temp.path().join("staged");
    let dest = output.clone();
    let reader = binding.clone();
    let mut writer = Writer::default();
    writer
        .job(move |slot| {
            save::save_checked(slot, &dest, archive, |bytes| {
                reader.restore(serde_json::from_reader(bytes)?).map(drop)
            })
        })
        .unwrap();
    let published = writer.finish().is_ok();
    assert_eq!(output.exists(), published);
    (opened, published)
}

#[test]
fn a_guest_on_a_ladder_must_have_a_possible_pose_and_departure_impulse() {
    let mut p: Value = serde_json::from_slice(&rules()).unwrap();
    p["geometry"] = json!({"spawn":[0.,4.,0.],
    "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![4.;81]},
    "box_colliders":[],"triangle_colliders":[],"ladders":[{
        "anchor":[0.,6.,-0.65],"center":[0.,6.,-0.65],"half_extents":[0.6,0.05,2.],
        "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]
    }]});
    let binding = Binding::new(&serde_json::to_vec(&p).unwrap()).unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut live = binding.start(&ids(), 2).unwrap();
    let up = Command {
        axes: [0, 1000],
        ..Default::default()
    };
    for tick in 1..=12 {
        live.step(&sim, tick, &[up; 2]).unwrap();
    }
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("group");
    store(&binding, &path, &live);
    let file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut accepted = Vec::new();
    for seat in ["/game/player", "/guests/0/player"] {
        let at = file["session"]["state"].pointer(seat).unwrap();
        assert_eq!(at["velocity"], json!([0., 2.25, 0.]));
        assert_eq!(at["pending_ladder_boost"], json!([0., -0.5]));
        for (field, v) in super::super::tests::bad_climb() {
            let mut image = file["session"].clone();
            image["state"].pointer_mut(seat).unwrap()[field] = v.clone();
            let (opened, published) = probe_image(&binding, image);
            if opened.is_ok() || published {
                accepted.push(format!("{seat} {field}={v}"));
            }
        }
    }
    for y in [1000, 101, 100, 0, -1000] {
        let mut g = binding.open(&path).unwrap();
        let c = Command {
            axes: [0, y],
            ..Default::default()
        };
        g.step(&sim, 13, &[c; 2]).unwrap();
        let path = temp.path().join(y.to_string());
        store(&binding, &path, &g);
        let mut again = binding.open(&path).unwrap();
        let exit = Command {
            yaw: 18000,
            ..Default::default()
        };
        for game in [&mut g, &mut again] {
            game.step(&sim, 14, &[exit; 2]).unwrap();
        }
        for i in [0, 1] {
            assert!(!g.snapshot(i).unwrap().climbing);
            assert_eq!(g.snapshot(i), again.snapshot(i));
        }
    }
    assert!(accepted.is_empty(), "inconsistent ladder data {accepted:?}");
}
