//! Force a late region failure after the slot worker has accepted tick 30.
//! Neither the failed turn nor an unrelated destination may be published.
use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};

fn drive(run: &mut Run, start: u64, from: u64) {
    let begin = Instant::now();
    while run.child.try_wait().unwrap().is_none() {
        let elapsed = begin.elapsed();
        assert!(elapsed < Duration::from_secs(12));
        let now = (elapsed.as_nanos() * 60 / 1_000_000_000) as u64;
        for (i, p) in run.seats.iter_mut().enumerate() {
            p.poll().unwrap();
            p.dispatch(now, |t, state| {
                assert_eq!(state.id, people()[i]);
                Command {
                    axes: if i == 1 && t >= start + from {
                        [1000, 0]
                    } else {
                        [0, 0]
                    },
                    presses: Some(Presses::default()),
                    ..Default::default()
                }
            })
            .unwrap();
            // The missing file belongs to the host. This client only needs
            // the authoritative view and does not request local prediction.
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    for p in &mut run.seats {
        assert!(p.participant().delivery().accepted > 12);
        p.finish().unwrap();
    }
}

fn rejected(conflict: bool) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let mut profile: Value = serde_json::from_slice(&flask_source()).unwrap();
    profile["geometry"] = json!({"spawn":[127.,0.,1.],
        "terrain":{"origin":[0.,0.],"spacing":64.,"dimensions":[9,3],"heights":vec![0.;27]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    let source = serde_json::to_vec(&profile).unwrap();
    fs::write(root.join("rules.json"), &source).unwrap();
    let key = json!({"x":35,"y":32});
    let region = serde_json::to_vec(&json!({"schema":1,"key":key,"colliders":[]})).unwrap();
    let index = root.join("index.json");
    let cell = root.join("35-32.json");
    let manifest =
        json!({"schema":1,"regions":[{"key":key,"sha256":Sha256::digest(&region).to_vec()}]});
    fs::write(&index, serde_json::to_vec(&manifest).unwrap()).unwrap();
    fs::write(&cell, &region).unwrap();
    let target = slot(root, 0);
    let mut run = launch(root, &source, 0, 45, Some(&index));
    assert!(!target.exists());
    fs::rename(&cell, root.join("unused-cell")).unwrap();
    let other = b"already claimed";
    if conflict {
        fs::write(&target, other).unwrap();
    }
    drive(&mut run, 0, 21);
    let (out, detail) = run.wait();
    assert_eq!(out.status.code(), Some(1), "{detail}");
    assert!(out.stdout.is_empty());
    assert!(
        detail.contains("Tick 35") && detail.contains("35-32.json") && detail.contains("NotFound"),
        "{detail}"
    );
    assert!(
        detail.contains("Region worker Work") && detail.contains("failures: 1"),
        "{detail}"
    );
    assert_eq!(
        detail.contains("Previous checkpoint failed:"),
        conflict,
        "{detail}"
    );
    eprintln!("slot occupied={conflict} {detail}");
    let original = fs::read(&target).unwrap();
    if conflict {
        assert_eq!(original, other);
        return;
    }
    let b = Binding::new(&source).unwrap();
    let saved = b.open_in(&target, Some(&index)).unwrap();
    assert_eq!(saved.game().tick(), 30);
    assert!((saved.game().snapshot(1).unwrap().position[0] - 127.75).abs() < 0.001);
    drop(saved);
    fs::write(&cell, region).unwrap();
    let mut again = launch(root, &source, 30, 45, Some(&index));
    drive(&mut again, 30, 21);
    let (out, detail) = again.wait();
    assert!(out.status.success() && !out.stdout.is_empty(), "{detail}");
    assert_eq!(fs::read(&target).unwrap(), original);
    let active = b.open_in(&slot(root, 30), Some(&index)).unwrap();
    assert_eq!(active.game().tick(), 75);
    // The restart deliberately has twenty quiet turns while the clients
    // reconnect. It is not a retry of the old queue for ticks 31..35.
    let mut direct = b.start_in(&people(), 2, Some(&index)).unwrap();
    let sim = native_engine::Simulator::new(1).unwrap();
    let neutral = Command {
        presses: Some(Presses::default()),
        ..Default::default()
    };
    for tick in 1..=75 {
        let drive = (21..=30).contains(&tick) || tick >= 51;
        let guest = Command {
            axes: if drive { [1000, 0] } else { [0, 0] },
            ..neutral
        };
        direct.step(&sim, tick, &[neutral, guest]).unwrap();
        if [30, 54, 55, 75].contains(&tick) {
            eprintln!(
                "reference {tick} X {}",
                direct.game().snapshot(1).unwrap().position[0]
            );
        }
    }
    for i in 0..2 {
        let saved = serde_json::to_value(active.game().snapshot(i).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::to_value(direct.game().snapshot(i).unwrap()).unwrap()
        );
    }
    direct.finish().unwrap();
    assert!((active.game().snapshot(1).unwrap().position[0] - 129.625).abs() < 0.001);
    assert_eq!(active.game().snapshot(0).unwrap().position[0], 127.);
}

#[test]
#[ignore = "uses wall-clock loopback and an actual asynchronous slot writer"]
fn failure_on_turn_35_finishes_the_previous_checkpoint_and_reports_both_errors() {
    rejected(false);
    rejected(true);
}
