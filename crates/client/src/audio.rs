//! Native playback and explicit diagnostic tones. Original clips require CONTENT-004.
mod backend;
mod mixer;

use backend::{AudioDiagnostics, NativeAudio};
use mixer::{ClipBank, ClipId, PcmClip, Play};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// This deliberately does not pretend procedural tones are original game assets.
/// It opens a device only for the explicit standalone --audio-self-test command.
pub(crate) fn self_test() -> Result<AudioDiagnostics, String> {
    let rate = 48000;
    let tone = |hz: f32| -> Result<PcmClip, String> {
        let frames = 4800;
        let samples = (0..frames)
            .map(|i| {
                let ramp = ((i.min(frames - 1 - i) as f32) / 240.0).min(1.0);
                (i as f32 * hz * std::f32::consts::TAU / rate as f32).sin() * 0.05 * ramp
            })
            .collect();
        PcmClip::new(1, rate, samples)
    };
    let bank = Arc::new(ClipBank::new(vec![tone(440.0)?, tone(660.0)?])?);
    let mut output = NativeAudio::start(bank)?;
    for id in [0, 1] {
        if !output.try_play(Play {
            clip: ClipId(id),
            gain: 0.1,
            pan: 0.0,
            pitch: 1.0,
        }) {
            return Err("Could not schedule diagnostic audio".into());
        }
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let report = output.diagnostics();
        if report.failed {
            return Err("Native audio device failed during diagnostic".into());
        }
        if report.completed_voices == 2
            && report.non_silent_frames > 100
            && report.active_voices == 0
        {
            output.stop_all();
            return Ok(report);
        }
        if Instant::now() >= deadline {
            return Err("Native audio callback diagnostic timed out".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
