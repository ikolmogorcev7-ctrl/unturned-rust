//! Offline replay against a separate local event oracle and the original PCM.
//! Neither game files nor a device are needed in normal CI.
use super::*;
use crate::audio::{
    interactions::{Cue, Event},
    mixer::{Command, Mixer},
};
use glam::Vec3;
use serde::Deserialize;
use std::{collections::BTreeMap, env, fs, path::PathBuf};

#[derive(Deserialize)]
struct Expected {
    clip: Vec<usize>,
    gain: f32,
    pitch: [f32; 2],
}

#[test]
#[ignore = "local movement, item and reference data only"]
fn local_item_audio() {
    let movement = PathBuf::from(env::var_os("NATIVE_MOVEMENT_BANK").unwrap());
    let items = PathBuf::from(env::var_os("NATIVE_ITEM_SOUNDS").unwrap());
    let hash = env::var("NATIVE_ITEM_SHA256").unwrap();
    let oracle = fs::read(env::var_os("NATIVE_ACTION_SOUNDS").unwrap()).unwrap();
    let expected: BTreeMap<u16, BTreeMap<String, Expected>> =
        serde_json::from_slice(&oracle).unwrap();
    let (base, _) = Playback::prepare(&movement, 0, None).unwrap();
    let (playback, bank) = Playback::prepare(&movement, 0, Some((&items, &hash))).unwrap();
    assert!(playback.output.is_none());
    assert_eq!((base.clips, base.pcm_bytes), (366, 28_994_260));
    assert_eq!((playback.clips, playback.pcm_bytes), (482, 67_847_316));
    let mut sounds = playback.sounds.unwrap();
    let extended = expected.contains_key(&1928);
    assert_eq!(expected.contains_key(&1930), extended);
    assert_eq!(expected.len(), if extended { 183 } else { 181 });
    let mut cases = 0;
    for (kind, events) in expected {
        for (name, cue) in [
            ("Inventory", Cue::Inventory),
            ("World", Cue::World(Vec3::ZERO)),
            ("Equip", Cue::Equip),
            ("Wear", Cue::Wear),
            ("Use", Cue::Use { fixed_pitch: false }),
        ] {
            let rule = events.get(name);
            let mut observed = Vec::new();
            for _ in 0..rule.map_or(1, |r| r.clip.len() * 2) {
                let mut played = None;
                sounds.dispatch(Event { kind, cue }, Vec3::ZERO, Vec3::ZERO, |p| {
                    played = Some(p);
                    true
                });
                assert_eq!(played.is_some(), rule.is_some(), "{kind} {name}");
                if let (Some(p), Some(r)) = (played, rule) {
                    let slot = usize::from(p.clip.0) - base.clips;
                    assert!(r.clip.contains(&slot), "{kind} {name}: {slot}");
                    assert!((r.gain - p.gain).abs() < 1e-6, "{kind} {name} gain");
                    assert!(
                        (r.pitch[0]..=r.pitch[1]).contains(&p.pitch),
                        "{kind} {name} pitch"
                    );
                    observed.push(slot);
                }
                cases += 1;
            }
            if let Some(r) = rule {
                assert!(r.clip.iter().all(|i| observed.contains(i)), "{kind} {name}");
            }
        }
    }
    let mut fracture = None;
    sounds.fracture(0., |p| {
        fracture = Some(p);
        true
    });
    let p = fracture.unwrap();
    assert_eq!(usize::from(p.clip.0), base.clips + 86);
    assert_eq!(p.gain, 0.33);
    assert!((0.9..=1.1).contains(&p.pitch));
    // Test every frame, including the tail after Use ends, at unity gain and
    // native sample rate. Routing above checks the per-event gain and pitch.
    let bytes = fs::read(items.with_file_name("interactions.pcm")).unwrap();
    let mut reference = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes);
    let mut long = 0;
    for i in base.clips..playback.clips {
        let clip = ClipId(i as u16);
        let info = bank.clip_info(clip).unwrap();
        if info.frames > u64::from(info.sample_rate) * 10 {
            assert_eq!((info.frames, info.sample_rate), (495_360, 44_100));
            long += 1;
        }
        let mut mixer = Mixer::new(Arc::clone(&bank), info.sample_rate).unwrap();
        assert!(mixer.apply(Command::Play(Play {
            clip,
            gain: 1.,
            pan: 0.,
            pitch: 1.
        })));
        for f in 0..info.frames {
            let left = reference.next().unwrap();
            let right = if info.channels == 2 {
                reference.next().unwrap()
            } else {
                left
            };
            assert_eq!(
                mixer.next_stereo(),
                [left, right].map(|v| v.clamp(-1., 1.)),
                "clip {i}, frame {f}"
            );
        }
        assert_eq!(mixer.stats().completed_voices, 1);
        assert_eq!(mixer.next_stereo(), [0., 0.]);
    }
    assert!(reference.next().is_none());
    assert_eq!(long, 2);
    eprintln!(
        "{cases} events, {} input samples, {long} clips over 10s",
        bytes.len() / 4
    );
}

#[test]
#[ignore = "local movement bank and item PCM"]
fn local_item_audio_remaps_scene_slots_and_keeps_mixer_output() {
    let movement = PathBuf::from(env::var_os("NATIVE_MOVEMENT_BANK").unwrap());
    let items = PathBuf::from(env::var_os("NATIVE_ITEM_SOUNDS").unwrap());
    let hash = env::var("NATIVE_ITEM_SHA256").unwrap();
    let item = Some((items.as_path(), hash.as_str()));
    let (mut reference, full) = Playback::prepare(&movement, 42, item).unwrap();
    let names = ["tile", "CONCRETE", "wood_static"];
    let parts = AudioBank::load_for_surfaces(&movement, |s| {
        names.iter().any(|name| name.eq_ignore_ascii_case(s))
    })
    .unwrap();
    let (mut scene, subset) = Playback::prepare_parts(parts, 42, item).unwrap();
    assert!(scene.pcm_bytes < reference.pcm_bytes && scene.clips < reference.clips);
    let mut a = Mixer::new(full, 48000).unwrap();
    let mut b = Mixer::new(subset, 48000).unwrap();
    let render = |mix: &mut Mixer, router: &mut Playback, i: usize| {
        let kind = [
            MotionSoundKind::FootstepWalk,
            MotionSoundKind::FootstepRun,
            MotionSoundKind::Land,
        ][i % 3];
        let event = MotionSoundEvent {
            kind,
            gain: 0.2,
            position: [0.; 3],
            min_distance: 1.,
            max_distance: 32.,
        };
        let name = names[(i / 3) % 3];
        assert!(
            router
                .router
                .dispatch(event, Some(name), [0.; 3], |p| mix.apply(Command::Play(p)))
        );
        let sounds = router.sounds.as_mut().unwrap();
        sounds.dispatch(
            Event {
                kind: 13,
                cue: Cue::Inventory,
            },
            Vec3::ZERO,
            Vec3::ZERO,
            |p| mix.apply(Command::Play(p)),
        );
        assert_eq!(sounds.stats.scheduled, (i + 1) as u64);
    };
    let mut audible = 0;
    for i in 0..90 {
        render(&mut a, &mut reference, i);
        render(&mut b, &mut scene, i);
        for _ in 0..4096 {
            let frame = a.next_stereo();
            assert_eq!(frame.map(f32::to_bits), b.next_stereo().map(f32::to_bits));
            audible += usize::from(frame != [0.; 2]);
        }
    }
    assert!(audible > 0);
}
