use super::*;
use crate::session_save::tests::flask_profile;
use native_engine::{
    ground::{GroundAction, GroundRequest},
    simulation::{Command, PlayerId, Scene},
};
use serde_json::{Value, json};
use std::fs;

fn profile(physical: bool) -> Value {
    let mut p = flask_profile();
    if physical {
        p["catalog"][0]["ground"] =
            json!({"half":[0.05,0.05,0.05],"center":[0,0,0],"height":0.18,"pivot":[0,0,0]});
    }
    assert!(p.get("spawns").is_none());
    p
}

fn extend(profile: &Value) -> Value {
    let mut b = profile.clone();
    let mut item = b["catalog"][0].clone();
    item["definition"]["id"] = json!(338);
    item["definition"]["flask"]["clean_water"] = json!(22);
    b["catalog"].as_array_mut().unwrap().push(item);
    b
}

fn write(p: &Path, v: &Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(v).unwrap();
    fs::write(p, &bytes).unwrap();
    bytes
}
fn commit(p: &Path, game: &Session, a: &[u8]) {
    let mut w = Writer::default();
    submit(&mut w, p.into(), game, Sha256::digest(a).into(), None).unwrap();
    w.finish().unwrap();
}
fn move_item(id: u32, revision: u64, action: GroundAction) -> Command {
    Command {
        ground: Some(GroundRequest {
            id,
            revision,
            action,
        }),
        ..Default::default()
    }
}

fn unchanged(source: &Path, bytes: &[u8], dest: &Path, b: &[u8]) {
    assert_eq!(fs::read(source).unwrap(), bytes);
    let s: Value = serde_json::from_slice(bytes).unwrap();
    let d: Value = serde_json::from_slice(&fs::read(dest).unwrap()).unwrap();
    assert_eq!(s["session"]["state"], d["session"]["state"]);
    assert_eq!(s["session"]["regions"], d["session"]["regions"]);
    assert_ne!(s["sha256"], d["sha256"]);
    assert_eq!(
        d["session"]["rules"],
        json!(<[u8; 32]>::from(Sha256::digest(b)))
    );
}

#[test]
fn v3_keeps_unfinished_use_and_every_subsequent_tick_without_extra_input() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, src, dst] = ["a", "b", "old", "new"].map(|n| dir.path().join(n));
    let p = profile(true);
    let old = write(&a, &p);
    let new = write(&b, &extend(&p));
    let sim = Simulator::new(1).unwrap();
    let mut original = open(None, false, &old, &sim, None).unwrap().0;
    for t in 1..=35 {
        original
            .step(
                &sim,
                t,
                Command {
                    slot: (t == 1).then_some(3),
                    primary: t == 30,
                    ..Default::default()
                },
                &Scene::default(),
            )
            .unwrap();
    }
    assert!(original.snapshot().using.is_some());
    commit(&src, &original, &old);
    let bytes = fs::read(&src).unwrap();
    assert!(open(Some(&src), true, &new, &sim, None).is_err());
    let report = migrate_catalog(&src, &dst, &a, &b, None).unwrap();
    assert_eq!((report.schema, report.tick, report.added), (3, 35, 1));
    unchanged(&src, &bytes, &dst, &new);
    assert!(open(Some(&dst), true, &old, &sim, None).is_err());
    let mut resumed = open(Some(&dst), true, &new, &sim, None).unwrap().0;
    let mut ends = 0;
    for t in 36..=211 {
        let busy = resumed.snapshot().using.is_some();
        for game in [&mut original, &mut resumed] {
            game.step(&sim, t, Command::default(), &Scene::default())
                .unwrap();
        }
        assert_eq!(original.snapshot(), resumed.snapshot());
        assert_eq!(
            save::digest(&original.freeze()).unwrap(),
            save::digest(&resumed.freeze()).unwrap()
        );
        ends += usize::from(busy && resumed.snapshot().using.is_none());
    }
    assert_eq!(ends, 1);
}

#[test]
fn v3_keeps_drop_mode_without_authored_spawns_and_explains_mixed_ground() {
    let sim = Simulator::new(1).unwrap();
    for (physical, nearby) in [(true, false), (true, true), (false, false)] {
        let dir = tempfile::tempdir().unwrap();
        let [a, b, src, dst] = ["a", "b", "old", "new"].map(|n| dir.path().join(n));
        let mut p = profile(physical);
        if nearby {
            p["items"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":8,"kind":337,"water":1,"place":{"page":8,"cell":[0,0]}}));
        }
        let old = write(&a, &p);
        let mut original = open(None, false, &old, &sim, None).unwrap().0;
        commit(&src, &original, &old);
        let bytes = fs::read(&src).unwrap();
        if physical {
            let mut mixed = extend(&p);
            mixed["catalog"][1]
                .as_object_mut()
                .unwrap()
                .remove("ground");
            // Ordinary legacy input remains readable. Mixing it into a
            // previously physical slot must not disable its future drops.
            let bad = write(&b, &mixed);
            assert!(Scenario::load_detailed(&bad).is_ok());
            let err = migrate_catalog(&src, &dst, &a, &b, None)
                .unwrap_err()
                .to_string();
            assert!(err.contains("catalog[1].ground id=338"), "{err}");
            assert_eq!(fs::read(&src).unwrap(), bytes);
            assert!(!dst.exists());
        }
        let new = write(&b, &extend(&p));
        assert_eq!(migrate_catalog(&src, &dst, &a, &b, None).unwrap().tick, 0);
        unchanged(&src, &bytes, &dst, &new);
        let mut loaded = open(Some(&dst), true, &new, &sim, None).unwrap().0;
        assert!(original.actor().state.definition(338).is_none());
        assert_eq!(loaded.actor().state.definition(338).unwrap().id, 338);
        assert_eq!(loaded.actor().state.ground_item(8).is_some(), nearby);
        for t in 1..=120 {
            let cmd = if t == 2 {
                move_item(2, original.snapshot().revision, GroundAction::Drop)
            } else {
                Command::default()
            };
            for g in [&mut original, &mut loaded] {
                g.step(&sim, t, cmd, &Scene::default()).unwrap();
                if t >= 2 {
                    assert_eq!(g.actor().state.ground_item(2).is_some(), physical);
                }
            }
            assert_eq!(original.snapshot(), loaded.snapshot());
            let a = original.actor().state.ground_item(2);
            let b = loaded.actor().state.ground_item(2);
            assert_eq!(a, b);
            if t >= 2 && physical {
                assert_eq!(b.unwrap().kind, 337);
            }
            // Comparing the entire Inventory would also compare the two
            // deliberately different catalogs. Snapshots contain instance
            // state, the shared cursor and all physics, without definitions.
            assert_eq!(
                save::digest(&original.freeze()).unwrap(),
                save::digest(&loaded.freeze()).unwrap()
            );
        }
    }
}

#[test]
fn v5_preserves_each_owner_one_world_and_the_pinned_index() {
    let sim = Simulator::new(1).unwrap();
    let ids = [500, 101].map(|i| PlayerId::new(i).unwrap());
    for regional in [false, true] {
        let d = tempfile::tempdir().unwrap();
        let [a, b, src, dst, manifest] =
            ["a", "b", "old", "new", "index.json"].map(|n| d.path().join(n));
        let index = regional.then_some(manifest.as_path());
        let index_bytes = write(&manifest, &json!({"schema":1,"regions":[]}));
        let p = profile(true);
        let old = write(&a, &p);
        let new = write(&b, &extend(&p));
        let first = group::Binding::new(&old).unwrap();
        let second = group::Binding::new(&new).unwrap();
        let mut game = first.start_in(&ids, 2, index).unwrap();
        for t in 1..=35 {
            let mut c = [Command::default(); 2];
            if t == 2 {
                c[0] = move_item(
                    2,
                    game.game().snapshot(0).unwrap().revision,
                    GroundAction::Drop,
                );
            }
            c[1].slot = (t == 1).then_some(3);
            c[1].primary = t == 30;
            game.step(&sim, t, &c).unwrap();
        }
        let mut w = Writer::default();
        game.submit(&first, &mut w, src.clone()).unwrap();
        w.finish().unwrap();
        let bytes = fs::read(&src).unwrap();
        let old_state: Value = serde_json::from_slice(&bytes).unwrap();
        let state = &old_state["session"]["state"];
        assert_eq!(state["first"], 500);
        assert_eq!(state["guests"][0]["id"], 101);
        assert_eq!(state["game"]["kit"]["distant"][0]["id"], 2);
        assert!(state["guests"][0]["kit"]["using"].is_object());
        assert!(second.open_in(&src, index).is_err());
        assert!(
            migrate_catalog(
                &src,
                &dst,
                &a,
                &b,
                (!regional).then_some(manifest.as_path())
            )
            .is_err()
        );
        assert!(!dst.exists());
        if regional {
            let mut changed = index_bytes.clone();
            changed.push(b' ');
            fs::write(&manifest, &changed).unwrap();
            assert!(migrate_catalog(&src, &dst, &a, &b, index).is_err());
            assert!(!dst.exists());
            fs::write(&manifest, &index_bytes).unwrap();
        }
        let result = migrate_catalog(&src, &dst, &a, &b, index).unwrap();
        assert_eq!((result.schema, result.tick, result.added), (5, 35, 1));
        unchanged(&src, &bytes, &dst, &new);
        assert!(first.open_in(&dst, index).is_err());
        let mut loaded = second.open_in(&dst, index).unwrap();
        for t in 36..=211 {
            let mut cmds = [Command::default(); 2];
            if t == 209 {
                cmds[1] = move_item(
                    2,
                    game.game().snapshot(1).unwrap().revision,
                    GroundAction::Nearby,
                );
            }
            game.step(&sim, t, &cmds).unwrap();
            loaded.step(&sim, t, &cmds).unwrap();
            for seat in 0..2 {
                assert_eq!(game.game().snapshot(seat), loaded.game().snapshot(seat));
            }
            assert_eq!(
                save::digest(&game.game().freeze().unwrap()).unwrap(),
                save::digest(&loaded.game().freeze().unwrap()).unwrap()
            );
        }
        let final_state = serde_json::to_value(loaded.game().freeze().unwrap()).unwrap();
        let guest = &final_state["guests"][0]["kit"];
        assert_eq!(guest["items"].as_array().unwrap().len(), 2);
        assert_eq!(guest["items"][0]["id"], 3);
        assert_eq!(guest["items"][0]["water"], 0);
        assert_eq!(guest["items"][1]["id"], 2);
        assert_eq!(guest["items"][1]["water"], 2);
        assert!(
            final_state["game"]["kit"]["distant"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        game.finish().unwrap();
        loaded.finish().unwrap();
    }
}

#[test]
fn a_new_slot_requires_an_exact_source_and_a_strictly_additive_profile() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, src, dst] = ["a", "b", "old", "new"].map(|n| dir.path().join(n));
    let p = profile(true);
    let old = write(&a, &p);
    let sim = Simulator::new(1).unwrap();
    let original = open(None, false, &old, &sim, None).unwrap().0;
    commit(&src, &original, &old);
    let bytes = fs::read(&src).unwrap();
    let valid = extend(&p);
    let mut cases = vec![p.clone()];
    for (field, new) in [
        ("/catalog/0/definition/id", json!(77)),
        ("/catalog/0/equip_ticks", json!(29)),
        ("/catalog/0/action/flask/drink", json!(30)),
        ("/catalog/0/definition/flask/clean_water", json!(9)),
        ("/catalog/0/ground/height", json!(0.21)),
        ("/items/0/water", json!(0)),
        ("/shortcuts/1", Value::Null),
        ("/hands/size/0", json!(6)),
        ("/catalog/1/definition/id", json!(337)),
    ] {
        let mut edited = valid.clone();
        *edited.pointer_mut(field).unwrap() = new;
        cases.push(edited);
    }
    let mut changed = valid.clone();
    changed["geometry"] = json!({"spawn":[0.,4.,0.],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![4.;81]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    cases.push(changed);
    for changed in cases {
        write(&b, &changed);
        let err = migrate_catalog(&src, &dst, &a, &b, None).unwrap_err();
        assert!(
            err.to_string().contains("incompatible catalog extension"),
            "{err}"
        );
        assert!(!dst.exists());
        assert_eq!(fs::read(&src).unwrap(), bytes);
    }
    let new = write(&b, &valid);
    // Same typed input with different bytes cannot stand in for the source.
    let mut near = old.clone();
    near.push(b' ');
    fs::write(&a, &near).unwrap();
    assert!(migrate_catalog(&src, &dst, &a, &b, None).is_err());
    assert!(!dst.exists());
    fs::write(&a, &old).unwrap();
    for target in [&a, &b, &src] {
        assert!(migrate_catalog(&src, target, &a, &b, None).is_err());
    }
    fs::write(&dst, b"other").unwrap();
    assert!(migrate_catalog(&src, &dst, &a, &b, None).is_err());
    assert_eq!(fs::read(&dst).unwrap(), b"other");
    assert_eq!(fs::read(&a).unwrap(), old);
    assert_eq!(fs::read(&b).unwrap(), new);
    assert_eq!(fs::read(&src).unwrap(), bytes);
    let broken = dir.path().join("broken");
    let target = dir.path().join("other");
    let mut image: Value = serde_json::from_slice(&bytes).unwrap();
    image["sha256"] = json!("0".repeat(64));
    let corrupt = write(&broken, &image);
    assert!(migrate_catalog(&broken, &target, &a, &b, None).is_err());
    assert_eq!(fs::read(&broken).unwrap(), corrupt);
    assert!(!target.exists());
}
