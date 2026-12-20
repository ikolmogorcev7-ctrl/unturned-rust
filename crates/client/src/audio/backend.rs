//! Device control stays on the client thread; the callback owns its bounded mixer.

use super::mixer::{ClipBank, Command, Mixer, Play};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::Duration;

use super::{
    demand::{Ready, Worker},
    interactions::index::Index,
};
pub(super) const COMMAND_CAPACITY: usize = 128;

#[derive(Default)]
struct Shared {
    callbacks: AtomicU64,
    frames: AtomicU64,
    non_silent_frames: AtomicU64,
    completed: AtomicU64,
    active: AtomicU64,
    mixer_rejected: AtomicU64,
    errors: AtomicU64,
    xruns: AtomicU64,
    device_changes: AtomicU64,
    priority_denied: AtomicU64,
    failed: AtomicBool,
}

#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct AudioDiagnostics {
    pub sample_rate: u32,
    pub channels: u16,
    pub sample_format: &'static str,
    pub clips: usize,
    pub callbacks: u64,
    pub output_frames: u64,
    pub non_silent_frames: u64,
    pub completed_voices: u64,
    pub active_voices: u64,
    pub mixer_rejected_commands: u64,
    pub queue_overflows: u64,
    pub invalid_commands: u64,
    pub backend_errors: u64,
    pub xruns: u64,
    pub device_changes: u64,
    pub priority_denied: u64,
    pub failed: bool,
}

enum Feed {
    Direct(rtrb::Producer<Ready>),
    Demand(Worker),
}

pub(crate) struct NativeAudio {
    // Drop the stream (including callback ownership) before its queue/bank owners.
    stream: Option<cpal::Stream>,
    feed: Feed,
    clips: usize,
    _bank: Arc<ClipBank>,
    shared: Arc<Shared>,
    rate: u32,
    channels: u16,
    format: &'static str,
    queue_overflows: u64,
    invalid_commands: u64,
}
impl NativeAudio {
    pub fn start(bank: Arc<ClipBank>) -> Result<Self, String> {
        Self::start_indexed(bank, None, 0)
    }
    pub(super) fn start_indexed(
        bank: Arc<ClipBank>,
        index: Option<Index>,
        budget: usize,
    ) -> Result<Self, String> {
        let clips = bank.len() + index.as_ref().map_or(0, Index::len);
        if bank.is_empty() && index.is_none() {
            return Err("Audio bank has no decoded clips".into());
        }
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or("No default audio output device")?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("Audio output config: {e}"))?;
        let config = supported.config();
        validate_config(config.sample_rate, config.channels)?;
        let shared = Arc::new(Shared::default());
        let (producer, consumer) = rtrb::RingBuffer::new(COMMAND_CAPACITY);
        let feed = if let Some(source) = index {
            Feed::Demand(Worker::start(source, bank.len(), producer, budget)?)
        } else {
            Feed::Direct(producer)
        };
        let mixer = Mixer::new(Arc::clone(&bank), config.sample_rate)?;
        let (stream, format) = match supported.sample_format() {
            cpal::SampleFormat::F32 => (
                build::<f32>(&device, config, consumer, mixer, Arc::clone(&shared))?,
                "f32",
            ),
            cpal::SampleFormat::I16 => (
                build::<i16>(&device, config, consumer, mixer, Arc::clone(&shared))?,
                "i16",
            ),
            cpal::SampleFormat::U16 => (
                build::<u16>(&device, config, consumer, mixer, Arc::clone(&shared))?,
                "u16",
            ),
            other => {
                return Err(format!(
                    "Unsupported audio sample format {other:?}; supported: f32/i16/u16"
                ));
            }
        };
        stream
            .play()
            .map_err(|e| format!("Start audio output: {e}"))?;
        Ok(Self {
            stream: Some(stream),
            feed,
            clips,
            _bank: bank,
            shared,
            rate: config.sample_rate,
            channels: config.channels,
            format,
            queue_overflows: 0,
            invalid_commands: 0,
        })
    }
    /// Scheduling acceptance, not proof of audible output or SDK logical handling.
    pub fn try_play(&mut self, play: Play) -> bool {
        self.submit(Command::Play(play))
    }
    pub fn stop_all(&mut self) -> bool {
        self.submit(Command::StopAll)
    }
    fn submit(&mut self, command: Command) -> bool {
        if !command.valid_for(self.clips) || self.shared.failed.load(Ordering::Acquire) {
            self.invalid_commands = self.invalid_commands.saturating_add(1);
            return false;
        }
        let sent = match &mut self.feed {
            Feed::Direct(sender) => sender.push(Ready(command, None)).is_ok(),
            Feed::Demand(worker) => worker.push(command),
        };
        if !sent {
            self.queue_overflows = self.queue_overflows.saturating_add(1);
            return false;
        }
        true
    }
    pub(super) fn demand_report(&self) -> Option<super::demand::Report> {
        match &self.feed {
            Feed::Demand(w) => Some(w.report()),
            Feed::Direct(_) => None,
        }
    }
    pub fn diagnostics(&self) -> AudioDiagnostics {
        let s = &self.shared;
        AudioDiagnostics {
            sample_rate: self.rate,
            channels: self.channels,
            sample_format: self.format,
            clips: self.clips,
            callbacks: s.callbacks.load(Ordering::Relaxed),
            output_frames: s.frames.load(Ordering::Relaxed),
            non_silent_frames: s.non_silent_frames.load(Ordering::Relaxed),
            completed_voices: s.completed.load(Ordering::Relaxed),
            active_voices: s.active.load(Ordering::Relaxed),
            mixer_rejected_commands: s.mixer_rejected.load(Ordering::Relaxed),
            queue_overflows: self.queue_overflows,
            invalid_commands: self.invalid_commands,
            backend_errors: s.errors.load(Ordering::Relaxed),
            xruns: s.xruns.load(Ordering::Relaxed),
            device_changes: s.device_changes.load(Ordering::Relaxed),
            priority_denied: s.priority_denied.load(Ordering::Relaxed),
            failed: s.failed.load(Ordering::Acquire),
        }
    }
}
impl Drop for NativeAudio {
    fn drop(&mut self) {
        drop(self.stream.take());
    }
}

fn validate_config(rate: u32, channels: u16) -> Result<(), String> {
    if !(8000..=192000).contains(&rate) || !(1..=8).contains(&channels) {
        return Err("Audio output requires 8000..192000 Hz and 1..8 channels".into());
    }
    Ok(())
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut consumer: rtrb::Consumer<Ready>,
    mut mixer: Mixer,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = usize::from(config.channels);
    let error_state = Arc::clone(&shared);
    device
        .build_output_stream::<T, _, _>(
            config,
            move |output, _| {
                // Fixed work ceiling even if the producer continuously refills the ring.
                for _ in 0..COMMAND_CAPACITY {
                    let Ok(Ready(command, clip)) = consumer.pop() else {
                        break;
                    };
                    mixer.apply_ready(command, clip);
                }
                let non_silent = fill_output(output, channels, &mut mixer);
                let stats = mixer.stats();
                shared.callbacks.fetch_add(1, Ordering::Relaxed);
                shared
                    .frames
                    .store(stats.rendered_frames, Ordering::Relaxed);
                shared
                    .non_silent_frames
                    .fetch_add(non_silent, Ordering::Relaxed);
                shared
                    .completed
                    .store(stats.completed_voices, Ordering::Relaxed);
                shared.active.store(stats.active_voices, Ordering::Relaxed);
                shared
                    .mixer_rejected
                    .store(stats.rejected_commands, Ordering::Relaxed);
            },
            move |error| {
                // Our handler only updates atomics. CPAL's error delivery can
                // itself lock and own an allocated message; this is not a
                // guarantee about the complete backend error path.
                error_state.errors.fetch_add(1, Ordering::Relaxed);
                match error.kind() {
                    cpal::ErrorKind::DeviceChanged => {
                        error_state.device_changes.fetch_add(1, Ordering::Relaxed);
                    }
                    cpal::ErrorKind::Xrun => {
                        error_state.xruns.fetch_add(1, Ordering::Relaxed);
                    }
                    cpal::ErrorKind::RealtimeDenied => {
                        error_state.priority_denied.fetch_add(1, Ordering::Relaxed);
                    }
                    _ => error_state.failed.store(true, Ordering::Release),
                }
            },
            Some(Duration::from_secs(3)),
        )
        .map_err(|e| format!("Build audio stream: {e}"))
}

fn fill_output<T: cpal::SizedSample + cpal::FromSample<f32>>(
    output: &mut [T],
    channels: usize,
    mixer: &mut Mixer,
) -> u64 {
    output.fill(T::from_sample(0.0));
    if !(1..=8).contains(&channels) {
        return 0;
    }
    let mut non_silent = 0;
    for frame in output.chunks_exact_mut(channels) {
        let [left, right] = mixer.next_stereo();
        if channels == 1 {
            frame[0] = T::from_sample((left + right) * 0.5);
        } else {
            frame[0] = T::from_sample(left);
            frame[1] = T::from_sample(right);
        }
        if frame.iter().any(|sample| *sample != T::from_sample(0.0)) {
            non_silent += 1;
        }
    }
    non_silent
}

#[cfg(test)]
mod tests {
    use super::super::mixer::{ClipId, PcmClip};
    use super::*;

    #[test]
    fn signed_and_unsigned_silence_use_equilibrium_not_zero_bits() {
        let bank = Arc::new(ClipBank::new(vec![]).unwrap());
        let mut mixer = Mixer::new(bank, 48000).unwrap();
        let mut unsigned = [0u16; 8];
        assert_eq!(fill_output(&mut unsigned, 2, &mut mixer), 0);
        assert_eq!(unsigned, [32768; 8]);
        let mut signed = [123i16; 8];
        fill_output(&mut signed, 2, &mut mixer);
        assert_eq!(signed, [0; 8]);
    }
    #[test]
    fn output_channel_mapping_and_incomplete_tail_are_bounded() {
        let bank = Arc::new(
            ClipBank::new(vec![PcmClip::new(2, 48000, vec![0.5, -0.25]).unwrap()]).unwrap(),
        );
        let mut mixer = Mixer::new(bank, 48000).unwrap();
        assert!(mixer.apply(Command::Play(Play {
            clip: ClipId(0),
            gain: 1.0,
            pan: 0.0,
            pitch: 1.0
        })));
        let mut output = [9.0f32; 7];
        assert_eq!(fill_output(&mut output, 6, &mut mixer), 1);
        assert_eq!(output, [0.5, -0.25, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(validate_config(0, 2).is_err());
        assert!(validate_config(48000, 0).is_err());
        assert!(validate_config(48000, 9).is_err());
        assert!(validate_config(48000, 2).is_ok());
    }
    #[test]
    fn command_ring_rejects_full_without_overwriting_and_preserves_order() {
        let (mut producer, mut consumer) = rtrb::RingBuffer::new(2);
        assert!(producer.push(1).is_ok());
        assert!(producer.push(2).is_ok());
        assert!(producer.push(3).is_err());
        assert_eq!(consumer.pop(), Ok(1));
        assert_eq!(consumer.pop(), Ok(2));
        assert!(consumer.pop().is_err());
    }

    #[test]
    fn non_silent_count_observes_written_mono_and_quantized_samples() {
        use super::super::mixer::{ClipId, PcmClip};
        let bank = Arc::new(
            ClipBank::new(vec![PcmClip::new(2, 48000, vec![0.5, -0.5]).unwrap()]).unwrap(),
        );
        let mut mixer = Mixer::new(bank, 48000).unwrap();
        mixer.apply(Command::Play(Play {
            clip: ClipId(0),
            gain: 1.0,
            pan: 0.0,
            pitch: 1.0,
        }));
        let mut mono = [9.0f32; 1];
        assert_eq!(fill_output(&mut mono, 1, &mut mixer), 0);
        assert_eq!(mono, [0.0]);
        let bank =
            Arc::new(ClipBank::new(vec![PcmClip::new(1, 48000, vec![0.000001]).unwrap()]).unwrap());
        let mut mixer = Mixer::new(bank, 48000).unwrap();
        mixer.apply(Command::Play(Play {
            clip: ClipId(0),
            gain: 1.0,
            pan: 0.0,
            pitch: 1.0,
        }));
        let mut signed = [9i16; 2];
        assert_eq!(fill_output(&mut signed, 2, &mut mixer), 0);
        assert_eq!(signed, [0, 0]);
    }
}
