//! Opt-in CPU example on four members of the existing catalogue-062.
//! No exports or banks are built. Test-specific format checks are not a
//! substitute for production loaders or for their synchronous startup audit.
use super::*;
use crate::character_cpu::{open_regular, parse_generation, read_input};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{env, io::Read, path::Path, sync::Arc, time::Instant};

const HELD: &str = "0e89c15afd6dad4a0705036fa4970374ff2cf873aea2249e8b802663cb3aa60f";
const AUDIO: &str = "4e57828eaebf8b4351375017a700bfaee72815626d72d0b866a401900d5587bf";
// CONTENT-052 clip 0, not the digest of the full PCM.
const CLIP: &str = "9042ebb23e26062077918f333c76c0f532c05d2881b9864f8b023c078aa0c625";
const CYCLES: usize = 100;

fn manifest(path: &Path, hash: &str) -> Value {
    let json = read_input(
        path,
        "profile",
        512 * 1024,
        Some(parse_generation(hash).unwrap()),
    )
    .unwrap();
    serde_json::from_slice(&json).unwrap()
}

fn inputs(root: &Path) -> Vec<Entry> {
    let base = Path::new("normal/held");
    let held = manifest(&root.join(base).join("held.json"), HELD);
    let sound = manifest(&root.join("interactions-183.json"), AUDIO);
    let item = held["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == 13)
        .unwrap();
    let model = &held["models"][item["model"].as_str().unwrap()];
    let equip = &item["actions"][0];
    assert_eq!(equip["name"], "Equip");
    let animation = &held["clips"][equip["clip"].as_str().unwrap()];
    let material = &held["materials"]["2f8ac42df4757e84fbf5d9a3d489dcc0"];
    let texture = &held["textures"][material["texture"].as_str().unwrap()];
    assert_eq!(texture["width"], 32);
    assert_eq!(texture["height"], 32);
    let binding = sound["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == 13)
        .unwrap();
    assert_eq!(binding["inventory"], 0);
    assert_eq!(sound["definitions"][0]["clips"][0], 0);
    let clip = &sound["clips"][0];
    assert_eq!(clip["frames"], 20081);
    assert_eq!(clip["sample_rate"], 48000);
    assert_eq!(clip["channels"], 1);
    let row = |kind, format: &str, r: &Value| Entry {
        key: Key {
            generation: parse_generation(HELD).unwrap(),
            kind,
            id: 13,
        },
        format: format.into(),
        bytes: r["bytes"].as_u64().unwrap() as usize,
        sha256: parse_generation(r["sha256"].as_str().unwrap()).unwrap(),
        path: base
            .join(r["file"].as_str().unwrap())
            .to_str()
            .unwrap()
            .replace('\\', "/")
            .into(),
    };
    vec![
        row(Kind::Model, "held-model-json", model),
        row(Kind::Texture, "rgba8-srgb-32x32", texture),
        row(Kind::Animation, "held-equip-json-60hz", animation),
        Entry {
            key: Key {
                generation: parse_generation(AUDIO).unwrap(),
                kind: Kind::Sound,
                id: 0,
            },
            format: "f32le-mono-48000".into(),
            bytes: 20081 * 4,
            sha256: parse_generation(CLIP).unwrap(),
            path: "interactions.pcm".into(),
        },
    ]
}

// Example consumer: keep the original file buffer and inspect its structure.
// This measures verified source residency, not a fully built mesh or rig.
fn inspect(kind: Kind, raw: Vec<u8>) -> Result<(Arc<Vec<u8>>, usize), String> {
    match kind {
        Kind::Model | Kind::Animation => {
            let v: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
            if kind == Kind::Model {
                let nodes = v["nodes"].as_array().unwrap();
                assert_eq!(nodes.len(), 13);
                assert!(
                    nodes
                        .iter()
                        .any(|n| n["material"] == "2f8ac42df4757e84fbf5d9a3d489dcc0")
                );
            } else {
                assert_eq!(v["duration_ticks"], 30);
                assert_eq!(v["name"], "Equip");
            }
        }
        Kind::Texture => assert_eq!(raw.len(), 32 * 32 * 4),
        Kind::Sound => unreachable!(),
    }
    let bytes = raw.capacity();
    Ok((Arc::new(raw), bytes))
}

fn range(root: &Path, entry: &Entry) -> Result<(Arc<Vec<f32>>, usize), String> {
    let (mut file, len) = open_regular(&root.join(&entry.path), "profile PCM")?;
    assert_eq!(len, 38_853_056);
    let mut raw = vec![0; entry.bytes];
    file.read_exact(&mut raw).map_err(|e| e.to_string())?;
    assert_eq!(Sha256::digest(&raw)[..], entry.sha256);
    let pcm: Vec<_> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect();
    assert!(pcm.iter().all(|v| v.is_finite() && v.abs() <= 16.));
    let bytes = pcm.capacity() * size_of::<f32>();
    Ok((Arc::new(pcm), bytes))
}

#[test]
#[ignore = "local authenticated catalogue-062 only"]
fn four_kinds() {
    let root = std::path::PathBuf::from(env::var_os("NATIVE_RESOURCE_PROFILE").unwrap());
    let rows = inputs(&root);
    let keys = rows.iter().map(|e| e.key).collect::<Vec<_>>();
    let registry = Registry::new(rows).unwrap();
    let mut cache = Cache::new(160 * 1024);
    let mut direct_bytes = 0;
    let mut direct_files = 0;
    let mut ranges = 0;
    let mut direct_time = std::time::Duration::ZERO;
    let mut cache_time = direct_time;
    for _ in 0..CYCLES {
        for &key in &keys {
            let entry = registry.get(key).unwrap();
            let start = Instant::now();
            if key.kind == Kind::Sound {
                let (direct, _) = range(&root, entry).unwrap();
                direct_time += start.elapsed();
                let start = Instant::now();
                let cached = cache
                    .get_or_insert_with(&registry, key, 2 * entry.bytes, |e| {
                        ranges += 1;
                        range(&root, e)
                    })
                    .unwrap();
                cache_time += start.elapsed();
                assert!(
                    direct
                        .iter()
                        .map(|x| x.to_bits())
                        .eq(cached.iter().map(|x| x.to_bits()))
                );
            } else {
                let raw = read_input(
                    &root.join(&entry.path),
                    "resource",
                    entry.bytes,
                    Some(entry.sha256),
                )
                .unwrap();
                assert_eq!(raw.len(), entry.bytes);
                let (direct, _) = inspect(key.kind, raw).unwrap();
                direct_time += start.elapsed();
                let start = Instant::now();
                let cached = cache
                    .get_or_load(&registry, key, &root, 64 * 1024, entry.bytes, |b| {
                        inspect(key.kind, b)
                    })
                    .unwrap();
                cache_time += start.elapsed();
                assert_eq!(direct, cached);
            }
            direct_bytes += entry.bytes;
            direct_files += 1;
        }
    }
    let s = cache.stats();
    assert_eq!((direct_files, direct_bytes), (400, 13_595_300));
    assert_eq!(
        (s.misses, s.hits, s.entries, s.evictions, s.errors),
        (4, 396, 4, 0, 0)
    );
    assert_eq!(
        (s.files, s.bytes_read, s.decodes, s.prepares, ranges),
        (3, 55_629, 3, 1, 1)
    );
    assert_eq!((s.bytes, s.high_water_bytes), (135_953, 135_953));
    eprintln!(
        "registry={} direct_files={direct_files} direct_bytes={direct_bytes} direct_us={} cache_us={} range_files={ranges} range_bytes=80324 {s:?}",
        registry.metadata_bytes(),
        direct_time.as_micros(),
        cache_time.as_micros()
    );
    assert_eq!(cache.clear_unused(), 4);
    assert_eq!(cache.stats().bytes, 0);
}
