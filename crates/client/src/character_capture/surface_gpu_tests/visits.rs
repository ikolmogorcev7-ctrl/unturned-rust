//! A continued view, a new visit and a recreated surface on one device.
use super::*;

const SIZE: [u32; 2] = [1440, 810];

fn capture(dir: &Path, backend: &str) {
    dashboard_frames::capture(dir, backend, SIZE, 9, |r, frame| {
        crate::dashboard::icon_probe::visits::sweep(r, frame);
    });
}

fn crop(rgba: &[u8], x: usize, y: usize, w: usize, h: usize) -> Vec<[u8; 4]> {
    rgba.as_chunks::<4>()
        .0
        .as_chunks::<{ SIZE[0] as usize }>()
        .0
        .iter()
        .skip(y)
        .take(h)
        .flat_map(|row| row[x..x + w].iter().copied())
        .collect()
}

fn verify(dir: &Path, backend: &str) {
    let image = |tag| dashboard_frames::pixels(dir, tag, SIZE);
    let [both, stayed, waiting, fresh] = ["both", "stayed", "waiting", "fresh"].map(|tag| {
        let pixels = image(tag);
        [935, 985].map(|x| crop(&pixels, x, 150, 50, 50))
    });
    let changes = |pixels: &[[u8; 4]], blank: &[[u8; 4]]| {
        pixels
            .iter()
            .zip(blank)
            .filter(|(p, b)| p[..3].iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 3))
            .count()
    };
    let counts =
        [&both, &stayed, &fresh].map(|pair| [0, 1].map(|i| changes(&pair[i], &waiting[i])));
    eprintln!("visits {} {backend} changed {counts:?}", dir.display());
    assert!(counts[0].iter().all(|n| *n > 100));
    assert_eq!(counts[1], [0, counts[0][1]]);
    assert_eq!(counts[2], [counts[0][1], 0]);
    assert!(both[1] == stayed[1] && stayed[1] == fresh[0]);
    assert!(stayed[0] == waiting[0] && fresh[1] == waiting[1]);
    let craft = image("craft");
    let drag = image("drag");
    for (reference, tag) in [
        (&craft, "recreated-craft"),
        (&craft, "after-chat"),
        (&drag, "recreated-drag"),
    ] {
        let next = image(tag);
        let diff = reference
            .as_chunks::<4>()
            .0
            .iter()
            .zip(next.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count();
        eprintln!("{tag} changed {diff}");
        assert_eq!(diff, 0, "{tag}");
    }
    assert!(changes(craft.as_chunks::<4>().0, drag.as_chunks::<4>().0) > 10000);
    let pointer = |rgba: &[u8]| crop(rgba, 1125, 295, 50, 50);
    assert!(changes(&pointer(&drag), &pointer(&image("fresh"))) > 100);
}

#[test]
#[ignore = "local profile, VISITS_BACKEND and tools/dev.ps1 -Gpu"]
fn the_inventory_and_crafting_tab_survive_surface_recreation() {
    let name = format!(
        "{}::the_inventory_and_crafting_tab_survive_surface_recreation",
        module_path!().split_once("::").unwrap().1
    );
    supervise("VISITS", &name, capture, verify);
}

#[test]
#[ignore = "local profile, SEAMS_BACKEND and tools/dev.ps1 -Gpu"]
fn the_same_cursor_at_fractional_scale_restores_the_original_frame() {
    const FULL: [u32; 2] = [1920, 1080];
    let name = format!(
        "{}::the_same_cursor_at_fractional_scale_restores_the_original_frame",
        module_path!().split_once("::").unwrap().1
    );
    supervise(
        "SEAMS",
        &name,
        |dir, backend| {
            dashboard_frames::capture(dir, backend, FULL, 6, |r, frame| {
                crate::dashboard::icon_probe::visits::stationary(r, frame);
            });
        },
        |dir, backend| {
            let mut totals = Vec::new();
            for (item, x, y, w, h) in [("carton", 484, 165, 165, 55), ("flask", 756, 574, 210, 210)]
            {
                let frame = |tag: &str| dashboard_frames::pixels(dir, tag, FULL);
                let before = frame(item);
                let moving = frame(&format!("{item}-drag"));
                let row = |y: usize| {
                    let i = (y * FULL[0] as usize + x) * 4;
                    i..i + w * 4
                };
                let drag: usize = (y..y + h)
                    .map(|r| {
                        let slice = row(r);
                        before[slice.clone()]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .zip(moving[slice].as_chunks::<4>().0)
                            .filter(|(a, b)| a != b)
                            .count()
                    })
                    .sum();
                // No other part of the frame should change either.
                let restored = frame(&format!("{item}-back"));
                let back = before
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(restored.as_chunks::<4>().0)
                    .filter(|(a, b)| a != b)
                    .count();
                eprintln!(
                    "seams {} {backend} {item} drag {drag} returned {back}",
                    dir.display()
                );
                assert!(drag > 100);
                totals.push(back);
            }
            assert_eq!(totals, [0, 0]);
        },
    );
}
