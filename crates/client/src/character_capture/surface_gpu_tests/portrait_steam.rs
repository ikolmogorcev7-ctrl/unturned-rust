//! One model clock, separate portrait projection. Compare an expired
//! attachment key against the live one without touching the model or atlas.
use super::*;

const SIZE: [u32; 2] = [1440, 810];

fn exercise(dir: &Path, backend: &str) {
    let path = std::path::PathBuf::from(std::env::var_os("NATIVE_GROUND_PROFILE").unwrap());
    let (mut ui, mut preview, mut menu) = crate::dashboard::load_with_menu(
        path.join("inventory/inventory.json").to_str().unwrap(),
        42,
    );
    let (mut events, mut window, mut r) = renderer_at(backend, SIZE);
    assert_eq!(r.dimensions(), SIZE);
    preview.install(&mut r).unwrap();
    preview.select_stew_for_probe();
    for epoch in 0..2 {
        if epoch == 1 {
            r.recreate(window.0.as_ref().unwrap()).unwrap();
            assert!(r.portrait_camera().is_none());
        }
        menu.prepare(&mut r, preview.gesture_ids(), true).unwrap();
        ui.resize(SIZE, 1.);
        for scene in [0, 1, 2, 3, 4, 7, 6, 5] {
            for active in [false, true] {
                events.pump_app_events(Some(Duration::ZERO), &mut window);
                crate::dashboard::icon_probe::stew_frame(
                    &mut ui, &mut r, &mut menu, &preview, scene, active,
                );
                let path = dir.join(format!("{epoch}-{scene}-{active}.png"));
                let first = matches!(scene, 2 | 4 | 7);
                // Include a portrait-only submit, plus hands and body submits.
                let on = matches!(scene, 2..=4 | 7);
                let count = preview.draw_steam_probe(&mut r, None, first, on, &path);
                assert_eq!(count > 0, on);
                preview.check_steam_pose(180, true);
            }
        }
    }
    let report = serde_json::to_value(r.particle_submissions().unwrap()).unwrap();
    println!("{report}");
    assert_eq!(report["portrait"]["draws"], 12);
    assert_eq!(report["first_person"]["draws"], 12);
    assert_eq!(report["third_person"]["draws"], 4);
    drop(preview);
    r.remove_character().unwrap();
    drop(r);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
}

fn pixels(file: &Path) -> Vec<u8> {
    let bytes = fs::read(file).unwrap();
    assert!(bytes.len() < 8 * 1024 * 1024);
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    assert_eq!([reader.info().width, reader.info().height], SIZE);
    let mut pixels = vec![0; SIZE[0] as usize * SIZE[1] as usize * 4];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(frame.buffer_size(), pixels.len());
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    reader.finish().unwrap();
    pixels
}

fn verify(dir: &Path, _: &str) {
    let path = |epoch, scene, active| dir.join(format!("{epoch}-{scene}-{active}.png"));
    let mut baseline = Vec::new();
    let mut unobscured = 0u64;
    for scene in 0..=7 {
        let [before, after] = [false, true].map(|active| {
            let frame = pixels(&path(0, scene, active));
            assert_eq!(sha256(&frame), sha256(&pixels(&path(1, scene, active))));
            if scene == 7 {
                let top = pixels(&path(0, 4, active));
                let (mut text, mut thumb, mut bottom) = (0, 0, 0);
                for (i, (a, b)) in frame
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(top.as_chunks::<4>().0)
                    .enumerate()
                {
                    if a == b {
                        continue;
                    }
                    let (x, y) = (i % 1440, i / 1440);
                    assert!(
                        (33..183).contains(&y),
                        "scroll escaped vertically at {x},{y}"
                    );
                    match x {
                        475..695 => {
                            text += 1;
                            if y >= 176 {
                                bottom += 1;
                            }
                        }
                        705..725 => thumb += 1,
                        _ => panic!("scroll escaped horizontally at {x},{y}"),
                    }
                }
                println!("Scrolled text {text}, bottom {bottom}, thumb {thumb}");
                assert!(text > 500 && bottom > 10 && thumb > 10);
            }
            if scene == 6 {
                assert_eq!(sha256(&frame), sha256(&pixels(&path(0, 0, active))));
            }
            if scene == 5 {
                assert_eq!(sha256(&frame), sha256(&pixels(&path(0, 1, active))));
            }
            frame
        });
        let delta: Vec<_> = before
            .as_chunks::<4>()
            .0
            .iter()
            .zip(after.as_chunks::<4>().0)
            .enumerate()
            .filter_map(|(i, (a, b))| (a[..3] != b[..3]).then_some((i % 1440, i / 1440)))
            .collect();
        let dy = if scene == 2 { 162 } else { 0 };
        println!(
            "scene {scene} visible changes {}, first {:?}, last {:?}",
            delta.len(),
            delta.first(),
            delta.last()
        );
        assert!(
            delta
                .iter()
                .all(|&(x, y)| x < 450 && (140 + dy..590 + dy).contains(&y))
        );
        let contrast: u64 = delta
            .iter()
            .map(|&(x, y)| {
                let at = (x + y * 1440) * 4;
                (at..at + 3)
                    .map(|i| u64::from(before[i].abs_diff(after[i])))
                    .sum::<u64>()
            })
            .sum();
        if scene == 1 {
            unobscured = contrast;
            baseline.clone_from(&delta);
        }
        if scene == 2 {
            // Different blurred backgrounds affect quantization. Compare
            // the moved coverage rather than demanding equal RGB values.
            let common = delta
                .iter()
                .filter(|&&(x, y)| baseline.contains(&(x, y - dy)))
                .count();
            assert!(common * 100 > baseline.len() * 95);
        }
        if scene == 3 {
            assert_ne!(delta, baseline);
        }
        if scene == 4 {
            // The dark backdrop covers the entire scene, including steam.
            assert!(contrast < unobscured);
        }
        assert_eq!(delta.is_empty(), matches!(scene, 0 | 6));
    }
    println!("portrait readback {}", dir.display());
}

#[test]
#[ignore = "local NATIVE_GROUND_PROFILE, NATIVE_INTERACTION_PROFILE, PORTRAIT_STEAM_BACKEND and Vulkan sync validation"]
fn portrait_steam_across_recreation() {
    let name = format!(
        "{}::portrait_steam_across_recreation",
        module_path!().split_once("::").unwrap().1
    );
    supervise("PORTRAIT_STEAM", &name, exercise, verify);
}
