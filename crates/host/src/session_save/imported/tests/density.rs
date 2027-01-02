//! Exercise a populated Nearby projection, separately from a map with
//! many distant bodies. Timing is opt-in and never an absolute CI threshold.
use super::*;
use native_engine::inventory::Reject;
use serde_json::Value;
use std::time::Instant;

fn fixture(n: usize, footprint: [u32; 2]) -> (Vec<u8>, Scenario, OfflineSeat) {
    let mut data: Value = serde_json::from_slice(&profile()).unwrap();
    data["items"] = json!([]);
    data["shortcuts"] = json!(vec![Value::Null; 8]);
    data["catalog"][0]["definition"]["size"] = json!(footprint);
    let mut template = data["spawns"][0].clone();
    template["position"] = json!([0., 4., -1.]);
    data["spawns"] = json!(vec![template; n]);
    let bytes = serde_json::to_vec(&data).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let game = Session::new(World::demo(42, 0), &rules).unwrap();
    let initial = offline(&game);
    let mut seat = initial
        .freeze_offline(initial.committed_input())
        .unwrap()
        .restore_offline(&rules)
        .unwrap();
    let actor = &mut seat.actor.inventory;
    let visible = actor.state.ground_items().map(|i| i.id).collect();
    assert!(actor.project_nearby(&visible).unwrap());
    assert_eq!(actor.state.items().len(), n);
    assert_eq!(actor.state.ground_items().count(), n);
    (bytes, rules, seat)
}

fn freeze(s: &OfflineSeat) -> SessionSave {
    let completed = CompletedSeat::offline(
        &s.world,
        &s.player,
        &s.life,
        &s.gestures,
        &s.actor,
        s.ground.as_ref(),
    )
    .unwrap();
    completed
        .freeze_offline(completed.committed_input())
        .unwrap()
}

#[test]
fn populated_nearby_keeps_item_order_rotation_and_sparse_rows_and_detects_overlap() {
    let (_, rules, seat) = fixture(128, [2, 1]);
    let mut data = serde_json::to_value(freeze(&seat)).unwrap();
    let items = data["kit"]["items"].as_array_mut().unwrap();
    items.reverse();
    for (i, item) in items.iter_mut().enumerate() {
        let turn = i % 4;
        let row = (i / 4) * 2;
        item["place"] = json!({"page":8,"cell":[(i%4)*2,row],"turn":turn});
    }
    // A real scrolling page can have a hole above the last occupied row.
    items[127]["place"]["cell"] = json!([7, 10000]);
    let resume = |v: &Value| {
        serde_json::from_value::<SessionSave>(v.clone())
            .unwrap()
            .restore_offline(&rules)
    };
    let again = resume(&data).unwrap();
    assert_eq!(serde_json::to_value(freeze(&again)).unwrap(), data);
    for (cell, turn, why) in [
        ([2u32, 1u32], 0, Reject::Occupied), // Lower half of the vertical 2x1.
        ([1, 0], 3, Reject::Occupied),       // Right half of the horizontal one.
        ([7, 10000], 2, Reject::OutOfBounds),
        ([7, u32::MAX], 1, Reject::OutOfBounds),
        ([u32::MAX, 0], 0, Reject::OutOfBounds),
        ([0, 200], 4, Reject::OutOfBounds),
    ] {
        let mut bad = data.clone();
        bad["kit"]["items"][127]["place"] = json!({"page":8,"cell":cell,"turn":turn});
        assert_eq!(resume(&bad).err(), Some(why));
    }
    let mut missing = data.clone();
    missing["physics"]["pending"][0]["id"] = json!(999);
    assert_eq!(resume(&missing).err(), Some(Reject::InvalidData));
    let mut duplicate = data.clone();
    duplicate["physics"]["pending"][0]["id"] = data["physics"]["pending"][1]["id"].clone();
    assert_eq!(resume(&duplicate).err(), Some(Reject::InvalidData));
}

#[test]
fn distant_cells_are_virtual_and_only_matching_ground_ids_can_have_bodies() {
    let (bytes, rules, seat) = fixture(4, [1, 1]);
    let mut image = serde_json::to_value(freeze(&seat)).unwrap();
    let kit = &mut image["kit"];
    let visible = kit["items"].as_array_mut().unwrap();
    let mut hidden = visible.split_off(2);
    // Distant coordinates are placeholders. They can alias each other
    // and a real visible cell without occupying any space.
    for item in &mut hidden {
        item["place"] = visible[0]["place"].clone();
    }
    let mut personal = visible[0].clone();
    personal["id"] = json!(5);
    personal["place"]["page"] = json!(2);
    visible.insert(1, personal);
    kit["distant"] = json!(hidden);
    kit["next_id"] = json!(6);

    // Keep a real rested motion, alongside an admitted motion and two
    // waiting ones. All definitions are identical to isolate ID checks.
    let mut falling = Session::new(World::demo(42, 0), &rules).unwrap();
    let sim = Simulator::new(1).unwrap();
    for tick in 1..=240 {
        falling
            .step(&sim, tick, Command::default(), &Scene::default())
            .unwrap();
    }
    let rested = serde_json::to_value(falling.freeze()).unwrap();
    let motion = &mut image["physics"];
    let queue = motion["pending"].as_array_mut().unwrap();
    let active = queue.remove(0);
    let id = queue.remove(0)["id"].clone();
    let sleeping = rested["physics"]["sleeping"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap();
    motion["active"] = json!([active]);
    motion["sleeping"] = json!([sleeping]);
    let resume = |img: &Value| {
        serde_json::from_value::<SessionSave>(img.clone())
            .unwrap()
            .restore_offline(&rules)
    };
    let again = resume(&image).unwrap();
    assert_eq!(serde_json::to_value(freeze(&again)).unwrap(), image);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mixed");
    let binding = || Binding::new([1; 32], [2; 32], bytes.clone());
    let mut writer = Writer::default();
    binding()
        .submit(&mut writer, path.clone(), freeze(&again), controls())
        .unwrap();
    writer.finish().unwrap();
    let (loaded, _) = binding().open(&path).unwrap();
    assert_eq!(serde_json::to_value(freeze(&loaded)).unwrap(), image);
    for phase in ["active", "pending", "sleeping"] {
        for other in ["active", "pending", "sleeping", "personal"] {
            if other == phase {
                continue;
            }
            let mut bad = image.clone();
            bad["physics"][phase][0]["id"] = if other == "personal" {
                json!(5)
            } else {
                image["physics"][other][0]["id"].clone()
            };
            assert_eq!(
                resume(&bad).err(),
                Some(Reject::InvalidData),
                "{phase} overlaps {other}"
            );
        }
        let mut bad = image.clone();
        bad["physics"][phase][0]["shape"]["half"][1] = json!(0.08);
        assert_eq!(
            resume(&bad).err(),
            Some(Reject::InvalidData),
            "wrong shape in {phase}"
        );
    }
}

fn median(values: &[u128]) -> u128 {
    let mut v = values.to_vec();
    v.sort_unstable();
    v[v.len() / 2]
}

#[test]
#[ignore = "host-side timing of verified scene publication and reopening"]
fn dense_scene_open_and_staged_check() {
    let dir = tempfile::tempdir().unwrap();
    for n in [1_000, 10_000] {
        let (bytes, _, seat) = fixture(n, [1, 1]);
        let make = || Binding::new([1; 32], [2; 32], bytes.clone());
        let binding = make();
        let mut freeze_times = vec![];
        let mut published = vec![];
        let mut read = vec![];
        let mut validation = vec![];
        let mut stamp = None;
        let mut size = 0;
        for pass in 0..9 {
            let path = dir.path().join(format!("{n}-{pass}"));
            let start = Instant::now();
            let image = freeze(&seat);
            let freeze_us = start.elapsed().as_micros();
            let mut writer = Writer::default();
            let current = make();
            let start = Instant::now();
            current
                .submit(&mut writer, path.clone(), image, controls())
                .unwrap();
            writer.finish().unwrap();
            let publish_us = start.elapsed().as_micros();
            let start = Instant::now();
            let (opened, _) = binding.open(&path).unwrap();
            let open_us = start.elapsed().as_micros();
            assert_eq!(opened.actor.state.items(), seat.actor.state.items());
            let raw = std::fs::read(path).unwrap();
            size = raw.len();
            if pass == 0 {
                let wire: Value = serde_json::from_slice(&raw).unwrap();
                let kit = &wire["session"]["state"]["kit"];
                let items = kit["items"].as_array().unwrap();
                assert_eq!(items.len(), n);
                assert!(items.iter().all(|i| i["place"]["page"] == 8));
                assert_eq!(kit["distant"], json!([]));
                println!("stored visible={} on page 8, distant=0", items.len());
            }
            let file: File<Image> = serde_json::from_slice(&raw).unwrap();
            assert_eq!(
                stamp.get_or_insert_with(|| file.sha256.clone()),
                &file.sha256
            );
            let start = Instant::now();
            let (staged, _) = binding.restore(file).unwrap();
            let validate_us = start.elapsed().as_micros();
            assert_eq!(staged.actor.state.items(), seat.actor.state.items());
            if pass >= 2 {
                freeze_times.push(freeze_us);
                published.push(publish_us);
                read.push(open_us);
                validation.push(validate_us);
            }
        }
        println!(
            "{}",
            json!({"case":"dense_nearby","visible":n,"bytes":size,"sha256":stamp,
            "samples":read.len(),"warmups":2,"debug_assertions":cfg!(debug_assertions),
            "freeze_median_us":median(&freeze_times),"freeze_us":freeze_times,
            "publish_median_us":median(&published),"open_median_us":median(&read),
            "validate_median_us":median(&validation),
            "publish_us":published,"open_us":read,"validate_us":validation})
        );
    }
}
