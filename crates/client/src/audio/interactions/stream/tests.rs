use super::super::{Clip, MAX_CLIPS, tests::fixture};
use super::*;
use std::io::ErrorKind;

fn clip(channels: u16, sample_rate: u32, frames: u32) -> Clip {
    Clip {
        channels,
        sample_rate,
        frames,
    }
}

fn rejected(data: Manifest, bytes: &[u8]) -> String {
    Sounds::decode(data, bytes, 0).err().unwrap()
}

struct Fragments<'a> {
    bytes: &'a [u8],
    width: usize,
    calls: usize,
    fail_at_end: bool,
}

impl Read for Fragments<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.calls += 1;
        if self.calls == 2 {
            return Err(ErrorKind::Interrupted.into());
        }
        if self.bytes.is_empty() && self.fail_at_end {
            return Err(io::Error::other("injected"));
        }
        let size = self.width.min(buf.len());
        self.bytes.read(&mut buf[..size])
    }
}

#[test]
fn short_reads_preserve_bits_across_samples_channels_clips_and_blocks() {
    // Mono first leaves one channel of a stereo frame in the next block.
    let frames = BLOCK / 8;
    let values = [-0.0, 0., -16., 16., f32::from_bits(1), -0.75, 0.125];
    let pcm: Vec<_> = values
        .into_iter()
        .cycle()
        .take(2 * frames + 1)
        .flat_map(f32::to_le_bytes)
        .collect();
    let key = Sha256::digest(&pcm).into();
    for width in [1, 2, 3, 5, BLOCK - 1, BLOCK] {
        let mut data = fixture();
        data.clips.push(clip(2, 48000, frames as u32));
        let mut input = Fragments {
            bytes: &pcm,
            width,
            calls: 0,
            fail_at_end: false,
        };
        let (_, clips) = read(data, &mut input, pcm.len() as u64, key, 510).unwrap();
        assert!(input.bytes.is_empty());
        assert_eq!(clips.len(), 2);
        let (info, samples) = clips[1].inspect_pcm();
        assert_eq!(
            (info.channels, info.sample_rate, info.frames),
            (2, 48000, frames as u64)
        );
        assert_eq!(samples.len(), 2 * frames);
        let actual = clips
            .iter()
            .flat_map(|c| c.inspect_pcm().1)
            .flat_map(|s| s.to_le_bytes());
        assert!(actual.eq(pcm.iter().copied()));
    }
}

#[test]
fn eof_growth_io_and_digest_precede_decode_errors() {
    let bad = f32::NAN.to_le_bytes();
    let err = |bytes: &[u8], len, fail_at_end| {
        let mut input = Fragments {
            bytes,
            width: 3,
            calls: 0,
            fail_at_end,
        };
        read(fixture(), &mut input, len, [0; 32], 0).err().unwrap()
    };
    assert!(err(&bad[..3], 4, false).starts_with("Reading character item PCM:"));
    assert_eq!(
        err(&bad[..3], 4, true),
        "Reading character item PCM: injected"
    );
    assert_eq!(
        err(&bad, 4, true),
        "Checking character item PCM length: injected"
    );
    assert_eq!(err(&bad, 3, false), "Character item PCM grew during read");
    let mut broken = vec![0; BLOCK + 7];
    broken[..4].copy_from_slice(&bad);
    let len = broken.len() as u64;
    assert_eq!(
        err(&broken, len, false),
        "Character item PCM SHA-256 mismatch"
    );
    assert_eq!(
        err(&broken, len + 1, true),
        "Reading character item PCM: injected"
    );
    assert_eq!(
        err(&broken, len - 1, false),
        "Character item PCM grew during read"
    );
    assert_eq!(
        rejected(fixture(), &broken),
        "PCM samples must be finite and in -16..16"
    );
    let mut data = fixture();
    data.schema = 3;
    let expected = Sha256::digest(&broken).into();
    broken[BLOCK + 6] ^= 1;
    assert_eq!(
        read(data, broken.as_slice(), len, expected, 0)
            .err()
            .unwrap(),
        "Character item PCM SHA-256 mismatch"
    );
}

#[test]
fn valid_but_changed_sample_never_publishes_the_bank() {
    let mut pcm = vec![0; BLOCK + 4];
    let key = Sha256::digest(&pcm).into();
    pcm[BLOCK..].copy_from_slice(&0.25f32.to_le_bytes());
    let mut data = fixture();
    data.clips[0].frames = (pcm.len() / 4) as u32;
    let len = pcm.len() as u64;
    assert_eq!(
        read(data, pcm.as_slice(), len, key, 0).err().unwrap(),
        "Character item PCM SHA-256 mismatch"
    );
}

#[test]
fn bad_samples_and_partial_extents_are_not_silently_discarded() {
    for v in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 16.001, -16.001] {
        let mut data = fixture();
        data.clips.push(clip(1, 8000, 1));
        assert_eq!(
            rejected(data, &[0.0f32.to_le_bytes(), v.to_le_bytes()].concat()),
            "PCM samples must be finite and in -16..16"
        );
    }
    for n in 1..=4 {
        let mut data = fixture();
        data.clips.push(clip(1, 8000, 1));
        assert_eq!(rejected(data, &vec![0; 8 - n]), "Truncated item PCM");
        assert_eq!(rejected(fixture(), &vec![0; 4 + n]), "Trailing item PCM");
    }
    for n in 1..=3 {
        assert_eq!(
            PcmClip::read_interaction_pcm(1, 8000, n, |_| panic!()).unwrap_err(),
            "Partial item PCM sample"
        );
    }
}

#[test]
fn invalid_extents_are_rejected_before_fill() {
    for len in [0, MAX_BYTES as u64 + 1, u64::MAX] {
        assert_eq!(
            read(fixture(), io::empty(), len, [0; 32], 0).err().unwrap(),
            "Character item PCM file length outside supported bounds"
        );
    }
    for (channels, rate, count, reason) in [
        (0, 8000, 0, "mono or stereo"),
        (3, 8000, 3, "mono or stereo"),
        (1, 7999, 1, "8000..192000"),
        (1, 192001, 1, "8000..192000"),
        (1, 8000, 0, "nonempty"),
        (2, 8000, 1, "interleaved"),
        (1, 8000, 96001, "12 seconds"),
        (2, 192000, 4194306, "16 MiB"),
    ] {
        let error =
            PcmClip::read_interaction_pcm(channels, rate, count * 4, |_| panic!()).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
    let mut data = fixture();
    data.clips = (0..MAX_CLIPS).map(|_| clip(1, 8000, 1)).collect();
    let pcm = vec![0; 4 * MAX_CLIPS];
    let limit = native_assets::cache::audio::MAX_CLIPS - MAX_CLIPS;
    assert!(Sounds::decode(data, &pcm, limit).is_ok());
    let mut data = fixture();
    data.clips = (0..=MAX_CLIPS).map(|_| clip(1, 8000, 1)).collect();
    assert!(rejected(data, &vec![0; pcm.len() + 4]).contains("catalog"));
    assert!(Sounds::decode(fixture(), &[0; 4], usize::MAX).is_err());
}

#[test]
fn exact_file_and_clip_limits_accept_a_single_pass() {
    let mut data = fixture();
    data.clips = [16, 16, 8]
        .map(|mib| clip(2, 192000, mib * 1024 * 1024 / 8))
        .into();
    let mut sha = Sha256::new();
    let chunk = vec![0; BLOCK];
    for _ in 0..MAX_BYTES / BLOCK {
        sha.update(&chunk);
    }
    let (_, clips) = read(
        data,
        io::repeat(0).take(MAX_BYTES as u64),
        MAX_BYTES as u64,
        sha.finalize().into(),
        0,
    )
    .unwrap();
    assert_eq!(
        clips.iter().map(|c| c.inspect_pcm().0.bytes).sum::<usize>(),
        MAX_BYTES
    );
}
