use super::super::{Clip, tests::fixture};
use super::*;
use crate::audio::{
    demand::{Ready, Worker},
    mixer::{ClipBank, ClipId, Command, Mixer, Play},
};
use std::{
    io::Write,
    time::{Duration, Instant},
};

fn source(count: usize, frames: u32) -> (File, Manifest, u64) {
    let mut m = fixture();
    m.clips.clear();
    let mut file = tempfile::tempfile().unwrap();
    let mut bytes = Vec::new();
    for i in 0..count {
        m.clips.push(Clip {
            channels: 1,
            sample_rate: 44100,
            frames,
        });
        for _ in 0..frames {
            bytes.extend_from_slice(&((i as f32 + 1.) / 8192.).to_le_bytes());
        }
    }
    file.write_all(&bytes).unwrap();
    file.rewind().unwrap();
    m.pcm_sha256 = format!("{:x}", Sha256::digest(&bytes));
    (file, m, bytes.len() as u64)
}
fn input(id: u16) -> Command {
    Command::Play(Play {
        clip: ClipId(id),
        gain: 1.,
        pan: 0.,
        pitch: 1.,
    })
}
fn index(n: usize, frames: u32) -> Index {
    let (f, m, l) = source(n, frames);
    Index::build(m, f, l, [7; 32], 0).unwrap().1
}
#[test]
fn catalog_and_voice_budgets_are_independent() {
    let (file, m, len) = source(4096, 2);
    let mut idx = Index::build(m, file, len, [9; 32], 512).unwrap().1;
    let mut cache = Cache::new(32);
    // Staging is a separate hard bound and includes the transfer block.
    assert!(idx.get(&mut cache, 0).is_err());
    let mut cache = Cache::with_staging(32, BLOCK + 8);
    for id in 0..4096 {
        let v = idx.get(&mut cache, id).unwrap();
        assert_eq!(v.inspect_pcm().1[0], (id as f32 + 1.) / 8192.);
    }
    assert_eq!(
        (
            cache.stats().bytes,
            cache.stats().entries,
            cache.stats().evictions
        ),
        (32, 4, 4092)
    );
    let (f, m, l) = source(4097, 1);
    assert!(Index::build(m, f, l, [7; 32], 0).is_err());
}
#[test]
fn cold_corruption_does_not_evict_a_usable_clip() {
    let mut idx = index(2, 17000);
    let mut cache = Cache::with_staging(68000, BLOCK + 68000);
    drop(idx.get(&mut cache, 0).unwrap());
    idx.file.seek(SeekFrom::Start(68000)).unwrap();
    idx.file.write_all(&0.75f32.to_le_bytes()).unwrap();
    assert!(idx.get(&mut cache, 1).is_err());
    assert_eq!(cache.stats().evictions, 0);
    idx.get(&mut cache, 0).unwrap();
    assert_eq!(cache.stats().hits, 1);
    let (file, mut m, l) = source(2, 1);
    m.pcm_sha256 = "00".repeat(32);
    assert!(Index::build(m, file, l, [9; 32], 0).is_err());
}
#[test]
fn queued_and_playing_sounds_survive_pressure_until_stop_or_completion() {
    let mut idx = index(2, 3);
    let mut cache = Cache::with_staging(12, BLOCK + 12);
    let mut mixer = Mixer::new(Arc::new(ClipBank::new(vec![]).unwrap()), 44100).unwrap();
    let lease = idx.get(&mut cache, 0).unwrap();
    assert!(idx.get(&mut cache, 1).is_err());
    for i in 0..33 {
        assert_eq!(mixer.apply_ready(input(0), Some(lease.clone())), i < 32);
    }
    drop(lease);
    assert!(idx.get(&mut cache, 1).is_err());
    assert_eq!(cache.clear_unused(), 0);
    assert_eq!(mixer.next_stereo(), [32. / 8192.; 2]);
    assert!(mixer.apply(Command::StopAll));
    let next = idx.get(&mut cache, 1).unwrap();
    assert_eq!(cache.stats().evictions, 1);
    assert!(mixer.apply_ready(input(1), Some(next)));
    for _ in 0..3 {
        assert_eq!(mixer.next_stereo(), [2. / 8192.; 2]);
    }
    assert_eq!(cache.clear_unused(), 1);
    assert_eq!(mixer.stats().completed_voices, 1);
}
#[test]
fn worker_preserves_order_and_joins_with_an_unread_full_queue() {
    let (mut tx, mut rx) = rtrb::RingBuffer::new(3);
    tx.push(Ready(Command::StopAll, None)).ok().unwrap();
    let w = Worker::start(index(2, 128), 2, tx, 2048).unwrap();
    assert!(w.push(input(0)));
    assert!(w.push(input(3)));
    assert!(w.push(input(3)));
    let t = Instant::now();
    while w.report().overflow == 0 {
        assert!(t.elapsed() < Duration::from_secs(5));
        std::thread::yield_now();
    }
    assert_eq!(rx.pop().unwrap().0, Command::StopAll);
    let Ready(cmd, clip) = rx.pop().unwrap();
    assert_eq!(cmd, input(0));
    assert!(clip.is_none());
    let Ready(cmd, clip) = rx.pop().unwrap();
    assert_eq!(cmd, input(3));
    assert_eq!(clip.unwrap().inspect_pcm().1[0], 2. / 8192.);
    for _ in 0..1024 {
        let _ = w.push(input(2));
    }
    drop(w);
}
#[test]
#[ignore = "local pinned item bank"]
fn local_item_audio_demand_matches_every_sample() {
    let path = std::env::var_os("NATIVE_ITEM_SOUNDS").unwrap();
    let hash = std::env::var("NATIVE_ITEM_SHA256").unwrap();
    let (_, full) = Sounds::load(Path::new(&path), &hash, 0).unwrap();
    let (_, mut source) = Index::open(Path::new(&path), &hash, 0).unwrap();
    assert_eq!(full.len(), source.len());
    let mut cache = Cache::new(crate::audio::demand::DEFAULT_BYTES);
    let mut words = 0;
    for _ in 0..2 {
        for (i, c) in full.iter().enumerate() {
            let v = source.get(&mut cache, i).unwrap();
            let (info, s) = v.inspect_pcm();
            let (reference, expected) = c.inspect_pcm();
            assert_eq!(reference, info);
            assert!(
                s.iter()
                    .map(|x| x.to_bits())
                    .eq(expected.iter().map(|x| x.to_bits()))
            );
            words += s.len();
            assert!(Arc::ptr_eq(&v, &source.get(&mut cache, i).unwrap()));
        }
    }
    eprintln!("checked {words} samples: {:?}", cache.stats());
    assert!(cache.stats().evictions > 0);
    cache.clear_unused();
    assert_eq!(cache.stats().bytes, 0);
}

#[test]
#[ignore = "local output stream and pinned PCM. Silent gain."]
fn local_streamed_voice_and_idle_release() {
    use crate::audio::backend::NativeAudio;
    let path = std::env::var_os("NATIVE_ITEM_SOUNDS").unwrap();
    let hash = std::env::var("NATIVE_ITEM_SHA256").unwrap();
    let (_, source) = Index::open(Path::new(&path), &hash, 0).unwrap();
    let mut output = NativeAudio::start_indexed(
        Arc::new(ClipBank::new(vec![]).unwrap()),
        Some(source),
        1 << 20,
    )
    .unwrap();
    for _ in 0..2 {
        assert!(output.try_play(Play {
            clip: ClipId(0),
            gain: 0.,
            pan: 0.,
            pitch: 1.
        }));
    }
    let start = Instant::now();
    loop {
        let diag = output.diagnostics();
        let stats = output.demand_report().unwrap();
        assert_eq!(
            (
                stats.failed,
                stats.overflow,
                diag.backend_errors,
                diag.mixer_rejected_commands
            ),
            (0, 0, 0, 0)
        );
        if diag.completed_voices == 2 && stats.resident == 0 {
            assert_eq!((stats.hits, stats.misses, stats.evictions), (1, 1, 1));
            eprintln!("Verified {} frames, {stats:?}", diag.output_frames);
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(17),
            "{diag:?} {stats:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
