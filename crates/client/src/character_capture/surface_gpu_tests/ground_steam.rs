//! Compare the same opaque bowl with and without its independent marker.
//! No changes to the profile on disk or to the production draw path.
use super::*;
use crate::renderer::{GroundItem, GroundShape};
use std::path::PathBuf;

fn exercise(dir: &Path, backend: &str) {
    let path = PathBuf::from(std::env::var_os("NATIVE_GROUND_PROFILE").unwrap()).join("inventory");
    let (mut ui, mut preview, _) =
        crate::dashboard::load_with_menu(path.join("inventory.json").to_str().unwrap(), 42);
    let mut models = ui.take_models().unwrap();
    let bank = preview.particle_bank().unwrap();
    let page: Value = serde_json::from_slice(&fs::read(path.join("ground.json")).unwrap()).unwrap();
    let row = page["page"]["shapes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == 1931)
        .unwrap();
    let mut control: GroundShape = serde_json::from_value(row.clone()).unwrap();
    control.kind = 14;
    models
        .extend(&[control], &fs::read(path.join("ground.rgba")).unwrap())
        .unwrap();
    let scene = native_assets::cache::SceneCache::load(&PathBuf::from(
        std::env::var_os("NATIVE_INTERACTION_SCENE").unwrap(),
    ))
    .unwrap();
    let geometry = crate::scene::SceneGeometry::from_cache(&scene).unwrap();
    let (mut events, mut window, mut renderer) = renderer_with_scene(backend, EXTENT, Some(&scene));
    renderer.install_ground(models, Some(bank)).unwrap();
    preview.install(&mut renderer).unwrap();
    preview.select_stew_for_probe();
    // Two cameras, four permutations. Keep both lifetime clocks fixed.
    for view in 0..2 {
        for step in 0..8 {
            if step == 4 {
                recreate(&mut renderer, window.0.as_ref().unwrap());
            }
            let hot = (2..=5).contains(&step);
            let held = matches!(step, 1 | 3 | 4 | 6);
            events.pump_app_events(Some(Duration::ZERO), &mut window);
            let item = GroundItem {
                id: 123,
                kind: if hot { 1931 } else { 14 },
                position: [0., 0.87, 0.27],
                rotation: glam::Quat::IDENTITY,
            };
            renderer.set_ground(&[item], [0.; 3], None, 0.).unwrap();
            let dest = dir.join(format!("{view}-{step}.png"));
            let count =
                preview.draw_steam_probe(&mut renderer, Some(&geometry), view == 1, held, &dest);
            assert_eq!(count > 0, held);
        }
    }
    let report = serde_json::to_value(renderer.particle_submissions().unwrap()).unwrap();
    println!("{report}");
    assert_eq!(report["ground"]["draws"], 8);
    assert_eq!(report["third_person"]["draws"], 4);
    assert_eq!(report["first_person"]["draws"], 4);
    drop(preview);
    renderer.remove_character().unwrap();
    drop(renderer);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
}

fn verify(dir: &Path, _: &str) {
    for view in 0..2 {
        let image = |i| read_capture(&dir.join(format!("{view}-{i}.png"))).1;
        for i in 0..4 {
            assert_eq!(sha256(&image(i)), sha256(&image(7 - i)));
        }
        for (i, j) in [(0, 2), (1, 3), (0, 1), (2, 3)] {
            let a = image(i);
            let b = image(j);
            let changed = a
                .as_chunks::<4>()
                .0
                .iter()
                .zip(b.as_chunks::<4>().0)
                .filter(|(left, right)| left[..3] != right[..3])
                .count();
            println!(
                "camera {view}, {i} to {j} changed RGB {changed} at {}",
                dir.display()
            );
            assert!(changed > 0 && changed < a.len() / 8);
        }
    }
}

#[test]
#[ignore = "local scene, NATIVE_GROUND_PROFILE, NATIVE_INTERACTION_PROFILE, GROUND_STEAM_BACKEND and Vulkan sync validation"]
fn world_and_hands_across_recreation() {
    let test = format!(
        "{}::world_and_hands_across_recreation",
        module_path!().split_once("::").unwrap().1
    );
    supervise("GROUND_STEAM", &test, exercise, verify);
}
