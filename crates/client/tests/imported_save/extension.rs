//! Only temporary files are changed. Old profiles, authored item IDs and the
//! original slot stay untouched. Do not copy any game files into the repo.
use super::*;
use std::fs;

#[path = "extended_inventory.rs"]
mod fixture;
use fixture::{copy_dir, extend, value};

fn grant_on_a_separate_branch(inputs: &Inputs, slot: &Path, extended: bool) {
    use native_engine::{
        inventory::{Inventory, Reject},
        simulation::ItemCommand,
    };
    use std::collections::BTreeMap;
    let instances = |bag: &Inventory| {
        bag.items()
            .iter()
            .copied()
            .chain(bag.ground_items())
            .map(|i| (i.id, i))
            .collect::<BTreeMap<_, _>>()
    };
    let bytes = fs::read(slot).unwrap();
    let (mut seat, _) = inputs.binding().open(slot).unwrap();
    let before = instances(&seat.actor.state);
    let next = value(slot)["session"]["state"]["kit"]["next_id"]
        .as_u64()
        .unwrap();
    assert_eq!(next, 21);
    let command = ItemCommand::Grant {
        revision: seat.actor.state.gameplay_revision(),
        kind: 61089,
        count: 1,
    };
    let result = seat
        .actor
        .item_command(seat.ground.as_mut(), command)
        .grant
        .unwrap();
    let mut after = instances(&seat.actor.state);
    if extended {
        let grant = result.unwrap();
        assert_eq!(
            (u64::from(grant.first_id), grant.carried + grant.dropped),
            (next, 1)
        );
        let new = after.remove(&grant.first_id).unwrap();
        assert_eq!((new.kind, new.quality, new.fill_percent), (61089, 100, 100));
    } else {
        assert_eq!(result, Err(Reject::UnknownDefinition));
    }
    assert_eq!(after, before);
    assert_eq!(fs::read(slot).unwrap(), bytes);
}

#[test]
#[ignore = "uses the local inventory, scene, player preview and window validation"]
fn migrated_scene_opens_in_the_real_window_without_restarting_the_draw() {
    let root = input("NATIVE_INTERACTION_PROFILE");
    let scene = input("NATIVE_INTERACTION_SCENE");
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let original = Inputs::new(&root, &scene, "inventory");
    let extended = Inputs::for_inventory(&root, &scene, extend(&root, dir));
    let [src, dst, control] = ["original", "extended.slot", "control"].map(|p| dir.join(p));
    let run = |inputs: &Inputs, slot: &Path, frames: u64, resume: bool| {
        let cmd = inputs.command(slot, if resume { "right" } else { "first" }, frames, resume);
        let (status, out, err) = launch(dir, cmd);
        assert_eq!(status, Some(0), "{}", String::from_utf8_lossy(&err));
        let report: Value = serde_json::from_slice(&out).unwrap();
        checks::inspect(
            value(slot),
            &report,
            &inputs.content,
            false,
            frames,
            if resume { HALF * 2 } else { frames },
        )
        .unwrap()
    };
    let whole = run(&original, &control, HALF * 2, false);
    let first = run(&original, &src, HALF, false);
    let bytes = fs::read(&src).unwrap();
    // A compatible definition may share existing art. With the reference
    // removed it must fail at presentation setup, before publishing a slot.
    let broken_path = dir.join("extended/broken.json");
    let mut broken = value(&dir.join("extended/inventory.json"));
    broken["catalog"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("art_source")
        .unwrap();
    fs::write(&broken_path, serde_json::to_vec(&broken).unwrap()).unwrap();
    let bad = Inputs::for_inventory(&root, &scene, broken_path);
    let mut cmd = bad.base(&dst, "right");
    cmd.args(["--loot-seed", "42", "--migrate-from-inventory"])
        .arg(root.join("inventory/inventory.json"))
        .arg("--load")
        .arg(&src);
    let (status, out, err) = launch(dir, cmd);
    let text = String::from_utf8_lossy(&err);
    assert_eq!(status, Some(1), "{text}");
    assert!(
        out.is_empty() && text.contains("Missing inventory art for 61089"),
        "{text}"
    );
    assert!(!dst.exists());
    assert_eq!(fs::read(&src).unwrap(), bytes);

    let independent = dir.join("fresh.slot");
    let fresh = run(&extended, &independent, HALF, false);
    checks::compare(&first, &first, &fresh).unwrap();
    assert_eq!(
        extended.binding().open(&independent).unwrap().0.world.tick,
        HALF
    );
    let cmd = extended.command(&src, "first", HALF, true);
    let (status, out, err) = launch(dir, cmd);
    checks::rejected(status, &out, &err, &bytes, &fs::read(&src).unwrap())
        .unwrap_or_else(|why| panic!("{why} — {}", String::from_utf8_lossy(&err)));
    let migrate = |inputs: &Inputs, seed: &str| {
        let mut cmd = inputs.base(&dst, "right");
        cmd.args(["--loot-seed", seed, "--migrate-from-inventory"])
            .arg(root.join("inventory/inventory.json"))
            .arg("--load")
            .arg(&src);
        launch(dir, cmd)
    };
    let wrong = dir.join("player");
    copy_dir(&root.join("player"), &wrong);
    let preview = wrong.join("preview.json");
    let mut contents = fs::read(&preview).unwrap();
    contents.push(b' ');
    fs::write(&preview, contents).unwrap();
    let mut changed = Inputs::for_inventory(&root, &scene, dir.join("extended/inventory.json"));
    let pin = changed
        .pinned
        .iter_mut()
        .find(|(k, _, _)| *k == "character-preview")
        .unwrap();
    pin.2 = format!("{:x}", digest(&preview));
    pin.1 = preview;
    for (inputs, seed, cause) in [
        (&changed, "42", "saved character preview"),
        (&extended, "43", "--loot-seed conflicts"),
    ] {
        let (status, out, err) = migrate(inputs, seed);
        let stderr = String::from_utf8_lossy(&err);
        assert_eq!(status, Some(1), "{stderr}");
        assert!(out.is_empty() && stderr.contains(cause), "{stderr}");
        assert!(!dst.exists());
        assert_eq!(fs::read(&src).unwrap(), bytes);
    }
    let (status, out, err) = migrate(&extended, "42");
    assert_eq!(status, Some(0), "{}", String::from_utf8_lossy(&err));
    assert_eq!(
        serde_json::from_slice::<Value>(&out).unwrap(),
        json!({"schema":4,"tick":HALF,"added":1})
    );
    let copy = value(&dst);
    let old = value(&src);
    for key in ["state", "view"] {
        assert_eq!(copy["session"][key], old["session"][key]);
    }
    assert!(original.binding().open(&dst).is_err());
    assert_eq!(extended.binding().open(&dst).unwrap().0.world.tick, HALF);
    grant_on_a_separate_branch(&original, &src, false);
    grant_on_a_separate_branch(&extended, &dst, true);
    let resumed = run(&extended, &dst, HALF, true);
    let count = checks::compare(&whole, &first, &resumed).unwrap();
    assert_eq!(fs::read(&src).unwrap(), bytes);
    assert_eq!(
        extended.binding().open(&dst).unwrap().0.world.tick,
        HALF * 2
    );
    grant_on_a_separate_branch(&extended, &dst, true);
    eprintln!(
        "extended profile, {count} instances, separately granted 61089 #21 at 12 and 24, three failed migrations, a clean launch and one verified window resume"
    );
}
