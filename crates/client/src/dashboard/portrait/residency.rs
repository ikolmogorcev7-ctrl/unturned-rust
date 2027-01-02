//! CPU-only opt-in measurement. Use a fresh process for each sample.
use super::super::tests::local::load_with_menu;
use super::*;
use crate::character_capture::equipment::Loadout;
use native_engine::stance::PlayerStance::Stand;
use std::{path::PathBuf, sync::Arc, time::Duration};

fn surface(n: usize, count: usize) -> Arc<Garment> {
    Arc::new(Garment {
        vertices: (0..n)
            .map(|i| [0.01 * (i % 7) as f32, 0.02, 0.03])
            .collect(),
        uv: vec![[2., 3.]; n],
        indices: (0..count).map(|i| (i % n) as u32).collect(),
        ..Default::default()
    })
}

fn mark(label: &str, d: &Dashboard) {
    let v = d.active.as_deref().unwrap().0.portrait.as_ref().unwrap();
    let bytes: usize = v
        .body
        .equipment
        .iter()
        .map(|(_, part)| {
            12 * part.vertices.capacity()
                + if Arc::strong_count(&part.surface) > 1 {
                    0
                } else {
                    8 * part.surface.uv.capacity()
                        + 4 * (part.surface.colors.capacity() + part.surface.indices.capacity())
                }
        })
        .sum();
    println!("probe_mem {label} {bytes}");
    if std::env::var_os("NATIVE_PROBE_SYNC").is_some() {
        let mut ack = String::new();
        std::io::stdin().read_line(&mut ack).unwrap();
    }
}

#[test]
#[ignore = "CPU only, local dense inventory and animation profile"]
fn local_page_switch() {
    let path = PathBuf::from(std::env::var_os("PAGE_PROBE_DIR").unwrap()).join("inventory.json");
    assert_eq!(
        native_assets::source::sha256(&std::fs::read(&path).unwrap()),
        "89543b8b1e554e9559c10b1976214ba3799601afb18b87c98754ad0c60bcc4fc"
    );
    let (mut d, mut v, _menu) = load_with_menu(path.to_str().unwrap(), 42);
    drop(d.take_models());
    d.resize([1920, 1080], 1.);
    let small = [Some(surface(561, 3072)), None, None];
    let mut trace = Vec::new();
    let mut scratch = Vec::new();
    mark("installed", &d);
    for n in 0..96u32 {
        let tick = 100 * u64::from(n);
        let page = 40000 + n as u16;
        let loadout = Loadout {
            held: Some((n + 1, 13)),
            ..Default::default()
        };
        let start = Instant::now();
        v.set_loadout(loadout, tick, false).unwrap();
        v.page_ids([Some(page), None, None]);
        let mut early = 0;
        let mut max_call = Duration::ZERO;
        let mut begin = start;
        loop {
            v.sample_pose(tick, 0.).unwrap();
            let (ready, m) = v.page_probe(&small, n % 2 == 0);
            let elapsed = begin.elapsed();
            max_call = max_call.max(elapsed);
            if ready {
                assert!(m.is_some());
                break;
            }
            early += usize::from(m.is_some());
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::yield_now();
            begin = Instant::now()
        }
        let latency = start.elapsed();
        assert_eq!(early, 0, "page shown before a valid template pose");
        let mut frames = Duration::ZERO;
        for i in 0..64 {
            let at = Instant::now();
            v.sample_pose(tick + i, 0.5).unwrap();
            let (ok, m) = v.page_probe(&small, n % 2 == 0);
            let elapsed = at.elapsed();
            frames += elapsed;
            max_call = max_call.max(elapsed);
            assert!(ok);
            for f in m.unwrap().to_cols_array() {
                assert!(f.is_finite());
                trace.extend_from_slice(&f.to_le_bytes());
            }
        }
        scratch.push((early, latency, max_call, frames));
    }
    for (early, latency, max_call, frames) in scratch {
        println!(
            "probe_swap {early} {} {} {}",
            latency.as_nanos(),
            max_call.as_nanos(),
            frames.as_nanos()
        );
    }
    println!("probe_trace {}", native_assets::source::sha256(&trace));
    for (i, (size, count)) in [(561, 3072), (65536, 65535)].into_iter().enumerate() {
        let tick = 10000 + i as u64 * 100;
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.set_mode(Mode::Inventory);
        p.motion
            .advance(Instant::now() + Duration::from_secs(1), true);
        let mut shapes = small.clone();
        let mut slots = [Some(40000), None, None];
        let mut weapons = [None, None];
        if i == 1 {
            shapes = std::array::from_fn(|_| Some(surface(size, count)));
            slots = [Some(40001), Some(40002), Some(40003)];
            weapons = [Some((200, 363)), Some((201, 97))];
        }
        v.set_loadout(
            Loadout {
                held: Some((150, 13)),
                weapons,
            },
            tick,
            false,
        )
        .unwrap();
        v.page_ids(slots);
        v.wait_for_held_probe();
        v.sample_pose(tick, 0.5).unwrap();
        v.page_probe(&shapes, false);
        d.inspect(&v, tick, Some(Stand), 1. / 60.).unwrap();
        {
            let view = d.active.as_deref().unwrap().0.portrait.as_ref().unwrap();
            assert_eq!(view.body.equipment.len(), if i == 0 { 1 } else { 3 });
            assert_eq!(view.body.hits.len(), 8 + view.body.equipment.len());
            for ((_, part), src) in view.body.equipment.iter().zip(&shapes) {
                assert!(Arc::ptr_eq(&part.surface, src.as_ref().unwrap()));
            }
        }
        mark(if i == 0 { "open" } else { "heavy" }, &d);
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.set_mode(Mode::Closed);
        p.motion
            .advance(Instant::now() + Duration::from_secs(1), false);
        d.inspect(&v, tick + 1, Some(Stand), 1. / 60.).unwrap();
        assert!(
            d.active
                .as_deref()
                .unwrap()
                .0
                .portrait
                .as_ref()
                .unwrap()
                .body
                .equipment
                .is_empty()
        );
        mark(if i == 0 { "closed" } else { "end" }, &d);
        std::hint::black_box(&shapes);
    }
}

#[test]
#[ignore = "CPU only, local equipment profile with Inspect shapes"]
fn local_page_arrival_refreshes_frozen_portrait_after_reopen() {
    let (mut d, mut v, _menu) = load_with_menu("inventory/inventory.json", 42);
    d.resize([1920, 1080], 1.);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(1), true);
    let loadout = Loadout {
        held: Some((1, 13)),
        ..Default::default()
    };
    let tick = 10;
    v.set_loadout(loadout, 0, false).unwrap();
    v.page_ids([Some(40000), None, None]);
    let shapes = [Some(surface(561, 3072)), None, None];
    // Even a resident page must not be drawn with an unvalidated root.
    let before = v.page_probe(&shapes, true);
    assert_eq!(before, (false, None));
    v.wait_for_held_probe();
    v.sample_pose(tick, 0.5).unwrap();
    let empty = [None, None, None];
    let (ready, pose) = v.page_probe(&empty, true);
    assert!(ready && pose.is_some());
    let refresh =
        |d: &mut Dashboard, v: &crate::Preview| d.inspect(v, tick, Some(Stand), 0.).unwrap();
    fn body(d: &Dashboard) -> &InspectMesh {
        &d.active
            .as_deref()
            .unwrap()
            .0
            .portrait
            .as_ref()
            .unwrap()
            .body
    }
    refresh(&mut d, &v);
    assert!(body(&d).equipment.is_empty());
    let hits = body(&d).hits.len();
    let set = |d: &mut Dashboard, mode, finish: bool| {
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.set_mode(mode);
        if finish {
            p.motion.advance(
                Instant::now() + Duration::from_secs(1),
                mode == Mode::Inventory,
            );
        }
    };
    v.page_probe(&shapes, true);
    refresh(&mut d, &v);
    let part = &body(&d).equipment[0];
    assert_eq!(part.0, 40000);
    assert_eq!(body(&d).hits.len(), hits + 1);
    let source = shapes[0].as_ref().unwrap();
    assert!(Arc::ptr_eq(&part.1.surface, source));
    let expected = part.1.vertices.clone();
    for (&src, &dst) in source.vertices.iter().zip(&expected) {
        assert_eq!(pose.unwrap().transform_point3(src.into()).to_array(), dst);
    }
    set(&mut d, Mode::Closed, false);
    refresh(&mut d, &v);
    assert_eq!(body(&d).equipment[0].1.vertices, expected);
    d.active
        .as_deref_mut()
        .unwrap()
        .0
        .motion
        .advance(Instant::now() + Duration::from_secs(1), false);
    refresh(&mut d, &v);
    assert!(body(&d).equipment.is_empty() && body(&d).hits.is_empty());
    assert_eq!(Arc::strong_count(source), 2);
    set(&mut d, Mode::Inventory, true);
    refresh(&mut d, &v);
    assert_eq!(body(&d).equipment[0].1.vertices, expected);
    v.page_ids([Some(40001), None, None]);
    v.page_probe(&shapes, true);
    refresh(&mut d, &v);
    assert_eq!(body(&d).equipment[0].0, 40001);
    v.page_probe(&empty, true);
    refresh(&mut d, &v);
    assert!(body(&d).equipment.is_empty());
    v.set_loadout(
        Loadout {
            held: Some((2, 13)),
            ..Default::default()
        },
        tick,
        false,
    )
    .unwrap();
    v.sample_pose(tick, 0.5).unwrap();
    refresh(&mut d, &v);
    // The test changes selection outside the Dashboard actor at a frozen
    // tick. Advance once to check the normal non-paged draw path, too.
    d.inspect(&v, tick + 1, Some(Stand), 0.).unwrap();
    assert_eq!(body(&d).equipment[0].0, 13);
    assert_eq!(body(&d).equipment[0].1.vertices.len(), 234);
}
