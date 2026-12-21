//! Bounded native PCM audit and typed playback import. Audits retain no samples;
//! explicit decode returns compact interleaved f32 from the same validated WAV.
//! No external codec process or Unity/CLR is loaded.
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, Write};
use unity_rs_core::{
    audio::{self, DirectWavKind, PcmSampleFormat},
    source::Region,
};

const MAX_INPUT: u64 = 4 * 1024 * 1024;
const MAX_OUTPUT: u64 = 8 * 1024 * 1024;
const MAX_DURATION: f64 = 10.0;
const MAX_CHUNKS: usize = 128;
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Serialize)]
pub struct DecodedAudit {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub duration_seconds: f64,
    pub pcm_sample_format: String,
    pub pcm_bytes: u64,
    pub pcm_sha256: String,
    pub finite_samples: bool,
    pub peak_abs: f64,
}

/// Native interleaved samples, independent of Unity metadata and audio devices.
/// The caller owns persistence and aggregate bank budgets. Source representation
/// hashes remain in DecodedAudit; these f32 samples have a separate byte identity.
#[derive(Debug)]
pub(super) struct DecodedPcm {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Box<[f32]>,
}

#[derive(Debug, Serialize)]
pub struct EncodedInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub duration_seconds: f64,
}

/// Cheap metadata inspection with the same explicit input/duration scope.
/// It does not construct a codec decoder or claim that PCM can be decoded.
pub(super) fn inspect(payload: &Region) -> Result<EncodedInfo> {
    if payload.len() > MAX_INPUT {
        return Err("Audio payload exceeds 4MiB input budget".into());
    }
    let (codec, sample_rate, channels, frames) = match read::<4>(payload, 0)? {
        [b'F', b'S', b'B', b'5'] => {
            let header = fsb5_preflight(payload)?;
            (
                codec_name(header.codec)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("fsb5_codec_{}_unsupported", header.codec)),
                header.rate,
                header.channels,
                header.frames,
            )
        }
        [b'R', b'I', b'F', b'F'] => {
            let wave = wave_info(payload)?;
            (
                "riff_wave_pcm".into(),
                wave.rate,
                wave.channels,
                wave.frames()?,
            )
        }
        _ => {
            return Err(
                "Unsupported audio payload: metadata inspection accepts FSB5 or PCM RIFF/WAVE"
                    .into(),
            );
        }
    };
    let duration_seconds = frames as f64 / f64::from(sample_rate);
    contract(sample_rate, channels, duration_seconds)?;
    Ok(EncodedInfo {
        codec,
        sample_rate,
        channels,
        frames,
        duration_seconds,
    })
}

pub(super) fn audit(
    payload: &Region,
    decoded_bits: Option<u16>,
    expected_rate: u32,
    expected_channels: u16,
    expected_duration: f64,
) -> Result<DecodedAudit> {
    let output = decoded_wave(
        payload,
        decoded_bits,
        expected_rate,
        expected_channels,
        expected_duration,
    )?;
    output.analyse(|_| {})
}

/// Decode once through the audited native path, retaining at most 8MiB of f32
/// samples. The WAV and f32 output coexist only during this import operation.
pub(super) fn decode(
    payload: &Region,
    decoded_bits: Option<u16>,
    expected_rate: u32,
    expected_channels: u16,
    expected_duration: f64,
) -> Result<(DecodedAudit, DecodedPcm)> {
    let output = decoded_wave(
        payload,
        decoded_bits,
        expected_rate,
        expected_channels,
        expected_duration,
    )?;
    // Validate the actual complete frames, not the caller's duration estimate,
    // before allocating any retained sample storage.
    let count = retained_sample_count(output.wave.frames()?, output.wave.channels)?;
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(count)
        .map_err(|error| format!("Cannot reserve bounded f32 PCM output: {error}"))?;
    let audit = output.analyse(|value| samples.push(value))?;
    if samples.len() != count {
        return Err("Decoded PCM sample count disagrees with complete WAV frames".into());
    }
    Ok((
        audit,
        DecodedPcm {
            sample_rate: output.wave.rate,
            channels: output.wave.channels,
            samples: samples.into_boxed_slice(),
        },
    ))
}

fn retained_sample_count(frames: u64, channels: u16) -> Result<usize> {
    if frames == 0 || !matches!(channels, 1 | 2) {
        return Err("Retained PCM requires nonempty mono/stereo frames".into());
    }
    let samples = frames
        .checked_mul(u64::from(channels))
        .ok_or("Retained PCM sample count overflow")?;
    let bytes = samples
        .checked_mul(size_of::<f32>() as u64)
        .ok_or("Retained f32 PCM byte count overflow")?;
    if bytes > MAX_OUTPUT {
        return Err("Retained f32 PCM exceeds 8MiB output budget".into());
    }
    usize::try_from(samples).map_err(|_| "Retained PCM sample count does not fit usize".into())
}

struct DecodedWave {
    bytes: Vec<u8>,
    wave: Wave,
    codec: &'static str,
}

fn decoded_wave(
    payload: &Region,
    decoded_bits: Option<u16>,
    expected_rate: u32,
    expected_channels: u16,
    expected_duration: f64,
) -> Result<DecodedWave> {
    if payload.len() > MAX_INPUT {
        return Err("Audio payload exceeds 4MiB input budget".into());
    }
    contract(expected_rate, expected_channels, expected_duration)?;
    let magic = read::<4>(payload, 0)?;
    let (kind, codec) = match magic {
        [b'F', b'S', b'B', b'5'] => {
            // This header-only pass uses fixed stack buffers before native
            // codec parsing, which can create setup/packet decoder state.
            let header = fsb5_preflight(payload)?;
            matches_expected(
                header.rate,
                header.channels,
                header.frames,
                expected_rate,
                expected_channels,
                expected_duration,
            )?;
            let (kind, codec) = fsb5_kind(payload, header.codec, decoded_bits)?;
            if let DirectWavKind::Fsb5Pcm(stream) = kind
                && stream.sample_format == PcmSampleFormat::Float32
            {
                // The native float->i16 path maps NaN to zero. Reject a
                // nonfinite source first rather than hiding that evidence.
                finite_float_source(
                    payload,
                    stream.data_offset,
                    stream.data_length,
                    stream.big_endian,
                )?;
            }
            (kind, codec)
        }
        [b'R', b'I', b'F', b'F'] => {
            let wave = wave_info(payload)?;
            matches_expected(
                wave.rate,
                wave.channels,
                wave.frames()?,
                expected_rate,
                expected_channels,
                expected_duration,
            )?;
            if wave.format == 3 {
                finite_float_source(payload, wave.data_offset, wave.data_bytes, false)?;
            }
            (DirectWavKind::ExistingWave, "riff_wave_pcm")
        }
        _ => {
            return Err(
                "Unsupported audio payload: bounded audit accepts FSB5 or PCM RIFF/WAVE".into(),
            );
        }
    };
    let output_size = audio::direct_wav_output_size(payload, kind).map_err(|e| e.to_string())?;
    if !(44..=MAX_OUTPUT).contains(&output_size) {
        return Err("Decoded WAV exceeds 8MiB output budget or has no complete header".into());
    }
    let size = usize::try_from(output_size).map_err(|_| "Decoded WAV size does not fit usize")?;
    let mut output = BoundedBuffer {
        bytes: Vec::new(),
        limit: size,
    };
    output
        .bytes
        .try_reserve_exact(size)
        .map_err(|e| format!("Cannot reserve bounded WAV output: {e}"))?;
    let written = audio::write_direct_wav(payload, kind, MAX_OUTPUT, &mut output)
        .map_err(|e| e.to_string())?;
    if written != output_size || output.bytes.len() != size {
        return Err(
            "Native decoder wrote a different byte count than its validated output size".into(),
        );
    }
    let wave = wave_info(output.bytes.as_slice())?;
    let frames = wave.frames()?;
    matches_expected(
        wave.rate,
        wave.channels,
        frames,
        expected_rate,
        expected_channels,
        expected_duration,
    )?;
    Ok(DecodedWave {
        bytes: output.bytes,
        wave,
        codec,
    })
}

impl DecodedWave {
    /// One scalar reader for audit and playback conversion. Keep f64 audit
    /// arithmetic unchanged; f32 conversion does not change hash/peak metadata.
    fn analyse(&self, mut retain_sample: impl FnMut(f32)) -> Result<DecodedAudit> {
        let wave = &self.wave;
        let frames = wave.frames()?;
        let start =
            usize::try_from(wave.data_offset).map_err(|_| "PCM offset does not fit usize")?;
        let length =
            usize::try_from(wave.data_bytes).map_err(|_| "PCM byte count does not fit usize")?;
        let end = start.checked_add(length).ok_or("PCM byte range overflow")?;
        let pcm = self
            .bytes
            .get(start..end)
            .ok_or("PCM data is outside decoded WAV")?;
        let width = usize::from(wave.bits / 8);
        let mut peak = 0.0_f64;
        for sample in pcm.chunks_exact(width) {
            let value = match (wave.format, wave.bits) {
                (1, 8) => (f64::from(sample[0]) - 128.0) / 128.0,
                (1, 16) => f64::from(i16::from_le_bytes([sample[0], sample[1]])) / 32768.0,
                (1, 24) => {
                    let raw = i32::from(sample[0])
                        | (i32::from(sample[1]) << 8)
                        | (i32::from(sample[2]) << 16);
                    f64::from((raw << 8) >> 8) / 8388608.0
                }
                (1, 32) => {
                    f64::from(i32::from_le_bytes([
                        sample[0], sample[1], sample[2], sample[3],
                    ])) / 2147483648.0
                }
                (3, 32) => f64::from(f32::from_le_bytes([
                    sample[0], sample[1], sample[2], sample[3],
                ])),
                _ => return Err("Unsupported PCM sample representation".into()),
            };
            if !value.is_finite() {
                return Err("Decoded PCM contains NaN/Inf samples".into());
            }
            peak = peak.max(value.abs());
            // All accepted representations map finite values to finite f32.
            // Integer max values may round to 1.0; no clipping/normalization of
            // authored float amplitudes or sign of zero is introduced here.
            retain_sample(value as f32);
        }
        Ok(DecodedAudit {
            codec: self.codec.into(),
            sample_rate: wave.rate,
            channels: wave.channels,
            frames,
            duration_seconds: frames as f64 / f64::from(wave.rate),
            pcm_sample_format: match (wave.format, wave.bits) {
                (1, 8) => "unsigned_pcm8",
                (1, 16) => "signed_pcm16_le",
                (1, 24) => "signed_pcm24_le",
                (1, 32) => "signed_pcm32_le",
                (3, 32) => "ieee_float32_le",
                _ => return Err("Unsupported decoded PCM format".into()),
            }
            .into(),
            pcm_bytes: wave.data_bytes,
            pcm_sha256: format!("{:x}", Sha256::digest(pcm)),
            finite_samples: true,
            peak_abs: peak,
        })
    }
}

fn contract(rate: u32, channels: u16, duration: f64) -> Result<()> {
    if !(8000..=96000).contains(&rate) {
        return Err("Audio sample rate must be 8000..96000Hz".into());
    }
    if !(1..=2).contains(&channels) {
        return Err("Audio channel budget is mono/stereo only".into());
    }
    if !duration.is_finite() || duration <= 0.0 || duration > MAX_DURATION {
        return Err("Audio duration must be finite, positive and at most 10 seconds".into());
    }
    Ok(())
}
fn matches_expected(
    rate: u32,
    channels: u16,
    frames: u64,
    expected_rate: u32,
    expected_channels: u16,
    expected_duration: f64,
) -> Result<()> {
    let duration = frames as f64 / f64::from(rate);
    contract(rate, channels, duration)?;
    if rate != expected_rate || channels != expected_channels {
        return Err("Decoded/source rate or channels disagree with AudioClip metadata".into());
    }
    let tolerance = 0.001 + 1.0 / f64::from(rate);
    if (duration - expected_duration).abs() > tolerance {
        return Err(format!(
            "Audio duration mismatch: source={duration}, expected={expected_duration}, tolerance={tolerance}"
        ));
    }
    Ok(())
}

struct FsbHeader {
    codec: u32,
    rate: u32,
    channels: u16,
    frames: u64,
}
fn fsb5_preflight(payload: &Region) -> Result<FsbHeader> {
    let version = u32_at(payload, 4)?;
    let base: u64 = match version {
        0 => 0x40,
        1 => 0x3c,
        _ => return Err("Unsupported FSB5 header version".into()),
    };
    let samples = u32_at(payload, 8)?;
    if samples != 1 {
        return Err("FSB5 banks must contain exactly one subsound for this audit".into());
    }
    let headers = u64::from(u32_at(payload, 12)?);
    let names = u64::from(u32_at(payload, 16)?);
    let data = u64::from(u32_at(payload, 20)?);
    let codec = u32_at(payload, 24)?;
    let header_end = base
        .checked_add(headers)
        .ok_or("FSB5 header range overflow")?;
    let data_start = header_end
        .checked_add(names)
        .ok_or("FSB5 name range overflow")?;
    let end = data_start
        .checked_add(data)
        .ok_or("FSB5 data range overflow")?;
    if headers < 8 || end != payload.len() {
        return Err("FSB5 section sizes disagree with payload length".into());
    }
    let mode = u64_at(payload, base)?;
    let frames = (mode >> 34) & 0x3fff_ffff;
    let data_offset = ((mode >> 7) & 0x07ff_ffff)
        .checked_mul(32)
        .ok_or("FSB5 sample offset overflow")?;
    if data_offset > data {
        return Err("FSB5 first subsound starts outside its sample-data section".into());
    }
    let mut channels: u16 = match (mode >> 5) & 3 {
        0 => 1,
        1 => 2,
        2 => 6,
        _ => 8,
    };
    let mut rate = match (mode >> 1) & 15 {
        0 => Some(4000),
        1 => Some(8000),
        2 => Some(11000),
        3 => Some(11025),
        4 => Some(16000),
        5 => Some(22050),
        6 => Some(24000),
        7 => Some(32000),
        8 => Some(44100),
        9 => Some(48000),
        10 => Some(96000),
        _ => None,
    };
    let mut cursor = base + 8;
    let mut next = mode & 1 != 0;
    let mut chunks = 0usize;
    while next {
        chunks += 1;
        if chunks > MAX_CHUNKS {
            return Err("FSB5 metadata exceeds 128-chunk work budget".into());
        }
        if cursor.checked_add(4).is_none_or(|end| end > header_end) {
            return Err("Truncated FSB5 metadata chunk header".into());
        }
        let chunk = u32_at(payload, cursor)?;
        cursor += 4;
        next = chunk & 1 != 0;
        let length = u64::from((chunk >> 1) & 0x00ff_ffff);
        let end = cursor
            .checked_add(length)
            .ok_or("FSB5 metadata chunk range overflow")?;
        if end > header_end {
            return Err("FSB5 metadata chunk exceeds the header section".into());
        }
        match chunk >> 25 {
            1 => {
                if length < 1 {
                    return Err("FSB5 channel override is empty".into());
                }
                channels = u16::from(read::<1>(payload, cursor)?[0]);
            }
            2 => {
                if length < 4 {
                    return Err("FSB5 sample-rate override is truncated".into());
                }
                rate = Some(u32_at(payload, cursor)?);
            }
            14 => {
                if length < 4 {
                    return Err("FSB5 layer override is truncated".into());
                }
                channels = u16::try_from(
                    u32::from(channels)
                        .checked_mul(u32_at(payload, cursor)?)
                        .ok_or("FSB5 layer-channel overflow")?,
                )
                .map_err(|_| "FSB5 layer channels exceed u16")?;
            }
            _ => {}
        }
        cursor = end;
    }
    let rate = rate.ok_or("FSB5 sample-rate code is unsupported")?;
    contract(rate, channels, frames as f64 / f64::from(rate))?;
    // Conservative 32-bit sample upper bound, before codec probing/output allocation.
    let output = frames
        .checked_mul(u64::from(channels))
        .and_then(|n| n.checked_mul(4))
        .and_then(|n| n.checked_add(44))
        .ok_or("FSB5 decoded PCM size overflow")?;
    if output > MAX_OUTPUT {
        return Err("FSB5 decoded samples exceed 8MiB output budget".into());
    }
    Ok(FsbHeader {
        codec,
        rate,
        channels,
        frames,
    })
}

fn fsb5_kind(
    payload: &Region,
    codec: u32,
    bits: Option<u16>,
) -> Result<(DirectWavKind, &'static str)> {
    let (kind, name) = match codec {
        1..=5 => (
            audio::parse_fsb5_pcm(payload, bits).map(|p| p.map(DirectWavKind::Fsb5Pcm)),
            "fsb5_pcm",
        ),
        6 => (
            audio::parse_fsb5_dsp(payload).map(|p| p.map(DirectWavKind::Fsb5Dsp)),
            "fsb5_dsp_adpcm",
        ),
        7 => (
            audio::parse_fsb5_ima(payload).map(|p| p.map(DirectWavKind::Fsb5Ima)),
            "fsb5_ima_adpcm",
        ),
        8 => (
            audio::parse_fsb5_vag(payload).map(|p| p.map(DirectWavKind::Fsb5Vag)),
            "fsb5_vag",
        ),
        9 => (
            audio::parse_fsb5_hevag(payload).map(|p| p.map(DirectWavKind::Fsb5Hevag)),
            "fsb5_hevag",
        ),
        11 => (
            audio::parse_fsb5_mpeg(payload).map(|p| p.map(DirectWavKind::Fsb5Mpeg)),
            "fsb5_mpeg",
        ),
        15 => (
            audio::parse_fsb5_vorbis(payload).map(|p| p.map(DirectWavKind::Fsb5Vorbis)),
            "fsb5_vorbis",
        ),
        16 => (
            audio::parse_fsb5_fadpcm(payload).map(|p| p.map(DirectWavKind::Fsb5Fadpcm)),
            "fsb5_fadpcm",
        ),
        17 => (
            audio::parse_fsb5_opus(payload).map(|p| p.map(DirectWavKind::Fsb5Opus)),
            "fsb5_opus",
        ),
        _ => {
            return Err(format!(
                "Unsupported FSB5 codec {codec}; no decoded-ready result"
            ));
        }
    };
    let kind = kind.map_err(|error| error.to_string())?.ok_or_else(|| {
        format!("Unsupported FSB5 codec/output preference: codec={codec}, decoded_bits={bits:?}")
    })?;
    Ok((kind, name))
}

fn codec_name(codec: u32) -> Option<&'static str> {
    Some(match codec {
        1..=5 => "fsb5_pcm",
        6 => "fsb5_dsp_adpcm",
        7 => "fsb5_ima_adpcm",
        8 => "fsb5_vag",
        9 => "fsb5_hevag",
        11 => "fsb5_mpeg",
        15 => "fsb5_vorbis",
        16 => "fsb5_fadpcm",
        17 => "fsb5_opus",
        _ => return None,
    })
}

trait Bytes {
    fn len(&self) -> u64;
    fn at(&self, offset: u64, bytes: &mut [u8]) -> Result<()>;
}
impl Bytes for Region {
    fn len(&self) -> u64 {
        Region::len(self)
    }
    fn at(&self, offset: u64, bytes: &mut [u8]) -> Result<()> {
        self.read_exact_at(offset, bytes).map_err(|e| e.to_string())
    }
}
impl Bytes for [u8] {
    fn len(&self) -> u64 {
        self.len() as u64
    }
    fn at(&self, offset: u64, bytes: &mut [u8]) -> Result<()> {
        let start = usize::try_from(offset).map_err(|_| "Audio offset does not fit usize")?;
        let end = start
            .checked_add(bytes.len())
            .ok_or("Audio byte range overflow")?;
        bytes.copy_from_slice(
            self.get(start..end)
                .ok_or("Audio byte range exceeds source")?,
        );
        Ok(())
    }
}
fn read<const N: usize>(source: &(impl Bytes + ?Sized), offset: u64) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    source.at(offset, &mut bytes)?;
    Ok(bytes)
}
fn u16_at(source: &(impl Bytes + ?Sized), offset: u64) -> Result<u16> {
    Ok(u16::from_le_bytes(read(source, offset)?))
}
fn u32_at(source: &(impl Bytes + ?Sized), offset: u64) -> Result<u32> {
    Ok(u32::from_le_bytes(read(source, offset)?))
}
fn u64_at(source: &(impl Bytes + ?Sized), offset: u64) -> Result<u64> {
    Ok(u64::from_le_bytes(read(source, offset)?))
}

struct Wave {
    format: u16,
    channels: u16,
    rate: u32,
    bits: u16,
    data_offset: u64,
    data_bytes: u64,
}
impl Wave {
    fn frames(&self) -> Result<u64> {
        let width = u64::from(self.channels) * u64::from(self.bits / 8);
        if width == 0 || !self.data_bytes.is_multiple_of(width) {
            return Err("WAV data is not aligned to complete sample frames".into());
        }
        Ok(self.data_bytes / width)
    }
}
fn wave_info(source: &(impl Bytes + ?Sized)) -> Result<Wave> {
    if read::<4>(source, 0)? != *b"RIFF" || read::<4>(source, 8)? != *b"WAVE" {
        return Err("Expected PCM RIFF/WAVE output".into());
    }
    let end = u64::from(u32_at(source, 4)?)
        .checked_add(8)
        .ok_or("RIFF byte count overflow")?;
    if end != source.len() {
        return Err("RIFF declared length disagrees with source length".into());
    }
    let mut format = None;
    let mut data = None;
    let mut cursor = 12u64;
    let mut chunks = 0usize;
    while cursor < end {
        chunks += 1;
        if chunks > MAX_CHUNKS {
            return Err("WAV exceeds 128-chunk work budget".into());
        }
        if cursor.checked_add(8).is_none_or(|n| n > end) {
            return Err("Truncated WAV chunk header".into());
        }
        let tag = read::<4>(source, cursor)?;
        let length = u64::from(u32_at(source, cursor + 4)?);
        let start = cursor + 8;
        let next = start
            .checked_add(length)
            .ok_or("WAV chunk range overflow")?;
        if next > end {
            return Err("WAV chunk extends beyond RIFF payload".into());
        }
        if tag == *b"fmt " {
            if format.is_some() || !(16..=256).contains(&length) {
                return Err("Duplicate or unsupported WAV fmt chunk".into());
            }
            let encoding = u16_at(source, start)?;
            let channels = u16_at(source, start + 2)?;
            let rate = u32_at(source, start + 4)?;
            let byte_rate = u32_at(source, start + 8)?;
            let align = u16_at(source, start + 12)?;
            let bits = u16_at(source, start + 14)?;
            if !matches!((encoding, bits), (1, 8 | 16 | 24 | 32) | (3, 32)) {
                return Err("Unsupported WAV encoding/sample width; native PCM audit does not decode this WAVE codec".into());
            }
            if !(1..=2).contains(&channels) || !(8000..=96000).contains(&rate) {
                return Err("WAV channel/rate budget exceeded".into());
            }
            let expected_align = channels
                .checked_mul(bits / 8)
                .ok_or("WAV frame width overflow")?;
            if align != expected_align
                || byte_rate
                    != rate
                        .checked_mul(u32::from(align))
                        .ok_or("WAV byte rate overflow")?
            {
                return Err("WAV byte rate/block alignment is inconsistent".into());
            }
            format = Some((encoding, channels, rate, bits));
        } else if tag == *b"data" {
            if data.is_some() {
                return Err("Multiple WAV data chunks are unsupported".into());
            }
            data = Some((start, length));
        }
        // The pinned native writer emits a terminal odd-length PCM8 data
        // chunk without an extra pad byte. Accept that bounded legacy form.
        cursor = if tag == *b"data" && next == end {
            next
        } else {
            next.checked_add(length & 1)
                .ok_or("WAV chunk padding overflow")?
        };
        if cursor > end {
            return Err("Missing WAV chunk alignment byte".into());
        }
    }
    let (format, channels, rate, bits) = format.ok_or("WAV fmt chunk is absent")?;
    let (data_offset, data_bytes) = data.ok_or("WAV data chunk is absent")?;
    Ok(Wave {
        format,
        channels,
        rate,
        bits,
        data_offset,
        data_bytes,
    })
}

fn finite_float_source(payload: &Region, offset: u64, length: u64, big_endian: bool) -> Result<()> {
    if !length.is_multiple_of(4) {
        return Err("Float PCM source is not 32-bit aligned".into());
    }
    let mut buffer = [0; 4096];
    let mut consumed = 0u64;
    while consumed < length {
        let count = usize::try_from((length - consumed).min(buffer.len() as u64))
            .map_err(|_| "Float PCM chunk overflow")?;
        let position = offset
            .checked_add(consumed)
            .ok_or("Float PCM source range overflow")?;
        payload
            .read_exact_at(position, &mut buffer[..count])
            .map_err(|e| e.to_string())?;
        for sample in buffer[..count].as_chunks::<4>().0 {
            let bytes = [sample[0], sample[1], sample[2], sample[3]];
            let value = if big_endian {
                f32::from_be_bytes(bytes)
            } else {
                f32::from_le_bytes(bytes)
            };
            if !value.is_finite() {
                return Err(
                    "Source float PCM contains NaN/Inf; conversion would hide invalid input".into(),
                );
            }
        }
        consumed += count as u64;
    }
    Ok(())
}

struct BoundedBuffer {
    bytes: Vec<u8>,
    limit: usize,
}
impl Write for BoundedBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(io::Error::other(
                "Decoded audio exceeds its prevalidated output byte count",
            ));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(format: u16, bits: u16, rate: u32, channels: u16, pcm: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&format.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        let align = channels * (bits / 8);
        bytes.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
        bytes.extend_from_slice(&align.to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        bytes.extend_from_slice(pcm);
        bytes
    }
    fn fsb_pcm(codec: u32, frames: u64, data: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x44];
        bytes[..4].copy_from_slice(b"FSB5");
        bytes[4..8].copy_from_slice(&1u32.to_le_bytes());
        bytes[8..12].copy_from_slice(&1u32.to_le_bytes());
        bytes[12..16].copy_from_slice(&8u32.to_le_bytes());
        bytes[20..24].copy_from_slice(&(data.len() as u32).to_le_bytes());
        bytes[24..28].copy_from_slice(&codec.to_le_bytes());
        bytes[0x3c..0x44].copy_from_slice(&((frames << 34) | (9 << 1)).to_le_bytes());
        bytes.extend_from_slice(data);
        bytes
    }
    #[test]
    fn audits_generated_pcm_wave_and_fsb_without_retaining_samples_in_report() {
        let pcm: Vec<_> = [0i16, 16384, -32768, 32767]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        for (payload, codec) in [
            (wave(1, 16, 48000, 1, &pcm), "riff_wave_pcm"),
            (fsb_pcm(2, 4, &pcm), "fsb5_pcm"),
        ] {
            let report = audit(
                &Region::from_bytes(payload),
                Some(16),
                48000,
                1,
                4.0 / 48000.0,
            )
            .unwrap();
            assert_eq!(report.codec, codec);
            assert_eq!(report.frames, 4);
            assert_eq!(report.pcm_bytes, 8);
            assert_eq!(report.pcm_sha256, format!("{:x}", Sha256::digest(&pcm)));
            assert_eq!(report.peak_abs, 1.0);
            assert!(report.finite_samples);
            let json = serde_json::to_value(report).unwrap();
            assert!(json.get("samples").is_none());
        }
    }
    #[test]
    fn refuses_nonfinite_float_before_conversion_can_hide_it() {
        for sample in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let raw = sample.to_le_bytes();
            let wav = Region::from_bytes(wave(3, 32, 48000, 1, &raw));
            assert!(audit(&wav, Some(32), 48000, 1, 1.0 / 48000.0).is_err());
            let fsb = Region::from_bytes(fsb_pcm(5, 1, &raw));
            assert!(audit(&fsb, Some(16), 48000, 1, 1.0 / 48000.0).is_err());
        }
    }
    #[test]
    fn checks_input_output_duration_and_expected_metadata_budgets() {
        let oversized = Region::from_bytes(vec![0u8; MAX_INPUT as usize + 1]);
        assert!(
            audit(&oversized, None, 48000, 1, 1.0)
                .unwrap_err()
                .contains("4MiB")
        );
        let small = Region::from_bytes(wave(1, 16, 48000, 1, &[0; 8]));
        for duration in [f64::NAN, f64::INFINITY, -1.0, 0.0, 10.01] {
            assert!(audit(&small, None, 48000, 1, duration).is_err());
        }
        assert!(audit(&small, None, 44100, 1, 4.0 / 48000.0).is_err());
        assert!(audit(&small, None, 48000, 2, 4.0 / 48000.0).is_err());
        assert!(audit(&small, None, 48000, 1, 0.1).is_err());
        let excessive = Region::from_bytes(fsb_pcm(2, 480_001, &[0; 2]));
        assert!(
            audit(&excessive, None, 48000, 1, 10.0)
                .unwrap_err()
                .contains("10 seconds")
        );
        let mut output = BoundedBuffer {
            bytes: Vec::new(),
            limit: 3,
        };
        assert!(output.write_all(&[0; 4]).is_err());
        assert!(output.bytes.is_empty());
    }
    #[test]
    fn rejects_multi_subsound_unknown_codec_and_malformed_ranges_or_counts() {
        let mut multiple = fsb_pcm(2, 1, &[0; 2]);
        multiple[8..12].copy_from_slice(&2u32.to_le_bytes());
        assert!(
            audit(&Region::from_bytes(multiple), None, 48000, 1, 1.0 / 48000.0)
                .unwrap_err()
                .contains("one subsound")
        );
        let unknown = fsb_pcm(99, 1, &[0; 2]);
        assert!(
            audit(&Region::from_bytes(unknown), None, 48000, 1, 1.0 / 48000.0)
                .unwrap_err()
                .contains("Unsupported FSB5 codec")
        );
        let short = fsb_pcm(2, 100, &[0; 2]);
        assert!(audit(&Region::from_bytes(short), None, 48000, 1, 100.0 / 48000.0).is_err());
        let mut malformed = wave(1, 16, 48000, 1, &[0; 8]);
        malformed[40..44].copy_from_slice(&100u32.to_le_bytes());
        assert!(
            audit(
                &Region::from_bytes(malformed),
                None,
                48000,
                1,
                4.0 / 48000.0
            )
            .is_err()
        );
        assert!(audit(&Region::from_bytes(vec![1, 2, 3]), None, 48000, 1, 1.0).is_err());
    }
    #[test]
    fn validates_float_samples_and_non_silent_stereo_frame_count() {
        let pcm: Vec<_> = [0.0f32, 0.5, -0.75, 1.5]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let report = audit(
            &Region::from_bytes(wave(3, 32, 48000, 2, &pcm)),
            None,
            48000,
            2,
            2.0 / 48000.0,
        )
        .unwrap();
        assert_eq!(report.frames, 2);
        assert_eq!(report.peak_abs, 1.5);
        assert_eq!(report.pcm_sample_format, "ieee_float32_le");
    }
    #[test]
    fn inspects_headers_without_marking_unknown_codec_decoded_and_accepts_native_pcm8_tail() {
        let payload = Region::from_bytes(fsb_pcm(99, 4800, &[0; 2]));
        let header = inspect(&payload).unwrap();
        assert_eq!(header.frames, 4800);
        assert_eq!(header.codec, "fsb5_codec_99_unsupported");
        assert!(audit(&payload, None, 48000, 1, 0.1).is_err());
        let payload = Region::from_bytes(fsb_pcm(1, 3, &[0, 128, 255]));
        assert_eq!(inspect(&payload).unwrap().frames, 3);
        let decoded = audit(&payload, Some(8), 48000, 1, 3.0 / 48000.0).unwrap();
        assert_eq!(decoded.pcm_sample_format, "unsigned_pcm8");
        assert_eq!(decoded.pcm_bytes, 3);
    }

    fn assert_typed_samples(bytes: Vec<u8>, bits: Option<u16>, channels: u16, expected: &[f32]) {
        let payload = Region::from_bytes(bytes);
        let frames = expected.len() / usize::from(channels);
        let duration = frames as f64 / 48000.0;
        let metadata_only = audit(&payload, bits, 48000, channels, duration).unwrap();
        let (report, pcm) = decode(&payload, bits, 48000, channels, duration).unwrap();
        assert_eq!(pcm.sample_rate, 48000);
        assert_eq!(pcm.channels, channels);
        assert_eq!(pcm.samples.len(), expected.len());
        // Bit comparison also protects the sign of authored floating zero.
        assert_eq!(
            pcm.samples
                .iter()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>(),
            expected
                .iter()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>()
        );
        assert_eq!(report.frames, frames as u64);
        assert_eq!(
            serde_json::to_value(report).unwrap(),
            serde_json::to_value(metadata_only).unwrap()
        );
    }

    #[test]
    fn typed_decode_preserves_unsigned8_mono_and_signed_integer_stereo() {
        assert_typed_samples(
            wave(1, 8, 48000, 1, &[0, 128, 255]),
            None,
            1,
            &[-1.0, 0.0, 127.0 / 128.0],
        );
        let pcm16: Vec<_> = [i16::MIN, -1, 0, 1, 16384, i16::MAX]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        assert_typed_samples(
            wave(1, 16, 48000, 2, &pcm16),
            None,
            2,
            &[
                -1.0,
                -1.0 / 32768.0,
                0.0,
                1.0 / 32768.0,
                0.5,
                32767.0 / 32768.0,
            ],
        );
        let pcm24: Vec<_> = [-8388608i32, -1, 0, 1, 4194304, 8388607]
            .into_iter()
            .flat_map(|value| {
                let bytes = value.to_le_bytes();
                [bytes[0], bytes[1], bytes[2]]
            })
            .collect();
        assert_typed_samples(
            wave(1, 24, 48000, 2, &pcm24),
            None,
            2,
            &[
                -1.0,
                -1.0 / 8388608.0,
                0.0,
                1.0 / 8388608.0,
                0.5,
                8388607.0 / 8388608.0,
            ],
        );
        let pcm32: Vec<_> = [i32::MIN, -1, 0, 1, 1073741824, i32::MAX]
            .into_iter()
            .flat_map(i32::to_le_bytes)
            .collect();
        assert_typed_samples(
            wave(1, 32, 48000, 2, &pcm32),
            None,
            2,
            &[-1.0, -1.0 / 2147483648.0, 0.0, 1.0 / 2147483648.0, 0.5, 1.0],
        );
    }

    #[test]
    fn typed_decode_preserves_float_amplitude_and_authored_negative_zero() {
        // Gain/clipping policy belongs to the bank/mixer. This bridge preserves
        // the finite source amplitude even when it exceeds that later contract.
        let expected = [-0.0f32, 0.5, -0.75, 16.5, f32::MAX, -f32::MAX];
        let pcm: Vec<_> = expected.into_iter().flat_map(f32::to_le_bytes).collect();
        assert_typed_samples(wave(3, 32, 48000, 2, &pcm), None, 2, &expected);
    }

    #[test]
    fn typed_decode_uses_native_fsb_big_endian_pcm_and_float_conversion() {
        let expected = [-1.0f32, 0.5, 0.0, 32767.0 / 32768.0];
        let big: Vec<_> = [i16::MIN, 16384, 0, i16::MAX]
            .into_iter()
            .flat_map(i16::to_be_bytes)
            .collect();
        let mut payload = fsb_pcm(2, 4, &big);
        payload[0x20..0x24].copy_from_slice(&1u32.to_le_bytes());
        assert_typed_samples(payload, Some(16), 1, &expected);

        let expected = [-0.0f32, 0.25, -0.75, 1.5];
        let big: Vec<_> = expected.into_iter().flat_map(f32::to_be_bytes).collect();
        let mut payload = fsb_pcm(5, 4, &big);
        payload[0x20..0x24].copy_from_slice(&1u32.to_le_bytes());
        assert_typed_samples(payload, Some(32), 1, &expected);
    }

    #[test]
    fn typed_decode_rejects_nonfinite_truncated_and_incomplete_pcm_frames() {
        for sample in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for big_endian in [false, true] {
                let raw = if big_endian {
                    sample.to_be_bytes()
                } else {
                    sample.to_le_bytes()
                };
                let mut fsb = fsb_pcm(5, 1, &raw);
                fsb[0x20..0x24].copy_from_slice(&u32::from(big_endian).to_le_bytes());
                assert!(
                    decode(&Region::from_bytes(fsb), Some(16), 48000, 1, 1.0 / 48000.0).is_err()
                );
            }
            let wave = Region::from_bytes(wave(3, 32, 48000, 1, &sample.to_le_bytes()));
            assert!(decode(&wave, None, 48000, 1, 1.0 / 48000.0).is_err());
        }
        let mut truncated = wave(1, 16, 48000, 1, &[0, 0, 0, 0]);
        truncated.pop();
        assert!(
            decode(
                &Region::from_bytes(truncated),
                None,
                48000,
                1,
                2.0 / 48000.0
            )
            .is_err()
        );
        let partial = Region::from_bytes(wave(1, 16, 48000, 2, &[0; 6]));
        assert!(decode(&partial, None, 48000, 2, 1.0 / 48000.0).is_err());
        let excess = Region::from_bytes(fsb_pcm(2, 480001, &[0; 2]));
        assert!(decode(&excess, Some(16), 48000, 1, 10.0).is_err());
    }

    #[test]
    fn typed_pcm_checks_retained_byte_limit_and_overflow_without_allocating() {
        let max_samples = MAX_OUTPUT / size_of::<f32>() as u64;
        assert_eq!(
            retained_sample_count(max_samples, 1).unwrap() as u64,
            max_samples
        );
        assert!(retained_sample_count(max_samples + 1, 1).is_err());
        assert_eq!(
            retained_sample_count(max_samples / 2, 2).unwrap() as u64,
            max_samples
        );
        assert!(retained_sample_count(max_samples / 2 + 1, 2).is_err());
        assert!(retained_sample_count(u64::MAX, 2).is_err());
        assert!(retained_sample_count(u64::MAX / 2, 1).is_err());
        assert!(retained_sample_count(0, 1).is_err());
        assert!(retained_sample_count(1, 0).is_err());
        assert!(retained_sample_count(1, 3).is_err());
    }

    #[test]
    fn typed_decode_retains_exact_ten_second_stereo_frame_count() {
        let frames = 96000 * 10;
        let mut source = vec![128u8; frames * 2];
        source[0] = 0;
        source[frames * 2 - 1] = 255;
        let payload = Region::from_bytes(wave(1, 8, 96000, 2, &source));
        let (audit, pcm) = decode(&payload, None, 96000, 2, 10.0).unwrap();
        assert_eq!(audit.frames, frames as u64);
        assert_eq!(pcm.samples.len(), frames * 2);
        assert_eq!(pcm.samples[0], -1.0);
        assert_eq!(pcm.samples[frames * 2 - 1], 127.0 / 128.0);
        assert!(
            pcm.samples[1..frames * 2 - 1]
                .iter()
                .all(|value| *value == 0.0)
        );
        assert!(pcm.samples.len() * size_of::<f32>() <= MAX_OUTPUT as usize);
    }
}
