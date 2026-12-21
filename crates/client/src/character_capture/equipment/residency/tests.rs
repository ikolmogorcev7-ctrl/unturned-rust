use super::super::Gear;
use super::*;
use native_assets::source::sha256;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

fn wait(gear: &mut Gear) {
    let start = Instant::now();
    while !gear.poll_held_for_test() {
        assert!(gear.held_error().is_none(), "{:?}", gear.held_error());
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::yield_now();
    }
}

fn file(root: &Path, name: &str, data: Value) -> Value {
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(root.join(name), &bytes).unwrap();
    json!({"file":name,"bytes":bytes.len(),"source_sha256":"a".repeat(64),"sha256":sha256(&bytes)})
}

// Small untextured models exercise the real background decoder on CI.
fn fixture() -> (tempfile::TempDir, Gear) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("models")).unwrap();
    fs::create_dir(root.join("meshes")).unwrap();
    let mesh = "b".repeat(32);
    let mat = "c".repeat(32);
    let shape = file(
        root,
        &format!("meshes/{mesh}.json"),
        json!({"vertices":[[1,0,0],[0,1,0],[0,0,0]],"indices":[0,1,2],"uv":[[0,0],[0,1],[1,0]],"colors_unorm8":null}),
    );
    let mut index = json!({
        "schema":1, "tick_rate":60, "catalog_sha256":"a".repeat(64), "items":[],
        "models":{}, "textures":{}, "meshes":{(mesh.clone()):shape}, "clips":{},
        "materials":{(mat.clone()):{
            "texture":null, "color":[1.,1.,1.,1.], "scale":[1,1], "offset":[0,0],
            "mode":0, "cutoff":0.5, "shader":"test", "source_sha256":"a".repeat(64)
        }}
    });
    let mut models = Vec::new();
    for id in 1..=3 {
        let key = format!("{id:032x}");
        let guid = format!("{:032x}", id + 100);
        let z = std::f32::consts::FRAC_1_SQRT_2;
        let mut f = file(
            root,
            &format!("models/{key}.json"),
            json!({
                "nodes":[{"name":"Item", "parent":null, "t":[0,0,0], "r":[0,0,z,z],
                    "s":[1,1,1], "lod":0, "mesh":mesh, "material":mat,
                    "threshold":0.5, "particle_anchor":false}],
                "empty_lod_slots":0
            }),
        );
        f["path_id"] = json!(id.to_string());
        index["models"][&key] = f;
        index["items"].as_array_mut().unwrap().push(json!({
            "id":id, "guid":guid, "type":"Synthetic", "kind":"Item", "model":key,
            "hook":"RightHook", "instance_name":"Toy", "inertia":false,
            "animation_source":"e".repeat(32), "animation_path_id":"1", "actions":[]
        }));
        let mut m: Model = serde_json::from_value(json!({
            "kind":id, "action":"equip", "parts":{"guid":guid,"actions":[]},
            "hand":{"joint":29,"offset":[0,0,0],"rotation":[0,0,0,1]},"stow":[null,null]
        }))
        .unwrap();
        m.compact = Some([3, 3]);
        models.push(m);
    }
    let record = file(root, "held.json", index);
    let generation = record["sha256"].as_str().unwrap().to_owned();
    let mut gear = Gear {
        by_kind: models
            .iter()
            .enumerate()
            .map(|(i, m)| (m.kind, i))
            .collect(),
        models,
        draw_slots: vec![10, 11, 12],
        capacity: 3,
        motion: Some(Residency::open(
            root.join("held.json"),
            generation,
            BTreeMap::new(),
        )),
        ..Default::default()
    };
    let start = Instant::now();
    while gear
        .motion
        .as_ref()
        .unwrap()
        .loader
        .as_ref()
        .unwrap()
        .busy()
    {
        assert!(start.elapsed() < Duration::from_secs(10));
        gear.poll_held_for_test();
        std::thread::yield_now();
    }
    assert!(gear.motion.as_ref().unwrap().terminal.is_none());
    (temp, gear)
}

#[test]
fn warm_selection_is_visible_on_first_sample_and_rejects_wrong_generation() {
    let (_temp, mut gear) = fixture();
    choose(&mut gear, 1, 21);
    choose(&mut gear, 2, 22);
    let initial = stats(&gear);
    for i in [0, 1].into_iter().cycle().take(32) {
        gear.select(Some(i)).unwrap();
        assert!(!gear.held_ready());
        gear.sample_parts(None).unwrap();
        assert_eq!(gear.draw_slot(), Some(10 + i));
        assert_eq!(gear.hand().unwrap().0.kind, (i + 1) as u16);
    }
    let warm = stats(&gear);
    assert_eq!(warm.files, initial.files);
    assert_eq!(warm.decodes, initial.decodes);
    assert_eq!(warm.hits, initial.hits + 32);
    gear.select(None).unwrap();
    gear.motion.as_mut().unwrap().generation = "0".repeat(64);
    gear.select(Some(0)).unwrap();
    gear.sample_parts(None).unwrap();
    assert!(gear.held_error().is_some() && gear.hand().is_none());
}

#[test]
fn page_tracks_anchors_without_writing_the_hidden_template() {
    let (_temp, mut gear) = fixture();
    choose(&mut gear, 1, 21);
    let expected = gear.pose.root;
    let original = gear.models[0].shape.vertices.clone();
    assert_ne!(expected, glam::Mat4::IDENTITY);
    let sentinel = [0.25, 0.75, 0.5];
    gear.models[0].shape.vertices.fill(sentinel);
    let warm = stats(&gear);
    for id in [40000, 40001, 40000] {
        gear.paged[0] = Some(id);
        gear.select(Some(0)).unwrap();
        assert!(!gear.held_ready());
        gear.sample_parts(None).unwrap();
        assert_eq!(gear.pose.root, expected);
        assert!(gear.held_ready() && gear.draw_slot().is_none());
        assert_eq!(gear.models[0].shape.vertices, [sentinel; 3]);
    }
    gear.paged[0] = None;
    gear.select(Some(0)).unwrap();
    gear.sample_parts(None).unwrap();
    assert_eq!(gear.models[0].shape.vertices, original);
    assert_eq!(gear.draw_slot(), Some(10));
    assert_eq!(stats(&gear).files, warm.files);
    gear.paged[0] = Some(40002);
    gear.sample_parts(Some((99, 0.25))).unwrap();
    assert!(!gear.held_ready() && gear.held_error().is_some());
    assert!(gear.hand().is_none() && gear.draw_slot().is_none());
}

#[test]
fn latest_selection_only_and_clear_while_waiting() {
    let (_temp, mut gear) = fixture();
    gear.select(Some(0)).unwrap();
    assert!(gear.draw_slot().is_none() && gear.hand().is_none());
    gear.select(Some(1)).unwrap();
    gear.select(Some(2)).unwrap();
    wait(&mut gear);
    assert!(!gear.held_ready()); // No pose was advanced by polling.
    gear.sample_parts(None).unwrap();
    assert_eq!(gear.draw_slot(), Some(12));
    assert_eq!(gear.hand().unwrap().0.kind, 3);
    assert_eq!(gear.motion.as_ref().unwrap().stats.misses, 2);
    gear.select(Some(0)).unwrap();
    gear.select(None).unwrap();
    gear.sample_parts(None).unwrap();
    assert!(gear.hand().is_none() && gear.held_ready());
    gear.select(Some(1)).unwrap();
    wait(&mut gear);
    gear.sample_parts(None).unwrap();
    assert_eq!(gear.draw_slot(), Some(11));
    assert!(gear.models[2].shape.vertices.is_empty());
}

#[test]
fn rigid_selection_stays_visible_when_a_moving_reply_arrives() {
    let (_temp, mut gear) = fixture();
    let rigid = &mut gear.models[1];
    rigid.parts = None;
    rigid.compact = None;
    rigid.shape.vertices = vec![[1., 0., 0.]; 3];
    gear.select(Some(0)).unwrap();
    gear.select(Some(1)).unwrap();
    let start = Instant::now();
    loop {
        gear.sample_parts(None).unwrap();
        assert_eq!(gear.draw_slot(), Some(11));
        assert_eq!(gear.hand().unwrap().0.shape.vertices, [[1., 0., 0.]; 3]);
        let stream = gear.motion.as_ref().unwrap();
        if !stream.loader.as_ref().unwrap().busy() {
            assert!(stream.item().is_none());
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
}

#[test]
fn failed_model_is_suppressed_until_selection_changes() {
    let (temp, mut gear) = fixture();
    let path = temp.path().join(format!("models/{:032x}.json", 1));
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, vec![0; bytes.len()]).unwrap();
    gear.active.held = Some((21, 1));
    gear.select(Some(0)).unwrap();
    let start = Instant::now();
    while gear.held_error().is_none() {
        gear.sample_parts(None).unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    assert!(matches!(gear.held_error(), Some(Error::Invalid(_))));
    fs::write(path, bytes).unwrap();
    for _ in 0..100 {
        gear.sample_parts(None).unwrap();
        assert_eq!(gear.draw_slot(), None);
        assert!(gear.held_error().is_some() && gear.hand().is_none());
        assert_eq!(gear.active.held, Some((21, 1)));
        assert!(
            !gear
                .motion
                .as_ref()
                .unwrap()
                .loader
                .as_ref()
                .unwrap()
                .busy()
        );
    }
    gear.select(Some(1)).unwrap();
    wait(&mut gear);
    gear.sample_parts(None).unwrap();
    assert_eq!(gear.draw_slot(), Some(11));
    gear.select(Some(0)).unwrap();
    wait(&mut gear);
    gear.sample_parts(None).unwrap();
    assert_eq!(gear.draw_slot(), Some(10));
}

#[test]
fn retired_error_and_invalid_clock_do_not_publish_stale_geometry() {
    let (temp, mut gear) = fixture();
    fs::remove_file(temp.path().join(format!("models/{:032x}.json", 1))).unwrap();
    gear.select(Some(0)).unwrap();
    gear.select(Some(2)).unwrap();
    wait(&mut gear);
    gear.sample_parts(None).unwrap();
    assert_eq!(gear.draw_slot(), Some(12));
    gear.sample_parts(Some((99, 0.5))).unwrap();
    assert!(gear.held_error().is_some() && gear.hand().is_none());
    gear.select(None).unwrap();
    assert!(gear.held_error().is_none());
}

// The same actions used by the normal client. Read only the pinned headers
// here; the production animation decoder also checks skeleton and curves.
fn action_slots(root: &Path, bank: &super::super::Bank) -> BTreeMap<String, (usize, u32)> {
    let bytes = fs::read(root.join("player/animations.json")).unwrap();
    assert_eq!(
        sha256(&bytes),
        "9e4c986e8947eb59c6af468099bf796f43902d5e323b9f1ee5c50570463b34de"
    );
    let actions: Value = serde_json::from_slice(&bytes).unwrap();
    let mut slots = BTreeMap::new();
    for (i, link) in actions["actions"].as_array().unwrap().iter().enumerate() {
        let name = link["id"].as_str().unwrap();
        if !bank.models.iter().any(|m| {
            m.parts.as_ref().is_some_and(|p| {
                [Action::Use, Action::Equip, Action::Refill, Action::Aid]
                    .into_iter()
                    .any(|a| p.matches(a, name))
            })
        }) {
            continue;
        }
        let data = fs::read(root.join(format!("player/anim_{name}.bin"))).unwrap();
        assert_eq!(sha256(&data), link["sha256"].as_str().unwrap());
        assert_eq!(&data[..8], b"RIGACT01");
        let duration = u32::from_le_bytes(data[40..44].try_into().unwrap());
        assert!(slots.insert(name.to_owned(), (i, duration)).is_none());
    }
    assert_eq!(slots.len(), 76);
    slots
}

fn stats(g: &Gear) -> crate::held_parts::cache::Stats {
    g.motion.as_ref().unwrap().stats
}

fn choose(gear: &mut Gear, id: Id, instance: u32) {
    let idx = gear.models.iter().position(|m| m.kind == id).unwrap();
    let held = Some((instance, id));
    gear.select_particles(held).unwrap();
    gear.select(Some(idx)).unwrap();
    gear.active.held = held;
    assert!(!gear.held_ready() && gear.hand().is_none() && gear.draw_slot().is_none());
    wait(gear);
    gear.sample_parts(None).unwrap();
    assert!(gear.held_ready() && gear.held_error().is_none());
    assert_eq!(gear.hand().unwrap().0.kind, id);
    assert_eq!(gear.draw_slot(), Some(gear.draw_slots[idx]));
}

fn compare_pose(gear: &mut Gear, item: &HeldItem, role: Action, phase: Option<(usize, f32)>) {
    let mut xyz = vec![[0.; 3]; item.vertex_count()];
    let pose = item
        .sample_pose(role, phase.map_or(0., |p| f64::from(p.1)), &mut xyz)
        .unwrap();
    gear.sample_parts(phase).unwrap();
    assert_eq!(gear.hand().unwrap().0.shape.vertices, xyz);
    assert_eq!(pose.root, gear.pose.root);
    let anchor = |p: crate::held_parts::ParticlePose| (p.hook_from_node, p.rotation);
    assert_eq!(pose.particle.map(anchor), gear.pose.particle.map(anchor));
    let anchors = item
        .sample_pose_into(role, phase.map_or(0., |p| f64::from(p.1)), None)
        .unwrap();
    assert_eq!(pose.root, anchors.root);
    assert_eq!(pose.particle.map(anchor), anchors.particle.map(anchor));
}

fn verify_steam(
    gear: &mut Gear,
    full: &crate::held_parts::HeldBank,
    slots: &BTreeMap<String, (usize, u32)>,
) {
    if gear.particles.is_none() {
        // The pinned equipment profile predates its emitter sidecar. Feed the
        // matching independent bundle through the production binding checks.
        let root = PathBuf::from(std::env::var_os("GPU061_SOURCE").unwrap());
        let pins: super::super::particles::Pins = serde_json::from_value(json!({
            "json_sha256":"e85a14b25e8e75913cade300d2d8c24e43fcc71c2f0e56cc1131c1d1161fd48d",
            "rgba_sha256":"671a399da31e15c34dd16be08e02eec0d0099703116a76cf9a5dfea5979e575b"
        }))
        .unwrap();
        gear.particles = Some(Box::new(pins.install_at(&root, full).unwrap()));
    }
    let mut previous = None;
    for (instance, id) in [(1, 1931), (2, 1931), (3, 1938), (4, 1978), (5, 79)] {
        let index = gear.models.iter().position(|m| m.kind == id).unwrap();
        let held = Some((instance, id));
        gear.select_particles(held).unwrap();
        gear.select(Some(index)).unwrap();
        gear.active.held = held;
        assert!(gear.inspect_source().is_none() && !gear.has_particles());
        wait(gear);
        assert!(gear.inspect_source().is_none() && !gear.has_particles());
        let item = full.item(id).unwrap();
        let link = gear.models[index].parts.as_ref().unwrap();
        let (slot, duration) = slots
            .iter()
            .find(|(name, _)| link.matches(Action::Use, name))
            .unwrap()
            .1;
        // The first presented pose is already in the middle of Use.
        let phase = Some((*slot, *duration as f32 * 0.5 + 0.25));
        compare_pose(gear, item, Action::Use, phase);
        if id == 79 {
            assert!(gear.inspect_source().is_none() && !gear.has_particles());
        } else {
            let keys = gear.particle_clocks().unwrap().map(|v| v.0);
            assert_ne!(previous, Some(keys));
            assert_eq!(gear.inspect_source().unwrap().key.0, keys[2]);
            gear.sample_parts(phase).unwrap();
            assert_eq!(gear.particle_clocks().unwrap().map(|v| v.0), keys);
            previous = Some(keys);
        }
    }
}

#[test]
fn broken_generation_is_not_reopened_per_selection() {
    let (temp, mut gear) = fixture();
    gear.select(Some(1)).unwrap();
    // Retire a generation with an outstanding reply. A failed Open in the
    // next one cannot inherit the old lease, even for an identical ID.
    gear.motion = Some(Residency::open(
        temp.path().join("held.json"),
        "0".repeat(64),
        BTreeMap::new(),
    ));
    gear.select(Some(1)).unwrap();
    let start = Instant::now();
    while gear.held_error().is_none() {
        gear.sample_parts(None).unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    for i in [0, 1, 2] {
        gear.select(Some(i)).unwrap();
        gear.sample_parts(None).unwrap();
        assert!(matches!(gear.held_error(), Some(Error::Invalid(_))));
        assert!(gear.draw_slot().is_none() && gear.hand().is_none());
        assert!(
            !gear
                .motion
                .as_ref()
                .unwrap()
                .loader
                .as_ref()
                .unwrap()
                .busy()
        );
    }
}

#[test]
#[ignore = "CPU only, pinned NATIVE_INTERACTION_PROFILE 062 and GPU061_SOURCE 063"]
fn local_equipment_residency() {
    verify_residency("3c38c738f05b77ec9bba51d7a861c6d84a26d9d2e26e08ab42504f0718844b48");
}

const CURRENT_EQUIPMENT: &str = "30ab481afc92a80f2002c385175b6b8302fe435bfc4c06ef330641b0faec6baf";

#[test]
#[ignore = "CPU only, pinned NATIVE_INTERACTION_PROFILE with built-in particles"]
fn local_current_residency() {
    verify_residency(CURRENT_EQUIPMENT);
}

fn verify_residency(expected: &str) {
    use super::super::{Bank, InspectParts, motion::Motion};
    use std::{collections::BTreeSet, sync::Arc};
    let root = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let path = root.join("inventory/equipment.json");
    let bytes = fs::read(&path).unwrap();
    assert_eq!(sha256(&bytes), expected);
    let read = || serde_json::from_slice::<Bank>(&bytes).unwrap();
    let mut source = read();
    let slots = action_slots(&root, &source);
    let slot = |name: &str| -> super::super::Result<_> { Ok(slots[name]) };
    let reference = Motion::bind_with(&mut source, &path, slot, |index, hash, ids| {
        Ok(crate::held_parts::cache::Seed::reference(index, hash, ids)?)
    })
    .unwrap()
    .unwrap();
    let before = reference.bank().usage();
    let headers = Motion::bind(&mut read(), &path, slot, [None; 2])
        .unwrap()
        .unwrap();
    let after = headers.bank().usage();
    assert_eq!(after.files, before.files);
    assert_eq!(after.bytes_read, before.bytes_read);
    assert_eq!(after.clips, before.clips);
    assert!(after.retained_bytes < before.retained_bytes);
    println!(
        "installation {after:?} upload {:?}",
        headers
            .pack(&path, source.levels_sha256.as_ref().unwrap())
            .unwrap()
            .usage()
    );
    drop(headers);
    let upload = reference
        .pack(&path, source.levels_sha256.as_ref().unwrap())
        .unwrap();
    println!("before {before:?} upload {:?}", upload.usage());

    let mut gear = Gear::default();
    let start = Instant::now();
    gear.install(read(), &path, slot).unwrap();
    let sheet = InspectParts::prepare(&gear).unwrap().unwrap();
    let packed = gear.packed.take().unwrap();
    println!(
        "install us={} upload {:?}",
        start.elapsed().as_micros(),
        packed.usage()
    );
    assert_eq!(upload.vertices(), packed.vertices());
    assert_eq!(upload.indices(), packed.indices());
    assert_eq!(upload.materials(), packed.materials());
    assert_eq!(upload.addresses(), packed.addresses());
    assert_eq!(upload.ranges(), packed.ranges());
    assert_eq!(upload.parts(), packed.parts());
    assert_eq!(upload.rgba(), packed.rgba());
    assert_eq!(sheet.items.len(), 170);
    let mut seen = BTreeSet::new();
    let mut inspect_bytes = 0;
    for (&id, sections) in &sheet.items {
        let item = reference.bank().item(id).unwrap();
        assert_eq!(item.parts().len(), sections.len());
        for (src, s) in item.parts().iter().zip(sections) {
            assert_eq!(s.first, src.first_vertex);
            assert_eq!(&*s.mesh.vertices, src.mesh.uv);
            assert_eq!(&*s.mesh.indices, src.mesh.indices);
            if seen.insert(Arc::as_ptr(&s.mesh)) {
                inspect_bytes += size_of_val(&*s.mesh.vertices)
                    + size_of_val(&*s.mesh.indices)
                    + size_of_val(&*s.mesh)
                    + 2 * size_of::<usize>();
            }
        }
    }
    println!("inspect unique={} buffers={inspect_bytes}", seen.len());
    drop((upload, packed));
    let read_counts = |g: &Gear| {
        let s = stats(g);
        (s.files, s.bytes_read, s.decodes, s.resident_bytes)
    };
    for (i, id) in [1931, 79, 1931].into_iter().enumerate() {
        let started = Instant::now();
        choose(&mut gear, id, i as u32 + 1);
        println!(
            "select {id} us={} {:?}",
            started.elapsed().as_micros(),
            stats(&gear)
        );
    }
    let warm = stats(&gear);
    assert_eq!((warm.hits, warm.misses, warm.items), (1, 2, 2));
    let totals = read_counts(&gear);
    let mut changes = Vec::new();
    for (i, id) in [79, 1931].into_iter().cycle().take(100).enumerate() {
        let started = Instant::now();
        choose(&mut gear, id, i as u32 + 4);
        changes.push(started.elapsed().as_nanos());
        assert_eq!(read_counts(&gear), totals);
    }
    changes.sort_unstable();
    println!(
        "changes ns p50={} p95={} max={} {:?}",
        changes[49],
        changes[94],
        changes[99],
        stats(&gear)
    );
    assert_eq!(stats(&gear).hits, warm.hits + 100);
    let mut poses = 0;
    for item in reference.bank().items() {
        choose(&mut gear, item.id, 200);
        compare_pose(&mut gear, item, Action::Rest, None);
        poses += 1;
        for a in item.actions().iter().filter(|a| a.enabled) {
            let slot = slots
                .iter()
                .find(|(name, _)| {
                    gear.hand()
                        .unwrap()
                        .0
                        .parts
                        .as_ref()
                        .unwrap()
                        .matches(a.action, name)
                })
                .unwrap()
                .1
                .0;
            let end = f32::from(a.duration_ticks);
            for t in [0., end * 0.5 + 0.25, end] {
                compare_pose(&mut gear, item, a.action, Some((slot, t)));
                poses += 1;
            }
        }
        assert!(stats(&gear).high_water_bytes <= BUDGET);
    }
    println!("poses={poses} all {:?}", stats(&gear));
    assert_eq!(poses, 1247);
    assert!(stats(&gear).evictions > 0);
    verify_steam(&mut gear, reference.bank(), &slots);
    // Installation failure must not discard the selected model or change
    // the frame. Pin the wrong level pack to fail after full model checking.
    let mut bad = read();
    bad.levels_sha256 = Some("0".repeat(64));
    let previous = gear.draw_slot();
    assert!(gear.install(bad, &path, slot).is_err());
    assert_eq!(gear.draw_slot(), previous);
    assert!(gear.held_ready());
}

// Run in a fresh process, without keeping the oracle or a second upload alive.
// Only the test waits. The frame path must never spin on a cold selection.
#[test]
#[ignore = "CPU only, pinned NATIVE_INTERACTION_PROFILE with built-in particles"]
fn local_install_and_switch() {
    let (mut gear, slots) = probe_gear();
    let moving: Vec<_> = gear
        .models
        .iter()
        .filter(|m| m.parts.is_some())
        .map(|m| m.kind)
        .collect();
    assert_eq!(moving.len(), 170);
    let mut instance = 0;
    for id in [1931, 79] {
        switch(&mut gear, &slots, &mut instance, "first", &[id]);
    }
    let warm = stats(&gear);
    for id in [1931, 79].into_iter().cycle().take(128) {
        switch(&mut gear, &slots, &mut instance, "warm", &[id]);
    }
    assert_eq!(stats(&gear).files, warm.files);
    assert_eq!(stats(&gear).decodes, warm.decodes);
    for &id in &moving {
        switch(&mut gear, &slots, &mut instance, "sweep", &[id]);
    }
    for ids in moving.chunks(5) {
        switch(&mut gear, &slots, &mut instance, "burst", ids);
    }
    assert!(stats(&gear).high_water_bytes <= BUDGET);
    println!("probe_end {:?}", stats(&gear));
}

fn switch(
    gear: &mut Gear,
    slots: &BTreeMap<String, (usize, u32)>,
    instance: &mut u32,
    mode: &str,
    ids: &[Id],
) {
    let target = *ids.last().unwrap();
    let index = |gear: &Gear, id| gear.models.iter().position(|m| m.kind == id).unwrap();
    let idx = index(gear, target);
    let (slot, duration) = slots[&gear.models[idx].action];
    let before = stats(gear);
    let mut start = Instant::now();
    let mut longest = Duration::ZERO;
    for &id in ids {
        *instance += 1;
        let held = Some((*instance, id));
        let next = index(gear, id);
        start = Instant::now();
        gear.select_particles(held).unwrap();
        gear.select(Some(next)).unwrap();
        gear.active.held = held;
        longest = longest.max(start.elapsed());
        assert!(gear.hand().is_none() && gear.draw_slot().is_none());
    }
    loop {
        let poll = Instant::now();
        let ready = gear.poll_held_for_test();
        longest = longest.max(poll.elapsed());
        if ready {
            break;
        }
        assert!(gear.held_error().is_none(), "{:?}", gear.held_error());
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
    let ready = start.elapsed();
    let phase = (ready.as_secs_f32() * 60.).min(duration as f32);
    let sample = Instant::now();
    gear.sample_parts(Some((slot, phase))).unwrap();
    longest = longest.max(sample.elapsed());
    let pose = start.elapsed();
    assert!(gear.held_ready() && gear.held_error().is_none());
    assert_eq!(gear.hand().unwrap().0.kind, target);
    assert_eq!(gear.draw_slot(), Some(gear.draw_slots[idx]));
    let after = stats(gear);
    println!(
        "probe_switch {mode} {target} {} {} {} {} {}",
        ready.as_nanos(),
        pose.as_nanos(),
        longest.as_nanos(),
        after.files - before.files,
        after.misses - before.misses
    );
}

fn probe_gear() -> (Gear, BTreeMap<String, (usize, u32)>) {
    // Default keeps the prefetch-free control. Set only for the paired
    // comparison of the same first choices, including the installation cost.
    let hints = if std::env::var_os("NATIVE_PROBE_PREFETCH").is_some() {
        [Some(1931), Some(79)]
    } else {
        [None; 2]
    };
    probe_with(hints)
}
fn probe_with(hints: [Option<Id>; 2]) -> (Gear, BTreeMap<String, (usize, u32)>) {
    let root = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let path = root.join("inventory/equipment.json");
    let bytes = fs::read(&path).unwrap();
    assert_eq!(sha256(&bytes), CURRENT_EQUIPMENT);
    let bank = serde_json::from_slice::<super::super::Bank>(&bytes).unwrap();
    drop(bytes);
    let slots = action_slots(&root, &bank);
    let mut gear = Gear::default();
    println!("probe_begin");
    let start = Instant::now();
    gear.install_with_hints(bank, &path, |name| Ok(slots[name]), hints)
        .unwrap();
    println!("probe_install {}", start.elapsed().as_micros());
    (gear, slots)
}

// Exactly one production poll per simulated frame, including the frame
// of selection. The test clock sleeps only between frames.
#[test]
#[ignore = "CPU only, same profile, one pose sample per 60 Hz frame"]
fn local_frame_switch() {
    let (mut gear, slots) = probe_gear();
    let mut instance = 0;
    let mut run = |mode: &str, ids: &[Id]| {
        let target = *ids.last().unwrap();
        let mut start = Instant::now();
        for &id in ids {
            let idx = gear.models.iter().position(|m| m.kind == id).unwrap();
            instance += 1;
            let held = Some((instance, id));
            start = Instant::now();
            gear.select_particles(held).unwrap();
            gear.select(Some(idx)).unwrap();
            gear.active.held = held;
        }
        let model = &gear.models[gear.selected.unwrap()];
        let (slot, duration) = slots[&model.action];
        let mut frame = 0;
        loop {
            let time = (start.elapsed().as_secs_f32() * 60.).min(duration as f32);
            gear.sample_parts(Some((slot, time))).unwrap();
            assert!(gear.held_error().is_none());
            if gear.held_ready() {
                let elapsed = start.elapsed().as_nanos();
                assert_eq!(gear.hand().unwrap().0.kind, target);
                println!("frame {mode} {target} {frame} {elapsed}");
                break;
            }
            assert!(gear.hand().is_none() && gear.draw_slot().is_none());
            frame += 1;
            assert!(frame < 180);
            let due = Duration::from_secs_f64(f64::from(frame) / 60.);
            std::thread::sleep(due.saturating_sub(start.elapsed()));
        }
    };
    for id in [1931, 79] {
        run("cold", &[id]);
    }
    for id in [1931, 79].into_iter().cycle().take(32) {
        run("warm", &[id]);
    }
    for ids in [[13, 14, 95], [337, 15, 13], [14, 79, 1931]] {
        run("burst", &ids);
    }
}

// Advance the worker only. No pose or emitter clock ticks during prediction.
fn drain(gear: &mut Gear) {
    let motion = gear.motion.as_mut().unwrap();
    let start = Instant::now();
    while motion.loader.as_ref().unwrap().busy() {
        motion.poll();
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now()
    }
    assert!(motion.terminal.is_none());
}

#[test]
fn prediction_keeps_the_hand_and_promotes_a_hit_while_the_worker_is_busy() {
    let (_temp, mut gear) = fixture();
    choose(&mut gear, 1, 100);
    let unchanged = gear.models[0].shape.vertices.clone();
    gear.prefetch([Some(2), Some(2)]);
    drain(&mut gear);
    assert_eq!(gear.hand().unwrap().0.kind, 1);
    assert_eq!(gear.models[0].shape.vertices, unchanged);
    let warm = stats(&gear);
    assert_eq!(warm.misses, 2);
    gear.prefetch([Some(3), Some(2)]);
    assert!(
        gear.motion
            .as_ref()
            .unwrap()
            .loader
            .as_ref()
            .unwrap()
            .busy()
    );
    gear.select(Some(1)).unwrap();
    assert_eq!(gear.motion.as_ref().unwrap().item().unwrap().id, 2);
    assert!(!gear.held_ready());
    gear.sample_parts(None).unwrap();
    assert_eq!(gear.hand().unwrap().0.kind, 2);
    drain(&mut gear);
    assert_eq!(stats(&gear).misses, warm.misses + 1);
    gear.select(Some(2)).unwrap();
    gear.sample_parts(None).unwrap();
    assert_eq!(gear.hand().unwrap().0.kind, 3);
}

#[test]
fn cancelled_and_failed_hints_cannot_poison_selection_or_spin() {
    let (temp, mut gear) = fixture();
    choose(&mut gear, 1, 100);
    gear.prefetch([Some(2), Some(3)]);
    gear.prefetch([None, None]);
    drain(&mut gear);
    assert_eq!(stats(&gear).misses, 2);
    let path = temp.path().join(format!("models/{:032x}.json", 3));
    fs::write(&path, b"broken").unwrap();
    gear.prefetch([Some(3), Some(999)]);
    drain(&mut gear);
    for _ in 0..16 {
        gear.prefetch([Some(3), Some(999)]);
        let s = gear.motion.as_ref().unwrap();
        assert!(!s.loader.as_ref().unwrap().busy());
        assert!(gear.held_error().is_none() && gear.held_ready());
        assert_eq!(gear.hand().unwrap().0.kind, 1);
    }
    gear.prefetch([None, None]);
    choose(&mut gear, 2, 101);
    gear.prefetch([Some(1), None]);
    gear.motion.as_mut().unwrap().generation = "0".repeat(64);
    gear.select(Some(0)).unwrap();
    assert!(gear.held_error().is_some() && gear.hand().is_none());
}

#[test]
fn two_holsters_keep_layout_and_hide_only_the_drawn_instance() {
    let (_temp, mut gear) = fixture();
    for (i, slot) in [(0, 0), (0, 1), (1, 0)] {
        let socket = gear.models[i].hand;
        gear.models[i].parts = None;
        gear.models[i].stow[slot] = Some(socket);
        gear.stowed.push((i, slot, socket));
    }
    let visible = |g: &Gear| {
        g.visible_stowed()
            .map(|(i, s, _)| (i, s))
            .collect::<Vec<_>>()
    };
    gear.active.weapons = [Some((91, 1)), Some((92, 1))];
    assert_eq!(visible(&gear), [(0, 0), (0, 1)]);
    gear.active.held = Some((91, 1));
    assert_eq!(visible(&gear), [(0, 1)]);
    gear.active.held = Some((92, 1));
    assert_eq!(visible(&gear), [(0, 0)]);
    gear.active.held = Some((93, 1));
    gear.active.weapons[0] = Some((94, 2));
    assert_eq!(visible(&gear), [(0, 1), (1, 0)]);
    gear.paged = [Some(401), Some(402), None];
    let sockets = |first| {
        gear.holsters(first)
            .map(|(_, s)| s.is_some())
            .collect::<Vec<_>>()
    };
    assert_eq!(sockets(true), [false, false, false]);
    assert_eq!(sockets(false), [false, true, false]);
}

#[test]
#[ignore = "CPU only, registered profile and two independent weapon sockets"]
fn local_prepared_motion_and_holsters() {
    for pair in [[1931, 79], [13, 14]] {
        let (mut gear, slots) = probe_with(pair.map(Some));
        assert_eq!(gear.models.len(), gear.by_kind.len());
        for (i, m) in gear.models.iter().enumerate() {
            assert_eq!(gear.model_index(m.kind), Some(i));
        }
        let initial = stats(&gear);
        assert_eq!(initial.items, 2);
        gear.active.weapons = [Some((91, 363)), Some((92, 97))];
        let visible = |g: &Gear| {
            g.visible_stowed()
                .map(|(i, s, _)| (g.models[i].kind, s))
                .collect::<Vec<_>>()
        };
        let mut weapons = visible(&gear);
        weapons.sort_unstable_by_key(|s| s.1);
        assert_eq!(weapons, [(363, 0), (97, 1)]);
        for (instance, id) in pair.into_iter().cycle().take(6).enumerate() {
            let i = gear.model_index(id).unwrap();
            let held = Some((instance as u32 + 10, id));
            gear.select_particles(held).unwrap();
            gear.select(Some(i)).unwrap();
            gear.active.held = held;
            assert!(!gear.held_ready());
            let (action, duration) = slots[&gear.models[i].action];
            for time in [0., 1., duration as f32] {
                gear.sample_parts(Some((action, time))).unwrap();
                assert!(gear.held_ready() && gear.held_error().is_none());
                assert_eq!(gear.hand().unwrap().0.kind, id);
                assert!(gear.pose.root.is_finite());
            }
            assert_eq!(visible(&gear).len(), 2);
        }
        let end = stats(&gear);
        assert_eq!(
            (end.files, end.bytes_read, end.decodes, end.misses),
            (initial.files, initial.bytes_read, initial.decodes, 0)
        );
        assert!(end.high_water_bytes <= BUDGET);
        println!("prepared {pair:?} {end:?}");
        for (i, weapon) in gear.active.weapons.into_iter().enumerate() {
            gear.active.held = weapon;
            let other = visible(&gear);
            assert_eq!(other.len(), 1);
            assert_eq!(other[0].1, 1 - i);
        }
    }
}
