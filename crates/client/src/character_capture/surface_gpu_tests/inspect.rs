//! Opt-in full inventory readback. The pose, panels, icons, blur and depth
//! share one device and one character installation for the entire sweep.
use super::*;

const SIZE: [u32; 2] = [1440, 810];

fn exercise(dir: &Path, backend: &str) {
    sweep(dir, backend, false);
}
fn sweep(dir: &Path, backend: &str, recipes: bool) {
    let (mut events, mut window, mut renderer) = renderer_at(backend, SIZE);
    assert_eq!(renderer.dimensions(), SIZE);
    let plan = CharacterPlan::new(
        GENERATION,
        &[CharacterMeshInput {
            vertex_count: QUAD.len(),
            indices: &INDICES,
            tint: TINT,
        }],
    )
    .unwrap();
    let handle = renderer.install_character(Arc::new(plan)).unwrap();
    let mut n = 0;
    let mut capture = |r: &mut Renderer| {
        events.pump_app_events(Some(Duration::ZERO), &mut window);
        let frame = handle.frame(n + 1, &[&QUAD], &[Affine::IDENTITY]).unwrap();
        let path = dir.join(format!("inspect-{n}.png"));
        let outcome = r
            .draw_with_character(None, EYE, Vec3::ZERO, Some(&path), &frame)
            .unwrap();
        assert!(outcome.presented && !outcome.needs_recreate);
        r.finish_character().unwrap();
        n += 1;
    };
    if recipes {
        crate::dashboard::icon_probe::inspect_recipes(&mut renderer, &mut capture);
        assert_eq!(n, 9);
    } else {
        crate::dashboard::icon_probe::inspect_can(&mut renderer, &mut capture);
        assert_eq!(n, 11);
    }
    renderer.remove_character().unwrap();
    drop(renderer);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
}

fn verify(dir: &Path, _: &str) {
    let mut portraits = Vec::new();
    let mut controls = Vec::new();
    let mut sliders = Vec::new();
    let mut last_pose = Vec::new();
    for i in 0..11 {
        let file = File::open(dir.join(format!("inspect-{i}.png"))).unwrap();
        assert!(file.metadata().unwrap().len() < 8 * 1024 * 1024);
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        assert_eq!([reader.info().width, reader.info().height], SIZE);
        assert!(reader.info().animation_control.is_none());
        let mut pixels = vec![0; SIZE[0] as usize * SIZE[1] as usize * 4];
        let frame = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(frame.buffer_size(), pixels.len());
        assert_eq!(frame.color_type, png::ColorType::Rgba);
        reader.finish().unwrap();
        if i == 8 {
            last_pose = pixels.clone();
        } else if i == 9 {
            // Pixels far from the card on the tab bar and character both
            // dim, and the card adds visible pixels in the right column.
            let mut darker = [0; 2];
            let mut lighter = 0;
            for (index, (pixel, before)) in pixels
                .as_chunks::<4>()
                .0
                .iter()
                .zip(last_pose.as_chunks::<4>().0)
                .enumerate()
            {
                let x = index % SIZE[0] as usize;
                let y = index / SIZE[0] as usize;
                if x < 220 && before[2].saturating_sub(pixel[2]) > 8 {
                    if (10..60).contains(&y) {
                        darker[0] += 1;
                    }
                    if (140..590).contains(&y) {
                        darker[1] += 1;
                    }
                }
                if x > 440 && pixel[1].saturating_sub(before[1]) > 25 {
                    lighter += 1;
                }
            }
            assert!(
                darker[0] > 100 && darker[1] > 1000 && lighter > 100,
                "card backdrop {darker:?} highlights {lighter}"
            );
            continue;
        } else if i == 10 {
            assert!(
                pixels == last_pose,
                "dismissal must restore the exact previous frame"
            );
            continue;
        }
        let crop = |x: usize, y: usize, w: usize, h: usize| {
            let stride = SIZE[0] as usize * 4;
            let data: Vec<_> = pixels
                .chunks_exact(stride)
                .skip(y)
                .take(h)
                .flat_map(|row| row[4 * x..4 * (x + w)].iter().copied())
                .collect();
            sha256(&data)
        };
        portraits.push(crop(20, 140, 410, 450));
        controls.push(crop(10, 10, 1420, 50));
        // With scene blur, the background extent is smaller than the final
        // pass. Verify draws *after* the mesh restore the full viewport.
        let blue = |x: usize, y: usize| pixels[(y * SIZE[0] as usize + x) * 4 + 2];
        for x in [460, 955] {
            assert!(
                blue(x, 75).saturating_sub(blue(x, 105)) > 32,
                "missing header {x}"
            );
        }
        sliders.push(crop(140, 605, 290, 20));
    }
    assert!(controls.iter().all(|c| c == &controls[0]));
    for i in 1..=4 {
        assert!(!sliders[..i].contains(&sliders[i]), "missing slider {i}");
    }
    assert!(sliders[5..].iter().all(|s| s == &sliders[0]));
    assert_eq!(portraits[0], portraits[4]);
    assert_eq!(portraits[0], portraits[5]);
    for i in [1, 2, 3, 6, 7, 8] {
        assert!(!portraits[..i].contains(&portraits[i]), "stale frame {i}");
    }
    println!("full inventory captures {}", dir.display());
}

#[test]
#[ignore = "local NATIVE_INTERACTION_PROFILE and INSPECT_BACKEND, tools/dev.ps1 -Gpu"]
fn can_in_full_inventory() {
    let name = format!(
        "{}::can_in_full_inventory",
        module_path!().split_once("::").unwrap().1
    );
    supervise("INSPECT", &name, exercise, verify);
}

#[test]
#[ignore = "local recipe overlay, NATIVE_INTERACTION_PROFILE and CRAFT_BACKEND, tools/dev.ps1 -Gpu"]
fn crafting_with_inventory() {
    let name = format!(
        "{}::crafting_with_inventory",
        module_path!().split_once("::").unwrap().1
    );
    supervise(
        "CRAFT",
        &name,
        |d, b| sweep(d, b, true),
        |dir, _| {
            let mut shots = std::collections::BTreeSet::new();
            for n in 0..9 {
                let data = std::fs::read(dir.join(format!("inspect-{n}.png"))).unwrap();
                assert!(
                    data.starts_with(b"\x89PNG")
                        && shots.insert(native_assets::source::sha256(&data))
                );
            }
            println!("crafting captures {}", dir.display());
        },
    );
}

#[test]
#[ignore = "local Tutorial scene, recipe profile and 3440x1440 Vulkan surface"]
fn crafting_wide_reference() {
    let name = format!(
        "{}::crafting_wide_reference",
        module_path!().split_once("::").unwrap().1
    );
    supervise(
        "CRAFT",
        &name,
        |dir, backend| {
            let path = std::env::var_os("NATIVE_INTERACTION_SCENE").unwrap();
            let scene =
                native_assets::cache::SceneCache::load(&std::path::PathBuf::from(path)).unwrap();
            let geometry = crate::scene::SceneGeometry::from_cache(&scene).unwrap();
            let (mut events, mut window, mut renderer) =
                renderer_with_scene(backend, [3440, 1440], Some(&scene));
            assert_eq!(renderer.dimensions(), [3440, 1440]);
            let mut n = 0;
            crate::dashboard::icon_probe::inspect_wide_recipes(&mut renderer, |r, preview| {
                events.pump_app_events(Some(Duration::ZERO), &mut window);
                preview.draw_craft_probe(
                    r,
                    &geometry,
                    &scene,
                    &dir.join(format!("inspect-{n}.png")),
                );
                n += 1;
            });
            assert_eq!(n, 6);
            renderer.remove_character().unwrap();
            drop(renderer);
            drop(window);
            drop(events);
            assert_eq!(validation(), [0; 3]);
        },
        |dir, _| {
            let mut shots = std::collections::BTreeSet::new();
            for n in 0..6 {
                let data = std::fs::read(dir.join(format!("inspect-{n}.png"))).unwrap();
                assert!(
                    data.starts_with(b"\x89PNG")
                        && shots.insert(native_assets::source::sha256(&data))
                );
            }
            println!("wide crafting captures {}", dir.display());
        },
    );
}
