//! Exercise the real particle shaders and stable image after the effect leaves.
use super::*;

fn exercise(dir: &Path, backend: &str) {
    let kit = std::path::PathBuf::from(std::env::var_os("NATIVE_STEAM_PROFILE").unwrap());
    let (_, mut preview, _) = crate::dashboard::load_with_menu(
        kit.join("inventory/inventory.json").to_str().unwrap(),
        42,
    );
    let (mut events, mut window, mut renderer) = validated_renderer(backend);
    preview.install(&mut renderer).unwrap();
    preview.select_stew_for_probe();
    let mut quads = [0; 2];
    for epoch in 0..2 {
        if epoch == 1 {
            recreate(&mut renderer, window.0.as_ref().unwrap());
        }
        for (index, total) in quads.iter_mut().enumerate() {
            for step in 0..3 {
                events.pump_app_events(Some(Duration::ZERO), &mut window);
                let path = dir.join(format!("{epoch}-{index}-{step}.png"));
                let n = preview.draw_steam_probe(&mut renderer, None, index == 1, step == 1, &path);
                assert_eq!(n > 0, step == 1);
                *total += n;
            }
        }
    }
    let report = serde_json::to_value(renderer.particle_submissions().unwrap()).unwrap();
    for (name, q) in ["third_person", "first_person"].into_iter().zip(quads) {
        assert_eq!(report[name], json!({"draws":2,"quads":q}));
    }
    assert_eq!(renderer.character_stats().completed_frames, 12);
    drop(preview);
    renderer.remove_character().unwrap();
    assert!(renderer.particle_submissions().is_none());
    drop(renderer);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
}

fn verify(dir: &Path, _: &str) {
    for index in 0..2 {
        let image = |epoch, step| read_capture(&dir.join(format!("{epoch}-{index}-{step}.png"))).1;
        let base = image(0, 0);
        let steam = image(0, 1);
        for (epoch, step) in [(0, 2), (1, 0), (1, 2)] {
            assert_eq!(sha256(&image(epoch, step)), sha256(&base));
        }
        assert_eq!(sha256(&image(1, 1)), sha256(&steam));
        let changed = base
            .as_chunks::<4>()
            .0
            .iter()
            .zip(steam.as_chunks::<4>().0)
            .filter(|(a, b)| a[..3] != b[..3])
            .count();
        println!(
            "camera {index}, changed RGB pixels {changed} in {}",
            dir.display()
        );
        assert!(changed > 0 && changed < base.len() / 8);
    }
}

#[test]
#[ignore = "local NATIVE_INTERACTION_PROFILE + NATIVE_STEAM_PROFILE, STEAM_BACKEND and sync validation via tools/dev.ps1 -Gpu"]
fn steam_across_cameras_and_recreation() {
    let test = format!(
        "{}::steam_across_cameras_and_recreation",
        module_path!().split_once("::").unwrap().1
    );
    supervise("STEAM", &test, exercise, verify);
}
