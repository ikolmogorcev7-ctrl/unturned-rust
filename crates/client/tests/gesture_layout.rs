//! CPU checks for U3 SDK c8f74c43, PlayerLifeUI.cs:1897–2048.
//! See LICENSE.txt, THIRDPARTYNOTICES.txt and docs/agents/agent-3/GPU-040.md.
#[path = "../src/gesture_menu/layout.rs"]
mod layout;

use layout::{Layout, Rect};

// Independent top-left offsets from the seven SDK slots, in a different order.
const SLOTS: [(&str, [f32; 2]); 7] = [
    ("surrender", [-160.0, -15.0]),
    ("point", [10.0, -15.0]),
    ("wave", [-75.0, -55.0]),
    ("salute", [-75.0, 25.0]),
    ("rest", [-160.0, 65.0]),
    ("facepalm", [10.0, -95.0]),
    ("t_pose", [10.0, 65.0]),
];

fn middle(r: Rect) -> [f32; 2] {
    [r.x + r.width / 2.0, r.y + r.height / 2.0]
}

fn separation(a: Rect, b: Rect) -> f32 {
    (a.x - (b.x + b.width))
        .max(b.x - (a.x + a.width))
        .max(a.y - (b.y + b.height))
        .max(b.y - (a.y + a.height))
}

fn check(layout: &Layout, extent: [u32; 2], buttons: usize, faces: usize) {
    assert_eq!(layout.buttons().len(), buttons);
    assert_eq!(layout.faces().len(), faces);
    let [w, h] = extent.map(|s| s as f32);
    let all: Vec<_> = layout
        .buttons()
        .iter()
        .chain(layout.faces())
        .copied()
        .collect();
    for (i, &r) in all.iter().enumerate() {
        let right = r.x + r.width;
        let bottom = r.y + r.height;
        assert!(r.x >= 0.0 && right <= w && r.y >= 0.0 && bottom <= h);
        assert!(r.width >= 12.0 && r.height >= 12.0);
        assert!(r.contains(middle(r)) && r.contains([r.x, r.y]));
        assert!(r.contains([right.next_down(), bottom.next_down()]));
        for miss in [
            [right, r.y],
            [r.x, bottom],
            [r.x.next_down(), r.y],
            [r.x, r.y.next_down()],
            [w / 2.0, h / 2.0],
            [(w / 2.0).floor(), (h / 2.0).floor()],
            [0.0, 0.0],
            [w, h],
        ] {
            assert!(!r.contains(miss), "{r:?} incorrectly picked at {miss:?}");
        }
        for &other in &all[..i] {
            assert!(separation(r, other) > 0.0, "{r:?} touches {other:?}");
            assert!(!other.contains(middle(r)) && !r.contains(middle(other)));
        }
    }
}

#[test]
fn standard_ids_keep_their_slots_for_every_subset_and_reversed_order() {
    let ids = SLOTS.map(|(name, _)| name);
    for mask in 0..(1 << ids.len()) {
        let mut subset: Vec<_> = ids
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, &id)| id)
            .collect();
        for faces in [0, 32] {
            for _ in 0..2 {
                let menu = Layout::new([1024, 576], &subset, faces).unwrap();
                check(&menu, [1024, 576], subset.len(), faces);
                for (&id, &r) in subset.iter().zip(menu.buttons()) {
                    let &(_, [x, y]) = SLOTS.iter().find(|&&(name, _)| name == id).unwrap();
                    assert_eq!(
                        r,
                        Rect {
                            x: 512.0 + x,
                            y: 288.0 + y,
                            width: 150.0,
                            height: 30.0
                        }
                    );
                }
                subset.reverse();
            }
        }
    }
}

#[test]
fn two_offset_rings_match_integer_centres_in_all_quadrants() {
    // First quadrant rounded toward zero, then rotate by quarter turns.
    // These samples avoid reproducing the implementation's trigonometry.
    let quadrants = [
        [[210, 0], [194, 80], [148, 148], [80, 194]],
        [[235, 46], [199, 133], [133, 199], [46, 235]],
    ];
    for extent in [
        [1024, 576],
        [1280, 720],
        [1920, 1080],
        [3440, 1440],
        [711, 1199],
    ] {
        let menu = Layout::new(extent, &[], 32).unwrap();
        check(&menu, extent, 0, 32);
        let [cx, cy] = extent.map(|side| side as f32 / 2.0);
        for (i, &r) in menu.faces().iter().enumerate() {
            let [mut x, mut y] = quadrants[i / 16][i % 4];
            for _ in 0..(i % 16) / 4 {
                [x, y] = [-y, x];
            }
            assert_eq!(middle(r), [cx + x as f32, cy + y as f32], "face {i}");
            assert_eq!([r.width, r.height], [40.0, 40.0]);
        }
    }
}

#[test]
fn physical_cursor_and_resize_use_the_current_window_centre_once() {
    let ids = ["facepalm", "salute", "wave", "point"];
    let mut previous = None;
    for dpi in [1.0, 1.25, 1.5, 2.0, 1.0] {
        let extent = [1024.0, 576.0].map(|s| (s * dpi) as u32);
        let menu = Layout::new(extent, &ids, 32).unwrap();
        check(&menu, extent, 4, 32);
        let wave = [512.0 * dpi, 288.0 * dpi - 40.0];
        let button = menu.buttons()[2];
        assert_eq!(middle(button), wave);
        assert_eq!(button.width, 150.0);
        assert_eq!(
            menu.buttons().iter().position(|r| r.contains(wave)),
            Some(2)
        );
        if let Some(old) = previous {
            assert!(!button.contains(old));
        }
        previous = Some(wave);
    }
}

#[test]
fn mixed_grid_fits_physical_extents_with_and_without_faces() {
    let names: Vec<_> = (0..48).map(|i| format!("custom_{i}")).collect();
    let mut ids: Vec<_> = names.iter().map(String::as_str).collect();
    ids[1] = "salute";
    ids[2] = "wave";
    ids[3] = "_";
    ids[4] = "0";
    for extent in [
        [1024, 576],
        [1280, 720],
        [1920, 1080],
        [3440, 1440],
        [320, 568],
        [577, 1023],
        [1536, 384],
    ] {
        for faces in [0, 32] {
            for n in 1..=32 {
                let menu = Layout::new(extent, &ids[..n], faces).unwrap();
                check(&menu, extent, n, faces);
                if n == 32 && faces == 32 {
                    let button = menu.buttons()[0];
                    let face = menu.faces()[0];
                    eprintln!(
                        "{extent:?} 32+32 button={:.2}x{:.2} face={:.2}",
                        button.width, button.height, face.width
                    );
                    let mut reversed = ids[..n].to_vec();
                    reversed.reverse();
                    let other = Layout::new(extent, &reversed, faces).unwrap();
                    assert_eq!(menu.buttons(), other.buttons());
                    assert_eq!(menu.faces(), other.faces());
                }
            }
        }
    }
    // Resource policy belongs to the caller. A larger list can still fit.
    check(
        &Layout::new([1280, 720], &ids, 32).unwrap(),
        [1280, 720],
        48,
        32,
    );
}

#[test]
fn narrow_window_scales_the_whole_profile_and_keeps_holes_unselectable() {
    let extent = [320, 569];
    let ids = ["salute", "wave"];
    let menu = Layout::new(extent, &ids, 32).unwrap();
    check(&menu, extent, 2, 32);
    let scale = menu.faces()[0].width / 40.0;
    assert!(scale < 1.0);
    let [cx, cy] = [160.0, 284.5];
    let wave = middle(menu.buttons()[1]);
    assert!((wave[0] - cx).abs() < 0.001 && (wave[1] - cy + 40.0 * scale).abs() < 0.001);
    for miss in [[cx + 85.0 * scale, cy], [cx, cy + 80.0 * scale]] {
        assert!(
            !menu
                .buttons()
                .iter()
                .chain(menu.faces())
                .any(|r| r.contains(miss))
        );
    }
}

#[test]
fn last_supported_scale_keeps_every_target_distinct() {
    // At 40% the standard rings need 204 pixels plus two four-pixel margins.
    let ids = SLOTS.map(|(name, _)| name);
    for extent in [[212, 212], [212, 1 << 22], [1 << 22, 212]] {
        let menu = Layout::new(extent, &ids, 32).unwrap();
        check(&menu, extent, 7, 32);
        assert_eq!(menu.buttons()[0].height, 12.0);
        assert_eq!(menu.faces()[0].width, 16.0);
    }
    for extent in [[211, 212], [212, 211], [212, (1 << 22) + 1]] {
        assert!(Layout::new(extent, &ids, 32).is_none());
    }
}

#[test]
fn invalid_inputs_fail_and_an_empty_menu_has_no_targets() {
    for extent in [[0, 1], [1, 0], [u32::MAX, 576], [1024, u32::MAX]] {
        assert!(Layout::new(extent, &[], 0).is_none());
    }
    let extent = [1024, 576];
    check(&Layout::new(extent, &[], 0).unwrap(), extent, 0, 0);
    assert!(Layout::new([64, 64], &["wave"], 0).is_none());
    assert!(Layout::new([80, 480], &["other"], 32).is_none());
    for faces in [1, 16, 31, 33, usize::MAX] {
        assert!(Layout::new(extent, &["wave"], faces).is_none());
    }
    for ids in [&["wave", "wave"][..], &["x", "point", "x"], &[""], &["  "]] {
        assert!(Layout::new(extent, ids, 32).is_none());
    }
}

#[test]
fn adjacent_rectangles_share_no_hits_and_nonfinite_coordinates_miss() {
    let a = Rect {
        x: 10.5,
        y: 2.0,
        width: 9.0,
        height: 5.0,
    };
    let b = Rect { x: 19.5, ..a };
    assert!(!a.contains([19.5, 2.0]) && b.contains([19.5, 2.0]));
    assert!(!a.contains([10.5, 7.0]));
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(!a.contains([bad, 3.0]) && !a.contains([15.0, bad]));
        assert!(!Rect { width: bad, ..a }.contains([15.0, 3.0]));
        assert!(!Rect { y: bad, ..a }.contains([15.0, 3.0]));
    }
}

#[test]
fn added_gesture_uses_the_mirror_slot_and_preserves_every_standard_anchor() {
    let ids = SLOTS.map(|(name, _)| name);
    for extent in [[1024, 768], [3440, 1440], [320, 568]] {
        for scale in [0.75, 1., 1.5, 2.] {
            let original = Layout::scaled(extent, &ids, 32, scale).unwrap();
            let [cx, _] = extent.map(|v| v as f32 / 2.);
            let [x, y] = middle(original.buttons()[5]);
            for index in 0..=ids.len() {
                let mut extended = ids.to_vec();
                extended.insert(index, "new_id");
                let layout = Layout::scaled(extent, &extended, 32, scale).unwrap();
                check(&layout, extent, 8, 32);
                assert_eq!(layout.faces(), original.faces());
                let mut buttons = layout.buttons().to_vec();
                let extra = buttons.remove(index);
                assert_eq!(buttons, original.buttons());
                assert!(extra.contains([cx - (x - cx), y]));
            }
        }
    }
}

#[test]
fn larger_banks_fit_inside_the_face_rings_when_legible() {
    let names: Vec<_> = (0..32).map(|i| format!("action_{i}")).collect();
    let ids: Vec<_> = names.iter().map(String::as_str).collect();
    for n in 1..=ids.len() {
        let m = Layout::new([1024, 768], &ids[..n], 32).unwrap();
        check(&m, [1024, 768], n, 32);
        for b in m.buttons() {
            let [x, y] = middle(*b);
            assert!((x - 512.).abs() < 160. && (y - 384.).abs() < 100.);
        }
    }
}
