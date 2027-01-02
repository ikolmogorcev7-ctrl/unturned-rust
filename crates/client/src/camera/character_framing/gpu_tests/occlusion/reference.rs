//! Independent pixel-center ray reference for two depth-crossing triangles.
use serde::Serialize;
use std::cmp::Ordering;

pub(super) const EXTENT: [u32; 2] = [160, 120];
pub(super) const EYE: [f32; 3] = [0., 0., 6.];
pub(super) const TARGET: [f32; 3] = [0.; 3];
pub(super) const TINTS: [[f32; 4]; 2] = [[0.75, 0.125, 0.25, 1.], [0.125, 0.375, 0.75, 1.]];
pub(super) const INDICES: [u32; 3] = [0, 1, 2];
pub(super) const PATCH_RADIUS: u32 = 1;

type Triangle = [[f32; 3]; 3];
type Scene = [Triangle; 2];
type Point3 = [f64; 3];

const LEFT_NEAR: Triangle = [[-2.5, -1.75, 1.], [2.5, -1.75, -1.], [0., 2.25, 0.]];
const RIGHT_NEAR: Triangle = [[-2.5, -1.75, -1.], [2.5, -1.75, 1.], [0., 2.25, 0.]];
// Fixed XY and topology. Each mesh changes Z in both directions in pose B,
// so the two planes cross in every pose while their depth order reverses.
pub(super) const POSES: [Scene; 2] = [[LEFT_NEAR, RIGHT_NEAR], [RIGHT_NEAR, LEFT_NEAR]];

const NEAR: f64 = 0.05;
const FAR: f64 = 300.;
const MIN_EDGE_PX: f64 = 2.;
const MIN_DEPTH_NDC: f64 = 0.001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    Clear,
    Red,
    Blue,
}

use Surface::{Blue, Clear, Red};

impl Surface {
    fn rgba(self) -> [u8; 4] {
        // Independently rounded standard sRGB transfer applied to the
        // fixture's opaque linear tints and Renderer clear RGB [.36,.60,.79].
        match self {
            Clear => [162, 203, 230, 255],
            Red => [225, 99, 137, 255],
            Blue => [99, 165, 225, 255],
        }
    }

    fn rgb_tolerance(self) -> u8 {
        if self == Clear { 1 } else { 2 }
    }
}

#[derive(Serialize)]
pub(super) struct Control {
    pub(super) label: &'static str,
    pub(super) center: [u32; 2],
    pub(super) expected: [[u8; 4]; 2],
    pub(super) rgb_tolerance: [u8; 2],
    pub(super) minimum_edge_margin_px: f64,
    pub(super) minimum_depth_margin_ndc: Option<f64>,
    pub(super) center_depths_ndc: [[Option<f64>; 2]; 2],
}

struct Site {
    label: &'static str,
    center: [u32; 2],
    expected: [Surface; 2],
    hit_count: usize,
}

// Coordinates and outcomes authored before the first Vulkan capture.
const SITES: [Site; 5] = [
    Site {
        label: "clear",
        center: [12, 12],
        expected: [Clear; 2],
        hit_count: 0,
    },
    Site {
        label: "left overlap",
        center: [59, 73],
        expected: [Red, Blue],
        hit_count: 2,
    },
    Site {
        label: "right overlap",
        center: [100, 73],
        expected: [Blue, Red],
        hit_count: 2,
    },
    Site {
        label: "left exclusive",
        center: [48, 87],
        expected: [Red, Blue],
        hit_count: 1,
    },
    Site {
        label: "right exclusive",
        center: [111, 87],
        expected: [Blue, Red],
        hit_count: 1,
    },
];

fn focal_pixels() -> f64 {
    f64::from(EXTENT[1]) / (2. * (65_f64.to_radians() / 2.).tan())
}

fn depth_ndc(forward_distance: f64) -> f64 {
    FAR / (FAR - NEAR) - FAR * NEAR / ((FAR - NEAR) * forward_distance)
}

/// Used only for edge distance and receipts. Visibility comes from ray hits.
pub(super) fn projected_triangles(phase_index: usize) -> [[Point3; 3]; 2] {
    let [width, height] = EXTENT.map(f64::from);
    let focal = focal_pixels();
    POSES[phase_index].map(|triangle| {
        triangle.map(|point| {
            let [x, y, z] = point.map(f64::from);
            let w = f64::from(EYE[2]) - z;
            assert!(NEAR < w && w < FAR);
            [
                width / 2. + focal * x / w,
                height / 2. - focal * y / w,
                depth_ndc(w),
            ]
        })
    })
}

fn sub(a: Point3, b: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot(a: Point3, b: Point3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point3, b: Point3) -> Point3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn pixel_ray([x, y]: [u32; 2]) -> Point3 {
    let [width, height] = EXTENT.map(f64::from);
    let focal = focal_pixels();
    // View is down world -Z with world +Y up. The unnormalized direction
    // makes the hit parameter also the forward distance from the camera.
    [
        (f64::from(x) + 0.5 - width / 2.) / focal,
        (height / 2. - f64::from(y) - 0.5) / focal,
        -1.,
    ]
}

fn intersect(ray: Point3, triangle: Triangle) -> Option<f64> {
    // World-space, double-sided Möller–Trumbore ray/triangle intersection.
    let [a, b, c] = triangle.map(|point| point.map(f64::from));
    let side1 = sub(b, a);
    let side2 = sub(c, a);
    let perpendicular = cross(ray, side2);
    let determinant = dot(side1, perpendicular);
    if determinant.abs() < 1e-12 {
        return None;
    }
    let from_vertex = sub(EYE.map(f64::from), a);
    let u = dot(from_vertex, perpendicular) / determinant;
    let normal = cross(from_vertex, side1);
    let v = dot(ray, normal) / determinant;
    let distance = dot(side2, normal) / determinant;
    (u >= 0. && v >= 0. && u + v <= 1. && NEAR < distance && distance < FAR).then_some(distance)
}

fn hits(phase: usize, pixel: [u32; 2]) -> [Option<f64>; 2] {
    POSES[phase].map(|triangle| intersect(pixel_ray(pixel), triangle))
}

fn visible(hits: [Option<f64>; 2]) -> Option<Surface> {
    match hits {
        [None, None] => Some(Clear),
        [Some(_), None] => Some(Red),
        [None, Some(_)] => Some(Blue),
        [Some(red), Some(blue)] => match red.partial_cmp(&blue).unwrap() {
            Ordering::Less => Some(Red),
            Ordering::Greater => Some(Blue),
            Ordering::Equal => None,
        },
    }
}

fn edge_margin(projected: [[Point3; 3]; 2], [x, y]: [u32; 2]) -> f64 {
    let [x, y] = [f64::from(x) + 0.5, f64::from(y) + 0.5];
    projected
        .into_iter()
        .flat_map(|[a, b, c]| [(a, b), (b, c), (c, a)])
        .map(|(from, to)| {
            let [dx, dy, _] = sub(to, from);
            let cross = dx * (y - from[1]) - dy * (x - from[0]);
            cross.abs() / dx.hypot(dy)
        })
        .fold(f64::INFINITY, f64::min)
}

fn patch_pixels([cx, cy]: [u32; 2]) -> impl Iterator<Item = [u32; 2]> {
    (cy - PATCH_RADIUS..=cy + PATCH_RADIUS)
        .flat_map(move |y| (cx - PATCH_RADIUS..=cx + PATCH_RADIUS).map(move |x| [x, y]))
}

pub(super) fn controls() -> [Control; 5] {
    let projected = [projected_triangles(0), projected_triangles(1)];
    SITES.map(|site| {
        let mut minimum_edge_margin_px = f64::INFINITY;
        let mut minimum_depth_margin_ndc = None;
        for (phase, triangles) in projected.into_iter().enumerate() {
            for pixel in patch_pixels(site.center) {
                let hits = hits(phase, pixel);
                assert_eq!(
                    hits.iter().flatten().count(),
                    site.hit_count,
                    "{} {pixel:?}",
                    site.label
                );
                assert_eq!(
                    visible(hits),
                    Some(site.expected[phase]),
                    "{} {pixel:?}",
                    site.label
                );
                minimum_edge_margin_px = minimum_edge_margin_px.min(edge_margin(triangles, pixel));
                if let [Some(red), Some(blue)] = hits {
                    let gap = (depth_ndc(red) - depth_ndc(blue)).abs();
                    minimum_depth_margin_ndc =
                        Some(minimum_depth_margin_ndc.map_or(gap, |old: f64| old.min(gap)));
                }
            }
        }
        assert!(minimum_edge_margin_px >= MIN_EDGE_PX, "{}", site.label);
        if let Some(gap) = minimum_depth_margin_ndc {
            assert!(gap >= MIN_DEPTH_NDC, "{} depth gap {gap}", site.label);
        }
        Control {
            label: site.label,
            center: site.center,
            expected: site.expected.map(Surface::rgba),
            rgb_tolerance: site.expected.map(Surface::rgb_tolerance),
            minimum_edge_margin_px,
            minimum_depth_margin_ndc,
            center_depths_ndc: [0, 1]
                .map(|phase| hits(phase, site.center).map(|hit| hit.map(depth_ndc))),
        }
    })
}

#[test]
fn both_shared_patches_reject_stale_pose_and_painter_order() {
    controls();
    // At every shared pixel, both triangles hit in both poses. The stale
    // result and each of the two forced draw orders must fail comparison.
    for (phase, expected_pair) in [[Red, Blue], [Blue, Red]].into_iter().enumerate() {
        for fixed_order in [[0, 1], [1, 0]] {
            let mut mismatches = 0;
            for (center, expected) in [[59, 73], [100, 73]].into_iter().zip(expected_pair) {
                for pixel in patch_pixels(center) {
                    let sample = hits(phase, pixel);
                    assert!(sample.iter().all(Option::is_some));
                    assert_eq!(visible(sample), Some(expected));
                    let stale = hits(1 - phase, pixel);
                    assert!(stale.iter().all(Option::is_some));
                    assert_ne!(visible(stale), Some(expected));
                    let painter_winner = fixed_order
                        .into_iter()
                        .filter(|&mesh| sample[mesh].is_some())
                        .map(|mesh| [Red, Blue][mesh])
                        .next_back()
                        .unwrap();
                    mismatches += usize::from(painter_winner != expected);
                }
            }
            assert_eq!(mismatches, 9);
        }
    }
}

#[test]
fn equal_depth_has_no_reference_winner() {
    // The center ray reaches both planes at the same point on the intersection.
    let overlap = POSES[0].map(|triangle| intersect([0., 0., -1.], triangle));
    assert_eq!(overlap, [Some(6.); 2]);
    assert_eq!(visible(overlap), None);
}
