//! Local item events. Load and validate the entire sidecar before opening
//! the shared device. No file I/O, allocation or inventory access on playback.
use super::{
    mixer::{ClipId, PcmClip, Play},
    selection::{Definition, Rng},
};
use crate::character_cpu::{open_regular, parse_generation, read_input};
use glam::Vec3;
use native_engine::inventory::DefinitionId;
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

pub(in crate::audio) mod index;
mod stream;

pub(super) const MAX_BYTES: usize = 40 * 1024 * 1024;
const MAX_CLIPS: usize = native_assets::cache::audio::MAX_CLIPS;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Cue {
    Inventory,
    Wrench,
    Rip,
    World(Vec3),
    Wear,
    Equip,
    Use { fixed_pitch: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Event {
    pub kind: DefinitionId,
    pub cue: Cue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Clip {
    channels: u16,
    sample_rate: u32,
    frames: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    clips: Vec<Option<u16>>,
    volume: f32,
    min_pitch: f32,
    max_pitch: f32,
}
// The same clip can be played with different gain by a flask and a bottle.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(Debug, PartialEq))]
struct UseSettings {
    gain: f32,
    fixed_pitch: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(Debug, PartialEq))]
struct Binding {
    kind: DefinitionId,
    inventory: Option<u16>,
    equip: Option<u16>,
    wear: Option<u16>,
    #[serde(rename = "use")]
    use_clip: Option<u16>,
    use_settings: Option<UseSettings>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u8,
    pcm_sha256: String,
    clips: Vec<Clip>,
    definitions: Vec<Source>,
    items: Vec<Binding>,
    ui: BTreeMap<String, u16>,
    rip: Option<u16>,
    wrench: Option<u16>,
    fracture: Option<u16>,
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub(crate) struct Stats {
    pub scheduled: u64,
    pub unavailable: u64,
    pub rejected: u64,
    pub inaudible: u64,
}

pub(super) struct Sounds {
    items: BTreeMap<DefinitionId, Binding>,
    definitions: Vec<Definition>,
    rip: Option<u16>,
    wrench: Option<u16>,
    fracture: Option<u16>,
    effect_rng: Rng,
    rng: Rng,
    pub stats: Stats,
}

impl Sounds {
    pub fn load(path: &Path, hash: &str, offset: usize) -> Result<(Self, Vec<PcmClip>), String> {
        let json = read_input(
            path,
            "item audio",
            4 * 1024 * 1024,
            Some(parse_generation(hash)?),
        )?;
        let data: Manifest =
            serde_json::from_slice(&json).map_err(|e| format!("Item audio: {e}"))?;
        drop(json);
        let key = parse_generation(&data.pcm_sha256)?;
        let (file, len) = open_regular(&path.with_file_name("interactions.pcm"), "item PCM")?;
        stream::read(data, file, len, key, offset)
    }

    #[cfg(test)]
    fn decode(data: Manifest, pcm: &[u8], offset: usize) -> Result<(Self, Vec<PcmClip>), String> {
        use sha2::{Digest, Sha256};
        stream::read(
            data,
            pcm,
            pcm.len() as u64,
            Sha256::digest(pcm).into(),
            offset,
        )
    }

    fn assemble<T>(
        data: Manifest,
        indexed: bool,
        mut remaining: usize,
        offset: usize,
        mut read_clip: impl FnMut(Clip, usize) -> Result<T, String>,
    ) -> Result<(Self, Vec<T>), String> {
        let max = if indexed {
            4096 // independent bound on seekable sounds
        } else {
            MAX_CLIPS
        };
        if !matches!(data.schema, 1 | 2)
            || !(1..=max).contains(&data.clips.len())
            || !(1..=native_assets::cache::MAX_DEFINITIONS).contains(&data.definitions.len())
            || !(1..=native_assets::cache::MAX_DEFINITIONS).contains(&data.items.len())
            || !data.ui.is_empty()
            || [data.fracture, data.rip, data.wrench]
                .into_iter()
                .flatten()
                .any(|i| usize::from(i) >= data.definitions.len())
            || if indexed {
                remaining > index::MAX_FILE || offset > MAX_CLIPS
            } else {
                remaining > MAX_BYTES || offset > MAX_CLIPS.saturating_sub(data.clips.len())
            }
        {
            return Err("Invalid item audio catalog or unsupported UI bindings".into());
        }
        let mut clips = Vec::with_capacity(data.clips.len());
        for c in data.clips {
            let bytes = (c.frames as usize)
                .checked_mul(usize::from(c.channels))
                .and_then(|n| n.checked_mul(4))
                .ok_or("PCM length overflow")?;
            remaining = remaining.checked_sub(bytes).ok_or("Truncated item PCM")?;
            clips.push(read_clip(c, bytes)?);
        }
        if remaining != 0 {
            return Err("Trailing item PCM".into());
        }
        let mut definitions = Vec::with_capacity(data.definitions.len());
        for d in data.definitions {
            if d.clips.is_empty()
                || d.clips
                    .iter()
                    .flatten()
                    .any(|&i| usize::from(i) >= clips.len())
            {
                return Err("Invalid item audio slot".into());
            }
            let slots = d
                .clips
                .into_iter()
                .map(|slot| slot.map(|c| ClipId(c + offset as u16)))
                .collect();
            definitions.push(Definition::new(slots, d.volume, d.min_pitch, d.max_pitch)?);
        }
        let mut items = BTreeMap::new();
        for b in data.items {
            if b.kind == 0
                || b.use_settings.is_some() != (data.schema == 2 && b.use_clip.is_some())
                || b.use_settings
                    .is_some_and(|s| !(0.0..=1.0).contains(&s.gain))
                || [b.inventory, b.wear, b.equip, b.use_clip]
                    .into_iter()
                    .flatten()
                    .any(|i| usize::from(i) >= definitions.len())
                || items.insert(b.kind, b).is_some()
            {
                return Err("Invalid or duplicate item audio binding".into());
            }
        }
        Ok((
            Self {
                items,
                definitions,
                rng: Rng::new(0x6974656D),
                fracture: data.fracture,
                wrench: data.wrench,
                rip: data.rip,
                effect_rng: Rng::new(0x426F6E65),
                stats: Stats::default(),
            },
            clips,
        ))
    }

    // PlayerDashboardInventoryUI, ItemAsset.PlayInventoryAudio2D,
    // ItemManager.PlayInventoryAudio and Player.PlayAudioReference (c8f74c43).
    pub fn dispatch(
        &mut self,
        event: Event,
        listener: Vec3,
        feet: Vec3,
        submit: impl FnOnce(Play) -> bool,
    ) {
        if matches!(event.cue, Cue::Rip | Cue::Wrench) {
            let sound = if event.cue == Cue::Rip {
                self.rip
            } else {
                self.wrench
            };
            return self.effect(sound, listener.distance(feet), submit);
        }
        let item = self.items.get(&event.kind);
        let binding = item.and_then(|b| match event.cue {
            Cue::Inventory | Cue::World(_) => b.inventory,
            Cue::Wear => b.wear,
            Cue::Rip | Cue::Wrench => None,
            Cue::Equip => b.equip,
            Cue::Use { .. } => b.use_clip,
        });
        let Some(s) = binding.and_then(|i| self.definitions[usize::from(i)].select(&mut self.rng))
        else {
            self.stats.unavailable += 1;
            return;
        };
        let (level, pitch) = match event.cue {
            Cue::Inventory => (0.2, s.pitch),
            Cue::Rip | Cue::Wrench => return,
            Cue::World(p) => (0.25 * attenuation(listener.distance(p), 0.5, 8.), s.pitch),
            Cue::Wear => (attenuation(listener.distance(feet), 1., 32.), s.pitch),
            Cue::Use { fixed_pitch } => {
                // Older profiles only specified pitch on the treatment.
                let settings = item.and_then(|b| b.use_settings).unwrap_or(UseSettings {
                    gain: 0.5,
                    fixed_pitch,
                });
                let pitch = if settings.fixed_pitch {
                    1.
                } else {
                    self.rng.range(0.9, 1.1)
                };
                (
                    settings.gain * attenuation(listener.distance(feet), 1., 32.),
                    pitch,
                )
            }
            Cue::Equip => (
                attenuation(listener.distance(feet), 1., 32.),
                self.rng.range(0.95, 1.05),
            ),
        };
        self.submit(s.clip, pitch, s.volume * level, submit);
    }

    // PlayerLife.breakLegs -> Bones. The effect belongs to the player, with
    // its own random pitch stream and no item id or inventory dependency.
    pub fn fracture(&mut self, distance: f32, submit: impl FnOnce(Play) -> bool) {
        self.effect(self.fracture, distance, submit);
    }
    fn effect(&mut self, sound: Option<u16>, distance: f32, submit: impl FnOnce(Play) -> bool) {
        let Some(s) =
            sound.and_then(|i| self.definitions[usize::from(i)].select(&mut self.effect_rng))
        else {
            self.stats.unavailable += 1;
            return;
        };
        self.submit(
            s.clip,
            s.pitch,
            s.volume * attenuation(distance, 0.5, 8.),
            submit,
        );
    }

    fn submit(&mut self, clip: ClipId, pitch: f32, gain: f32, submit: impl FnOnce(Play) -> bool) {
        let gain = gain.clamp(0., 1.);
        if !gain.is_finite() || gain == 0. {
            self.stats.inaudible += 1;
        } else if submit(Play {
            clip,
            pitch,
            gain,
            pan: 0.,
        }) {
            self.stats.scheduled += 1;
        } else {
            self.stats.rejected += 1;
        }
    }
}

fn attenuation(distance: f32, min: f32, max: f32) -> f32 {
    ((max - distance) / (max - min)).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn fixture() -> Manifest {
        serde_json::from_str(r#"{"schema":1,"pcm_sha256":"","clips":[{"channels":1,"sample_rate":44100,"frames":1}],
          "definitions":[{"clips":[0],"volume":0.5,"min_pitch":1,"max_pitch":1}],
          "items":[{"kind":93,"inventory":0,"wear":0,"equip":null,"use":0},{"kind":94,"inventory":0,"equip":0}],"ui":{}}"#).unwrap()
    }
    #[test]
    fn many_bindings_reuse_one_clip_with_separate_definition_limits() {
        for n in [
            255,
            256,
            257,
            native_assets::cache::MAX_DEFINITIONS,
            native_assets::cache::MAX_DEFINITIONS + 1,
        ] {
            let mut manifest = fixture();
            manifest.items = (1..=n)
                .map(|id| Binding {
                    kind: id as u16,
                    inventory: Some(0),
                    equip: None,
                    wear: None,
                    use_clip: None,
                    use_settings: None,
                })
                .collect();
            let result = Sounds::decode(manifest, &[0; 4], 1);
            if n > native_assets::cache::MAX_DEFINITIONS {
                assert!(result.is_err());
            } else {
                assert_eq!(result.unwrap().1.len(), 1);
            }
        }
    }
    #[test]
    fn consume_honors_fixed_pitch_and_uses_player_position() {
        let (mut sounds, _) = Sounds::decode(fixture(), &0.3_f32.to_le_bytes(), 17).unwrap();
        for fixed_pitch in [true, false] {
            let event = Event {
                kind: 93,
                cue: Cue::Use { fixed_pitch },
            };
            let mut heard = None;
            sounds.dispatch(event, Vec3::ZERO, Vec3::X * 16.5, |p| {
                heard = Some(p);
                true
            });
            let play = heard.unwrap();
            assert_eq!(play.gain, 0.125);
            assert!((0.9..=1.1).contains(&play.pitch));
            if fixed_pitch {
                assert_eq!(play.pitch, 1.);
            }
        }
    }

    #[test]
    fn use_call_parameters_belong_to_item_even_when_clip_is_shared() {
        let mut data = fixture();
        data.schema = 2;
        data.items[0].use_settings = Some(UseSettings {
            gain: 0.5,
            fixed_pitch: true,
        });
        data.items[1].use_clip = Some(0);
        data.items[1].use_settings = Some(UseSettings {
            gain: 1.,
            fixed_pitch: false,
        });
        let (mut sounds, _) = Sounds::decode(data, &[0; 4], 20).unwrap();
        let mut play = |kind, fixed_pitch, distance| {
            let mut heard = None;
            let event = Event {
                kind,
                cue: Cue::Use { fixed_pitch },
            };
            sounds.dispatch(event, Vec3::ZERO, Vec3::X * distance, |p| {
                heard = Some(p);
                true
            });
            heard
        };
        let first = play(93, false, 1.).unwrap();
        let second = play(94, true, 1.).unwrap();
        assert_eq!(first.clip, second.clip);
        assert_eq!((first.gain, first.pitch), (0.25, 1.));
        assert_eq!(second.gain, 0.5);
        assert!((0.9..=1.1).contains(&second.pitch));
        assert_ne!(second.pitch, 1.);
        assert_eq!(play(94, false, 16.5).unwrap().gain, 0.25);
        assert!(play(94, false, 32.).is_none());
    }

    #[test]
    fn new_schema_requires_exactly_one_setting_per_use_binding() {
        for (schema, gain, index) in [
            (1, Some(1.), 0),
            (2, None, 0),
            (2, Some(-0.1), 0),
            (2, Some(1.1), 0),
            (2, Some(f32::NAN), 0),
            (2, Some(1.), 1),
        ] {
            let mut d = fixture();
            d.schema = schema;
            d.items[0].use_settings = Some(UseSettings {
                gain: 1.,
                fixed_pitch: false,
            });
            d.items[index].use_settings = gain.map(|gain| UseSettings {
                gain,
                fixed_pitch: false,
            });
            assert!(Sounds::decode(d, &[0; 4], 0).is_err());
        }
        let max = native_assets::cache::audio::MAX_CLIPS;
        assert!(Sounds::decode(fixture(), &[0; 4], max - 1).is_ok());
        assert!(Sounds::decode(fixture(), &[0; 4], max).is_err());
    }

    #[test]
    fn one_definition_serves_multiple_items_and_respects_the_origin() {
        let (mut sounds, _) = Sounds::decode(fixture(), &0.3_f32.to_le_bytes(), 17).unwrap();
        let mut plays = Vec::new();
        for (kind, cue) in [
            (93, Cue::Inventory),
            (94, Cue::World(Vec3::ZERO)),
            (93, Cue::World(Vec3::X * 4.25)),
            (93, Cue::World(Vec3::X * 8.)),
            (93, Cue::Wear),
            (93, Cue::Equip),
            (94, Cue::Equip),
            (99, Cue::Inventory),
        ] {
            sounds.dispatch(Event { kind, cue }, Vec3::ZERO, Vec3::ZERO, |p| {
                plays.push(p);
                true
            });
        }
        assert_eq!(
            plays.iter().map(|p| p.gain).collect::<Vec<_>>(),
            [0.1, 0.125, 0.0625, 0.5, 0.5]
        );
        assert!(plays.iter().all(|p| p.clip == ClipId(17)));
        assert!((0.95..=1.05).contains(&plays[4].pitch));
        assert_eq!(sounds.stats.inaudible, 1);
        assert_eq!(sounds.stats.unavailable, 2);
        sounds.dispatch(
            Event {
                kind: 93,
                cue: Cue::Inventory,
            },
            Vec3::ZERO,
            Vec3::ZERO,
            |_| false,
        );
        assert_eq!(sounds.stats.rejected, 1);
    }
    #[test]
    fn craft_effects_are_single_events_without_an_item_binding() {
        for cue in [Cue::Rip, Cue::Wrench] {
            let mut bad = fixture();
            if cue == Cue::Rip {
                bad.rip = Some(1);
            } else {
                bad.wrench = Some(1);
            }
            assert!(Sounds::decode(bad, &[0; 4], 17).is_err());
            let mut data = fixture();
            if cue == Cue::Rip {
                data.rip = Some(0);
            } else {
                data.wrench = Some(0);
            }
            let (mut sounds, _) = Sounds::decode(data, &[0; 4], 17).unwrap();
            let event = Event { kind: 500, cue };
            sounds.dispatch(event, Vec3::ZERO, Vec3::X * 4.25, |play| {
                assert_eq!(play.gain, 0.25);
                assert_eq!(play.clip, ClipId(17));
                true
            });
            sounds.dispatch(event, Vec3::ZERO, Vec3::X * 8., |_| panic!("out of range"));
            assert_eq!((sounds.stats.scheduled, sounds.stats.inaudible), (1, 1));
        }
    }

    #[test]
    fn fracture_binding_is_optional_checked_and_attenuated() {
        let mut data = fixture();
        data.fracture = Some(1);
        assert!(Sounds::decode(data, &[0; 4], 17).is_err());
        let mut data = fixture();
        data.fracture = Some(0);
        let (mut sounds, _) = Sounds::decode(data, &[0; 4], 17).unwrap();
        sounds.fracture(4.25, |play| {
            assert_eq!(play.gain, 0.25);
            assert_eq!(play.clip, ClipId(17));
            true
        });
        sounds.fracture(8., |_| panic!("out of range"));
        assert_eq!((sounds.stats.scheduled, sounds.stats.inaudible), (1, 1));
    }
    #[test]
    fn rejects_bad_pcm_offsets_links_and_duplicate_kinds() {
        for pcm in [vec![0; 3], vec![0; 5], f32::NAN.to_le_bytes().to_vec()] {
            assert!(Sounds::decode(fixture(), &pcm, 0).is_err());
        }
        for i in 0..6 {
            let mut d = fixture();
            match i {
                0 => d.items[0].kind = 94,
                1 => d.items[0].use_clip = Some(1),
                2 => d.definitions[0].clips[0] = Some(1),
                3 => d.clips[0].frames = u32::MAX,
                4 => d.schema = 2,
                _ => d.definitions[0].volume = f32::NAN,
            }
            assert!(Sounds::decode(d, &[0; 4], 0).is_err());
        }
    }
}
