//! Bounded offline PCM and a single-owner DSP mixer. No device, I/O, locks or
//! allocations occur in apply()/next_stereo(). Clip storage lives in the bank;
//! ending or stopping a voice never releases an individual PCM allocation.

use std::{fmt, sync::Arc};

pub(crate) const MAX_VOICES: usize = 32;
// Movement and local interactions share one bank and the same voice pool.
const MAX_CLIPS: usize = native_assets::cache::audio::MAX_CLIPS;
const MAX_CLIP_BYTES: usize = 16 * 1024 * 1024;
const MAX_BANK_BYTES: usize = 32 * 1024 * 1024;
const MIN_SAMPLE_RATE: u32 = 8_000;
const MAX_SAMPLE_RATE: u32 = 192_000;
const MAX_SECONDS: usize = 10;
// Two original food clips run for 495,360 frames at 44,100 Hz.
const MAX_INTERACTION_SECONDS: usize = 12;

/// Only immutable sample ranges reach the device. Arc clones happen at installation.
pub(super) struct SampleBank(pub Box<[f32]>);
struct Samples {
    bank: Arc<SampleBank>,
    range: std::ops::Range<usize>,
}
impl std::ops::Deref for Samples {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        &self.bank.0[self.range.clone()]
    }
}

pub(crate) struct PcmClip {
    channels: u16,
    sample_rate: u32,
    frames: usize,
    samples: Samples,
}

impl fmt::Debug for PcmClip {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PcmClip")
            .field("info", &self.info())
            .finish()
    }
}

impl PcmClip {
    pub(super) fn from_bank(
        channels: u16,
        sample_rate: u32,
        bank: Arc<SampleBank>,
        range: std::ops::Range<usize>,
    ) -> Result<Self, String> {
        let slice = bank
            .0
            .get(range.clone())
            .ok_or("PCM range outside validated bank")?;
        let frames = Self::check_length(channels, sample_rate, slice.len(), MAX_SECONDS)?;
        Self::checked(channels, sample_rate, frames, Samples { bank, range })
    }
    pub(crate) fn new(channels: u16, sample_rate: u32, samples: Vec<f32>) -> Result<Self, String> {
        let frames = Self::check_length(channels, sample_rate, samples.len(), MAX_SECONDS)?;
        Self::from_frames(channels, sample_rate, frames, samples)
    }

    pub(super) fn interaction_size(
        channels: u16,
        rate: u32,
        bytes: usize,
    ) -> Result<usize, String> {
        if !bytes.is_multiple_of(size_of::<f32>()) {
            return Err("Partial item PCM sample".into());
        }
        let count = bytes / size_of::<f32>();
        Self::check_length(channels, rate, count, MAX_INTERACTION_SECONDS)?;
        Ok(count)
    }

    /// Validate the complete extent before allocating the final sample storage.
    pub(super) fn read_interaction_pcm(
        channels: u16,
        sample_rate: u32,
        bytes: usize,
        fill: impl FnOnce(&mut [f32]) -> Result<(), String>,
    ) -> Result<Self, String> {
        let count = Self::interaction_size(channels, sample_rate, bytes)?;
        let frames = count / usize::from(channels);
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(count)
            .map_err(|_| "Item PCM allocation failed")?;
        samples.resize(count, 0.);
        fill(&mut samples)?;
        Self::from_frames(channels, sample_rate, frames, samples)
    }

    #[cfg(test)]
    pub(super) fn inspect_pcm(&self) -> (ClipInfo, &[f32]) {
        (self.info(), &self.samples)
    }

    // Pre-streaming slice decoder retained only as a comparison oracle.
    #[cfg(test)]
    pub(super) fn from_interaction_pcm(
        channels: u16,
        sample_rate: u32,
        src: &[u8],
    ) -> Result<Self, String> {
        let (words, tail) = src.as_chunks::<4>();
        if !tail.is_empty() {
            return Err("Partial item PCM sample".into());
        }
        let frames =
            Self::check_length(channels, sample_rate, words.len(), MAX_INTERACTION_SECONDS)?;
        let samples = words.iter().copied().map(f32::from_le_bytes).collect();
        Self::from_frames(channels, sample_rate, frames, samples)
    }

    fn check_length(
        channels: u16,
        sample_rate: u32,
        sample_count: usize,
        seconds: usize,
    ) -> Result<usize, String> {
        if !matches!(channels, 1 | 2) {
            return Err("PCM supports only mono or stereo".into());
        }
        if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sample_rate) {
            return Err("PCM sample rate must be 8000..192000 Hz".into());
        }
        if sample_count == 0 || !sample_count.is_multiple_of(usize::from(channels)) {
            return Err("PCM must contain complete, nonempty interleaved frames".into());
        }
        let bytes = sample_count
            .checked_mul(size_of::<f32>())
            .ok_or("PCM byte count overflow")?;
        if bytes > MAX_CLIP_BYTES {
            return Err("PCM clip exceeds 16 MiB".into());
        }
        let frames = sample_count / usize::from(channels);
        let frame_limit = (sample_rate as usize)
            .checked_mul(seconds)
            .ok_or("PCM duration overflow")?;
        if frames > frame_limit {
            return Err(format!("PCM clip exceeds {seconds} seconds"));
        }
        Ok(frames)
    }

    fn from_frames(
        channels: u16,
        sample_rate: u32,
        frames: usize,
        samples: Vec<f32>,
    ) -> Result<Self, String> {
        let range = 0..samples.len();
        let bank = Arc::new(SampleBank(samples.into_boxed_slice()));
        Self::checked(channels, sample_rate, frames, Samples { bank, range })
    }
    fn checked(
        channels: u16,
        sample_rate: u32,
        frames: usize,
        samples: Samples,
    ) -> Result<Self, String> {
        if samples
            .iter()
            .any(|sample| !sample.is_finite() || sample.abs() > 16.0)
        {
            return Err("PCM samples must be finite and in -16..16".into());
        }
        Ok(Self {
            channels,
            sample_rate,
            frames,
            samples,
        })
    }

    fn info(&self) -> ClipInfo {
        ClipInfo {
            channels: self.channels,
            sample_rate: self.sample_rate,
            frames: self.frames as u64,
            bytes: self.samples.len() * size_of::<f32>(),
        }
    }

    fn interpolated_stereo(&self, cursor: f64) -> [f32; 2] {
        // Integer duration decides whether the voice is active. A rounded f64
        // phase can already equal the endpoint on its last eligible frame;
        // hold the final source frame rather than indexing past the buffer.
        let cursor = cursor.min((self.frames - 1) as f64);
        let frame = cursor as usize;
        // The last frame is held until the nominal clip endpoint. This does
        // not insert silence into the authored buffer or change its channels.
        let next = (frame + 1).min(self.frames - 1);
        let fraction = cursor - frame as f64;
        let sample = |channel: usize| {
            let a = f64::from(self.samples[frame * usize::from(self.channels) + channel]);
            let b = f64::from(self.samples[next * usize::from(self.channels) + channel]);
            (a + (b - a) * fraction) as f32
        };
        if self.channels == 1 {
            let value = sample(0);
            [value, value]
        } else {
            [sample(0), sample(1)]
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ClipInfo {
    pub channels: u16,
    pub sample_rate: u32,
    pub frames: u64,
    pub bytes: usize,
}

pub(crate) struct ClipBank {
    clips: Box<[PcmClip]>,
    has_interactions: bool,
    bytes: usize,
}
impl fmt::Debug for ClipBank {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClipBank")
            .field("clips", &self.len())
            .field("pcm_bytes", &self.bytes)
            .finish()
    }
}
fn checked_payload(offset: usize, clips: &[PcmClip], limit: usize) -> Result<usize, String> {
    if clips.len() > MAX_CLIPS.saturating_sub(offset) {
        return Err("PCM bank exceeds 512 clips".into());
    }
    let bytes = clips
        .iter()
        .try_fold(0usize, |n, clip| n.checked_add(clip.info().bytes))
        .ok_or("PCM bank byte count overflow")?;
    if bytes > limit {
        return Err("PCM bank exceeds byte budget".into());
    }
    Ok(bytes)
}

impl ClipBank {
    pub(crate) fn new(clips: Vec<PcmClip>) -> Result<Self, String> {
        let bytes = checked_payload(0, &clips, MAX_BANK_BYTES)
            .map_err(|why| format!("Movement PCM bank (32 MiB): {why}"))?;
        Ok(Self {
            clips: clips.into_boxed_slice(),
            bytes,
            has_interactions: false,
        })
    }

    /// The optional item bank gets a separate budget, attached exactly once.
    pub(super) fn with_interactions(self, extra: Vec<PcmClip>) -> Result<Self, String> {
        if self.has_interactions {
            return Err("Item audio already attached".into());
        }
        let bytes = checked_payload(self.len(), &extra, super::interactions::MAX_BYTES)?;
        let mut clips = self.clips.into_vec();
        clips.extend(extra);
        Ok(Self {
            bytes: self.bytes + bytes,
            clips: clips.into_boxed_slice(),
            has_interactions: true,
        })
    }

    pub(super) fn pcm_bytes(&self) -> usize {
        self.bytes
    }

    pub(crate) fn len(&self) -> usize {
        self.clips.len()
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }
    #[cfg(test)]
    pub(crate) fn clip_info(&self, id: ClipId) -> Option<ClipInfo> {
        self.clips.get(usize::from(id.0)).map(PcmClip::info)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ClipId(pub u16);
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Play {
    pub clip: ClipId,
    pub gain: f32,
    pub pan: f32,
    pub pitch: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    Play(Play),
    StopAll,
}
impl Command {
    pub(super) fn valid_for(&self, clips: usize) -> bool {
        match self {
            Self::StopAll => true,
            Self::Play(play) => {
                usize::from(play.clip.0) < clips
                    && play.gain.is_finite()
                    && (0.0..=1.0).contains(&play.gain)
                    && play.pan.is_finite()
                    && (-1.0..=1.0).contains(&play.pan)
                    && play.pitch.is_finite()
                    && (0.25..=4.0).contains(&play.pitch)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct MixerStats {
    pub rendered_frames: u64,
    pub completed_voices: u64,
    pub rejected_commands: u64,
    pub active_voices: u64,
}
#[derive(Debug)]
struct Voice {
    streamed: Option<Arc<PcmClip>>,
    clip: ClipId,
    cursor: f64,
    output_frames: u64,
    end_frames: u64,
    step: f64,
    left_gain: f32,
    right_gain: f32,
}

#[derive(Debug)]
pub(crate) struct Mixer {
    bank: Arc<ClipBank>,
    output_rate: u32,
    voices: [Option<Voice>; MAX_VOICES],
    stats: MixerStats,
}
impl Mixer {
    pub(crate) fn new(bank: Arc<ClipBank>, output_rate: u32) -> Result<Self, String> {
        if !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&output_rate) {
            return Err("Mixer output rate must be 8000..192000 Hz".into());
        }
        Ok(Self {
            bank,
            output_rate,
            voices: [const { None }; MAX_VOICES],
            stats: MixerStats::default(),
        })
    }

    /// Full voice storage rejects the newest request. StopAll cancels voices;
    /// cancelled voices are not counted as naturally completed clips.
    #[cfg(test)]
    pub(crate) fn apply(&mut self, command: Command) -> bool {
        self.apply_ready(command, None)
    }

    pub(super) fn apply_ready(&mut self, command: Command, streamed: Option<Arc<PcmClip>>) -> bool {
        if !command.valid_for(if streamed.is_some() {
            usize::MAX
        } else {
            self.bank.len()
        }) {
            self.stats.rejected_commands = self.stats.rejected_commands.saturating_add(1);
            return false;
        }
        match command {
            Command::StopAll => {
                self.voices.fill_with(|| None);
                self.stats.active_voices = 0;
                true
            }
            Command::Play(play) => {
                let Some(slot) = self.voices.iter_mut().find(|voice| voice.is_none()) else {
                    self.stats.rejected_commands = self.stats.rejected_commands.saturating_add(1);
                    return false;
                };
                let clip = streamed
                    .as_deref()
                    .unwrap_or_else(|| &self.bank.clips[usize::from(play.clip.0)]);
                *slot = Some(Voice {
                    clip: play.clip,
                    cursor: 0.0,
                    output_frames: 0,
                    end_frames: output_frame_budget(clip, self.output_rate, play.pitch),
                    step: f64::from(clip.sample_rate) / f64::from(self.output_rate)
                        * f64::from(play.pitch),
                    left_gain: play.gain * (1.0 - play.pan).min(1.0),
                    right_gain: play.gain * (1.0 + play.pan).min(1.0),
                    streamed,
                });
                self.stats.active_voices = self.stats.active_voices.saturating_add(1);
                true
            }
        }
    }

    /// One output frame, independent of render FPS and callback block size.
    /// The caller can convert or downmix this stereo value for its device.
    pub(crate) fn next_stereo(&mut self) -> [f32; 2] {
        let mut output = [0.0; 2];
        for slot in &mut self.voices {
            let Some(voice) = slot.as_mut() else {
                continue;
            };
            let clip = voice
                .streamed
                .as_deref()
                .unwrap_or_else(|| &self.bank.clips[usize::from(voice.clip.0)]);
            let sample = clip.interpolated_stereo(voice.cursor);
            output[0] += sample[0] * voice.left_gain;
            output[1] += sample[1] * voice.right_gain;
            voice.output_frames += 1;
            // Deriving phase from an integer frame counter avoids cumulative
            // addition drift at rational rates, while retaining f64 precision.
            voice.cursor = voice.output_frames as f64 * voice.step;
            if voice.output_frames >= voice.end_frames {
                *slot = None;
                self.stats.completed_voices = self.stats.completed_voices.saturating_add(1);
                self.stats.active_voices = self.stats.active_voices.saturating_sub(1);
            }
        }
        self.stats.rendered_frames = self.stats.rendered_frames.saturating_add(1);
        output.map(|sample| sample.clamp(-1.0, 1.0))
    }
    pub(crate) fn stats(&self) -> MixerStats {
        self.stats
    }
}

/// Exact duration for the validated normal-positive f32 pitch domain 0.25..4.
/// pitch = mantissa / 2^(150-exponent); source/output rates are integers.
/// Ceil uses u128, never a rounded float endpoint. Existing clip/rate bounds
/// keep all intermediates in u128 and the result at most 9_216_000 frames.
fn output_frame_budget(clip: &PcmClip, output_rate: u32, pitch: f32) -> u64 {
    let bits = pitch.to_bits();
    let exponent = (bits >> 23) & 0xff;
    let mantissa = (bits & 0x7f_ffff) | 0x80_0000;
    let shift = 150 - exponent;
    let numerator = (clip.frames as u128 * u128::from(output_rate)) << shift;
    let denominator = u128::from(clip.sample_rate) * u128::from(mantissa);
    numerator.div_ceil(denominator) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_uses_one_bank_and_holds_endpoints_inside_each_range() {
        let bank = Arc::new(SampleBank(vec![1., 2., 3., 4.].into_boxed_slice()));
        let a = PcmClip::from_bank(1, 8000, bank.clone(), 0..2).unwrap();
        let b = PcmClip::from_bank(1, 8000, bank.clone(), 2..4).unwrap();
        assert_eq!(a.samples.as_ptr(), bank.0.as_ptr());
        assert_eq!(b.samples.as_ptr(), bank.0[2..].as_ptr());
        assert!(PcmClip::from_bank(1, 8000, bank.clone(), 2..5).is_err());
        drop(bank);
        assert_eq!(a.interpolated_stereo(1.9), [2., 2.]);
        assert_eq!(b.interpolated_stereo(0.), [3., 3.]);
    }

    fn clip(channels: u16, rate: u32, samples: &[f32]) -> PcmClip {
        PcmClip::new(channels, rate, samples.to_vec()).unwrap()
    }
    fn mixer(clip: PcmClip, rate: u32) -> Mixer {
        Mixer::new(Arc::new(ClipBank::new(vec![clip]).unwrap()), rate).unwrap()
    }
    fn play(gain: f32, pan: f32, pitch: f32) -> Command {
        Command::Play(Play {
            clip: ClipId(0),
            gain,
            pan,
            pitch,
        })
    }

    #[test]
    fn pcm_validation_covers_channels_rates_frames_finite_values_and_limits() {
        for channels in [0, 3, u16::MAX] {
            assert!(PcmClip::new(channels, 8000, vec![0.0]).is_err());
        }
        for rate in [0, 7999, 192001, u32::MAX] {
            assert!(PcmClip::new(1, rate, vec![0.0]).is_err());
        }
        for samples in [
            vec![],
            vec![f32::NAN],
            vec![f32::INFINITY],
            vec![16.01],
            vec![-16.01],
        ] {
            assert!(PcmClip::new(1, 8000, samples).is_err());
        }
        assert!(PcmClip::new(2, 8000, vec![0.0; 3]).is_err());
        assert!(
            PcmClip::new(1, 8000, vec![0.0; 80001])
                .unwrap_err()
                .contains("10 seconds")
        );
        assert!(
            PcmClip::new(2, 192000, vec![0.0; MAX_CLIP_BYTES / 4 + 2])
                .unwrap_err()
                .contains("16 MiB")
        );
        assert!(PcmClip::new(1, 192000, vec![-16.0, 16.0]).is_ok());
    }

    #[test]
    fn pcm_compaction_and_clip_info_do_not_preserve_unused_capacity() {
        let mut samples = Vec::with_capacity(4096);
        samples.extend([0.25, -0.5]);
        let bank = ClipBank::new(vec![PcmClip::new(2, 8000, samples).unwrap()]).unwrap();
        assert_eq!(bank.len(), 1);
        assert!(!bank.is_empty());
        assert_eq!(
            bank.clip_info(ClipId(0)),
            Some(ClipInfo {
                channels: 2,
                sample_rate: 8000,
                frames: 1,
                bytes: 8
            })
        );
        assert_eq!(bank.clip_info(ClipId(1)), None);
        assert_eq!(bank.clip_info(ClipId(u16::MAX)), None);
        assert_eq!(bank.clips[0].samples.len(), 2);
    }

    #[test]
    fn empty_bank_is_silent_and_clip_count_is_inclusive() {
        let bank = Arc::new(ClipBank::new(vec![]).unwrap());
        assert!(bank.is_empty());
        let mut mixer = Mixer::new(Arc::clone(&bank), 48000).unwrap();
        assert!(!play(1.0, 0.0, 1.0).valid_for(bank.len()));
        assert_eq!(mixer.next_stereo(), [0.0; 2]);
        assert_eq!(mixer.stats().rendered_frames, 1);
        assert!(mixer.apply(Command::StopAll));
        let clips = (0..MAX_CLIPS).map(|_| clip(1, 8000, &[0.0])).collect();
        assert_eq!(ClipBank::new(clips).unwrap().len(), MAX_CLIPS);
        let clips = (0..=MAX_CLIPS).map(|_| clip(1, 8000, &[0.0])).collect();
        assert!(ClipBank::new(clips).is_err());
        for rate in [0, 7999, 192001] {
            assert!(Mixer::new(Arc::clone(&bank), rate).is_err());
        }
    }

    #[test]
    fn aggregate_pcm_byte_budget_accepts_exact_limit_and_rejects_one_more_frame() {
        let make_clips = || {
            (0..8)
                .map(|_| PcmClip::new(1, 192000, vec![0.0; MAX_BANK_BYTES / 8 / 4]).unwrap())
                .collect::<Vec<_>>()
        };
        let bank = ClipBank::new(make_clips()).unwrap();
        assert_eq!(bank.bytes, MAX_BANK_BYTES);
        drop(bank);
        let mut clips = make_clips();
        clips.push(clip(1, 8000, &[0.0]));
        assert!(ClipBank::new(clips).unwrap_err().contains("32 MiB"));
    }

    #[test]
    fn longer_clips_only_allowed_for_item_pcm() {
        let raw = vec![0u8; 12 * 8_000 * 4 + 4];
        let exact = &raw[..raw.len() - 4];
        let sound = PcmClip::from_interaction_pcm(1, 8000, exact).unwrap();
        assert_eq!(sound.info().frames, 96_000);
        assert!(PcmClip::new(1, 8000, vec![0.; 96_000]).is_err());
        assert!(PcmClip::from_interaction_pcm(1, 8000, &raw).is_err());
        assert!(PcmClip::from_interaction_pcm(2, 8000, &raw).is_err());
        assert!(PcmClip::from_interaction_pcm(1, 8000, &[0; 5]).is_err());
        assert_eq!(output_frame_budget(&sound, 192_000, 0.25), 9_216_000);
    }

    #[test]
    fn shared_bank_keeps_separate_payload_limits_and_one_clip_id_space() {
        let item_bytes = super::super::interactions::MAX_BYTES;
        let mut items = (0..10)
            .map(|_| PcmClip::new(1, 192_000, vec![0.; item_bytes / 40]).unwrap())
            .collect::<Vec<_>>();
        let single = || clip(1, 8000, &[0.]);
        items.push(single());
        assert!(checked_payload(1, &items, item_bytes).is_err());
        items.pop();
        let bank = ClipBank::new(vec![single()])
            .unwrap()
            .with_interactions(items)
            .unwrap();
        assert_eq!(bank.pcm_bytes(), item_bytes + 4);
        assert!(bank.with_interactions(vec![single()]).is_err());
        let make = || ClipBank::new((1..MAX_CLIPS).map(|_| single()).collect()).unwrap();
        assert_eq!(
            make().with_interactions(vec![single()]).unwrap().len(),
            MAX_CLIPS
        );
        assert!(make().with_interactions(vec![single(), single()]).is_err());
    }

    #[test]
    fn mono_center_is_full_gain_in_both_channels_and_stereo_is_preserved() {
        let mut mono = mixer(clip(1, 8000, &[0.5]), 8000);
        assert!(mono.apply(play(0.5, 0.0, 1.0)));
        assert_eq!(mono.next_stereo(), [0.25, 0.25]);
        let mut stereo = mixer(clip(2, 8000, &[0.5, -0.25]), 8000);
        assert!(stereo.apply(play(1.0, 0.0, 1.0)));
        assert_eq!(stereo.next_stereo(), [0.5, -0.25]);
    }

    #[test]
    fn pan_attenuates_the_opposite_channel_without_crossfeed() {
        for (pan, expected) in [
            (-1.0, [0.5, 0.0]),
            (-0.5, [0.5, 0.125]),
            (0.5, [0.25, 0.25]),
            (1.0, [0.0, 0.25]),
        ] {
            let mut mixer = mixer(clip(2, 8000, &[0.5, 0.25]), 8000);
            mixer.apply(play(1.0, pan, 1.0));
            assert_eq!(mixer.next_stereo(), expected);
        }
    }

    #[test]
    fn half_rate_linear_resampling_holds_the_endpoint_and_completes_once() {
        let mut mixer = mixer(clip(1, 8000, &[0.0, 1.0, 0.0]), 16000);
        mixer.apply(play(1.0, 0.0, 1.0));
        let values: Vec<_> = (0..7).map(|_| mixer.next_stereo()[0]).collect();
        assert_eq!(values, [0.0, 0.5, 1.0, 0.5, 0.0, 0.0, 0.0]);
        assert_eq!(
            mixer.stats(),
            MixerStats {
                rendered_frames: 7,
                completed_voices: 1,
                rejected_commands: 0,
                active_voices: 0
            }
        );
    }

    #[test]
    fn pitch_changes_readout_speed_and_stop_all_cancels_without_completion() {
        let mut fast = mixer(clip(1, 8000, &[0.0, 0.25, 0.5, 0.75]), 8000);
        fast.apply(play(1.0, 0.0, 2.0));
        assert_eq!(fast.next_stereo(), [0.0; 2]);
        assert_eq!(fast.next_stereo(), [0.5; 2]);
        assert_eq!(fast.stats().completed_voices, 1);
        assert_eq!(fast.stats().active_voices, 0);
        let mut slow = mixer(clip(1, 8000, &[1.0; 4]), 8000);
        slow.apply(play(1.0, 0.0, 0.25));
        assert_eq!(slow.next_stereo(), [1.0; 2]);
        assert_eq!(slow.stats().active_voices, 1);
        assert!(slow.apply(Command::StopAll));
        assert_eq!(slow.next_stereo(), [0.0; 2]);
        assert_eq!(slow.stats().completed_voices, 0);
        assert_eq!(slow.stats().active_voices, 0);
    }

    #[test]
    fn full_voice_storage_rejects_newest_and_output_clamps_after_mixing() {
        let mut mixer = mixer(clip(1, 8000, &[0.5]), 8000);
        for _ in 0..MAX_VOICES {
            assert!(mixer.apply(play(1.0, 0.0, 1.0)));
        }
        assert!(!mixer.apply(play(1.0, 0.0, 1.0)));
        assert_eq!(mixer.stats().active_voices, 32);
        assert_eq!(mixer.next_stereo(), [1.0; 2]);
        assert_eq!(mixer.stats().completed_voices, 32);
        assert_eq!(mixer.stats().rejected_commands, 1);
        assert_eq!(mixer.stats().active_voices, 0);
        assert!(mixer.apply(play(1.0, 0.0, 1.0)));
        assert_eq!(mixer.stats().active_voices, 1);
        let mut negative = self::mixer(clip(1, 8000, &[-16.0]), 8000);
        negative.apply(play(1.0, 0.0, 1.0));
        assert_eq!(negative.next_stereo(), [-1.0; 2]);
    }

    #[test]
    fn invalid_commands_leave_voices_unchanged_and_rejections_are_counted() {
        let mut mixer = mixer(clip(1, 8000, &[1.0]), 8000);
        for command in [
            play(f32::NAN, 0.0, 1.0),
            play(1.01, 0.0, 1.0),
            play(-0.1, 0.0, 1.0),
            play(1.0, f32::INFINITY, 1.0),
            play(1.0, 1.01, 1.0),
            play(1.0, 0.0, 0.249),
            play(1.0, 0.0, 4.01),
            play(1.0, 0.0, f32::NAN),
            Command::Play(Play {
                clip: ClipId(1),
                gain: 1.0,
                pan: 0.0,
                pitch: 1.0,
            }),
        ] {
            assert!(!mixer.apply(command));
        }
        assert_eq!(mixer.stats().rejected_commands, 9);
        assert_eq!(mixer.stats().active_voices, 0);
        assert_eq!(mixer.next_stereo(), [0.0; 2]);
    }

    #[test]
    fn callback_partitioning_does_not_change_samples_or_phase() {
        let bank = Arc::new(
            ClipBank::new(vec![clip(1, 44100, &[0.0, 0.25, -0.5, 0.75].repeat(64))]).unwrap(),
        );
        let render = |partitions: &[usize]| {
            let mut mixer = Mixer::new(Arc::clone(&bank), 48000).unwrap();
            mixer.apply(play(0.25, -0.5, 1.1));
            let mut output = Vec::new();
            let mut part = 0;
            while output.len() < 600 {
                let frames = partitions[part % partitions.len()].min(600 - output.len());
                for _ in 0..frames {
                    output.push(mixer.next_stereo().map(f32::to_bits));
                }
                part += 1;
            }
            (output, mixer.stats())
        };
        assert_eq!(render(&[600]), render(&[1, 19, 64, 3, 7]));
    }

    #[test]
    fn rational_rate_endpoint_and_saturating_statistics_are_stable() {
        let mut mixer = mixer(PcmClip::new(1, 44100, vec![0.0; 44100]).unwrap(), 48000);
        mixer.apply(play(1.0, 0.0, 1.0));
        for _ in 0..48000 {
            mixer.next_stereo();
        }
        assert_eq!(mixer.stats().active_voices, 0);
        assert_eq!(mixer.stats().completed_voices, 1);
        mixer.stats.rendered_frames = u64::MAX;
        mixer.stats.completed_voices = u64::MAX;
        mixer.stats.rejected_commands = u64::MAX;
        assert!(mixer.apply(play(1.0, 0.0, 4.0)));
        mixer.apply(Command::StopAll);
        assert!(!mixer.apply(play(-1.0, 0.0, 1.0)));
        mixer.next_stereo();
        assert_eq!(mixer.stats().rendered_frames, u64::MAX);
        assert_eq!(mixer.stats().rejected_commands, u64::MAX);
        assert_eq!(mixer.stats().completed_voices, u64::MAX);
        let mut ending = self::mixer(clip(1, 8000, &[0.0]), 8000);
        ending.stats.completed_voices = u64::MAX;
        ending.apply(play(1.0, 0.0, 1.0));
        ending.next_stereo();
        assert_eq!(ending.stats().completed_voices, u64::MAX);
        assert_eq!(ending.stats().active_voices, 0);
    }

    #[test]
    fn three_quarter_pitch_finishes_on_exactly_14700_output_frames() {
        let mut mixer = mixer(PcmClip::new(1, 8000, vec![0.5; 8000]).unwrap(), 11025);
        assert!(mixer.apply(play(1.0, 0.0, 0.75)));
        for _ in 0..14699 {
            assert_eq!(mixer.next_stereo(), [0.5; 2]);
        }
        assert_eq!(mixer.stats().active_voices, 1);
        assert_eq!(mixer.stats().completed_voices, 0);
        assert_eq!(mixer.next_stereo(), [0.5; 2]);
        assert_eq!(mixer.stats().rendered_frames, 14700);
        assert_eq!(mixer.stats().active_voices, 0);
        assert_eq!(mixer.stats().completed_voices, 1);
        assert_eq!(mixer.next_stereo(), [0.0; 2]);
    }

    #[test]
    fn exact_f32_pitch_and_rate_ratios_keep_the_expected_integer_duration() {
        // Hard-coded rational results, including the adjacent binary32 values
        // on either side of 0.75. Do not round pitch to a decimal UI value.
        for (frames, source_rate, output_rate, pitch, expected) in [
            (100, 8000, 11025, 0.25, 552),
            (257, 44100, 48000, 1.5, 187),
            (8000, 8000, 44100, 1.25, 35280),
            (1, 192000, 8000, 4.0, 1),
            (1, 8000, 192000, 0.25, 96),
            (8000, 8000, 48000, f32::from_bits(0x3f8c_cccd), 43637),
            (8000, 8000, 11025, f32::from_bits(0x3f3f_ffff), 14701),
            (8000, 8000, 11025, f32::from_bits(0x3f40_0001), 14700),
        ] {
            let mut mixer = mixer(
                PcmClip::new(1, source_rate, vec![0.5; frames]).unwrap(),
                output_rate,
            );
            assert!(mixer.apply(play(1.0, 0.0, pitch)));
            for _ in 0..expected - 1 {
                mixer.next_stereo();
            }
            assert_eq!(
                mixer.stats().active_voices,
                1,
                "{frames}/{source_rate}->{output_rate}, pitch {pitch:?}"
            );
            assert_eq!(mixer.next_stereo(), [0.5; 2]);
            assert_eq!(mixer.stats().rendered_frames, expected);
            assert_eq!(mixer.stats().active_voices, 0, "pitch {pitch:?}");
            assert_eq!(mixer.stats().completed_voices, 1);
        }
    }

    #[test]
    fn rounded_phase_at_endpoint_holds_last_source_frame() {
        let clip = clip(1, 8000, &[0.25, 0.75]);
        assert_eq!(clip.interpolated_stereo(2.0), [0.75; 2]);
        assert_eq!(clip.interpolated_stereo(2.0000000000000004), [0.75; 2]);
    }
}
