use super::*;

impl Package {
    fn install(&self, ids: &[u16]) -> Result<HeldBank> {
        let (path, hash) = self.write_index();
        HeldBank::for_install(&path, &hash, ids)
    }
}

#[test]
fn shared_header_keeps_individual_bindings_and_identical_rest() {
    let mut f = fixture();
    let mut other = f.index["items"][0].clone();
    other["id"] = json!(80);
    other["guid"] = json!("8".repeat(32));
    other["instance_name"] = json!("Other");
    other["actions"][0]["bindings"][0] = Value::Null;
    f.index["items"].as_array_mut().unwrap().push(other);
    let mut p = f.write();
    let full = p.load(None).unwrap();
    let lean = p.install(&[80, 77]).unwrap();
    assert_eq!(lean.usage().files, full.usage().files);
    assert_eq!(lean.usage().clips, 1);
    assert!(lean.usage().retained_bytes < full.usage().retained_bytes);
    let shared = &lean.item(77).unwrap().actions()[0].clip;
    for id in [77, 80] {
        let source = full.item(id).unwrap();
        let item = lean.item(id).unwrap();
        let action = item.action(Action::Use).unwrap();
        assert!(Arc::ptr_eq(shared, &action.clip));
        assert_eq!(action.bindings(), source.actions()[0].bindings());
        assert_eq!(action.track_path(0), source.actions()[0].track_path(0));
        assert_eq!(action.track_path(1), None);
        let mut a = [[0.; 3]; 6];
        let mut b = a;
        source.sample(Action::Rest, 0., &mut a).unwrap();
        item.sample(Action::Rest, 0., &mut b).unwrap();
        assert_eq!(a, b);
        assert!(matches!(
            item.sample(Action::Use, 0., &mut b),
            Err(Error::Unavailable(Action::Use))
        ));
        assert_eq!(a, b);
    }
    p.index["items"][1]["actions"][0]["bindings"][0] = json!(0);
    assert!(p.install(&[77, 80]).is_err());
    assert!(p.install(&[77]).is_ok());
}

#[test]
fn disabled_and_empty_tracks_are_checked_without_becoming_playable() {
    let mut f = fixture();
    f.index["items"][0]["actions"][0]["enabled"] = json!(false);
    let mut p = f.write();
    let bank = p.install(&[77]).unwrap();
    let item = bank.item(77).unwrap();
    assert!(item.action(Action::Use).is_none());
    assert_eq!(item.actions()[0].bindings(), [Some(0)]);
    p.index["items"][0]["actions"][0]["bindings"][0] = Value::Null;
    assert!(p.install(&[77]).is_err());
    let mut f = fixture();
    f.index["items"][0]["actions"][0]["bindings"] = json!([]);
    f.clip["tracks"] = json!([]);
    f.clip["times_s"] = json!([]);
    let p = f.write();
    let mut out = [[42.; 3]; 6];
    let lean = p.install(&[77]).unwrap();
    assert!(lean.sample(77, Action::Use, 2., &mut out).is_err());
    assert_eq!(out, [[42.; 3]; 6]);
    p.load(None)
        .unwrap()
        .sample(77, Action::Use, 2., &mut out)
        .unwrap();
}

#[test]
fn late_corruption_and_second_lod_are_not_skipped() {
    let mut f = fixture();
    f.index["items"][0]["actions"][0]["enabled"] = json!(false);
    f.clip["tracks"][0]["s"]["keys"][2][2][0] = json!(1000);
    let p = f.write();
    assert!(p.install(&[77]).is_err());
    let mut f = fixture();
    f.model["nodes"][3]["mesh"] = json!("f".repeat(32));
    assert!(f.write().install(&[77]).is_err());
    let p = fixture().write();
    let path = p.dir.path().join(format!("clips/{CLIP}.json"));
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 1;
    fs::write(&path, bytes).unwrap();
    assert!(p.install(&[77]).is_err());
}

// Exercise real authenticated files, not a mock loader. All 512 definitions
// share one model, a second LOD and a TRS clip but keep individual bindings.
fn shared_templates(n: u16) -> Package {
    let mut f = fixture();
    let mut rows = Vec::new();
    for id in (1..=n).rev() {
        let mut item = f.index["items"][0].clone();
        item["id"] = json!(id);
        item["guid"] = json!(format!("{id:032x}"));
        if id % 2 == 0 {
            item["instance_name"] = json!("Other");
            item["actions"][0]["bindings"][0] = Value::Null;
        }
        rows.push(item);
    }
    f.index["items"] = Value::Array(rows);
    f.write()
}

#[test]
fn full_template_limit_transfers_only_predictions_and_never_rereads_index() {
    use crate::held_parts::cache::{HeldLoader, Seed};
    let p = shared_templates(512);
    let (path, hash) = p.write_index();
    let ids: Vec<_> = (1..=512).rev().collect();
    let seed = Seed::read(&path, &hash, &ids, [Some(511), Some(512)]).unwrap();
    let bank = seed.bank();
    let usage = bank.usage();
    assert_eq!(
        (usage.files, usage.clips, usage.models, usage.meshes),
        (5, 1, 1, 1)
    );
    assert_eq!(bank.items().len(), 512);
    for item in bank.items() {
        let action = item.action(Action::Use).unwrap();
        assert_eq!(
            action.bindings(),
            [if item.id % 2 == 0 { None } else { Some(0) }]
        );
        assert!(Arc::ptr_eq(
            &action.clip,
            &bank.items()[0].actions()[0].clip
        ));
    }
    drop(p);
    let mut io = HeldLoader::from_install(seed, 2 << 20).unwrap();
    let before = io.idle_stats().unwrap();
    assert_eq!(before.items, 2);
    assert!(io.try_resident(1).unwrap().is_none());
    let mut a = [[0.; 3]; 6];
    let mut b = a;
    for (id, dst) in [(511, &mut a), (512, &mut b)] {
        let lease = io.try_resident(id).unwrap().unwrap();
        assert_eq!(lease.generation(), hash);
        lease.item().sample(Action::Use, 1., dst).unwrap();
    }
    assert_ne!(a, b);
    let end = io.idle_stats().unwrap();
    assert_eq!(
        (end.files, end.bytes_read, end.decodes),
        (before.files, before.bytes_read, before.decodes)
    );
    assert_eq!((end.misses, end.hits), (0, 2));
    assert!(end.high_water_bytes <= end.budget);
    println!("seed512 {usage:?} {end:?}");
    io.shutdown().unwrap();
}

#[test]
fn startup_pressure_releases_less_likely_first_and_checks_unpredicted_dependencies() {
    use crate::held_parts::cache::{HeldLoader, Seed};
    let mut p = shared_templates(3);
    let (path, hash) = p.write_index();
    let load = |hints, budget| {
        HeldLoader::from_install(Seed::read(&path, &hash, &[1, 2, 3], hints).unwrap(), budget)
    };
    let one = load([Some(3), Some(3)], 2 << 20)
        .unwrap()
        .idle_stats()
        .unwrap();
    assert_eq!(one.items, 1);
    let hints = [Some(3), Some(1)];
    let mut limited = load(hints, one.resident_bytes).unwrap();
    assert!(limited.try_resident(1).unwrap().is_none());
    assert!(limited.try_resident(3).unwrap().is_some());
    assert_eq!(
        limited.idle_stats().unwrap().resident_bytes,
        one.resident_bytes
    );
    let empty = load(hints, one.fixed_bytes).unwrap().idle_stats().unwrap();
    assert_eq!((empty.items, empty.high_water_bytes), (0, one.fixed_bytes));
    assert!(matches!(
        load(hints, one.fixed_bytes - 1),
        Err(Error::CacheBudget { .. })
    ));
    assert!(Seed::read(&path, &hash, &[1, 2, 1], hints).is_err());
    assert!(Seed::read(&path, &hash, &[1, 2, 4], hints).is_err());
    p.index["items"][1]["actions"][0]["bindings"][0] = json!(0);
    let (path, hash) = p.write_index();
    assert!(Seed::read(&path, &hash, &[1, 2, 3], hints).is_err());
    assert!(shared_templates(513).load(None).is_err());
}

#[test]
fn a_cold_clip_never_inherits_a_header_in_the_playback_pool() {
    use crate::held_parts::cache::{HeldLoader, Reply, Seed};
    let p = fixture().write();
    let (path, hash) = p.write_index();
    let reference = Seed::reference(&path, &hash, &[77]).unwrap();
    let seed = Seed::read(&path, &hash, &[77], [None, Some(500)]).unwrap();
    assert!(seed.bank().usage().retained_bytes < reference.bank().usage().retained_bytes);
    let mut io = HeldLoader::from_install(seed, 2 << 20).unwrap();
    // The dependency files are available but reopening the index would fail.
    fs::write(&path, b"invalid").unwrap();
    assert_eq!(io.idle_stats().unwrap().items, 0);
    io.try_request(77).unwrap();
    let start = std::time::Instant::now();
    loop {
        if let Some(reply) = io.poll().unwrap() {
            let Reply::Ready(l, stats) = reply else {
                panic!("expected a model")
            };
            assert_eq!(stats.files, 5);
            l.item().sample(Action::Use, 2., &mut [[0.; 3]; 6]).unwrap();
            break;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::yield_now()
    }
}
