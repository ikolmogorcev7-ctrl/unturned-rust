//! Scalar perspective and raster reference for the authored GPU-020 fixture.

use serde::Serialize;

pub(super) const EXTENT: [u32; 2] = [160, 120];
pub(super) const POSITIONS: [[f32; 3]; 3] = [
    [-1.75, -1.35, 1.15],
    [2.05, -1.05, -1.1],
    [-0.65, 1.75, -2.0],
];
pub(super) const UV: [[f32; 2]; 3] = [[0.07, 0.12], [0.92, 0.2], [0.26, 0.91]];
pub(super) const TEXTURE_SIZE: [u32; 2] = [6, 4];

// Top-first rows. Red encodes the column, green the row and blue both.
// Each cell has a distinct sRGB color, with no alpha or channel ambiguity.
pub(super) const TEXELS: [[u8; 4]; 24] = {
    let mut texels = [[0; 4]; 24];
    let mut i = 0;
    while i < texels.len() {
        let x = (i % 6) as u8;
        let y = (i / 6) as u8;
        texels[i] = [30 + 38 * x, 36 + 51 * y, 17 + 11 * x + 37 * y, 255];
        i += 1;
    }
    texels
};

#[derive(Clone, Copy)]
pub(super) struct Phase {
    pub(super) label: &'static str,
    pub(super) eye: [f32; 3],
    pub(super) target: [f32; 3],
}

const A: Phase = Phase {
    label: "A",
    eye: [-1.3, 1.2, 4.7],
    target: [0., 0., -0.2],
};

pub(super) const PHASES: [Phase; 3] = [
    A,
    Phase {
        label: "B",
        eye: [1.5, -1.7, 4.5],
        ..A
    },
    Phase {
        label: "return-A",
        ..A
    },
];

type Point3 = [f64; 3];
type Texel = [u32; 2];

#[derive(Clone, Copy)]
struct ProjectedVertex {
    pixel: [f64; 2],
    depth_ndc: f64,
    clip_w: f64,
}

fn sub(a: Point3, b: Point3) -> Point3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

fn cross(a: Point3, b: Point3) -> Point3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(vector: Point3) -> Point3 {
    let norm = dot(vector, vector).sqrt();
    assert!(norm.is_finite() && norm > 0.);
    vector.map(|component| component / norm)
}

fn project(
    points: [Point3; 3],
    eye: Point3,
    target: Point3,
    extent: [u32; 2],
    vertical_fov_degrees: f64,
    [near, far]: [f64; 2],
) -> [ProjectedVertex; 3] {
    let forward = unit(sub(target, eye));
    let right = unit(cross(forward, [0., 1., 0.]));
    let up = cross(right, forward);
    let [width, height] = extent.map(f64::from);
    let focal_pixels = height / (2. * (vertical_fov_degrees.to_radians() / 2.).tan());
    points.map(|point| {
        let view = sub(point, eye);
        let clip_w = dot(view, forward);
        assert!(near < clip_w && clip_w < far);
        ProjectedVertex {
            pixel: [
                width / 2. + focal_pixels * dot(view, right) / clip_w,
                height / 2. - focal_pixels * dot(view, up) / clip_w,
            ],
            depth_ndc: far / (far - near) - far * near / ((far - near) * clip_w),
            clip_w,
        }
    })
}

fn edge(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

struct Fragment {
    uv: [f64; 2],
    affine_uv: [f64; 2],
    depth_ndc: f64,
}

struct PixelSample {
    fragment: Option<Fragment>,
    edge_margin_px: f64,
}

fn sample_pixel(
    vertices: [ProjectedVertex; 3],
    uv: [[f64; 2]; 3],
    [x, y]: [u32; 2],
) -> PixelSample {
    let pixel = [f64::from(x) + 0.5, f64::from(y) + 0.5];
    let [a, b, c] = vertices.map(|v| v.pixel);
    let area = edge(a, b, c);
    assert!(area.is_finite() && area != 0.);
    let edges = [(b, c), (c, a), (a, b)].map(|(start, end)| {
        let signed_area = edge(start, end, pixel);
        let length = (end[0] - start[0]).hypot(end[1] - start[1]);
        (signed_area / area, signed_area.abs() / length)
    });
    let edge_margin_px = edges
        .iter()
        .map(|test| test.1)
        .fold(f64::INFINITY, f64::min);
    let barycentric = edges.map(|test| test.0);
    let fragment = barycentric.iter().all(|weight| *weight > 0.).then(|| {
        let reciprocal_w = vertices.map(|v| v.clip_w.recip());
        let numerator_weights = std::array::from_fn(|i| barycentric[i] * reciprocal_w[i]);
        let denominator = dot(barycentric, reciprocal_w);
        let uv_columns = [uv.map(|pair| pair[0]), uv.map(|pair| pair[1])];
        Fragment {
            uv: uv_columns.map(|values| dot(numerator_weights, values) / denominator),
            affine_uv: uv_columns.map(|values| dot(barycentric, values)),
            // Vulkan interpolates already divided Z in screen space.
            depth_ndc: dot(barycentric, vertices.map(|v| v.depth_ndc)),
        }
    });
    PixelSample {
        fragment,
        edge_margin_px,
    }
}

fn nearest_clamped(uv: [f64; 2], size: [u32; 2]) -> Texel {
    std::array::from_fn(|i| {
        (uv[i] * f64::from(size[i]))
            .floor()
            .clamp(0., f64::from(size[i] - 1)) as u32
    })
}

fn texel_boundary_margin(uv: [f64; 2], size: [u32; 2]) -> f64 {
    let grid = std::array::from_fn::<_, 2, _>(|i| uv[i] * f64::from(size[i]));
    let [u, v] = grid.map(|value| (value - value.round()).abs());
    u.min(v)
}

fn fixture_projection(phase_index: usize, extent: [u32; 2]) -> [ProjectedVertex; 3] {
    let phase = PHASES[phase_index];
    project(
        POSITIONS.map(|p| p.map(f64::from)),
        phase.eye.map(f64::from),
        phase.target.map(f64::from),
        extent,
        65.,
        [0.05, 300.],
    )
}

/// Per vertex: pixel X, pixel Y, NDC depth and clip W.
pub(super) fn projected_vertices(phase_index: usize, extent: [u32; 2]) -> [[f64; 4]; 3] {
    fixture_projection(phase_index, extent).map(|v| [v.pixel[0], v.pixel[1], v.depth_ndc, v.clip_w])
}

#[derive(Serialize)]
pub(super) struct ControlPhase {
    pub(super) expected_rgba: [u8; 4],
    pub(super) rgb_tolerance: u8,
    pub(super) texel: Option<Texel>,
    pub(super) uv: Option<[f64; 2]>,
    pub(super) depth_ndc: Option<f64>,
    pub(super) minimum_edge_margin_px: f64,
    pub(super) minimum_texel_boundary_margin: Option<f64>,
}

#[derive(Serialize)]
pub(super) struct Control {
    pub(super) label: &'static str,
    pub(super) center: [u32; 2],
    pub(super) phases: [ControlPhase; 3],
}

pub(super) const PATCH_RADIUS: u32 = 1;
const MIN_EDGE_PX: f64 = 2.5;
const MIN_TEXEL_MARGIN: f64 = 0.125;
const CLEAR_RGBA: [u8; 4] = [162, 203, 230, 255];
type ControlSite = (&'static str, [u32; 2], [Option<Texel>; 2]);
const SITES: [ControlSite; 7] = [
    ("clear", [2, 2], [None; 2]),
    ("perspective A", [78, 67], [Some([2, 1]); 2]),
    ("perspective and orientation", [67, 64], [Some([1, 1]); 2]),
    ("camera change", [85, 58], [Some([3, 1]), Some([2, 2])]),
    ("first row A", [62, 88], [Some([1, 0]), None]),
    ("third row A", [63, 47], [Some([1, 2]), None]),
    ("first column A", [52, 94], [Some([0, 0]), None]),
];

pub(super) fn controls(extent: [u32; 2]) -> [Control; 7] {
    assert_eq!(
        extent, EXTENT,
        "fixed control pixels need the authored extent"
    );
    let views = std::array::from_fn::<_, 3, _>(|i| fixture_projection(i, extent));
    let uv = UV.map(|pair| pair.map(f64::from));
    SITES.map(|(label, center, [a, b])| {
        let phases = std::array::from_fn(|i| {
            let texel = [a, b, a][i];
            let [cx, cy] = center;
            let mut minimum_edge_margin_px = f64::INFINITY;
            let mut minimum_texel_boundary_margin = None;
            for y in cy - PATCH_RADIUS..=cy + PATCH_RADIUS {
                for x in cx - PATCH_RADIUS..=cx + PATCH_RADIUS {
                    let sample = sample_pixel(views[i], uv, [x, y]);
                    let found_texel = sample
                        .fragment
                        .as_ref()
                        .map(|f| nearest_clamped(f.uv, TEXTURE_SIZE));
                    assert_eq!(found_texel, texel, "{label}, phase {i}, pixel [{x},{y}]");
                    minimum_edge_margin_px = minimum_edge_margin_px.min(sample.edge_margin_px);
                    if let Some(fragment) = sample.fragment {
                        assert!(0. < fragment.depth_ndc && fragment.depth_ndc < 1.);
                        let margin = texel_boundary_margin(fragment.uv, TEXTURE_SIZE);
                        minimum_texel_boundary_margin = Some(
                            minimum_texel_boundary_margin
                                .map_or(margin, |old: f64| old.min(margin)),
                        );
                    }
                }
            }
            assert!(minimum_edge_margin_px >= MIN_EDGE_PX);
            assert!(minimum_texel_boundary_margin.is_none_or(|margin| margin >= MIN_TEXEL_MARGIN));
            let fragment = sample_pixel(views[i], uv, center).fragment;
            // Nearest fetch, sRGB decode, multiplication by a unit linear tint
            // and sRGB encode compose to the authored RGB byte (with tolerance).
            let expected_rgba = texel.map_or(CLEAR_RGBA, |[x, y]| {
                TEXELS[(y * TEXTURE_SIZE[0] + x) as usize]
            });
            ControlPhase {
                expected_rgba,
                rgb_tolerance: if texel.is_some() { 2 } else { 1 },
                texel,
                uv: fragment.as_ref().map(|f| f.uv),
                depth_ndc: fragment.map(|f| f.depth_ndc),
                minimum_edge_margin_px,
                minimum_texel_boundary_margin,
            }
        });
        Control {
            label,
            center,
            phases,
        }
    })
}

#[test]
fn authored_surface_has_stable_cells_and_depth_in_both_views() {
    let controls = controls(EXTENT);
    let center = &controls[2].phases;
    assert_eq!(center[0].expected_rgba, [68, 87, 65, 255]);
    assert_eq!(center[1].expected_rgba, [68, 87, 65, 255]);
    assert_eq!(center[0].uv, center[2].uv);
    for (phase_index, [expect_u, expect_v, expect_depth]) in [
        [
            0.289_870_197_527_020_7,
            0.402_413_568_105_040_03,
            0.990_581_521_971_569_2,
        ],
        [
            0.258_240_453_023_721_5,
            0.426_686_490_852_953_9,
            0.991_122_304_962_572,
        ],
    ]
    .into_iter()
    .enumerate()
    {
        let projection = fixture_projection(phase_index, EXTENT);
        let [a, b, c] = projection.map(|p| p.pixel);
        assert!(edge(a, b, c) < -100., "CCW in the camera-facing view");
        let depths = projection.map(|p| p.clip_w);
        let nearest = depths.into_iter().fold(f64::INFINITY, f64::min);
        let furthest = depths.into_iter().fold(0., f64::max);
        assert!(furthest / nearest > 1.75);
        let [u, v] = center[phase_index].uv.unwrap();
        let depth = center[phase_index].depth_ndc.unwrap();
        // Independent scalar calculation performed before any Vulkan capture.
        assert!((u - expect_u).abs() < 1e-12);
        assert!((v - expect_v).abs() < 1e-12);
        assert!((depth - expect_depth).abs() < 1e-12);
    }
    // The texture addresses normalized coordinates with clamp on each axis.
    assert_eq!(nearest_clamped([-0.25, 1.25], TEXTURE_SIZE), [0, 3]);
    assert_eq!(nearest_clamped([1.25, -0.25], TEXTURE_SIZE), [5, 0]);
}

#[test]
fn perspective_orientation_and_axis_mutations_change_the_sampled_texel() {
    let uv = UV.map(|pair| pair.map(f64::from));
    for phase in 0..2 {
        let vertices = fixture_projection(phase, EXTENT);
        for y in 63..=65 {
            for x in 66..=68 {
                let fragment = sample_pixel(vertices, uv, [x, y]).fragment.unwrap();
                let [u, v] = fragment.uv;
                let correct = [1, 1];
                assert_eq!(nearest_clamped(fragment.uv, TEXTURE_SIZE), correct);
                for (name, wrong) in [
                    ("screen-affine UV", fragment.affine_uv),
                    ("flipped V", [u, 1. - v]),
                    ("swapped U/V", [v, u]),
                ] {
                    assert_ne!(
                        nearest_clamped(wrong, TEXTURE_SIZE),
                        correct,
                        "{name}, phase {phase}, pixel [{x},{y}]"
                    );
                }
            }
        }
    }
}

#[test]
fn stale_camera_selects_a_different_texel_at_the_same_covered_pixels() {
    let [a, b] = [0, 1].map(|i| fixture_projection(i, EXTENT));
    let uv = UV.map(|pair| pair.map(f64::from));
    for y in 57..=59 {
        for x in 84..=86 {
            let stale = sample_pixel(a, uv, [x, y]).fragment.unwrap();
            let active = sample_pixel(b, uv, [x, y]).fragment.unwrap();
            assert_eq!(nearest_clamped(stale.uv, TEXTURE_SIZE), [3, 1]);
            assert_eq!(nearest_clamped(active.uv, TEXTURE_SIZE), [2, 2]);
        }
    }
}
