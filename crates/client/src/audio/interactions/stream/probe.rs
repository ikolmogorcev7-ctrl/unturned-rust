//! Opt-in CPU comparison. Neither device setup nor playback is involved.
use super::*;
use crate::character_cpu::{open_regular, parse_generation, read_input};
use std::{env, fs::File, path::Path, time::Instant};

const OFFSET: usize = 17;

fn manifest(path: &Path, hash: &str) -> Manifest {
    let json = read_input(
        path,
        "item audio",
        256 * 1024,
        Some(parse_generation(hash).unwrap()),
    )
    .unwrap();
    serde_json::from_slice(&json).unwrap()
}

// Same bounded whole-file read, SHA and slice decoder as before the change.
// Keep the catalog and binding logic common to both paths.
fn legacy(path: &Path, hash: &str) -> (Sounds, Vec<PcmClip>) {
    let data = manifest(path, hash);
    let key = parse_generation(&data.pcm_sha256).unwrap();
    let raw = read_input(
        &path.with_file_name("interactions.pcm"),
        "item PCM",
        MAX_BYTES,
        Some(key),
    )
    .unwrap();
    assert_eq!(raw.len(), raw.capacity());
    let mut pcm = raw.as_slice();
    let result = Sounds::assemble(data, false, pcm.len(), OFFSET, |clip, bytes| {
        let (src, rest) = pcm.split_at_checked(bytes).ok_or("Truncated item PCM")?;
        pcm = rest;
        PcmClip::from_interaction_pcm(clip.channels, clip.sample_rate, src)
    })
    .unwrap();
    assert!(pcm.is_empty());
    result
}

struct Counted {
    file: File,
    calls: usize,
    bytes: usize,
    largest_request: usize,
}

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.calls += 1;
        self.largest_request = self.largest_request.max(buf.len());
        let n = self.file.read(buf)?;
        self.bytes += n;
        Ok(n)
    }
}

// Count Read calls separately from timings, including the final EOF probe.
// The old reader is private, so replay its two read_exact requests on the file.
fn counts(path: &Path, hash: &str, streamed: bool) {
    let (file, len) = open_regular(&path.with_file_name("interactions.pcm"), "item PCM").unwrap();
    assert!((1..=MAX_BYTES as u64).contains(&len));
    let mut input = Counted {
        file,
        calls: 0,
        bytes: 0,
        largest_request: 0,
    };
    if streamed {
        let data = manifest(path, hash);
        let key = parse_generation(&data.pcm_sha256).unwrap();
        read(data, &mut input, len, key, OFFSET).unwrap();
        assert_eq!(input.largest_request, BLOCK);
    } else {
        input.read_exact(&mut vec![0; len as usize]).unwrap();
        assert_eq!(
            input.read_exact(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
    assert_eq!(input.bytes as u64, len);
    println!(
        "stream={streamed} PCM bytes={} calls={} largest={} live_payload={}",
        input.bytes,
        input.calls,
        input.largest_request,
        input.bytes + input.largest_request
    );
}

fn compare(path: &Path, hash: &str, items: usize) {
    let (old, a) = legacy(path, hash);
    let (new, b) = Sounds::load(path, hash, OFFSET).unwrap();
    assert_eq!(old.items, new.items);
    assert_eq!(new.items.len(), items);
    assert_eq!(old.fracture, new.fracture);
    assert_eq!((old.rng, old.effect_rng), (new.rng, new.effect_rng));
    assert_eq!(new.definitions.len(), 58);
    // Debug includes all private slots in order (including nulls) and settings.
    assert_eq!(
        format!("{:?}", old.definitions),
        format!("{:?}", new.definitions)
    );
    assert_eq!((a.len(), b.len()), (116, 116));
    let mut count = 0;
    for (i, (left, right)) in a.iter().zip(&b).enumerate() {
        let (info, x) = left.inspect_pcm();
        let (other, y) = right.inspect_pcm();
        assert_eq!(info, other);
        assert!(
            x.iter()
                .map(|s| s.to_bits())
                .eq(y.iter().map(|s| s.to_bits())),
            "different bits in clip {i}"
        );
        count += y.len();
    }
    assert_eq!(count, 9_713_264);
    println!(
        "{items} bindings, {} clips, {count} samples matched",
        b.len()
    );
}

#[test]
#[ignore = "requires local 052 compact and 057 banks"]
fn compare_pinned_banks() {
    for (name, hash, items) in [
        (
            "NATIVE_AUDIO_052",
            "0fc176abb64f746b518c50bf6b64bb3dba8187916356f89f13476e6e4283e4d6",
            181,
        ),
        (
            "NATIVE_AUDIO_057",
            "4e57828eaebf8b4351375017a700bfaee72815626d72d0b866a401900d5587bf",
            183,
        ),
    ] {
        let path = Path::new(&env::var_os(name).expect(name)).join("interactions.json");
        println!("{name}");
        compare(&path, hash, items);
        counts(&path, hash, false);
        counts(&path, hash, true);
        let mut times = [[0u128; 12]; 2];
        for i in 0..times[0].len() {
            for j in [i % 2, 1 - i % 2] {
                let start = Instant::now();
                let bank = if j == 0 {
                    legacy(&path, hash)
                } else {
                    Sounds::load(&path, hash, OFFSET).unwrap()
                };
                times[j][i] = start.elapsed().as_micros();
                drop(std::hint::black_box(bank));
            }
        }
        for (i, mut t) in times.into_iter().enumerate() {
            println!("stream={} us={t:?}", i == 1);
            t.sort_unstable();
            println!(
                "min={} median={} max={} us",
                t[0],
                (t[5] + t[6]) as f64 / 2.,
                t[11]
            );
        }
    }
}
