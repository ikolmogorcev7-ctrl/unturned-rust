use super::*;
use sha2::{Digest, Sha256};
use std::{fs, path::Path, sync::Arc};

fn key(id: u64) -> Key {
    Key {
        generation: [7; 32],
        kind: Kind::Model,
        id,
    }
}

fn entry(id: u64) -> Entry {
    Entry {
        key: key(id),
        format: "mesh-v1".into(),
        path: format!("{id}.bin").into(),
        bytes: 8,
        sha256: Sha256::digest(id.to_le_bytes()).into(),
    }
}

fn prepared(cache: &mut Cache, registry: &Registry, id: u64) -> Result<Arc<u64>, String> {
    cache.get_or_insert_with(registry, key(id), 8, |e| Ok((Arc::new(e.key.id), 8)))
}

#[test]
fn registry_is_offline_bounded_and_unambiguous() {
    let empty = Registry::new(vec![]).unwrap();
    assert!(empty.is_empty());
    assert!(Registry::new(vec![entry(9), entry(1), entry(9)]).is_err());
    for name in [
        "",
        "/",
        "../private",
        "file/..",
        "dir/./file",
        "dir//file",
        "x/",
        r"C:\x",
        r"\\server\share",
        "a:stream",
        "a\u{0}b",
        "folder./x",
        "a/.. /x",
    ] {
        let mut bad = entry(0);
        bad.path = name.into();
        assert!(Registry::new(vec![bad]).is_err(), "{name:?}");
    }
    for format in ["", " ", " wrong", "line\nbreak", &"z".repeat(129)] {
        let mut bad = entry(0);
        bad.format = format.into();
        assert!(Registry::new(vec![bad]).is_err());
    }
    let mut bad = entry(0);
    bad.bytes = 0;
    assert!(Registry::new(vec![bad]).is_err());
    let mut oversized = entry(1);
    oversized.path.reserve(MAX_METADATA_BYTES);
    assert!(Registry::new(vec![oversized]).is_err());
    assert!(
        Registry::new(vec![entry(0); MAX_ENTRIES + 1])
            .unwrap_err()
            .contains("too many")
    );
}

#[test]
fn aliases_share_prepared_slices_but_not_incompatible_types_formats_or_generations() {
    let first = entry(1);
    let mut alias = first.clone();
    alias.key.id = 2;
    alias.path = "alias".into();
    let mut other = first.clone();
    other.key.kind = Kind::Animation;
    let mut next = first.clone();
    next.key.generation = [8; 32];
    let mut format = first.clone();
    format.key.id = 3;
    format.format = "mesh-v2".into();
    let mut size = first.clone();
    size.key.id = 4;
    size.bytes += 1;
    let separate = [other.key, next.key, format.key, size.key];
    let registry = Registry::new(vec![size, next, other, alias, first, format]).unwrap();
    let mut cache = Cache::new(64);
    let original: Arc<[u8]> = Arc::from(1u64.to_le_bytes());
    let a = cache
        .get_or_insert_with(&registry, key(1), 8, |_| Ok((original.clone(), 8)))
        .unwrap();
    let b = cache
        .get_or_load::<[u8]>(
            &registry,
            key(2),
            Path::new("not-opened"),
            8,
            8,
            |_| panic!(),
        )
        .unwrap();
    assert!(Arc::ptr_eq(&original, &a) && Arc::ptr_eq(&a, &b));
    assert_eq!(
        cache
            .get_or_insert_with::<Vec<u8>>(&registry, key(2), 8, |_| panic!())
            .unwrap_err(),
        "resource type conflict"
    );
    assert_eq!(
        cache
            .get_or_load::<[u8]>(&registry, key(1), Path::new(""), 7, 8, |_| panic!())
            .unwrap_err(),
        "resource input limit exceeded"
    );
    assert!(
        cache
            .get_or_insert_with::<[u8]>(&registry, key(10), 8, |_| panic!())
            .is_err()
    );
    let s = cache.stats();
    assert_eq!(
        (
            s.bytes,
            s.high_water_bytes,
            s.entries,
            s.hits,
            s.misses,
            s.errors
        ),
        (8, 8, 1, 1, 1, 3)
    );
    assert_eq!((s.files, s.bytes_read, s.decodes, s.prepares), (0, 0, 0, 1));
    for k in separate {
        let other: Arc<[u8]> = cache
            .get_or_insert_with(&registry, k, 8, |_| Ok((original.to_vec().into(), 8)))
            .unwrap();
        assert!(!Arc::ptr_eq(&a, &other));
    }
    assert_eq!(cache.clear_unused(), 4);
    assert_eq!(cache.stats().bytes, 8);
    drop((a, b, original));
    assert_eq!(cache.clear_unused(), 1);
    let before = cache.stats();
    assert_eq!(cache.clear_unused(), 0);
    assert_eq!(cache.stats(), before);
}

#[test]
fn authenticated_misses_and_failures_preserve_previous_values() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut wrong_len = entry(3);
    wrong_len.bytes += 1;
    let registry = Registry::new(vec![entry(1), entry(2), wrong_len, entry(4)]).unwrap();
    fs::write(root.join("1.bin"), 1u64.to_le_bytes()).unwrap();
    fs::write(root.join("2.bin"), 0u64.to_le_bytes()).unwrap();
    fs::write(root.join("3.bin"), 3u64.to_le_bytes()).unwrap();
    let mut cache = Cache::with_staging(8, 17);
    let load = |cache: &mut Cache, id| {
        cache.get_or_load(&registry, key(id), root, 9, 8, |data| {
            let n = data.capacity();
            Ok((Arc::new(data), n))
        })
    };
    let old = load(&mut cache, 1).unwrap();
    assert_eq!(&**old, &1u64.to_le_bytes());
    drop(old);
    fs::remove_file(root.join("1.bin")).unwrap();
    assert!(load(&mut cache, 2).unwrap_err().contains("SHA-256"));
    assert!(load(&mut cache, 3).unwrap_err().contains("length mismatch"));
    assert!(load(&mut cache, 4).is_err());
    fs::write(root.join("4.bin"), 4u64.to_le_bytes()).unwrap();
    let err =
        cache.get_or_load::<Vec<u8>>(&registry, key(4), root, 8, 8, |_| Err("bad decoder".into()));
    assert_eq!(err.unwrap_err(), "bad decoder");
    for _ in 0..100 {
        assert_eq!(load(&mut cache, 1).unwrap().as_slice(), 1u64.to_le_bytes());
    }
    let s = cache.stats();
    assert_eq!((s.files, s.bytes_read, s.decodes, s.errors), (2, 16, 2, 4));
    assert_eq!(
        (s.hits, s.misses, s.entries, s.evictions, s.bytes),
        (100, 5, 1, 0, 8)
    );
}

#[cfg(unix)]
#[test]
fn package_symlink_cannot_escape_the_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("package");
    fs::create_dir(&root).unwrap();
    let outside = temp.path().join("outside");
    fs::write(&outside, 1u64.to_le_bytes()).unwrap();
    std::os::unix::fs::symlink(outside, root.join("1.bin")).unwrap();
    let registry = Registry::new(vec![entry(1)]).unwrap();
    let mut cache = Cache::new(8);
    let result = cache.get_or_load::<u64>(&registry, key(1), &root, 8, 8, |_| panic!());
    assert_eq!(result.unwrap_err(), "resource outside package");
}

#[test]
fn pinned_and_oversized_failures_are_transactional_and_overflow_safe() {
    let registry = Registry::new((1..=4).map(entry).collect()).unwrap();
    let mut cache = Cache::new(16);
    drop(prepared(&mut cache, &registry, 1).unwrap());
    let pinned = prepared(&mut cache, &registry, 2).unwrap();
    let weak = Arc::downgrade(&pinned);
    for size in [9, 16, 17, usize::MAX] {
        assert!(
            cache
                .get_or_insert_with(&registry, key(3), size, |_| Ok((Arc::new(3u64), size)))
                .is_err()
        );
    }
    assert_eq!(cache.stats().evictions, 0);
    assert_eq!(cache.stats().entries, 2);
    assert_eq!(*prepared(&mut cache, &registry, 1).unwrap(), 1);
    assert_eq!(cache.stats().hits, 1);
    drop(pinned);
    assert_eq!(cache.clear_unused(), 1);
    assert_eq!(*weak.upgrade().unwrap(), 2);
    drop(weak);
    assert_eq!(cache.clear_unused(), 1);
    let mut huge = Cache::new(usize::MAX);
    let active = huge
        .get_or_insert_with(&registry, key(1), usize::MAX, |_| {
            Ok((Arc::new(1u64), usize::MAX))
        })
        .unwrap();
    assert!(prepared(&mut huge, &registry, 2).is_err());
    assert_eq!(huge.stats().bytes, usize::MAX);
    drop(active);
    assert!(prepared(&mut huge, &registry, 2).is_ok());
    assert_eq!(huge.stats().bytes, 8);
    assert!(prepared(&mut Cache::new(0), &registry, 1).is_err());
}

#[test]
fn lru_skips_pins_and_clear_is_repeatable() {
    let registry = Registry::new((1..=4).map(entry).collect()).unwrap();
    let mut cache = Cache::new(24);
    let fixed = cache.stats().metadata_bytes;
    for _ in 0..100 {
        let pinned = prepared(&mut cache, &registry, 1).unwrap();
        for id in [2, 3, 2, 4, 2] {
            drop(prepared(&mut cache, &registry, id).unwrap());
        }
        assert_eq!(*pinned, 1);
        assert_eq!(cache.clear_unused(), 2);
        drop(pinned);
        assert_eq!(cache.clear_unused(), 1);
        assert_eq!(cache.stats().metadata_bytes, fixed);
    }
    let s = cache.stats();
    assert_eq!((s.bytes, s.entries, s.high_water_bytes), (0, 0, 24));
    assert_eq!(
        (s.misses, s.hits, s.evictions, s.prepares, s.errors),
        (400, 200, 400, 400, 0)
    );
}

#[test]
fn large_table_and_small_payloads_keep_both_metadata_bounds() {
    let registry = Registry::new((0..MAX_ENTRIES as u64).rev().map(entry).collect()).unwrap();
    assert_eq!(registry.len(), MAX_ENTRIES);
    assert!(registry.metadata_bytes() <= MAX_METADATA_BYTES);
    let mut cache = Cache::new(8 * MAX_ENTRIES);
    for id in 0..MAX_ENTRIES as u64 {
        assert_eq!(*prepared(&mut cache, &registry, id).unwrap(), id);
    }
    let last = MAX_ENTRIES as u64 - 1;
    let before = cache.stats();
    let dir = tempfile::tempdir().unwrap();
    let row = registry.get(key(last)).unwrap();
    let path = dir.path().join(&row.path);
    fs::write(&path, last.to_le_bytes()).unwrap();
    for _ in 0..100 {
        let direct =
            crate::character_cpu::read_input(&path, "synthetic", 8, Some(row.sha256)).unwrap();
        let cached = cache
            .get_or_load::<u64>(&registry, key(last), dir.path(), 8, 8, |_| panic!())
            .unwrap();
        assert_eq!(cached.to_le_bytes(), direct.as_slice());
    }
    let s = cache.stats();
    assert_eq!(s.hits, 100);
    assert_eq!(s.misses, MAX_ENTRIES as u64);
    assert_eq!(s.entries as u64 + s.evictions, MAX_ENTRIES as u64);
    assert!(s.metadata_bytes <= MAX_METADATA_BYTES);
    assert_eq!(s.bytes, s.entries * 8);
    assert_eq!(before, Stats { hits: 0, ..s });
    eprintln!(
        "synthetic rows={} registry={} cache={s:?}",
        registry.len(),
        registry.metadata_bytes()
    );
    // Even zero-cost prepared values in a second generation must compete
    // for the same index budget. Long interpretation keys add pressure.
    let mut extra = Vec::new();
    for id in 0..1024 {
        let mut row = entry(id);
        row.key.generation = [8; 32];
        row.format = "x".repeat(128).into();
        extra.push(row);
    }
    let next = Registry::new(extra).unwrap();
    for id in 0..1024 {
        let k = Key {
            generation: [8; 32],
            ..key(id)
        };
        drop(
            cache
                .get_or_insert_with(&next, k, 0, |_| Ok((Arc::new(()), 0)))
                .unwrap(),
        );
    }
    let after = cache.stats();
    assert!(after.entries <= MAX_ENTRIES);
    assert!(after.metadata_bytes <= MAX_METADATA_BYTES);
    assert!(after.evictions >= 1024);
    assert_eq!(after.bytes, (after.entries - 1024) * 8);
    assert_eq!(after.evictions as usize + after.entries, MAX_ENTRIES + 1024);
    eprintln!("synthetic after zero-cost inserts {after:?}");
    assert_eq!(cache.clear_unused(), after.entries);
    assert_eq!(cache.stats().bytes, 0);
}

#[test]
fn separate_staging_limit_prevents_io_or_publication_without_losing_a_hit() {
    let root = tempfile::tempdir().unwrap();
    let registry = Registry::new(vec![entry(1), entry(2)]).unwrap();
    fs::write(root.path().join("2.bin"), 2u64.to_le_bytes()).unwrap();
    let load = |cache: &mut Cache| {
        cache.get_or_load(&registry, key(2), root.path(), 8, 8, |v| {
            Ok((Arc::new(v), 8))
        })
    };
    let mut tiny = Cache::with_staging(8, 7);
    assert!(load(&mut tiny).is_err());
    assert_eq!(tiny.stats().files, 0);
    let mut constrained = Cache::with_staging(8, 15);
    drop(prepared(&mut constrained, &registry, 1).unwrap());
    assert!(load(&mut constrained).is_err());
    assert_eq!(constrained.stats().evictions, 0);
    assert_eq!(
        (constrained.stats().files, constrained.stats().decodes),
        (0, 0)
    );
    assert!(
        constrained
            .get_or_insert_with::<u64>(&registry, key(2), 16, |_| panic!("over budget"))
            .is_err()
    );
    assert!(
        constrained
            .get_or_insert_with(&registry, key(2), 4, |_| Ok((Arc::new(2u64), 8)))
            .is_err()
    );
    assert_eq!(constrained.stats().entries, 1);
    assert_eq!(constrained.stats().evictions, 0);

    drop(prepared(&mut constrained, &registry, 1).unwrap());
    assert_eq!(constrained.stats().hits, 1);
    let mut exact = Cache::with_staging(8, 16);
    drop(prepared(&mut exact, &registry, 1).unwrap());
    drop(load(&mut exact).unwrap());
    assert_eq!(
        (
            exact.stats().staging_peak,
            exact.stats().peak_with_candidate
        ),
        (16, 24)
    );
}
