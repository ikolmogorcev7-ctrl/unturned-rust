//! Opt-in end-to-end check with the local launch kit and a real audio output.
//! No private profile data or application window needed by regular CI.
use super::*;
use clap::Parser;
use glam::Vec3;
use std::path::PathBuf;

fn load(profile: &str, seed: u64) -> Dashboard {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let mut argv = vec![
        "check".to_owned(),
        "--player-view".into(),
        "right".into(),
        "--character-live".into(),
        "--loot-seed".into(),
        seed.to_string(),
    ];
    for (flag, file) in [
        ("character-preview", "player/preview.json"),
        ("gesture-theme", "ui/player.json"),
        ("inventory-profile", profile),
    ] {
        let path = dir.join(file);
        let sha = native_assets::source::sha256(&std::fs::read(&path).unwrap());
        argv.extend([
            format!("--{flag}"),
            path.display().to_string(),
            format!("--{flag}-sha256"),
            sha,
        ]);
    }
    let args = Args::try_parse_from(argv).unwrap();
    let mut preview = crate::Preview::prepare(&args).unwrap();
    let mut menu = Menu::load(&args, preview.as_mut()).unwrap();
    Dashboard::load(&args, &mut menu, preview.as_mut()).unwrap()
}

fn sync(d: &mut Dashboard, feet: Vec3) {
    d.sync_ground(
        feet,
        feet + Vec3::Y * 1.6,
        0.,
        false,
        |base, offset, _| base + offset,
        |_, _| true,
    )
    .unwrap();
}

fn loot(d: &Dashboard) -> Vec<Item> {
    d.drops().map(|b| d.ground_item(b.id).unwrap()).collect()
}

#[test]
#[ignore = "requires local Tutorial and Normal kit, movement bank and audio device"]
fn local_interaction_round_trip() {
    let dir = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let bank = PathBuf::from(std::env::var_os("NATIVE_MOVEMENT_BANK").unwrap());
    let manifest = dir.join("inventory/interactions.json");
    let hash = native_assets::source::sha256(&std::fs::read(&manifest).unwrap());
    let mut d = load("normal/inventory.json", 42);
    let initial = loot(&d);
    assert_eq!(initial.len(), 4);
    assert_eq!(initial, loot(&load("normal/inventory.json", 42)));
    assert_ne!(initial, loot(&load("normal/inventory.json", 888)));
    assert!(
        loot(&load("inventory/inventory.json", 42))
            .iter()
            .all(|i| i.quality == 100)
    );
    println!("seed 42 {initial:?}");
    let can = initial.iter().find(|i| i.kind == 28).unwrap();
    assert_eq!(can.fill_percent, 0);
    let mut audio = crate::audio::Playback::load(&bank, 42, Some((&manifest, &hash))).unwrap();
    assert!(audio.report().startup_error.is_none());
    let id = can.id;
    let feet = d.drop_body(id).unwrap().anchor;
    let listener = (feet + Vec3::Y * 1.6).to_array();
    sync(&mut d, feet);
    d.drain_sounds(Some(&mut audio), listener, feet.to_array());
    assert_eq!(audio.report().interactions.unwrap().scheduled, 0);
    let start = d.drop_body(id).unwrap().pivot.y - feet.y;
    assert!((start - 0.75).abs() < 0.001, "pivot {start}");
    for _ in 0..10 {
        d.step_drops();
    }
    assert!(d.drop_body(id).unwrap().pivot.y - feet.y < start);
    d.pickup(id, true);
    d.pickup(id, true);
    sync(&mut d, feet);
    assert!(d.drop_body(id).is_none());
    let p = &mut d.active.as_deref_mut().unwrap().0;
    assert_eq!(p.state.item(id).unwrap().quality, can.quality);
    p.set_mode(Mode::Inventory);
    p.apply(
        p.state.revision(),
        Action::Transfer(id, p.state.nearby().page),
    );
    sync(&mut d, feet);
    let body = *d.drop_body(id).unwrap();
    assert!((body.pivot.y - body.anchor.y - 0.75).abs() < 0.001);
    for _ in 0..60 {
        d.step_drops();
        sync(&mut d, feet);
    }
    assert!(
        d.drop_body(id)
            .unwrap()
            .base
            .abs_diff_eq(body.anchor, 0.001)
    );
    sync(&mut d, feet + Vec3::X * 10.);
    sync(&mut d, feet);
    let item = d.ground_item(id).unwrap();
    assert_eq!((item.quality, item.fill_percent), (can.quality, 0));
    d.pickup(id, false);
    sync(&mut d, feet);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    let recovered = p.state.item(id).unwrap();
    assert_eq!(
        (recovered.quality, recovered.fill_percent),
        (can.quality, 0)
    );
    assert_eq!(
        p.sounds.events.iter().map(|e| e.cue).collect::<Vec<_>>(),
        [
            Cue::World(feet),
            Cue::World(body.anchor),
            Cue::World(body.anchor)
        ]
    );
    for _ in 0..2 {
        d.drain_sounds(Some(&mut audio), listener, feet.to_array());
    }
    for _ in 0..100 {
        if audio.report().output.unwrap().completed_voices >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let report = audio.report();
    println!("{}", serde_json::to_string(&report).unwrap());
    assert_eq!(report.interactions.unwrap().scheduled, 3);
    let output = report.output.unwrap();
    assert!(output.non_silent_frames > 0 && output.completed_voices == 3 && !output.failed);
    assert_eq!(
        output.backend_errors + output.queue_overflows + output.mixer_rejected_commands,
        0
    );
}
