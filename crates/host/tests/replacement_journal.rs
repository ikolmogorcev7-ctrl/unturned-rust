//! Recorded on de6a2d68, before moving a replacement to the end of
//! its page. Only the second item (ID 3) is bound. The first use
//! finishes on turn 29 and the second on turn 92.
use native_engine::{
    Simulator, World,
    inventory::actor::{Control, Scenario},
    simulation::{Command, Presses, Scene, Session},
};
use native_host::{checkpoint::Journal, save::Writer};
use serde_json::json;

fn rules() -> Vec<u8> {
    let items: Vec<_> = [1, 3, 2, 4]
        .into_iter()
        .enumerate()
        .map(|(i, id)| {
            json!({
                "kind":42,"id":id,"quality":50+id,"place":{"page":2,"cell":[i,0]}
            })
        })
        .collect();
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,2]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":42,"size":[1,1]},"usable":true,"equip_ticks":6,
                   "action":{"consume":{"ticks":12,"effect":{"food":3}}}}],
        "items":items, "shortcuts":[3,null,null,null,null,null,null,null]
    }))
    .unwrap()
}

fn run(game: &mut Session, journal: &mut Journal, sim: &Simulator, to: u64) {
    for tick in (game.world().tick + 1)..=to {
        let mut cmd = Command {
            presses: Some(Presses {
                hand: game.actor().held(),
                ..Default::default()
            }),
            ..Default::default()
        };
        match tick {
            1 | 45 => {
                let id = if tick == 1 { 1 } else { 4 };
                cmd.control = Some((
                    game.actor().state.gameplay_revision(),
                    Control::Activate(id),
                ));
            }
            11 | 76 => {
                let p = cmd.presses.as_mut().unwrap();
                assert_eq!(p.hand, Some(if tick == 11 { 1 } else { 4 }));
                p.primary = true;
                p.primary_released = true;
            }
            _ => {}
        }
        game.step(sim, tick, cmd, &Scene::default()).unwrap();
        journal.record(cmd).unwrap();
    }
}

fn verify(game: &Session, order: &[u32], selected: u32, bound: Option<u32>) {
    let a = game.actor();
    assert_eq!(
        a.state.items().iter().map(|i| i.id).collect::<Vec<_>>(),
        order
    );
    assert_eq!(a.selected(), Some(selected));
    assert_eq!(a.quick().iter().nth(2), Some(bound));
    assert!(a.state.items().iter().all(|i| i.quality == 50 + i.id as u8));
}

fn save(j: Journal, path: &std::path::Path) {
    let mut writer = Writer::default();
    j.submit(path.to_owned(), &mut writer).unwrap();
    writer.finish().unwrap();
}

fn assert_ticks(path: &std::path::Path, original: Option<u64>) {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let journal = &data["journal"];
    assert_eq!(journal["schema"], 5);
    assert_eq!(journal["release_ticks"].as_u64(), original);
    assert_eq!(journal["order_ticks"].as_u64(), original);
    if original == Some(28) {
        let mut end = 0;
        assert!(journal["runs"].as_array().unwrap().iter().any(|r| {
            let start = end;
            end += r["count"].as_u64().unwrap();
            start < 28 && end > 28
        }));
    }
}

#[test]
fn old_replacements_keep_their_order_across_resaves_and_new_completions_use_the_new_rule() {
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for (tick, bytes) in [
        (28, &include_bytes!("fixtures/order-v3-28.json")[..]),
        (31, &include_bytes!("fixtures/order-v3-31.json")[..]),
        (105, &include_bytes!("fixtures/order-v3-105.json")[..]),
    ] {
        let path = dir.path().join(format!("old{tick}.json"));
        std::fs::write(&path, bytes).unwrap();
        let (mut journal, mut game) = Journal::restore(&path, &source, &sim).unwrap();
        assert_eq!(game.world().tick, tick);
        match tick {
            28 => {
                verify(&game, &[1, 3, 2, 4], 1, Some(3));
                assert_eq!(game.snapshot().using, Some(1));
                run(&mut game, &mut journal, &sim, 31);
                verify(&game, &[2, 4, 3], 3, None);
            }
            31 => verify(&game, &[3, 2, 4], 3, Some(3)),
            _ => verify(&game, &[3, 2], 3, Some(3)),
        }
        run(&mut game, &mut journal, &sim, 112);
        let continued = dir.path().join(format!("new{tick}.json"));
        save(journal, &continued);
        assert_ticks(&continued, Some(tick));
        let (_, resumed) = Journal::restore(&continued, &source, &sim).unwrap();
        assert_eq!(game.snapshot(), resumed.snapshot());
        for actor in [&game, &resumed] {
            match tick {
                28 => verify(actor, &[3, 2], 2, None),
                31 => verify(actor, &[2, 3], 3, None),
                _ => verify(actor, &[3, 2], 3, Some(3)),
            }
        }
    }
}

#[test]
fn a_new_journal_starts_with_cell_based_shortcuts_and_append_order() {
    let source = rules();
    let sim = Simulator::new(1).unwrap();
    let mut world = World::demo(42, 0);
    world.obstacles.clear();
    let mut game = Session::new(world, &Scenario::load(&source).unwrap()).unwrap();
    let mut journal = Journal::new(game.world(), &source).unwrap();
    run(&mut game, &mut journal, &sim, 31);
    verify(&game, &[2, 4, 3], 3, None);
    run(&mut game, &mut journal, &sim, 105);
    verify(&game, &[3, 2], 2, None);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fresh.json");
    save(journal, &path);
    assert_ticks(&path, None);
    let (_, loaded) = Journal::restore(&path, &source, &sim).unwrap();
    verify(&loaded, &[3, 2], 2, None);
    assert_eq!(game.snapshot(), loaded.snapshot());
}
