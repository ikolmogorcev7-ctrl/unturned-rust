use super::*;
use std::time::{Duration, Instant};

// Inspect readiness without consuming the only reply. The time limit
// guards against a stopped worker and is not a performance assertion.
fn ready(stream: &Stream) {
    let start = Instant::now();
    while stream.rx.is_empty() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "missing region worker reply"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn guess(stream: &Stream) -> Option<u8> {
    stream.requested.map(|s| s.keys()[0].x)
}

#[test]
fn turning_away_keeps_the_accepted_cache_and_predicts_the_new_side() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    for first_guess in [true, false] {
        let mut loader = Stream::open(&path, Obstacles::default()).unwrap();
        let initial = loader
            .prepare([126., 0., 0.], [if first_guess { 3. } else { 0. }, 0., 0.])
            .unwrap();
        assert_eq!(initial.center().x, 32);
        if first_guess {
            assert_eq!(guess(&loader), Some(33));
            ready(&loader);
        }
        let current = loader.prepare([1., 0., 0.], [-3., 0., 0.]).unwrap();
        assert_eq!(current.center().x, 32);
        assert_eq!(loader.stats().reads, 5);
        let predicted = guess(&loader);
        if predicted.is_some() {
            ready(&loader);
        }
        assert_eq!(
            loader.prepare([-1., 0., 0.], [0.; 3]).unwrap().center().x,
            31
        );
        loader.finish().unwrap();
        let stats = loader.stats();
        assert_eq!(loader.work().read_files, if first_guess { 7 } else { 6 });
        assert_eq!(loader.work().requests, if first_guess { 3 } else { 2 });
        println!("turned={first_guess}, prediction={predicted:?}, accepted={stats:?}");
        assert_eq!(
            (predicted, stats.reads, stats.hits, stats.evictions),
            (Some(31), 6, 4, 1)
        );
    }
}

#[test]
fn a_matching_ready_prediction_survives_another_approach() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    let mut loader = Stream::open(&path, Obstacles::default()).unwrap();
    loader.prepare([126., 0., 0.], [3., 0., 0.]).unwrap();
    ready(&loader);
    // The verified reply already contains this cell. A second read now fails.
    fs::rename(root.path().join("35-32.json"), root.path().join("held")).unwrap();
    loader.prepare([127., 0., 0.], [3., 0., 0.]).unwrap();
    assert_eq!(guess(&loader), Some(33));
    assert_eq!(
        loader.prepare([128., 0., 0.], [0.; 3]).unwrap().center().x,
        33
    );
    assert_eq!(loader.stats().reads, 6);
    loader.finish().unwrap();
}

#[test]
fn finishing_counts_an_unread_proposal_without_publishing_it() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    let mut loader = Stream::open(&path, Obstacles::default()).unwrap();
    loader.prepare([126., 0., 0.], [3., 0., 0.]).unwrap();
    let initial = loader.work();
    assert_eq!(initial.read_files, 5);
    let additional = fs::metadata(root.path().join("35-32.json")).unwrap().len();
    loader.finish().unwrap();
    let expected = Work {
        requests: 2,
        failures: 0,
        attempted_files: 6,
        read_files: 6,
        read_bytes: initial.read_bytes + additional,
    };
    assert_eq!(loader.work(), expected);
    assert_eq!(loader.stats().reads, 5);
    assert!(loader.rx.is_empty());
    assert_eq!(loader.current.as_ref().unwrap().center().x, 32);
    loader.finish().unwrap();
    assert_eq!(loader.work(), expected);
}

#[test]
fn failed_prefetch_does_not_replace_the_active_cache_or_hide_io() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    fs::write(root.path().join("35-32.json"), b"{}").unwrap();
    let mut loader = Stream::open(&path, Obstacles::default()).unwrap();
    loader.prepare([126., 0., 0.], [3., 0., 0.]).unwrap();
    let initial = loader.work();
    ready(&loader);
    loader.prepare([1., 0., 0.], [-3., 0., 0.]).unwrap();
    assert_eq!(loader.work().failures, 1);
    assert_eq!(loader.work().read_bytes, initial.read_bytes + 2);
    assert_eq!(guess(&loader), Some(31));
    assert_eq!(
        loader.prepare([-1., 0., 0.], [0.; 3]).unwrap().center().x,
        31
    );
    loader.finish().unwrap();
    assert_eq!((loader.work().read_files, loader.stats().reads), (7, 6));
}

#[test]
fn only_the_last_guest_reverses_and_the_accepted_cell_stays_usable() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    let mut loader = Stream::open(&path, Obstacles::default()).unwrap();
    let mut players = [([64., 0., 0.], [0.; 3]); native_engine::simulation::MAX_PLAYERS];
    let last = players.len() - 1;
    players[last] = ([126., 0., 0.], [3., 0., 0.]);
    loader.prepare_players(&players).unwrap();
    ready(&loader);
    let far = Key { x: 30, y: 32 };
    let cached = Arc::downgrade(&loader.accepted.live[&far]);
    // The wrong proposal would evict 30 in a single-player window.
    // For this group it adds 35, but must never contribute any cache hits.
    fs::rename(root.path().join("30-32.json"), root.path().join("in-use")).unwrap();
    players[last] = ([1., 0., 0.], [-3., 0., 0.]);
    loader.prepare_players(&players).unwrap();
    assert_eq!(
        loader
            .requested
            .unwrap()
            .keys()
            .iter()
            .map(|k| k.x)
            .collect::<Vec<_>>(),
        [31, 32]
    );
    ready(&loader);
    players[last] = ([-1., 0., 0.], [0.; 3]);
    assert_eq!(
        loader
            .prepare_players(&players)
            .unwrap()
            .centers()
            .keys()
            .len(),
        2
    );
    loader.finish().unwrap();
    let s = loader.stats();
    assert_eq!((s.resident, s.reads, s.hits, s.evictions), (6, 6, 5, 0));
    assert_eq!(loader.work().read_files, 7);
    assert!(Arc::ptr_eq(
        &cached.upgrade().unwrap(),
        &loader.accepted.live[&far]
    ));
}

#[test]
fn changing_direction_before_a_missing_transition_keeps_the_old_cache() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    let mut loader = Stream::open(&path, Obstacles::default()).unwrap();
    loader.prepare([126., 0., 0.], [3., 0., 0.]).unwrap();
    ready(&loader);
    let retained = root.path().join("30-32.json");
    let missing = root.path().join("29-32.json");
    let backup = root.path().join("new-cell");
    fs::rename(retained, root.path().join("in-use")).unwrap();
    fs::rename(&missing, &backup).unwrap();
    // Go directly across the opposite seam, with no intermediate tick
    // to drain the stale reply. Only the newly required cell may be read.
    let failure = loader.prepare([-1., 0., 0.], [0.; 3]).err().unwrap();
    assert_eq!(failure.kind(), io::ErrorKind::NotFound);
    assert!(failure.to_string().contains("29-32.json"));
    assert_eq!(loader.stats().reads, 5);
    assert_eq!(loader.current.as_ref().unwrap().center().x, 32);
    let failed = loader.work();
    assert_eq!(
        (
            failed.requests,
            failed.failures,
            failed.attempted_files,
            failed.read_files
        ),
        (3, 1, 7, 6)
    );
    fs::rename(backup, missing).unwrap();
    assert_eq!(
        loader.prepare([-1., 0., 0.], [0.; 3]).unwrap().center().x,
        31
    );
    loader.finish().unwrap();
    let work = loader.work();
    assert_eq!(
        (work.attempted_files, work.read_files, work.failures),
        (8, 7, 1)
    );
    let active = loader.stats();
    assert_eq!((active.reads, active.hits, active.evictions), (6, 4, 1));
}

#[test]
fn a_required_bad_prediction_identifies_its_cell_and_can_be_retried() {
    let root = tempfile::tempdir().unwrap();
    let path = write_map(root.path());
    let mut loader = Stream::open(&path, Obstacles::default()).unwrap();
    let file = root.path().join("35-32.json");
    let original = fs::read(&file).unwrap();
    loader.prepare([126., 0., 0.], [0.; 3]).unwrap();
    fs::write(&file, b"{}").unwrap();
    loader.prepare([126., 0., 0.], [3., 0., 0.]).unwrap();
    ready(&loader);
    let at = [129., 0., 0.];
    let failure = loader.prepare(at, [0.; 3]).err().unwrap();
    let error = at_tick(35, failure);
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        error.to_string(),
        "Tick 35 region preparation: region 35-32.json: bad region digest"
    );
    assert_eq!(loader.stats().reads, 5);
    assert_eq!(loader.current.as_ref().unwrap().center().x, 32);
    assert_eq!(loader.work().failures, 1);
    assert_eq!(loader.work().read_files, 6);
    fs::write(file, original).unwrap();
    assert_eq!(loader.prepare(at, [0.; 3]).unwrap().center().x, 33);
    loader.finish().unwrap();
    assert_eq!(loader.stats().reads, 6);
    assert_eq!(loader.work().read_files, 7);
}
