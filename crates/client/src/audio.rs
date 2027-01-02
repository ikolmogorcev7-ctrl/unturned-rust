//! Native playback of separately imported original PCM and explicit diagnostic tones.
mod backend;
pub(crate) mod contacts;
mod demand;
mod interactions;
mod mixer;
pub(crate) use interactions::{Cue, Event as ItemEvent};
mod route;
mod selection;
pub(crate) use route::{Playback, PlaybackReport};

use backend::{AudioDiagnostics, NativeAudio};
use mixer::{ClipBank, ClipId, PcmClip, Play};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// Explicit original-clip output diagnostic, independent of Vulkan and physics.
pub(crate) fn original_test(path: &Path, surface: &str) -> Result<PlaybackReport, String> {
    use native_engine::motion_audio::{MotionSoundEvent, MotionSoundKind};
    let mut playback = Playback::load(path, 42, None)?;
    if let Some(error) = &playback.report().startup_error {
        return Err(error.clone());
    }
    for kind in [
        MotionSoundKind::FootstepWalk,
        MotionSoundKind::FootstepRun,
        MotionSoundKind::Land,
    ] {
        let event = MotionSoundEvent {
            kind,
            gain: if kind == MotionSoundKind::Land {
                0.15
            } else {
                0.125
            },
            position: [0.; 3],
            min_distance: 1.,
            max_distance: if kind == MotionSoundKind::Land {
                24.
            } else {
                32.
            },
        };
        if !playback.handle(event, Some(surface), [0., 1.75, 0.]) {
            return Err(format!(
                "Original bank has no selected clip for {surface}/{kind:?}"
            ));
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let report = playback.report();
        let device = report.output.as_ref().ok_or("No native output device")?;
        if device.failed {
            return Err("Original audio output device failed".into());
        }
        if device.completed_voices == 3
            && device.active_voices == 0
            && device.non_silent_frames > 100
        {
            return Ok(report);
        }
        if Instant::now() >= deadline {
            return Err("Original audio output diagnostic timed out".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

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
