//! Imported inventory pixels, including the portrait, the scroll boundary,
//! a floating item preview and a real swap with a partially visible item.
use super::*;

const SIZE: [u32; 2] = [1024, 576];

fn capture(dir: &Path, backend: &str) {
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
    // Move the scene quad out of view. These translucent controls need
    // the same clear colour behind the full rectangle and its visible rows.
    let offscreen = QUAD.map(|[x, y, z]| [x - 6., y, z]);
    let positions = [offscreen.as_slice()];
    let mut n = 0;
    crate::dashboard::icon_probe::viewport::sweep(&mut renderer, |r, tag| {
        events.pump_app_events(Some(Duration::ZERO), &mut window);
        n += 1;
        let frame = handle.frame(n, &positions, &[Affine::IDENTITY]).unwrap();
        let path = dir.join(format!("{tag}.png"));
        let outcome = r
            .draw_with_character(None, EYE, Vec3::ZERO, Some(&path), &frame)
            .unwrap();
        assert!(outcome.presented && !outcome.needs_recreate);
        r.finish_character().unwrap();
    });
    assert_eq!(n, 29);
    renderer.remove_character().unwrap();
    drop(renderer);
    drop(window);
    drop(events);
    assert_eq!(validation(), [0; 3]);
}

fn read_pixels(dir: &Path, tag: &str) -> Vec<u8> {
    let file = File::open(dir.join(format!("{tag}.png"))).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; SIZE[0] as usize * SIZE[1] as usize * 4];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!([frame.width, frame.height], SIZE);
    assert_eq!(frame.buffer_size(), pixels.len());
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    reader.finish().unwrap();
    pixels
}

fn changed(a: &[u8], b: &[u8], x: usize, y: usize, w: usize, h: usize) -> usize {
    let mut n = 0;
    for row in y..y + h {
        let at = (row * SIZE[0] as usize + x) * 4;
        for (c, d) in a[at..at + w * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b[at..at + w * 4].as_chunks::<4>().0)
        {
            if c[..3].iter().zip(d).any(|(i, j)| i.abs_diff(*j) > 3) {
                n += 1;
            }
        }
    }
    n
}

// A scissor trims a rectangle without changing UVs or label positions.
// Compare the visible rows with the same rows at a fully visible offset.
// Use the empty cells at each offset to account for the background.
fn compare_visible(
    dir: &Path,
    short: [&str; 2],
    full: [&str; 2],
    x: usize,
    y: usize,
    reference_y: usize,
    h: usize,
) -> (usize, usize, u16) {
    let [a, b] = short.map(|tag| read_pixels(dir, tag));
    let [c, d] = full.map(|tag| read_pixels(dir, tag));
    let mut changed = 0;
    let mut mismatch = 0;
    let mut worst = 0;
    for row in y..y + h {
        for col in x..x + 100 {
            let i = (row * SIZE[0] as usize + col) * 4;
            let j = ((reference_y + row - y) * SIZE[0] as usize + col) * 4;
            assert_eq!(
                &b[i..i + 3],
                &d[j..j + 3],
                "background {short:?} {col} {row}"
            );
            let mut peak = 0;
            let mut weight = 0;
            for k in 0..3 {
                let got = i16::from(a[i + k]) - i16::from(b[i + k]);
                let reference = i16::from(c[j + k]) - i16::from(d[j + k]);
                peak = peak.max(got.abs_diff(reference));
                weight = weight.max(reference.unsigned_abs());
            }
            if weight > 3 {
                changed += 1;
            }
            if peak > 3 {
                mismatch += 1;
            }
            worst = worst.max(peak);
        }
    }
    println!(
        "crop {short:?} matches {full:?}: nonempty={changed} mismatched={mismatch} worst={worst}"
    );
    (changed, mismatch, worst)
}

// Count bright lettering that stays at the same screen coordinates
// while the list behind the two card views moves down by 15 pixels.
fn fixed_ink(a: &[u8], b: &[u8], x: usize, y: usize, w: usize, h: usize) -> (usize, usize) {
    let mut ink = 0;
    let mut same = 0;
    for row in y..y + h {
        for col in x..x + w {
            let at = (row * SIZE[0] as usize + col) * 4;
            if a[at..at + 3].iter().all(|&channel| channel >= 170) {
                ink += 1;
                if a[at..at + 3]
                    .iter()
                    .zip(&b[at..at + 3])
                    .all(|(m, n)| m.abs_diff(*n) <= 5)
                {
                    same += 1;
                }
            }
        }
    }
    (ink, same)
}

// The two gun slots use the same inset button as the scrollable grid.
// Text and condition marks stay relative to the full, centred footprint.
fn fixed_slots(dir: &Path) {
    let base = read_pixels(dir, "loaded-40");
    for tag in ["loaded-0", "loaded-80", "loaded-100"] {
        let other = read_pixels(dir, tag);
        assert_eq!(changed(&base, &other, 0, 405, 440, 151), 0, "{tag}");
    }
    for (left, right) in [(45, 245), (305, 405)] {
        let mut counts = [0; 3];
        for y in 430..535 {
            for x in left..=right {
                let i = (y * SIZE[0] as usize + x) * 4;
                let [r, g, b] = [base[i], base[i + 1], base[i + 2]].map(u16::from);
                if x >= right - 30 && y < 460 && r > 160 && r > b + 90 && g > b + 55 {
                    counts[0] += 1;
                    assert!(
                        (right - 20..right - 5).contains(&x) && (438..450).contains(&y),
                        "key {x} {y}"
                    );
                }
                if g > r + 55 && g > b + 55 {
                    if x < left + 46 && y >= 500 {
                        counts[1] += 1;
                        assert!(
                            (left + 5..left + 46).contains(&x) && (510..524).contains(&y),
                            "percent {x} {y}"
                        );
                    } else if x >= right - 36 && y >= 493 {
                        counts[2] += 1;
                        assert!(
                            (right - 30..right - 10).contains(&x) && (501..521).contains(&y),
                            "quality mark {x} {y}"
                        );
                    }
                }
            }
        }
        println!("weapon x={left} coloured pixels {counts:?}");
        assert!(counts[0] >= 8 && counts[1] >= 45 && counts[2] >= 120);
    }
}

fn verify(dir: &Path, _: &str) {
    fixed_slots(dir);
    println!("inventory boundaries {}", dir.display());
    let load = |s: &str| read_pixels(dir, s);
    let mut counts = Vec::new();
    for offset in [0, 40, 80, 100] {
        let a = load(&format!("loaded-{offset}"));
        let b = load(&format!("empty-{offset}"));
        let (y, w, h) = if offset == 100 {
            (80, 100, 20)
        } else {
            (510 - offset, 100, (46 + offset).min(100))
        };
        let shown = changed(&a, &b, 440, y, w, h);
        let above = changed(&a, &b, 440, 0, 100, 80);
        let below = changed(&a, &b, 440, 556, 100, 20);
        println!("scroll={offset}, visible={shown}, above={above}, below={below}");
        counts.push((shown, above, below));
    }
    let before = load("loaded-40");
    let swapped = load("swapped");
    let cursor = load("cursor");
    let card = load("details");
    let modal_slide = load("details-slide");
    let ink = [
        fixed_ink(&card, &modal_slide, 700, 256, 250, 150),
        fixed_ink(&card, &modal_slide, 700, 416, 210, 150),
    ];
    let slide = load("loaded-slide");
    let empty_slide = load("empty-slide");
    let moving = [
        changed(&slide, &empty_slide, 440, 556, 100, 15),
        changed(&slide, &empty_slide, 440, 571, 100, 5),
    ];
    println!("fixed card lettering {ink:?}, moving list {moving:?}");
    let swap = [
        changed(&before, &swapped, 440, 470, 100, 86),
        changed(&before, &swapped, 690, 420, 100, 100),
    ];
    let outside = changed(&before, &cursor, 855, 556, 50, 20);
    let modal = changed(&before, &card, 0, 0, 1024, 576);
    println!("both items {swap:?}, floating={outside}, modal={modal}");
    let mut rotations = Vec::new();
    for turn in [1, 3] {
        for offset in [4, 5, 6, 14, 54] {
            let a = load(&format!("milk-0-{offset}"));
            let b = load(&format!("milk-{turn}-{offset}"));
            let inside = changed(&a, &b, 690, 560 - offset, 100, offset - 4);
            let leaked = changed(&a, &b, 690, 556, 100, 20);
            println!("turn={turn}, scroll={offset}, visible={inside}, leaked={leaked}");
            rotations.push((offset, inside, leaked));
        }
    }
    let crops = [
        compare_visible(
            dir,
            ["loaded-slide", "empty-slide"],
            ["loaded-80", "empty-80"],
            440,
            485,
            430,
            86,
        ),
        compare_visible(
            dir,
            ["loaded-100", "empty-100"],
            ["loaded-0", "empty-0"],
            440,
            80,
            180,
            20,
        ),
        compare_visible(
            dir,
            ["loaded-0", "empty-0"],
            ["loaded-80", "empty-80"],
            440,
            510,
            430,
            46,
        ),
        compare_visible(
            dir,
            ["loaded-40", "empty-40"],
            ["loaded-80", "empty-80"],
            440,
            470,
            430,
            86,
        ),
        compare_visible(
            dir,
            ["milk-1-14", "milk-0-14"],
            ["milk-1-54", "milk-0-54"],
            690,
            546,
            506,
            10,
        ),
        compare_visible(
            dir,
            ["milk-3-14", "milk-0-14"],
            ["milk-3-54", "milk-0-54"],
            690,
            546,
            506,
            10,
        ),
    ];
    assert!(
        crops
            .iter()
            .all(|&(signal, mismatch, _)| signal > 20 && mismatch == 0),
        "{crops:?}"
    );
    assert!(
        counts
            .iter()
            .all(|&(visible, above, below)| visible > 100 && above == 0 && below == 0)
    );
    assert!(counts[0].0 < counts[1].0 && counts[1].0 < counts[2].0);
    assert!(moving[0] > 100 && moving[1] == 0);
    assert!(
        ink.into_iter()
            .all(|(n, fixed)| n > 20 && fixed * 100 >= 90 * n)
    );
    assert!(swap.into_iter().all(|n| n > 100));
    assert!(outside > 10 && modal > 10000);
    // The alpha of the outermost source row may be zero on a valid icon.
    assert!(
        rotations
            .into_iter()
            .all(|(offset, n, leaked)| leaked == 0 && (offset < 14 || n > 20))
    );
}

#[test]
#[ignore = "local profile, VIEWPORT_BACKEND and tools/dev.ps1 -Gpu"]
fn inventory_edges_and_an_unclipped_cursor() {
    let name = format!(
        "{}::inventory_edges_and_an_unclipped_cursor",
        module_path!().split_once("::").unwrap().1
    );
    supervise("VIEWPORT", &name, capture, verify);
}
