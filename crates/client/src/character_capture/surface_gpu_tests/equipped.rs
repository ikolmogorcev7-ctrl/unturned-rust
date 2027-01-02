//! A real local model, another material, legacy equipment, empty hands,
//! the remaining shared clips, then the original selection after a rebuild.
use super::*;

fn kinds() -> &'static [u16] {
    if std::env::var_os("NATIVE_FULL_CATALOGUE").is_some() {
        &[
            0, 13, 14, 95, 97, 0, 15, 337, 462, 463, 13, 0, 1708, 1928, 79, 471, 1431, 1975, 573,
            1076, 1928, 0,
        ]
    } else {
        &[0, 13, 14, 95, 97, 0, 15, 337, 462, 463, 13, 0]
    }
}

fn exercise(dir: &Path, backend: &str) {
    let mut preview = crate::dashboard::held_test_preview();
    let (mut events, mut window, mut renderer) = validated_renderer(backend);
    preview.install(&mut renderer).unwrap();
    for (i, kind) in kinds().iter().copied().enumerate() {
        if i == 6 {
            recreate(&mut renderer, window.0.as_ref().unwrap())
        }
        events.pump_app_events(Some(Duration::ZERO), &mut window);
        preview.draw_held_probe(&mut renderer, (kind != 0).then_some(kind), i, dir, true);
    }
    let stats = renderer.character_stats();
    assert_eq!(renderer.character_installations(), 1);
    assert_eq!(
        (stats.texture_uploads, stats.uv_uploads, stats.index_uploads),
        (1, 1, 1)
    );
    assert_eq!(stats.completed_frames, kinds().len() as u64);
    assert_eq!(
        stats.held_draws,
        kinds().iter().filter(|&&id| id != 0).count() as u64
    );
    // The four-layer array also uploads its complete generated mip chain.
    let texels: u64 = (0..10)
        .map(|level| (640_u64 >> level).max(1) * (256_u64 >> level).max(1))
        .sum();
    assert_eq!(stats.texture_upload_bytes, texels * 4 * 4);
    assert_eq!(stats.pipeline_generation, 2);
    drop(preview);
    renderer.remove_character().unwrap();
    drop(renderer);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
}

fn verify(dir: &Path, _: &str) {
    let clear = read_capture(&dir.join("item-0.png")).1;
    let mut seen = std::collections::BTreeMap::new();
    for (i, id) in kinds().iter().copied().enumerate() {
        let rgba = read_capture(&dir.join(format!("item-{i}.png"))).1;
        let visible = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(clear.as_chunks::<4>().0)
            .filter(|(p, q)| p != q)
            .count();
        if id == 0 {
            assert_eq!(visible, 0)
        } else {
            assert!(visible > 32, "{id}: {visible} pixels")
        }
        let key = sha256(&rgba);
        if let Some(old) = seen.insert(id, key.clone()) {
            assert_eq!(old, key)
        }
        println!("slot test {i}, kind {id}, {visible} pixels");
    }
    assert_ne!(seen[&462], seen[&463]);
    println!("captures {}", dir.display());
}

#[test]
#[ignore = "local NATIVE_INTERACTION_PROFILE with schema 3 or 4 equipment and EQUIPPED_BACKEND, tools/dev.ps1 -Gpu"]
fn selects_packed_and_legacy_items() {
    let test = format!(
        "{}::selects_packed_and_legacy_items",
        module_path!().split_once("::").unwrap().1
    );
    supervise("EQUIPPED", &test, exercise, verify);
}

fn third_person(dir: &Path, backend: &str) {
    let mut preview = crate::dashboard::held_test_preview();
    let ids = preview.light_probe_models();
    assert!(!ids.is_empty());
    let (mut events, mut window, mut renderer) = validated_renderer(backend);
    preview.install(&mut renderer).unwrap();
    preview.draw_held_probe(&mut renderer, None, 0, dir, false);
    for (i, &id) in ids.iter().enumerate() {
        events.pump_app_events(Some(Duration::ZERO), &mut window);
        preview.draw_held_probe(&mut renderer, Some(id), i + 1, dir, false);
    }
    let stats = renderer.character_stats();
    assert_eq!(stats.held_draws, 2 * ids.len() as u64);
    assert!(stats.normal_upload_bytes > 0);
    renderer.remove_character().unwrap();
    drop(renderer);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
    serde_json::to_writer(File::create_new(dir.join("ids.json")).unwrap(), &ids).unwrap();
}

fn verify_third_person(dir: &Path, _: &str) {
    let ids: Vec<u16> = serde_json::from_slice(&read_bounded(&dir.join("ids.json"))).unwrap();
    let clear = read_capture(&dir.join("item-0.png")).1;
    let mut visible = 0;
    for (i, id) in ids.iter().enumerate() {
        let n = i + 1;
        let rgba = read_capture(&dir.join(format!("item-{n}.png"))).1;
        let reference = read_capture(&dir.join(format!("reference-{n}.png"))).1;
        let pixels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(clear.as_chunks::<4>().0)
            .filter(|(p, q)| p != q)
            .count();
        assert!(pixels > 0, "empty third-person item {id}");
        assert!(rgba == reference, "body changed lighting for {id}");
        visible += pixels;
    }
    println!(
        "{} items, {visible} visible pixels, {}",
        ids.len(),
        dir.display()
    );
}

#[test]
#[ignore = "local NATIVE_INTERACTION_PROFILE and EQUIPPED_BACKEND, tools/dev.ps1 -Gpu"]
fn third_person_items_use_their_own_lighting() {
    let test = format!(
        "{}::third_person_items_use_their_own_lighting",
        module_path!().split_once("::").unwrap().1
    );
    supervise("EQUIPPED", &test, third_person, verify_third_person);
}
