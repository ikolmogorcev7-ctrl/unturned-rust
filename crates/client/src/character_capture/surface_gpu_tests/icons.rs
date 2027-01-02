//! Compare the actual overlay with the input PNGs and uncompressed grid pages.
//! The fixed-size test surface covers large cards in several unscaled draws.
use super::*;
use crate::{dashboard::icon_probe, gesture_menu::paint::packet};

fn exercise(dir: &Path, backend: &str) {
    let (image, frames) = icon_probe::frames(EXTENT);
    draw_frames(
        dir,
        backend,
        image,
        frames.into_iter().map(|p| vec![p]).collect(),
    );
}

fn draw_frames(dir: &Path, backend: &str, image: Vec<u8>, frames: Vec<Vec<[u32; 32]>>) {
    let (mut events, mut window, mut renderer) = validated_renderer(backend);
    renderer
        .prepare_overlay(
            1 + frames.iter().map(Vec::len).max().unwrap(),
            1024,
            (image.len() / 4096) as u32,
            &image,
            false,
        )
        .unwrap();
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
    let size = EXTENT.map(|v| v as f32);
    let bg = packet(size, [0., 0., size[0], size[1]], [0., 0., 0., 1.], 0., 0.);
    for (i, item) in frames.iter().enumerate() {
        events.pump_app_events(Some(Duration::ZERO), &mut window);
        let list = renderer.overlay_items(false);
        list.clear();
        list.push(bg);
        list.extend_from_slice(item);
        let frame = handle
            .frame(1 + i as u64, &[&QUAD], &[Affine::IDENTITY])
            .unwrap();
        let path = dir.join(format!("overlay-{i}.png"));
        let outcome = renderer
            .draw_with_character(None, EYE, Vec3::ZERO, Some(&path), &frame)
            .unwrap();
        assert!(outcome.presented && !outcome.needs_recreate);
        renderer.finish_character().unwrap();
    }
    renderer.remove_character().unwrap();
    drop(renderer);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
}

fn verify(dir: &Path, _: &str) {
    let source = std::path::PathBuf::from(std::env::var_os("NATIVE_ICON_SOURCE").unwrap());
    let info: Value = serde_json::from_slice(&read_bounded(&source.join("index.json"))).unwrap();
    let mut i = 0;
    let mut compared = 0;
    let mut worst = 0;
    for (id, shape) in icon_probe::SAMPLES {
        for role in ["preview", "item", "hud"] {
            let spec = &info["regions"][format!("{role}_{id}")];
            let [w, h]: [u32; 2] = serde_json::from_value(spec["wh"].clone()).unwrap();
            let raw = if role == "preview" {
                assert_eq!([w, h], shape);
                let png = read_bounded(&source.join(format!("cards/preview_{id}.png")));
                let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
                assert_eq!([reader.info().width, reader.info().height], shape);
                let mut data = vec![0; (w * h * 4) as usize];
                assert_eq!(
                    reader.next_frame(&mut data).unwrap().buffer_size(),
                    data.len()
                );
                data
            } else {
                let [x, y, sw, sh]: [usize; 4] =
                    serde_json::from_value(spec["xywh"].clone()).unwrap();
                let page = spec["page"].as_u64().unwrap();
                assert!(page < 5 && sw == w as usize && sh == h as usize);
                let data = fs::read(source.join(format!("page_{page}.rgba"))).unwrap();
                assert_eq!(data.len(), 512 * 512 * 4);
                (y..y + sh)
                    .flat_map(|j| {
                        data[4 * (j * 512 + x)..4 * (j * 512 + x + sw)]
                            .iter()
                            .copied()
                    })
                    .collect()
            };
            assert_eq!(sha256(&raw), spec["rgba_sha256"].as_str().unwrap());
            for top in (0..h).step_by(EXTENT[1] as usize) {
                for left in (0..w).step_by(EXTENT[0] as usize) {
                    let (_, pixels) = read_capture(&dir.join(format!("overlay-{i}.png")));
                    i += 1;
                    for y in 0..(h - top).min(EXTENT[1]) {
                        for x in 0..(w - left).min(EXTENT[0]) {
                            let src = 4 * ((top + y) * w + left + x) as usize;
                            let dst = 4 * (y * EXTENT[0] + x) as usize;
                            assert!(matches!(raw[src + 3], 0 | 255));
                            for c in 0..3 {
                                let expect = if raw[src + 3] == 0 { 0 } else { raw[src + c] };
                                let diff = pixels[dst + c].abs_diff(expect);
                                assert!(diff <= 1, "{role} {id} at {left}+{x},{top}+{y}: {diff}");
                                worst = worst.max(diff);
                            }
                            compared += 1;
                        }
                    }
                }
            }
        }
    }
    println!("{i} frames, {compared} pixels, max RGB error {worst}");
}

#[test]
#[ignore = "local NATIVE_ICON_PACK, NATIVE_ICON_SOURCE, NATIVE_INTERACTION_PROFILE, ICONS_BACKEND and tools/dev.ps1 -Gpu"]
fn lossless_overlay_cards() {
    let test = format!(
        "{}::lossless_overlay_cards",
        module_path!().split_once("::").unwrap().1
    );
    supervise("ICONS", &test, exercise, verify);
}

#[test]
#[ignore = "local schema 4 NATIVE_INTERACTION_PROFILE and INSPECT_BACKEND, tools/dev.ps1 -Gpu"]
fn selects_inventory_surfaces() {
    let test = format!(
        "{}::selects_inventory_surfaces",
        module_path!().split_once("::").unwrap().1
    );
    supervise(
        "INSPECT",
        &test,
        |dir, backend| {
            let (image, mut frames) = icon_probe::held_frames(EXTENT);
            assert_eq!(frames.len(), 10);
            frames.extend(clip_frames());
            for (i, frame) in frames.iter().enumerate() {
                let bytes: Vec<_> = frame
                    .iter()
                    .flatten()
                    .flat_map(|x| x.to_le_bytes())
                    .collect();
                fs::write(dir.join(format!("packets-{i}.bin")), bytes).unwrap();
            }
            draw_frames(dir, backend, image, frames);
        },
        |dir, _| {
            let mut hashes = Vec::new();
            for i in 0..10 {
                let (_, rgba) = read_capture(&dir.join(format!("overlay-{i}.png")));
                let count = rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|v| v[..3] != [0; 3])
                    .count();
                if i == 0 || i == 6 {
                    assert_eq!(count, 0)
                } else {
                    assert!(count > 32, "frame {i} only {count} pixels")
                }
                println!("portrait {i} {count} pixels");
                hashes.push(sha256(&rgba));
            }
            assert_eq!(hashes[0], hashes[6]);
            assert_eq!(hashes[1], hashes[7]);
            check_clipping(dir);
            assert_ne!(hashes[2], hashes[3]);
            println!("captures {}", dir.display());
        },
    );
}

// A shifted square with its left edge outside the window. Oversized
// triangles would bleed onto other controls if projected in the full viewport.
fn clip_frames() -> Vec<Vec<[u32; 32]>> {
    let size = EXTENT.map(|v| v as f32);
    let after = packet(size, [210., 2., 16., 16.], [0., 1., 0., 1.], 0., 0.);
    let flat = |w: f32| [[-w, -w, w], [3. * w, -w, w], [-w, 3. * w, w]];
    [
        flat(1.),
        flat(0.009),
        flat(16.1),
        [
            [-0.005, -0.005, 0.005],
            [0.12, -0.04, 0.04],
            [-0.04, 0.12, 0.04],
        ],
        [[-1., -1., 1.], [1., -1., 1.], [0., 2., -1.]],
    ]
    .map(|tri| {
        let mut mesh = packet([120.; 2], [-20., 20., 0., 0.], [1., 0., 0., 1.], -1., -3.);
        for (i, p) in tri.into_iter().enumerate() {
            mesh[12 + 4 * i..15 + 4 * i].copy_from_slice(&p.map(f32::to_bits));
        }
        vec![mesh, after]
    })
    .into()
}

fn check_clipping(dir: &Path) {
    for frame in 10..15 {
        let (_, rgba) = read_capture(&dir.join(format!("overlay-{frame}.png")));
        let mut red = 0;
        for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let x = i % EXTENT[0] as usize;
            let y = i / EXTENT[0] as usize;
            let inside = x < 100 && (20..140).contains(&y);
            let restored = (210..226).contains(&x) && (2..18).contains(&y);
            let rgb = if restored {
                [0, 255, 0]
            } else if inside
                && match frame {
                    10 | 14 => true,
                    // 1/W = 200*a + 25*(1-a), a = 1-(x+20.5+139.5-y)/240.
                    // W >= 0.01 iff x-y >= -22.857 (integer centres).
                    13 => x as isize - y as isize >= -22,
                    _ => false,
                }
            {
                red += 1;
                [255, 0, 0]
            } else {
                [0; 3]
            };
            assert_eq!(p[..3], rgb, "frame {frame}, ({x},{y})");
        }
        println!("clip {frame} pixels {red}");
    }
}
