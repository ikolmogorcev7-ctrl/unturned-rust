//! Main-thread routing. Definition state is shared by all source surface aliases.
//! Local character cues are centred and use a linear distance envelope at onset;
//! this does not implement Unity's complete moving-source spatializer/mixer DSP.
use super::{
    backend::{AudioDiagnostics, NativeAudio},
    mixer::{ClipBank, ClipId, PcmClip, Play},
    selection::{Definition, Rng},
};
use native_assets::cache::audio::{AudioBank, BankMetadata, DefinitionRecord, SurfaceRecord};
use native_engine::motion_audio::{MotionSoundEvent, MotionSoundKind};
use std::{path::Path, sync::Arc};

#[derive(Clone, Debug, Default, serde::Serialize)]
pub(crate) struct RouteStats {
    pub unknown_surfaces: u64,
    pub absent_definitions: u64,
    pub null_selections: u64,
    pub resolved_clips: u64,
    pub scheduled_clips: u64,
    pub not_scheduled: u64,
}
#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct PlaybackReport {
    pub clips: usize,
    pub pcm_bytes: usize,
    pub item_cache: Option<super::demand::Report>,
    pub routing: RouteStats,
    pub interactions: Option<super::interactions::Stats>,
    pub startup_error: Option<String>,
    pub output: Option<AudioDiagnostics>,
}
struct Router {
    definitions: Vec<Definition>,
    surfaces: Vec<SurfaceRecord>,
    rng: Rng,
    stats: RouteStats,
}
impl Router {
    fn new(
        definitions: &[DefinitionRecord],
        surfaces: &[SurfaceRecord],
        seed: u64,
    ) -> Result<Self, String> {
        Ok(Self {
            definitions: definitions
                .iter()
                .map(|definition| {
                    Definition::new(
                        definition
                            .clips
                            .iter()
                            .map(|slot| slot.map(ClipId))
                            .collect(),
                        definition.volume,
                        definition.min_pitch,
                        definition.max_pitch,
                    )
                })
                .collect::<Result<_, _>>()?,
            surfaces: surfaces.to_vec(),
            rng: Rng::new(seed),
            stats: RouteStats::default(),
        })
    }
    fn dispatch(
        &mut self,
        event: MotionSoundEvent,
        name: Option<&str>,
        listener: [f32; 3],
        mut submit: impl FnMut(Play) -> bool,
    ) -> bool {
        let surface = name.and_then(|name| {
            self.surfaces.iter().find(|surface| {
                surface
                    .unity_names
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(name))
            })
        });
        let Some(surface) = surface else {
            self.stats.unknown_surfaces = self.stats.unknown_surfaces.saturating_add(1);
            return false;
        };
        let binding = match event.kind {
            MotionSoundKind::FootstepWalk => &surface.walk,
            MotionSoundKind::FootstepRun => &surface.run,
            MotionSoundKind::Land => &surface.land,
        };
        let Some(definition) = binding
            .definition
            .and_then(|index| self.definitions.get_mut(usize::from(index)))
        else {
            self.stats.absent_definitions = self.stats.absent_definitions.saturating_add(1);
            return false;
        };
        let Some(selected) = definition.select(&mut self.rng) else {
            self.stats.null_selections = self.stats.null_selections.saturating_add(1);
            return false;
        };
        self.stats.resolved_clips = self.stats.resolved_clips.saturating_add(1);
        let valid = event.gain.is_finite()
            && event.gain >= 0.
            && event
                .position
                .iter()
                .chain(listener.iter())
                .all(|value| value.is_finite())
            && event.min_distance.is_finite()
            && event.max_distance.is_finite()
            && event.min_distance > 0.
            && event.max_distance > event.min_distance;
        let scheduled = if valid {
            let distance = event
                .position
                .iter()
                .zip(listener)
                .map(|(&source, listener)| (f64::from(source) - f64::from(listener)).powi(2))
                .sum::<f64>()
                .sqrt();
            let attenuation = ((f64::from(event.max_distance) - distance)
                / f64::from(event.max_distance - event.min_distance))
            .clamp(0., 1.) as f32;
            // AudioSource.volume is0..1. Source event/definition gains precede
            // distance attenuation. Documentation links and DSP limits: AUDIO.md.
            let gain = (event.gain * selected.volume).clamp(0., 1.) * attenuation;
            attenuation > 0.
                && submit(Play {
                    clip: selected.clip,
                    gain,
                    pan: 0.,
                    pitch: selected.pitch,
                })
        } else {
            false
        };
        if scheduled {
            self.stats.scheduled_clips = self.stats.scheduled_clips.saturating_add(1);
        } else {
            self.stats.not_scheduled = self.stats.not_scheduled.saturating_add(1);
        }
        // A nonnull source clip acknowledges landing even when native output
        // is missing/full/failed or outside the audible distance.
        true
    }
}
pub(crate) struct Playback {
    router: Router,
    sounds: Option<super::interactions::Sounds>,
    output: Option<NativeAudio>,
    startup_error: Option<String>,
    clips: usize,
    pcm_bytes: usize,
}
impl Playback {
    pub(crate) fn load(
        path: &Path,
        seed: u64,
        interactions: Option<(&Path, &str)>,
    ) -> Result<Self, String> {
        Self::open(Self::prepare(path, seed, interactions)?)
    }

    pub(crate) fn load_scene(
        path: &Path,
        seed: u64,
        interactions: Option<(&Path, &str)>,
        contacts: Option<&super::contacts::ContactWorld>,
        fixed: Option<&str>,
        item_mib: Option<u32>,
    ) -> Result<Self, String> {
        // Ladders override both the contact material and --audio-surface.
        let names = contacts
            .into_iter()
            .flat_map(|c| c.materials())
            .chain(fixed)
            .chain(["Tile"])
            .collect::<std::collections::BTreeSet<_>>();
        let parts = AudioBank::load_for_surfaces(path, |alias| {
            names.iter().any(|name| name.eq_ignore_ascii_case(alias))
        })?;
        let (mut playback, bank) = Self::prepare_parts(parts, seed, None)?;
        let Some((path, hash)) = interactions else {
            return Self::open((playback, bank));
        };
        let (sounds, index) = super::interactions::index::Index::open(path, hash, bank.len())?;
        playback.sounds = Some(sounds);
        playback.clips += index.len();
        let budget = item_mib.map_or(super::demand::DEFAULT_BYTES, |n| (n as usize) << 20);
        match NativeAudio::start_indexed(bank, Some(index), budget) {
            Ok(output) => playback.output = Some(output),
            Err(error) => playback.startup_error = Some(error),
        }
        Ok(playback)
    }

    fn open((mut playback, bank): (Self, Arc<ClipBank>)) -> Result<Self, String> {
        match NativeAudio::start(bank) {
            Ok(output) => playback.output = Some(output),
            Err(error) => playback.startup_error = Some(error),
        }
        Ok(playback)
    }

    fn prepare(
        path: &Path,
        seed: u64,
        interactions: Option<(&Path, &str)>,
    ) -> Result<(Self, Arc<ClipBank>), String> {
        Self::prepare_parts(AudioBank::load(path)?.into_parts(), seed, interactions)
    }
    fn prepare_parts(
        (metadata, samples): (BankMetadata, Box<[f32]>),
        seed: u64,
        interactions: Option<(&Path, &str)>,
    ) -> Result<(Self, Arc<ClipBank>), String> {
        let samples = Arc::new(super::mixer::SampleBank(samples));
        let BankMetadata {
            clips,
            definitions,
            surfaces,
            ..
        } = metadata;
        let router = Router::new(&definitions, &surfaces, seed)?;
        let mut native_clips = Vec::new();
        for clip in &clips {
            let start = usize::try_from(clip.pcm_offset / 4).map_err(|_| "PCM offset overflow")?;
            let count = usize::try_from(
                clip.frames
                    .checked_mul(u64::from(clip.channels))
                    .ok_or("PCM count overflow")?,
            )
            .map_err(|_| "PCM count overflow")?;
            let end = start.checked_add(count).ok_or("PCM range overflow")?;
            native_clips.push(PcmClip::from_bank(
                clip.channels,
                clip.sample_rate,
                samples.clone(),
                start..end,
            )?);
        }
        drop(samples);
        let mut bank = ClipBank::new(native_clips)?;
        let mut sounds = None;
        if let Some((path, hash)) = interactions {
            let (events, extra) = super::interactions::Sounds::load(path, hash, bank.len())?;
            bank = bank.with_interactions(extra)?;
            sounds = Some(events);
        }
        Ok((
            Self {
                router,
                sounds,
                output: None,
                startup_error: None,
                clips: bank.len(),
                pcm_bytes: bank.pcm_bytes(),
            },
            Arc::new(bank),
        ))
    }
    pub(crate) fn handle(
        &mut self,
        event: MotionSoundEvent,
        surface: Option<&str>,
        listener: [f32; 3],
    ) -> bool {
        let output = &mut self.output;
        self.router.dispatch(event, surface, listener, |play| {
            output.as_mut().is_some_and(|output| output.try_play(play))
        })
    }
    pub(crate) fn fracture(&mut self, distance: f32) {
        if let Some(sounds) = &mut self.sounds {
            sounds.fracture(distance, |play| {
                self.output.as_mut().is_some_and(|o| o.try_play(play))
            });
        }
    }

    pub(crate) fn item(&mut self, event: super::ItemEvent, listener: [f32; 3], feet: [f32; 3]) {
        if let Some(sounds) = &mut self.sounds {
            sounds.dispatch(event, listener.into(), feet.into(), |play| {
                self.output.as_mut().is_some_and(|o| o.try_play(play))
            });
        }
    }
    pub(crate) fn report(&self) -> PlaybackReport {
        let item_cache = self.output.as_ref().and_then(NativeAudio::demand_report);
        PlaybackReport {
            clips: self.clips,
            pcm_bytes: self.pcm_bytes + item_cache.as_ref().map_or(0, |s| s.resident as usize),
            item_cache,
            routing: self.router.stats.clone(),
            interactions: self.sounds.as_ref().map(|s| s.stats),
            startup_error: self.startup_error.clone(),
            output: self.output.as_ref().map(NativeAudio::diagnostics),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_assets::cache::audio::{Binding, BindingStatus};
    fn router(slots: Vec<Option<u16>>) -> Router {
        let binding = Binding {
            status: BindingStatus::Resolved,
            definition: Some(0),
        };
        Router::new(
            &[DefinitionRecord {
                id: "def".into(),
                volume: 1.,
                min_pitch: 1.,
                max_pitch: 1.,
                clips: slots,
            }],
            &[SurfaceRecord {
                guid: "surface".into(),
                unity_names: vec!["Tile".into(), "Alias".into()],
                walk: binding.clone(),
                run: binding.clone(),
                land: binding,
            }],
            42,
        )
        .unwrap()
    }
    fn event(kind: MotionSoundKind) -> MotionSoundEvent {
        MotionSoundEvent {
            kind,
            gain: 0.125,
            position: [0.; 3],
            min_distance: 1.,
            max_distance: 32.,
        }
    }
    #[test]
    fn logical_handling_survives_queue_rejection_and_distance_culling() {
        let mut router = router(vec![Some(0)]);
        assert!(
            router.dispatch(event(MotionSoundKind::Land), Some("tile"), [0.; 3], |_| {
                false
            })
        );
        assert!(router.dispatch(
            event(MotionSoundKind::Land),
            Some("Tile"),
            [100.; 3],
            |_| panic!("culled")
        ));
        assert_eq!(router.stats.resolved_clips, 2);
        assert_eq!(router.stats.not_scheduled, 2);
        assert_eq!(router.stats.scheduled_clips, 0);
    }
    #[test]
    fn unknown_surface_and_null_slot_never_invent_fallback() {
        let mut router = router(vec![None]);
        assert!(
            !router.dispatch(event(MotionSoundKind::Land), None, [0.; 3], |_| panic!(
                "unknown"
            ))
        );
        assert!(!router.dispatch(
            event(MotionSoundKind::Land),
            Some("Grass"),
            [0.; 3],
            |_| panic!("unknown")
        ));
        assert!(!router.dispatch(
            event(MotionSoundKind::Land),
            Some("Tile"),
            [0.; 3],
            |_| panic!("null")
        ));
        assert_eq!(router.stats.unknown_surfaces, 2);
        assert_eq!(router.stats.null_selections, 1);
    }
    #[test]
    fn bindings_share_definition_cycle_and_apply_linear_onset_gain() {
        let mut router = router(vec![Some(0), Some(1), Some(2)]);
        let mut ids = Vec::new();
        for alias in ["Tile", "Alias", "tile"] {
            assert!(router.dispatch(
                event(MotionSoundKind::FootstepWalk),
                Some(alias),
                [0., 16.5, 0.],
                |play| {
                    ids.push(play.clip.0);
                    assert!((play.gain - 0.0625).abs() < 1e-6);
                    assert_eq!(play.pan, 0.);
                    true
                }
            ));
        }
        ids.sort();
        assert_eq!(ids, vec![0, 1, 2]);
        assert_eq!(router.stats.scheduled_clips, 3);
    }
    #[test]
    fn invalid_listener_does_not_change_logical_source_ack() {
        let mut router = router(vec![Some(0)]);
        assert!(router.dispatch(
            event(MotionSoundKind::Land),
            Some("Tile"),
            [f32::NAN; 3],
            |_| panic!("invalid")
        ));
        assert_eq!(router.stats.not_scheduled, 1);
    }
}

#[cfg(test)]
mod local_item_audio;
