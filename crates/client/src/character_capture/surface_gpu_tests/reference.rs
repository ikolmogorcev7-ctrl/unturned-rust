//! Authored screen-space answers. Neither renderer matrices nor captures
//! supply the palette, the order of the patches or their coordinates.
use super::{Surface, first, second};

pub(super) const EXTENT: [u32; 2] = [240, 160];
pub(super) const TINT: [f32; 4] = [0.25, 0.5, 0.125, 1.0];
pub(super) const CENTERS: [[usize; 2]; 7] = [
    [78, 58],
    [119, 58],
    [161, 58],
    [78, 101],
    [119, 101],
    [161, 101],
    [20, 80], // Clear, well outside the quad.
];
const CLEAR: [u8; 3] = [162, 203, 230];
const A: [[u8; 3]; 6] = [
    [220, 32, 48],
    [16, 192, 64],
    [40, 72, 232],
    [248, 176, 24],
    [168, 48, 208],
    [24, 200, 208],
];
// B maps the upper left vertex to the *bottom right* of the new image.
const B: [[u8; 3]; 6] = [
    [240, 96, 128],
    [88, 232, 152],
    [120, 136, 248],
    [176, 120, 8],
    [112, 16, 144],
    [8, 128, 136],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Appearance {
    First,
    Second,
    Tint,
}

impl Appearance {
    pub(super) fn rgb(self, patch: usize) -> [u8; 3] {
        if patch == 6 {
            return CLEAR;
        }
        match self {
            Self::First => A[patch],
            Self::Second => B[patch],
            Self::Tint => [137, 188, 99],
        }
    }
}

pub(super) const TOLERANCE: u8 = 1;
pub(super) const PIXELS: usize = CENTERS.len() * 9;

pub(super) fn check(rgba: &[u8], appearance: Appearance) -> u8 {
    assert_eq!(rgba.len(), (EXTENT[0] * EXTENT[1] * 4) as usize);
    let mut worst = 0;
    for (patch, [cx, cy]) in CENTERS.into_iter().enumerate() {
        let expected = appearance.rgb(patch);
        for y in cy - 1..=cy + 1 {
            for x in cx - 1..=cx + 1 {
                let offset = 4 * (y * EXTENT[0] as usize + x);
                let pixel = &rgba[offset..offset + 4];
                assert_eq!(pixel[3], 255, "{appearance:?} alpha at ({x},{y})");
                for (&actual, target) in pixel.iter().zip(expected) {
                    worst = worst.max(actual.abs_diff(target));
                    assert!(
                        worst <= TOLERANCE,
                        "{appearance:?} ({x},{y}) {pixel:?} vs {expected:?}"
                    );
                }
            }
        }
    }
    worst
}

// Intersect a pixel ray with the plane at distance 3. The authored quad
// spans x = -1.5..1.5 and y = 1..-1 in a 65 degree vertical field of view.
fn plane(x: usize, y: usize) -> [f64; 2] {
    let scale = 3.0 * 32.5_f64.to_radians().tan() / 80.0;
    [
        0.5 + (x as f64 + 0.5 - 120.0) * scale / 3.0,
        0.5 + (y as f64 + 0.5 - 80.0) * scale / 2.0,
    ]
}

fn sample(image: &Surface, coords: &Surface, [u, v]: [f64; 2]) -> [u8; 3] {
    // Both authored UV layouts are affine over the whole rectangle.
    let texel = |axis: usize, size: usize| {
        let read = |vertex: usize| f64::from(f32::from_ne_bytes(coords.uv[2 * vertex + axis]));
        let top = read(0) * (1.0 - u) + read(1) * u;
        let bottom = read(3) * (1.0 - u) + read(2) * u;
        ((top * (1.0 - v) + bottom * v) * size as f64).floor() as usize
    };
    let w = image.width as usize;
    let index = 4 * (texel(1, image.height as usize) * w + texel(0, w));
    image.pixels[index..index + 3].try_into().unwrap()
}

#[test]
fn all_patch_pixels_reject_stale_image_or_stale_uv() {
    let a = first();
    let b = second();
    for (i, [cx, cy]) in CENTERS.into_iter().enumerate() {
        for y in cy - 1..=cy + 1 {
            for x in cx - 1..=cx + 1 {
                let [u, v] = plane(x, y);
                if i == 6 {
                    assert!(u < -0.2);
                    continue;
                }
                // At least 0.4 of a tile to any colour boundary (>16 pixels).
                assert!((u * 3.0 - (i % 3) as f64 - 0.5).abs() < 0.1);
                assert!((v * 2.0 - (i / 3) as f64 - 0.5).abs() < 0.1);
                assert_eq!(sample(&a, &a, [u, v]), A[i]);
                assert_eq!(sample(&b, &b, [u, v]), B[i]);
                for wrong in [sample(&a, &b, [u, v]), sample(&b, &a, [u, v]), A[i]] {
                    assert!(
                        wrong
                            .into_iter()
                            .zip(B[i])
                            .any(|(x, y)| x.abs_diff(y) > 2 * TOLERANCE)
                    );
                }
            }
        }
    }
}

#[test]
fn linear_tint_and_clear_encode_to_the_declared_srgb_bytes() {
    let encode = |v: f32| ((1.055 * f64::from(v).powf(1.0 / 2.4) - 0.055) * 255.0).round() as u8;
    assert_eq!(TINT.map(encode)[..3], Appearance::Tint.rgb(0));
    assert_eq!([0.36, 0.60, 0.79].map(encode), CLEAR);
}
