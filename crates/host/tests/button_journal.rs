//! The prefix was replayed on the 28da9b95 executable. It uses only
//! levels. On 33 it presses, on 34 it misses, on 35 it releases. The
//! old sampler has already reserved a refill, which starts on 39.
use native_engine::{
    Simulator,
    life::WaterKind,
    simulation::{Command, Presses, Scene},
};
use native_host::{checkpoint::Journal, save::Writer};
use std::path::Path;

#[test]
fn the_old_button_sampler_stops_at_the_first_explicit_command_in_a_rewritten_journal() {
    let rules = include_bytes!("fixtures/buttons-v3-rules.json");
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let initial = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/buttons-v3.json");
    let (mut journal, mut game) = Journal::restore(&initial, rules, &sim).unwrap();
    assert_eq!(game.world().tick, 39);
    assert_eq!(game.snapshot().using, Some(2));
    assert_eq!(game.actor().state.item(2).unwrap().water, WaterKind::Clean);
    let mut starts = Vec::new();
    for tick in 40..=340 {
        // The last five old commands and the first new one are neutral
        // and have the same physical levels. They cannot merge into a run.
        // Drink, then reproduce 33..39 at the same clock phase, with the
        // physical release before the next sample. Finally press anew.
        let command = Command {
            yaw: if tick == 312 { 18000 } else { 0 },
            secondary: matches!(tick, 311 | 312),
            presses: Some(Presses {
                hand: Some(2),
                primary: tick == 141,
                secondary: matches!(tick, 311 | 318),
                ..Default::default()
            }),
            ..Command::default()
        };
        let result = game.step(&sim, tick, command, &Scene::default()).unwrap();
        if result.started {
            starts.push(tick);
        }
        journal.record(command).unwrap();
        if (312..=317).contains(&tick) {
            assert_eq!(game.snapshot().using, None);
            assert_eq!(game.actor().state.item(2).unwrap().water, WaterKind::Empty);
            assert!(
                serde_json::to_value(game.freeze()).unwrap()["buttons"]["secondary_pending"]
                    .is_null()
            );
        }
        if matches!(tick, 40 | 312 | 313 | 317 | 340) {
            let path = dir.path().join(tick.to_string());
            let mut writer = Writer::default();
            journal.submit(path.clone(), &mut writer).unwrap();
            writer.finish().unwrap();
            let file: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let runs = &file["journal"]["runs"];
            assert_eq!(runs[4]["count"], 5);
            assert!(runs[4]["command"].get("presses").is_none());
            assert!(runs[5]["command"]["presses"].is_object());
            let (j, resumed) = Journal::restore(&path, rules, &sim).unwrap();
            assert_eq!(
                serde_json::to_vec(&game.freeze()).unwrap(),
                serde_json::to_vec(&resumed.freeze()).unwrap()
            );
            journal = j;
            game = resumed;
        }
    }
    assert_eq!(starts, [144, 322]);
    assert_eq!(game.actor().state.item(2).unwrap().water, WaterKind::Clean);
}
