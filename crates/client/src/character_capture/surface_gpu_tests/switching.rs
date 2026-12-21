//! Exercise the live frame path without waiting for a model or reading back
//! its pixels. The isolated image probe checks the actual slot contents.
use super::*;

fn exercise(dir: &Path, backend: &str) {
    use crate::{camera::third::Frame, character_capture::equipment::Loadout};
    let mut preview = crate::dashboard::held_test_preview();
    let scene = native_assets::cache::SceneCache::load(&std::path::PathBuf::from(
        std::env::var_os("NATIVE_INTERACTION_SCENE").unwrap(),
    ))
    .unwrap();
    let geometry = crate::scene::SceneGeometry::from_cache(&scene).unwrap();
    // Keep pixel comparisons separate from the presentation workload. The
    // image test shares the small reference size even on wide displays.
    let extent = match std::env::var("SWITCH_EXTENT").as_deref() {
        Ok("1920x1080") => [1920, 1080],
        Ok("3440x1440") => [3440, 1440],
        Err(std::env::VarError::NotPresent) => EXTENT,
        _ => panic!("expected SWITCH_EXTENT=1920x1080 or 3440x1440"),
    };
    let (mut events, mut window, mut renderer) = renderer_with_scene(backend, extent, Some(&scene));
    assert_eq!(renderer.dimensions(), extent);
    preview.install(&mut renderer).unwrap();
    let obstacles = native_engine::Obstacles::default();
    let mut frame = 0u64;
    let mut samples = Vec::new();
    for view in 0..2 {
        if view == 1 {
            preview
                .press(winit::keyboard::KeyCode::KeyH, frame)
                .unwrap();
        }
        for (i, id) in [
            13, 14, 1931, 79, 337, 1928, 97, 13, 79, 1931, 79, 1931, 79, 1931,
        ]
        .into_iter()
        .enumerate()
        {
            let mut first = None;
            let mut longest = Duration::ZERO;
            let mut longest_sample = Duration::ZERO;
            let mut start = Instant::now();
            let held = Some((frame as u32 + 1, id));
            for sub in 0..96 {
                events.pump_app_events(Some(Duration::ZERO), &mut window);
                let before = Instant::now();
                if sub == 0 {
                    start = before;
                    assert!(
                        preview
                            .set_loadout(
                                Loadout {
                                    held,
                                    ..Default::default()
                                },
                                frame,
                                false
                            )
                            .unwrap()
                    );
                }
                let yaw = (frame % 360) as f32 * 0.002;
                preview
                    .update_camera(
                        Frame {
                            feet: Vec3::ZERO,
                            eye: Vec3::Y * 1.65,
                            yaw,
                            pitch: -0.08,
                            stance: native_engine::stance::PlayerStance::Stand,
                            dt: 1. / 60.,
                            obstacles: &obstacles,
                            triangles: None,
                            terrain: None,
                        },
                        None,
                        None,
                    )
                    .unwrap();
                assert_eq!(preview.current_view().unwrap().show_body, view == 0);
                preview.sample_pose(frame, 1.).unwrap();
                let ready = preview.check_held_frame(held);
                longest_sample = longest_sample.max(before.elapsed());
                let result = preview
                    .draw(&mut renderer, &geometry, Vec3::ZERO, yaw, frame)
                    .unwrap();
                assert!(result.presented && !result.needs_recreate);
                longest = longest.max(before.elapsed());
                if ready {
                    first.get_or_insert((sub, start.elapsed().as_micros()));
                }
                frame += 1;
            }
            let (pending, latency) = first.expect("model never became ready");
            samples.push([
                view as u128,
                i as u128,
                u128::from(id),
                pending,
                latency,
                longest_sample.as_micros(),
                longest.as_micros(),
            ]);
        }
    }
    renderer.finish_character().unwrap();
    assert_eq!(renderer.character_installations(), 1);
    drop(preview);
    renderer.remove_character().unwrap();
    drop(renderer);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
    fs::write(
        dir.join("switches.json"),
        serde_json::to_vec(&samples).unwrap(),
    )
    .unwrap();
}

fn verify(dir: &Path, _: &str) {
    let rows: Vec<[u64; 7]> =
        serde_json::from_slice(&fs::read(dir.join("switches.json")).unwrap()).unwrap();
    assert_eq!(rows.len(), 28);
    println!(
        "view (0 third, 1 first), switch, ID, pending frames, first ready present us, max selection + pose us, max through present us"
    );
    for row in rows {
        println!("{row:?}");
    }
}
#[test]
#[ignore = "local launch kit, SWITCH_BACKEND, Vulkan synchronization validation"]
fn selects_while_presenting_both_views() {
    let test = format!(
        "{}::selects_while_presenting_both_views",
        module_path!().split_once("::").unwrap().1
    );
    supervise("SWITCH", &test, exercise, verify);
}
