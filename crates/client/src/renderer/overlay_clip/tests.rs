use crate::overlay_clip::{Batch, Clip, Clips, Error, Plan};
use native_client::inspect_projection::Camera;

fn scissor(x: i32, y: i32, width: u32, height: u32) -> Clip {
    Clip::Scissor {
        offset: [x, y],
        extent: [width, height],
    }
}

fn one(rect: [f32; 4], dy: f32, extent: [u32; 2]) -> Clip {
    let mut clips = Clips::default();
    clips.push(0..1, rect, dy).unwrap();
    clips.prepare(1, extent, None).unwrap().batches()[0].clip
}

#[test]
fn empty_hidden_and_resize_keep_the_rest_of_the_window() {
    let mut clips = Clips::default();
    assert!(clips.prepare(0, [0; 2], None).unwrap().batches().is_empty());
    clips.push(0..0, [0.; 4], 0.).unwrap();
    clips.push(1..4, [-3., 10., 15., 12.], 0.).unwrap();
    for (size, middle) in [
        ([20, 10], Clip::Skip),
        ([20, 11], scissor(0, 10, 12, 1)),
        ([5, 40], scissor(0, 10, 5, 12)),
    ] {
        assert_eq!(
            clips.prepare(5, size, None).unwrap().batches(),
            &[
                Batch {
                    packets: 0..1,
                    clip: Clip::Full
                },
                Batch {
                    packets: 1..4,
                    clip: middle
                },
                Batch {
                    packets: 4..5,
                    clip: Clip::Full
                },
            ]
        );
    }
    assert_eq!(
        clips.prepare(5, [0, 40], None).unwrap().batches(),
        &[Batch {
            packets: 0..5,
            clip: Clip::Skip
        }]
    );
    assert_eq!(one([1., 2., 0., 20.], 0., [20; 2]), Clip::Skip);
    assert_eq!(one([1., 2., 20., 0.], 0., [20; 2]), Clip::Skip);
    assert_eq!(one([-30., -30., 60., 60.], 0., [20; 2]), Clip::Full);
    assert_eq!(
        one([12., 0., 10., 10.], 10., [20; 2]),
        scissor(12, 10, 8, 10)
    );
    assert_eq!(one([12., 0., 10., 10.], 20., [20; 2]), Clip::Skip);
    // translate_y rounds the sum to f32 *before* testing the mask.
    // Widening both inputs first puts the upper edge past the first sample.
    assert!(f64::from(0.4_f32) + f64::from(0.1_f32) > 0.5);
    assert_eq!(one([1., 0.4, 3., 2.], 0.1, [6; 2]), scissor(1, 0, 3, 2));
}

#[test]
fn adjacent_ranges_and_terminal_clip_preserve_absolute_indices() {
    let mut clips = Clips::default();
    clips.push(0..1, [1., 2., 3., 4.], 0.).unwrap();
    clips.push(1..9, [1., 2., 3., 4.], 4.).unwrap();
    assert_eq!(
        clips.prepare(9, [20; 2], None).unwrap().batches(),
        &[
            Batch {
                packets: 0..1,
                clip: scissor(1, 2, 3, 4)
            },
            Batch {
                packets: 1..9,
                clip: scissor(1, 6, 3, 4)
            },
        ]
    );
    let mut equal = Clips::default();
    for r in [0..1, 1..usize::MAX] {
        equal.push(r, [1., 2., 3., 4.], 0.).unwrap();
    }
    assert_eq!(
        equal.prepare(usize::MAX, [20; 2], None).unwrap().batches(),
        &[Batch {
            packets: 0..usize::MAX,
            clip: scissor(1, 2, 3, 4)
        }]
    );
    println!(
        "BYTES {} {} {}",
        size_of::<Clips>(),
        size_of::<Plan>(),
        size_of::<Batch>()
    );
}

#[test]
fn reject_invalid_bounds_before_recording_even_when_hidden() {
    let rect = [1., 2., 3., 4.];
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for i in 0..4 {
            let mut bad = rect;
            bad[i] = v;
            assert_eq!(
                Clips::default().push(0..1, bad, 0.),
                Err(Error::InvalidRect)
            );
        }
        assert_eq!(
            Clips::default().push(0..1, rect, v),
            Err(Error::InvalidRect)
        );
    }
    for (bad, dy) in [
        ([0., 0., -1., 1.], 0.),
        ([0., 0., 1., -1.], 0.),
        ([f32::MAX, 0., f32::MAX, 1.], 0.),
        ([0., f32::MAX, 1., 1.], f32::MAX),
        ([0., 0., 1., f32::MAX], f32::MAX),
    ] {
        assert_eq!(
            Clips::default().push(0..1, bad, dy),
            Err(Error::InvalidRect)
        );
    }
    let mut clips = Clips::default();
    let reversed = std::ops::Range { start: 5, end: 4 };
    assert_eq!(clips.push(reversed, rect, 0.), Err(Error::PacketRange));
    clips.push(3..5, rect, 100.).unwrap();
    for bad in [4..6, 0..1, 3..5] {
        assert_eq!(clips.push(bad, rect, 0.), Err(Error::PacketOrder));
    }
    assert_eq!(
        clips.prepare(4, [0; 2], None).unwrap_err(),
        Error::PacketRange
    );
    assert_eq!(
        clips.prepare(6, [100; 2], Some(3..4)).unwrap_err(),
        Error::PortraitOverlap
    );
    for p in [Some(5..5), Some(6..7)] {
        assert_eq!(
            clips.prepare(6, [100; 2], p).unwrap_err(),
            Error::PacketRange
        );
    }
    clips.push(7..7, rect, 0.).unwrap();
    assert_eq!(
        clips.prepare(6, [100; 2], None).unwrap_err(),
        Error::PacketRange
    );
    clips.push(7..9, rect, 0.).unwrap();
    assert_eq!(clips.push(9..10, rect, 0.), Err(Error::TooManyViews));
    assert_eq!(
        clips.prepare(8, [1, u32::MAX], None).unwrap_err(),
        Error::Extent
    );
    let max = i32::MAX as u32;
    assert_eq!(
        one([1., 1., f32::MAX, f32::MAX], 0., [max; 2]),
        scissor(1, 1, max - 1, max - 1)
    );
}

fn contains(clip: Clip, x: u32, y: u32) -> bool {
    match clip {
        Clip::Full => true,
        Clip::Skip => false,
        Clip::Scissor {
            offset: [l, t],
            extent: [w, h],
        } => (l as u32..l as u32 + w).contains(&x) && (t as u32..t as u32 + h).contains(&y),
    }
}

#[test]
fn quarter_steps_and_half_pixel_ties_match_direct_sample_membership() {
    let mut samples = 0;
    for x in -9..=25 {
        for y in -9..=21 {
            for w in [0, 1, 2, 3, 6, 15, 36] {
                for dy in [-7, 0, 9] {
                    let top = y + dy;
                    let clip = one(
                        [x as f32 / 4., y as f32 / 4., w as f32 / 4., 2.25],
                        dy as f32 / 4.,
                        [6, 5],
                    );
                    for row in 0..5 {
                        for col in 0..6 {
                            let inside = (x..x + w).contains(&(4 * col + 2))
                                && (top..top + 9).contains(&(4 * row + 2));
                            assert_eq!(contains(clip, col as u32, row as u32), inside);
                            samples += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(samples, 683550);
    let half = 0.5_f32.to_bits();
    for (bits, start) in [(half - 1, 0), (half, 0), (half + 1, 1)] {
        let v = f32::from_bits(bits);
        assert_eq!(
            one([v, v, 5., 5.], 0., [4; 2]),
            if start == 0 {
                Clip::Full
            } else {
                scissor(1, 1, 3, 3)
            }
        );
        assert_eq!(
            one([0., 0., v, v], 0., [4; 2]),
            if start == 0 {
                Clip::Skip
            } else {
                scissor(0, 0, 1, 1)
            }
        );
    }
}

// Physical origins from CONTENT-068/070 after clamping and truncating in
// canvas units. Opening points are client (465,171) and (1720,720).
struct Card {
    extent: [u32; 2],
    scale: f32,
    origin: [f32; 2],
    // Samples in the predicted line box, its test shadow and the scrolled line.
    water: [usize; 3],
}

const CARDS: [Card; 4] = [
    Card {
        extent: [1440, 810],
        scale: 1.,
        origin: [220., 6.],
        water: [9, 8, 13],
    },
    Card {
        extent: [1440, 810],
        scale: 1.25,
        origin: [158.75, 0.],
        water: [11, 10, 17],
    },
    Card {
        extent: [3440, 1440],
        scale: 1.,
        origin: [1475., 555.],
        water: [9, 8, 13],
    },
    Card {
        extent: [3440, 1440],
        scale: 1.25,
        origin: [1413.75, 513.75],
        water: [12, 10, 17],
    },
];

impl Card {
    fn rect(&self, top: f32, width: f32) -> [f32; 4] {
        let [x, y] = self.origin;
        [
            x + 230. * self.scale,
            y + top * self.scale,
            width * self.scale,
            150. * self.scale,
        ]
    }

    // Independent inverse mapping into canvas units. The rectangle is
    // separable, so checking every row and column covers both complete axes.
    fn verify(&self, clip: Clip, top: i32, width: i32) {
        let [ox, oy] = self.origin.map(f64::from);
        let s = f64::from(self.scale);
        let x = (ox + 235. * s) as u32;
        let y = (oy + f64::from(top + 5) * s) as u32;
        for i in 0..self.extent[0] {
            let local = (f64::from(i) + 0.5 - ox) / s;
            assert_eq!(
                contains(clip, i, y),
                (230.0..230. + f64::from(width)).contains(&local)
            );
        }
        for j in 0..self.extent[1] {
            let local = (f64::from(j) + 0.5 - oy) / s;
            assert_eq!(
                contains(clip, x, j),
                (f64::from(top)..f64::from(top + 150)).contains(&local)
            );
        }
    }

    fn rows(&self, clip: Clip, top: f64, height: f64) -> usize {
        let x = (self.origin[0] + 235. * self.scale) as u32;
        (0..self.extent[1])
            .filter(|&y| {
                let local =
                    (f64::from(y) + 0.5 - f64::from(self.origin[1])) / f64::from(self.scale);
                contains(clip, x, y) && (top..top + height).contains(&local)
            })
            .count()
    }
}

// Bounds of the face metrics, not predictions about glyph ink. Line 11
// of #1931 at 100% is water, assuming the observed two-line description.
const FIRST_TOP: f64 = 10. + 3.;
const LEADING: f64 = 13.798828125;
const LINE: f64 = 13.40625;

#[test]
fn card_after_inspect_clips_water_and_its_shadow_together() {
    for card in CARDS {
        let [_, h] = card.extent;
        let s = card.scale;
        let camera = Camera::new(
            [20. * s, 140. * s, 410. * s, h as f32 - 360. * s],
            0.,
            1.,
            true,
        )
        .unwrap();
        let square = camera.square();
        // Full UI, two triangles, preview, shadow, foreground, scrollbar,
        // two buttons and cursor. Only the mesh belongs to the moving page.
        let mut items = [[0u32; 32]; 10];
        for i in [1, 2] {
            items[i][11] = (-3f32).to_bits();
            items[i][0] = square[0].to_bits();
            items[i][1] = (square[1] + 75.).to_bits();
            items[i][8] = square[2].to_bits();
            items[i][9] = square[3].to_bits();
        }
        let water = FIRST_TOP + 10. * LEADING;
        for (i, d) in [(4, 1.), (5, 0.)] {
            items[i][11] = (-4f32).to_bits();
            items[i][1] = (card.origin[1] + (water as f32 + d) * card.scale).to_bits();
            items[i][16] = if i == 4 { 0.25f32.to_bits() } else { 0 };
        }
        let mut clips = Clips::default();
        clips.push(4..6, card.rect(10., 220.), 0.).unwrap();
        clips.push(7..9, card.rect(170., 210.), 0.).unwrap();
        let plan = clips.prepare(items.len(), card.extent, Some(1..3)).unwrap();
        let b = plan.batches();
        assert_eq!(b.len(), 5);
        assert_eq!(
            b[0],
            Batch {
                packets: 0..4,
                clip: Clip::Full
            }
        );
        for i in [1, 2] {
            assert!(b[0].packets.contains(&i));
            assert_eq!(items[i][11], (-3f32).to_bits());
            assert_eq!(f32::from_bits(items[i][1]), square[1] + 75.);
            assert!(contains(
                b[0].clip,
                (225. * s) as u32,
                (square[1] + 75. + square[3] / 2.) as u32
            ));
        }
        assert_eq!(b[1].packets, 4..6);
        assert_eq!(
            b[2],
            Batch {
                packets: 6..7,
                clip: Clip::Full
            }
        );
        assert_eq!(b[3].packets, 7..9);
        assert_eq!(
            b[4],
            Batch {
                packets: 9..10,
                clip: Clip::Full
            }
        );
        card.verify(b[1].clip, 10, 220);
        card.verify(b[3].clip, 170, 210);
        let rows = [0., 1., -7.40].map(|d| card.rows(b[1].clip, water + d, LINE));
        assert_eq!(rows, card.water);
        let x = (card.origin[0] + 240. * card.scale) as u32;
        for item in &items[b[1].packets.clone()] {
            assert_eq!(item[11], (-4f32).to_bits());
            let top = f32::from_bits(item[1]);
            assert!(contains(b[1].clip, x, top.ceil() as u32));
            assert!(!contains(b[1].clip, x, (top + 12. * card.scale) as u32));
        }
        println!(
            "WATER {:?} {} {:?} {rows:?}",
            card.extent, card.scale, b[1].clip
        );
    }
}

#[test]
fn long_description_and_scrollbar_disappearance_use_layout_width() {
    for card in CARDS {
        // #1510 at 49%, first wheel step and maximum scroll.
        let narrow = one(card.rect(10., 220.), 0., card.extent);
        card.verify(narrow, 10, 220);
        for (d, visible) in [(40., 3..=14), (103.99, 8..=18)] {
            for i in 1..=18 {
                let top = FIRST_TOP + f64::from(i - 1) * LEADING - d;
                assert_eq!(card.rows(narrow, top, LINE) > 0, visible.contains(&i));
            }
        }
        // #1975 changes from 11 lines (49%) to 9 (50%). No stale strip.
        let wide = one(card.rect(10., 250.), 0., card.extent);
        card.verify(wide, 10, 250);
        let [x, y, _, _] = card.rect(10., 220.);
        let gutter = (x + 225. * card.scale) as u32;
        assert!(!contains(narrow, gutter, y as u32 + 1));
        assert!(contains(wide, gutter, y as u32 + 1));
        assert_eq!(
            card.rows(narrow, FIRST_TOP + 10. * LEADING - 7.40, LINE),
            card.water[2]
        );
        assert_eq!(
            card.rows(wide, FIRST_TOP + 8. * LEADING, LINE),
            card.rows(Clip::Full, FIRST_TOP + 8. * LEADING, LINE)
        );
    }
}

#[test]
fn partial_actions_keep_original_nine_slice_coordinates() {
    // Dirty #337 with storage and five actions. At scroll 20 both outer
    // buttons show ten logical units. The nine-unit outer borders survive.
    for card in CARDS {
        let rect = card.rect(170., 180.);
        let mut clips = Clips::default();
        clips.push(0..5, rect, 0.).unwrap();
        let plan = clips.prepare(5, card.extent, None).unwrap();
        let mask = plan.batches()[0].clip;
        card.verify(mask, 170, 180);
        let edge = if card.scale == 1. { 10 } else { 13 };
        let full = if card.scale == 1. { 30 } else { 38 };
        for (d, expected) in [
            (0., [full, full, full, full, 0]),
            (20., [edge, full, full, full, edge]),
            (40., [0, full, full, full, full]),
        ] {
            let rows = [0, 1, 2, 3, 4].map(|i| card.rows(mask, 170. + 40. * f64::from(i) - d, 30.));
            assert_eq!(rows, expected);
        }
        let s = card.scale;
        // Pixel offsets just inside the two cuts are in the centre slice,
        // not at the original UV edges. Rebuilding the rect would be wrong.
        let Clip::Scissor {
            offset: [x, top],
            extent: [_, h],
        } = mask
        else {
            panic!()
        };
        for (y, button_y) in [
            (top, rect[1] - 20. * s),
            (top + h as i32 - 1, rect[1] + 140. * s),
        ] {
            let local = (y as f32 + 0.5 - button_y) / s;
            assert!(contains(mask, x as u32, y as u32));
            assert!((9.0..21.0).contains(&local));
        }
        assert!(!contains(mask, x as u32, top as u32 - 1));
        assert!(!contains(mask, x as u32, top as u32 + h));
    }
}

#[test]
fn scrolling_columns_slide_without_moving_the_card_or_clipping_the_portrait_and_cursor() {
    for (dy, expected) in [
        (0., scissor(0, 100, 1280, 595)),
        (-37.5, scissor(0, 62, 1280, 595)),
        (111., scissor(0, 211, 1280, 509)),
        (-695., Clip::Skip),
    ] {
        let mut clips = Clips::default();
        clips.push(11..35, [0., 100., 1280., 595.], dy).unwrap();
        clips.push(51..65, [300., 40., 200., 82.], 0.).unwrap();
        clips.push(68..70, [540., 20., 183., 216.], 0.).unwrap();
        let plan = clips.prepare(73, [1280, 720], Some(3..11)).unwrap();
        assert_eq!(
            plan.batches(),
            &[
                Batch {
                    packets: 0..11,
                    clip: Clip::Full
                },
                Batch {
                    packets: 11..35,
                    clip: expected
                },
                Batch {
                    packets: 35..51,
                    clip: Clip::Full
                },
                Batch {
                    packets: 51..65,
                    clip: scissor(300, 40, 200, 82)
                },
                Batch {
                    packets: 65..68,
                    clip: Clip::Full
                },
                Batch {
                    packets: 68..70,
                    clip: scissor(540, 20, 183, 216)
                },
                Batch {
                    packets: 70..73,
                    clip: Clip::Full
                },
            ]
        );
        assert_eq!(
            clips.prepare(73, [1280, 720], Some(4..12)).unwrap_err(),
            Error::PortraitOverlap
        );
    }
}
