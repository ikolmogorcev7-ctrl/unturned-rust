use super::*;
use crate::held_parts::cache::{HeldLoader, Lease, Reply, Stats};
use std::time::{Duration, Instant};

const BUDGET: usize = 1 << 20;

fn shared() -> Package {
    let mut f = fixture();
    for id in [79, 78] {
        let mut i = f.index["items"][0].clone();
        i["id"] = json!(id);
        i["guid"] = json!(format!("{id:032x}"));
        f.index["items"].as_array_mut().unwrap().push(i);
    }
    f.write()
}

fn io(s: Stats) -> (u64, u64, u64) {
    (s.files, s.bytes_read, s.decodes)
}

#[test]
fn shared_hot_hit_and_release_after_last_consumer() {
    let package = shared();
    let (path, hash) = package.write_index();
    let mut c = HeldBank::open_cache(&path, &hash, BUDGET).unwrap();
    let a = c.request(77).unwrap();
    let before = c.stats();
    assert_eq!((before.files, before.decodes), (5, 4));
    drop(package);
    let b = c.request(77).unwrap();
    let other = c.request(78).unwrap();
    assert!(std::ptr::eq(a.item(), b.item()));
    assert!(Arc::ptr_eq(&a.item().model, &other.item().model));
    assert!(Arc::ptr_eq(
        &a.item().actions[0].clip,
        &other.item().actions[0].clip
    ));
    assert_eq!(io(before), io(c.stats()));
    assert_eq!(a.generation(), hash);
    let mesh = a.item().parts()[0].mesh.clone();
    let frame = a.clone();
    drop((a, b, other));
    c.trim();
    assert_eq!((c.stats().pinned, c.stats().items), (1, 1));
    assert_eq!(c.stats().resident_bytes, before.resident_bytes);
    drop(frame);
    c.trim();
    assert_eq!(c.stats().items, 0);
    assert!(c.stats().resident_bytes > before.fixed_bytes);
    drop(mesh);
    c.trim();
    assert_eq!(c.stats().resident_bytes, before.fixed_bytes);
}

#[test]
fn exact_budget_pin_refusal_and_lru() {
    let package = shared();
    let (path, hash) = package.write_index();
    let open = |n| HeldBank::open_cache(&path, &hash, n);
    let mut c = open(BUDGET).unwrap();
    let fixed = c.stats().fixed_bytes;
    drop(c.request(77).unwrap());
    let one = c.stats().resident_bytes;
    drop(c.request(78).unwrap());
    let two = c.stats().resident_bytes;
    assert!(matches!(open(usize::MAX), Err(Error::CacheBudget { .. })));
    assert!(matches!(open(fixed - 1), Err(Error::CacheBudget { .. })));
    let mut small = open(one - 1).unwrap();
    assert!(matches!(small.request(77),Err(Error::CacheBudget{needed,..}) if needed==one));
    assert_eq!(small.stats().resident_bytes, fixed);
    let mut c = open(two).unwrap();
    let a = c.request(77).unwrap();
    let b = c.request(78).unwrap();
    let pinned = c.stats();
    assert_eq!(pinned.pinned, 2);
    assert!(
        matches!(c.request(79),Err(Error::CacheBudget{needed,limit}) if limit==two && needed>two)
    );
    assert!(matches!(c.request(0), Err(Error::MissingItem(0))));
    assert_eq!(c.stats().resident_bytes, two);
    assert_eq!(c.stats().evictions, 0);
    drop((a, b));
    // Touch 77 again. Only the older entry (78) may be evicted.
    drop(c.request(77).unwrap());
    let active = c.request(79).unwrap();
    assert_eq!(c.stats().evictions, 1);
    drop(c.request(77).unwrap());
    assert_eq!(c.stats().hits, 2);
    drop(c.request(78).unwrap());
    assert_eq!(c.stats().evictions, 2);
    assert!(std::ptr::eq(active.item(), c.request(79).unwrap().item()));
    assert_eq!(c.stats().high_water_bytes, two);
    assert_eq!(io(c.stats()), io(pinned));
}

#[test]
fn selective_corruption_isolated_and_full_audit_preserved() {
    let mut p = shared();
    let key = "9".repeat(32);
    let file = format!("models/{key}.json");
    p.index["models"][&key] = p.index["models"][MODEL].clone();
    p.index["models"][&key]["file"] = json!(file);
    p.index["items"][1]["model"] = json!(key);
    p.index["items"][2]["actions"][0]["bindings"][0] = Value::Null;
    let original = fs::read(p.dir.path().join(format!("models/{MODEL}.json"))).unwrap();
    let mut corrupt = original.clone();
    corrupt[0] ^= 1;
    fs::write(p.dir.path().join(&file), corrupt).unwrap();
    let (path, hash) = p.write_index();
    let mut c = HeldBank::open_cache(&path, &hash, BUDGET).unwrap();
    let a = c.request(77).unwrap();
    let clean = c.stats();
    assert!(p.load(Some(&[77])).is_ok());
    assert!(p.load(None).is_err());
    assert!(matches!(c.request(79), Err(Error::Invalid(_))));
    assert!(matches!(
        c.request(78),
        Err(Error::Invalid("held binding mismatch"))
    ));
    assert_eq!(c.stats().resident_bytes, clean.resident_bytes);
    assert!(std::ptr::eq(a.item(), c.request(77).unwrap().item()));
    fs::write(p.dir.path().join(file), original).unwrap();
    let other = c.request(79).unwrap();
    assert_eq!(c.stats().decodes, clean.decodes + 1);
    assert!(Arc::ptr_eq(
        &a.item().parts()[0].mesh,
        &other.item().parts()[0].mesh
    ));
    assert!(p.load(None).is_err());
}

// Waiting is restricted to tests. The frame loop polls once and keeps drawing.
fn wait(w: &mut HeldLoader) -> Result<Reply> {
    let start = Instant::now();
    loop {
        if let Some(reply) = w.poll()? {
            return Ok(reply);
        }
        assert!(start.elapsed() < Duration::from_secs(120));
        std::thread::yield_now();
    }
}
fn request(w: &mut HeldLoader, id: u16) -> (Lease, Stats) {
    w.try_request(id).unwrap();
    let Reply::Ready(l, s) = wait(w).unwrap() else {
        panic!("expected a model")
    };
    assert_eq!(l.item().id, id);
    (l, s)
}

#[test]
fn worker_backpressure_failed_reopen_and_generation_change() {
    let mut p = shared();
    let (path, hash) = p.write_index();
    let mut w = HeldLoader::spawn().unwrap();
    assert!(w.poll().unwrap().is_none());
    w.try_request(77).unwrap();
    assert!(matches!(wait(&mut w), Err(Error::Invalid(_))));
    w.try_open(path.clone(), hash.clone(), BUDGET).unwrap();
    assert!(w.busy());
    assert!(matches!(w.try_request(77), Err(Error::Busy)));
    assert!(matches!(w.try_resident(77), Err(Error::Busy)));
    assert!(w.idle_stats().is_none());
    assert!(matches!(wait(&mut w), Ok(Reply::Opened(_))));
    assert!(!w.busy());
    let (active, first) = request(&mut w, 77);
    w.try_trim().unwrap();
    assert!(matches!(wait(&mut w),Ok(Reply::Trimmed(s)) if s.pinned==1));
    w.try_open(path.clone(), hash.clone(), BUDGET).unwrap();
    assert!(matches!(wait(&mut w), Err(Error::InUse)));
    assert_eq!(active.generation(), hash);
    drop(active);
    w.try_open(path.clone(), "0".repeat(64), BUDGET).unwrap();
    assert!(matches!(wait(&mut w), Err(Error::Invalid(_))));
    w.try_open(path.clone(), hash.clone(), 1).unwrap();
    assert!(matches!(wait(&mut w), Err(Error::CacheBudget { .. })));
    w.try_request(900).unwrap();
    assert!(matches!(wait(&mut w), Err(Error::MissingItem(900))));
    assert!(w.try_resident(78).unwrap().is_none());
    let a = w.try_resident(77).unwrap().unwrap();
    let s = w.idle_stats().unwrap();
    assert_eq!(s.hits, first.hits + 1);
    assert_eq!(io(first), io(s));
    assert_eq!(a.generation(), hash);
    let texture = a.item().parts()[0].material.texture.clone().unwrap();
    drop(a);
    w.try_open(path, hash.clone(), BUDGET).unwrap();
    assert!(matches!(wait(&mut w), Err(Error::InUse)));
    let (unchanged, after) = request(&mut w, 77);
    assert_eq!(io(s), io(after));
    assert_eq!(s.evictions, after.evictions);
    drop((texture, unchanged));
    p.index["items"][0]["inertia"] = json!(true);
    let (path, next) = p.write_index();
    assert_ne!(hash, next);
    w.try_open(path, next.clone(), BUDGET).unwrap();
    assert!(matches!(wait(&mut w),Ok(Reply::Opened(s)) if s.items==0 && s.files==1));
    let (a, _) = request(&mut w, 77);
    assert_eq!(a.generation(), next);
    assert!(a.item().inertia);
    w.try_request(78).unwrap();
    w.shutdown().unwrap();
    assert_eq!(a.item().id, 77);
}

#[test]
fn early_return_joins_real_worker_with_pending_success_or_error() {
    fn leave(mut w: HeldLoader, id: u16) -> Result<()> {
        w.try_request(id)?;
        // Force an early return without polling, even if a reply is ready.
        w.try_trim()?;
        Ok(())
    }

    let p = shared();
    let (path, hash) = p.write_index();
    for id in [78, 999] {
        let mut w = HeldLoader::spawn().unwrap();
        w.try_open(path.clone(), hash.clone(), BUDGET).unwrap();
        assert!(matches!(wait(&mut w), Ok(Reply::Opened(_))));
        let (a, _) = request(&mut w, 77);
        let mesh = Arc::downgrade(&a.item().parts()[0].mesh);
        drop(a);
        assert!(mesh.upgrade().is_some());
        assert!(matches!(leave(w, id), Err(Error::Busy)));
        assert!(mesh.upgrade().is_none(), "worker still owns the cache");
    }
}

#[test]
fn candidate_generation_must_supply_a_model_before_switching() {
    // A valid new index alone cannot guarantee valid model bytes.
    let live = fixture().write();
    let (path, hash) = live.write_index();
    let mut serving = HeldLoader::spawn().unwrap();
    serving.try_open(path, hash.clone(), BUDGET).unwrap();
    assert!(matches!(wait(&mut serving), Ok(Reply::Opened(_))));
    let (a, before) = request(&mut serving, 77);
    let mut changed = fixture();
    changed.index["items"][0]["inertia"] = json!(true);
    let candidate = changed.write();
    let (path, new_hash) = candidate.write_index();
    fs::write(
        candidate.dir.path().join(format!("textures/{IMAGE}.rgba")),
        [0; 4],
    )
    .unwrap();
    assert_ne!(hash, new_hash);
    let mut trial = HeldLoader::spawn().unwrap();
    trial.try_open(path, new_hash, BUDGET).unwrap();
    assert!(matches!(wait(&mut trial), Ok(Reply::Opened(_))));
    trial.try_request(77).unwrap();
    assert!(matches!(wait(&mut trial), Err(Error::Invalid(_))));
    trial.shutdown().unwrap();
    let (b, after) = request(&mut serving, 77);
    assert_eq!(b.generation(), hash);
    assert!(std::ptr::eq(a.item(), b.item()));
    assert_eq!(io(before), io(after));
    serving.shutdown().unwrap();
}

fn timings(name: &str, mut times: Vec<u128>) {
    times.sort_unstable();
    println!(
        "{name} ns p50={} p95={} max={} total={}",
        times[49],
        times[94],
        times[99],
        times.iter().sum::<u128>()
    );
}

fn same_model(a: &HeldItem, b: &HeldItem) -> usize {
    assert_eq!(
        (a.id, &a.guid, &a.instance_name, a.hook, a.inertia),
        (b.id, &b.guid, &b.instance_name, b.hook, b.inertia)
    );
    assert_eq!(a.vertex_count(), b.vertex_count());
    assert_eq!(a.parts().len(), b.parts().len());
    for (x, y) in a.parts().iter().zip(b.parts()) {
        assert_eq!((x.node, x.first_vertex), (y.node, y.first_vertex));
        let (m, n) = (&x.mesh, &y.mesh);
        assert_eq!(
            (&m.vertices, &m.uv, &m.colors_unorm8, &m.indices),
            (&n.vertices, &n.uv, &n.colors_unorm8, &n.indices)
        );
        let (m, n) = (&x.material, &y.material);
        assert_eq!(
            (&m.shader, m.color, m.scale, m.offset, m.mode, m.cutoff),
            (&n.shader, n.color, n.scale, n.offset, n.mode, n.cutoff)
        );
        let pixels = |t: &Texture| {
            (
                t.width,
                t.height,
                t.srgb,
                t.mipmaps,
                t.filter_mode,
                t.wrap_u,
                t.wrap_v,
            )
        };
        assert_eq!(
            m.texture.as_deref().map(pixels),
            n.texture.as_deref().map(pixels)
        );
        assert_eq!(
            m.texture.as_ref().map(|t| &t.rgba),
            n.texture.as_ref().map(|t| &t.rgba)
        );
    }
    let mut lhs = vec![[0.; 3]; a.vertex_count()];
    let mut rhs = lhs.clone();
    let mut sample = |action, tick| {
        let p = a.sample_pose(action, tick, &mut lhs).unwrap();
        let q = b.sample_pose(action, tick, &mut rhs).unwrap();
        assert_eq!(lhs, rhs);
        assert_eq!(p.root, q.root);
        let particle = |v: ParticlePose| (v.hook_from_node, v.rotation);
        assert_eq!(p.particle.map(particle), q.particle.map(particle));
    };
    sample(Action::Rest, 0.);
    let mut poses = 1;
    assert_eq!(a.actions().len(), b.actions().len());
    for (x, y) in a.actions().iter().zip(b.actions()) {
        assert_eq!(
            (
                x.action,
                x.slot,
                x.duration_ticks,
                x.enabled,
                x.clip_path_id,
                x.bindings()
            ),
            (
                y.action,
                y.slot,
                y.duration_ticks,
                y.enabled,
                y.clip_path_id,
                y.bindings()
            )
        );
        for i in 0..x.bindings().len() {
            assert_eq!(x.track_path(i), y.track_path(i));
        }
        if x.enabled {
            let end = f64::from(x.duration_ticks);
            for t in [0., end * 0.5 + 0.25, end] {
                sample(x.action, t);
                poses += 1;
            }
        }
    }
    poses
}

#[test]
#[ignore = "local authenticated 170-item held catalog, CPU only"]
fn local_cache_workload() {
    let path = std::path::PathBuf::from(std::env::var_os("GPU061_HELD").unwrap()).join("held.json");
    let hash = LOCAL_HELD_HASH;
    let start = Instant::now();
    let full = HeldBank::load(&path, hash, None).unwrap();
    let usage = full.usage();
    println!(
        "full us={} decodes={} {usage:?}",
        start.elapsed().as_micros(),
        usage.files - usage.textures
    );
    assert_eq!(full.items().len(), 170);
    for id in [1931, 79, 1931] {
        let start = Instant::now();
        let old = HeldBank::load(&path, hash, Some(&[id])).unwrap();
        let u = old.usage();
        println!(
            "single {id} us={} decodes={} {u:?}",
            start.elapsed().as_micros(),
            u.files - u.textures
        );
        same_model(full.item(id).unwrap(), old.item(id).unwrap());
    }

    let switches = || [79, 1931].into_iter().cycle().take(100);
    let mut times = Vec::new();
    let mut totals = (0, 0, 0);
    for id in switches() {
        let start = Instant::now();
        let single = HeldBank::load(&path, hash, Some(&[id])).unwrap();
        times.push(start.elapsed().as_nanos());
        let u = single.usage();
        totals.0 += u.files;
        totals.1 += u.bytes_read;
        totals.2 += u.files - u.textures;
    }
    println!("single totals {totals:?}");
    timings("100 singles", times);

    let start = Instant::now();
    let mut w = HeldLoader::spawn().unwrap();
    w.try_open(path.clone(), hash.into(), 32 << 20).unwrap();
    let Reply::Opened(open) = wait(&mut w).unwrap() else {
        panic!()
    };
    println!("open us={} {open:?}", start.elapsed().as_micros());
    let mut current = None;
    let mut warm = open;
    for id in [1931, 79, 1931] {
        let start = Instant::now();
        let (l, s) = request(&mut w, id);
        println!("request {id} us={} {s:?}", start.elapsed().as_micros());
        if s.hits > 0 {
            assert_eq!(io(s), io(warm));
        }
        same_model(full.item(id).unwrap(), l.item());
        current = Some(l);
        warm = s;
    }
    assert_eq!((warm.hits, warm.misses, warm.items), (1, 2, 2));
    let mut times = Vec::new();
    for id in switches() {
        let start = Instant::now();
        let (l, s) = request(&mut w, id);
        times.push(start.elapsed().as_nanos());
        assert_eq!(s.pinned, 2);
        assert_eq!(io(s), io(warm));
        assert_eq!(s.resident_bytes, warm.resident_bytes);
        current = Some(l);
    }
    timings("100 hits", times);
    // Rebuild the CPU consumer twice while the frame holds a lease.
    for _ in 0..2 {
        let previous = current.take().unwrap();
        let start = Instant::now();
        let (l, s) = request(&mut w, 1931);
        println!("rebind ns={} {s:?}", start.elapsed().as_nanos());
        assert!(std::ptr::eq(previous.item(), l.item()));
        assert_eq!(io(s), io(warm));
        current = Some(l);
    }
    drop(current);
    let mut poses = 0;
    let mut all = warm;
    for a in full.items() {
        let (l, s) = request(&mut w, a.id);
        poses += same_model(a, l.item());
        all = s;
    }
    assert_eq!(all.items, full.items().len());
    assert_eq!(all.evictions, 0);
    assert_eq!(
        io(all),
        (
            usage.files as u64,
            usage.bytes_read as u64,
            (usage.files - usage.textures) as u64
        )
    );
    println!("all {poses} poses {all:?}");
    w.try_trim().unwrap();
    let Reply::Trimmed(s) = wait(&mut w).unwrap() else {
        panic!()
    };
    assert_eq!((s.resident_bytes, s.items, s.pinned), (s.fixed_bytes, 0, 0));
    w.shutdown().unwrap();
    // Two actual worker restarts with a smaller, measured budget.
    for _ in 0..2 {
        let start = Instant::now();
        let mut w = HeldLoader::spawn().unwrap();
        w.try_open(path.clone(), hash.into(), warm.resident_bytes)
            .unwrap();
        assert!(matches!(wait(&mut w), Ok(Reply::Opened(_))));
        let (a, _) = request(&mut w, 1931);
        let (b, s) = request(&mut w, 79);
        println!("restart us={} {s:?}", start.elapsed().as_micros());
        assert_eq!(io(s), io(warm));
        assert_eq!(s.resident_bytes, warm.resident_bytes);
        assert_eq!(s.pinned, 2);
        drop((a, b));
        w.shutdown().unwrap();
    }
}

#[test]
fn rejected_large_candidate_preserves_a_reusable_shared_entry() {
    let mut p = shared();
    p.index["items"][1]["instance_name"] = json!("a_longer_name_for_the_new_candidate");
    p.index["items"][1]["actions"][0]["bindings"][0] = json!(null);
    let (path, hash) = p.write_index();
    let mut cache = HeldBank::open_cache(&path, &hash, BUDGET).unwrap();
    drop(cache.request(77).unwrap());
    let active = cache.request(78).unwrap();
    let before = cache.stats();
    drop((active, cache));
    let mut cache = HeldBank::open_cache(&path, &hash, before.resident_bytes).unwrap();
    drop(cache.request(77).unwrap());
    let active = cache.request(78).unwrap();
    assert!(matches!(cache.request(79), Err(Error::CacheBudget { .. })));
    assert_eq!(cache.stats().evictions, 0);
    assert_eq!(cache.stats().items, 2);
    assert!(cache.stats().peak_with_candidate > before.resident_bytes);
    assert!(cache.stats().peak_with_input >= cache.stats().peak_with_candidate);
    assert!(cache.stats().staging_peak > 0);
    drop(cache.request(77).unwrap());
    assert_eq!(cache.stats().hits, 1);
    assert_eq!(active.item().id, 78);
}
