//! Bounded, immutable heightfield shared by the CPU controller and presentation.
//!
//! This is the native cache's triangulation, not a claim that Unity's terrain
//! collider uses the same diagonal. Samples are world Y in metres, stored with
//! X varying fastest. Every cell is split along its minimum-X/Z to maximum-X/Z
//! diagonal; `cell_triangles` is the authoritative presentation topology.

use crate::collision::{Capsule, sweep_capsule_triangle};
use crate::{PLAYER_HEIGHT, POSITION_LIMITS};
use std::fmt;

pub const MAX_HEIGHT_SAMPLES: usize = 1_048_576;
/// Keeps a standing player's footprint query to at most 5 by 5 grid cells.
pub const MIN_HEIGHT_SPACING: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainSupport {
    /// Lowest nonpenetrating foot height for the rounded lower hemisphere.
    pub height: f32,
    /// Radial contact normal of the lower sphere, including edges/ridges.
    pub normal: [f64; 3],
    /// Plane normal of the contacted authoritative heightfield triangle.
    pub surface_normal: [f64; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeightField {
    origin: [f32; 2],
    spacing: f32,
    dimensions: [usize; 2],
    heights: Vec<f32>,
    maximum: [f32; 2],
    minimum_height: f32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HeightFieldError(pub &'static str);

impl fmt::Display for HeightFieldError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid heightfield: {}", self.0)
    }
}

impl std::error::Error for HeightFieldError {}

impl HeightField {
    /// Validates the complete grid before it can enter simulation or rendering.
    /// The caller bounds its input allocation; this constructor takes ownership
    /// without copying. A patch must span at least a metre on each axis so a
    /// standing controller's complete 0.8 metre footprint fits within it.
    pub fn new(
        origin: [f32; 2],
        spacing: f32,
        dimensions: [usize; 2],
        heights: Vec<f32>,
    ) -> Result<Self, HeightFieldError> {
        if dimensions.iter().any(|size| *size < 2) {
            return Err(HeightFieldError("at least two samples per axis required"));
        }
        let count = dimensions[0]
            .checked_mul(dimensions[1])
            .filter(|count| *count <= MAX_HEIGHT_SAMPLES)
            .ok_or(HeightFieldError("sample budget exceeded"))?;
        if count != heights.len() {
            return Err(HeightFieldError("sample count does not match dimensions"));
        }
        if !spacing.is_finite() || spacing < MIN_HEIGHT_SPACING {
            return Err(HeightFieldError(
                "spacing must be finite and at least 0.25m",
            ));
        }
        let mut maximum = [0.0; 2];
        for axis in 0..2 {
            let limit = POSITION_LIMITS[axis * 2];
            let span = (dimensions[axis] - 1) as f64 * f64::from(spacing);
            let end = f64::from(origin[axis]) + span;
            if !origin[axis].is_finite()
                || origin[axis] < -limit
                || span < 1.0
                || end > f64::from(limit)
            {
                return Err(HeightFieldError(
                    "horizontal bounds exceed world or are too small",
                ));
            }
            maximum[axis] = end as f32;
        }
        let mut minimum_height = f32::INFINITY;
        for &height in &heights {
            if !height.is_finite()
                || height < -POSITION_LIMITS[1]
                || height > POSITION_LIMITS[1] - PLAYER_HEIGHT
            {
                return Err(HeightFieldError("non-finite or out-of-world height"));
            }
            minimum_height = minimum_height.min(height);
        }
        Ok(Self {
            origin,
            spacing,
            dimensions,
            heights,
            maximum,
            minimum_height,
        })
    }

    pub(crate) fn minimum_height(&self) -> f32 {
        self.minimum_height
    }

    pub fn origin(&self) -> [f32; 2] {
        self.origin
    }

    pub fn spacing(&self) -> f32 {
        self.spacing
    }

    /// `[columns along X, rows along Z]`.
    pub fn dimensions(&self) -> [usize; 2] {
        self.dimensions
    }

    pub fn heights(&self) -> &[f32] {
        &self.heights
    }

    /// Inclusive world X/Z bounds.
    pub fn bounds(&self) -> ([f32; 2], [f32; 2]) {
        (self.origin, self.maximum)
    }

    pub fn vertex(&self, x: usize, z: usize) -> Option<[f32; 3]> {
        if x >= self.dimensions[0] || z >= self.dimensions[1] {
            return None;
        }
        Some([
            self.axis_coordinate(0, x),
            self.heights[z * self.dimensions[0] + x],
            self.axis_coordinate(1, z),
        ])
    }

    /// Upward winding in right-handed X/Y/Z coordinates. The renderer must use
    /// these same triangles rather than bilinear interpolation or another split.
    pub fn cell_triangles(&self, x: usize, z: usize) -> Option<[[[f32; 3]; 3]; 2]> {
        if x >= self.dimensions[0] - 1 || z >= self.dimensions[1] - 1 {
            return None;
        }
        let p00 = self.vertex(x, z)?;
        let p01 = self.vertex(x, z + 1)?;
        let p11 = self.vertex(x + 1, z + 1)?;
        let p10 = self.vertex(x + 1, z)?;
        Some([[p00, p01, p11], [p00, p11, p10]])
    }

    /// Exact piecewise planar height, including the last row/column. Returns
    /// `None` outside this patch; no implicit infinite ground is introduced.
    pub fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        let grid = self.grid_point([x, z])?;
        let cell: [usize; 2] = std::array::from_fn(|axis| {
            (grid[axis].floor() as usize).min(self.dimensions[axis] - 2)
        });
        Some(self.cell_height(cell, [grid[0] - cell[0] as f64, grid[1] - cell[1] as f64]) as f32)
    }

    /// Maximum of the triangle surface under an inclusive world X/Z rectangle.
    /// The rectangle must fit in the patch. Evaluates clipped triangle vertices,
    /// including diagonal intersections; corner-only sampling misses ridges.
    /// A fixed query budget prevents a very large rectangle becoming tick work.
    /// The returned f32 rounds upwards so a box on this plane cannot penetrate.
    pub fn max_height_in_rect(&self, min: [f32; 2], max: [f32; 2]) -> Option<f32> {
        if min[0] > max[0] || min[1] > max[1] {
            return None;
        }
        let lower = self.grid_point(min)?;
        let upper = self.grid_point(max)?;
        let first: [usize; 2] = std::array::from_fn(|axis| {
            (lower[axis].floor() as usize).min(self.dimensions[axis] - 2)
        });
        let last: [usize; 2] = std::array::from_fn(|axis| {
            (upper[axis].floor() as usize).min(self.dimensions[axis] - 2)
        });
        if (last[0] - first[0] + 1).checked_mul(last[1] - first[1] + 1)? > 4096 {
            return None;
        }
        let mut highest = f64::NEG_INFINITY;
        for z in first[1]..=last[1] {
            for x in first[0]..=last[0] {
                let low = [
                    (lower[0] - x as f64).max(0.0),
                    (lower[1] - z as f64).max(0.0),
                ];
                let high = [
                    (upper[0] - x as f64).min(1.0),
                    (upper[1] - z as f64).min(1.0),
                ];
                for u in [low[0], high[0]] {
                    for v in [low[1], high[1]] {
                        highest = highest.max(self.cell_height([x, z], [u, v]));
                    }
                }
                // The diagonal cuts the rectangle in a segment [start, end].
                // Its endpoints are the remaining vertices of the two clipped
                // triangles; no heap allocation or polygon clipping is needed.
                let start = low[0].max(low[1]);
                let end = high[0].min(high[1]);
                if start <= end {
                    for value in [start, end] {
                        highest = highest.max(self.cell_height([x, z], [value, value]));
                    }
                }
            }
        }
        Some(outward_above(highest))
    }

    /// Exact rounded-foot support against local rendered cell triangles. The
    /// rectangular maximum only bounds the initial sweep height; it is never
    /// assigned as the support height. A capsule's lower hemisphere is enough
    /// for a heightfield without overhangs, including its prone-sphere stance.
    /// The complete circular footprint must fit in the bounded patch.
    /// No per-query allocation or BVH construction is performed.
    pub fn capsule_support(&self, center: [f32; 2], radius: f32) -> Option<TerrainSupport> {
        if !radius.is_finite() || radius < 0.000001 {
            return None;
        }
        let min = center.map(|value| outward_below(f64::from(value) - f64::from(radius)));
        let max = center.map(|value| outward_above(f64::from(value) + f64::from(radius)));
        let lower = self.grid_point(min)?;
        let upper = self.grid_point(max)?;
        let first: [usize; 2] = std::array::from_fn(|axis| {
            (lower[axis].floor() as usize).min(self.dimensions[axis] - 2)
        });
        let last: [usize; 2] = std::array::from_fn(|axis| {
            (upper[axis].floor() as usize).min(self.dimensions[axis] - 2)
        });
        if (last[0] - first[0] + 1).checked_mul(last[1] - first[1] + 1)? > 4096 {
            return None;
        }
        let ceiling = f64::from(self.max_height_in_rect(min, max)?) + 0.001;
        let floor = f64::from(self.height_at(center[0], center[1])?) - 0.001;
        let distance = ceiling - floor;
        let radius = f64::from(radius);
        let sphere = Capsule::new(
            [f64::from(center[0]), ceiling, f64::from(center[1])],
            2.0 * radius,
            radius,
        )
        .ok()?;
        let delta = [0.0, -distance, 0.0];
        let mut nearest = None;
        for z in first[1]..=last[1] {
            for x in first[0]..=last[0] {
                for triangle in self.cell_triangles(x, z)? {
                    if let Some(hit) = sweep_capsule_triangle(&sphere, &triangle, delta)
                        && nearest
                            .as_ref()
                            .is_none_or(|old: &crate::collision::SweepHit| {
                                hit.fraction < old.fraction
                                    || (hit.fraction == old.fraction
                                        && hit.surface_normal[1] > old.surface_normal[1])
                            })
                    {
                        nearest = Some(hit);
                    }
                }
            }
        }
        let hit = nearest?;
        Some(TerrainSupport {
            // The point directly below the center is part of the footprint.
            // This analytic lower bound also preserves exact flat elevations
            // when subtracting the sweep distance incurs f64 cancellation.
            height: outward_above(ceiling - distance * hit.fraction)
                .max(self.height_at(center[0], center[1])?),
            normal: hit.normal,
            surface_normal: hit.surface_normal,
        })
    }

    fn grid_point(&self, point: [f32; 2]) -> Option<[f64; 2]> {
        if (0..2).any(|axis| {
            !point[axis].is_finite()
                || point[axis] < self.origin[axis]
                || point[axis] > self.maximum[axis]
        }) {
            return None;
        }
        Some(std::array::from_fn(|axis| {
            let approximate =
                (f64::from(point[axis]) - f64::from(self.origin[axis])) / f64::from(self.spacing);
            let mut cell = (approximate.floor() as usize).min(self.dimensions[axis] - 2);
            // Vertex positions are f32, including at a distant world origin.
            // Locate/interpolate those actual rendered coordinates, so even a
            // spacing that is not exactly representable shares the same plane.
            while cell > 0 && point[axis] < self.axis_coordinate(axis, cell) {
                cell -= 1;
            }
            while cell < self.dimensions[axis] - 2
                && point[axis] > self.axis_coordinate(axis, cell + 1)
            {
                cell += 1;
            }
            let low = f64::from(self.axis_coordinate(axis, cell));
            let high = f64::from(self.axis_coordinate(axis, cell + 1));
            cell as f64 + (f64::from(point[axis]) - low) / (high - low)
        }))
    }

    fn axis_coordinate(&self, axis: usize, index: usize) -> f32 {
        (f64::from(self.origin[axis]) + index as f64 * f64::from(self.spacing)) as f32
    }

    fn cell_height(&self, [x, z]: [usize; 2], [u, v]: [f64; 2]) -> f64 {
        let width = self.dimensions[0];
        let a = f64::from(self.heights[z * width + x]);
        let b = f64::from(self.heights[z * width + x + 1]);
        let c = f64::from(self.heights[(z + 1) * width + x]);
        let d = f64::from(self.heights[(z + 1) * width + x + 1]);
        if v >= u {
            a + (d - c) * u + (c - a) * v
        } else {
            a + (b - a) * u + (d - b) * v
        }
    }
}

fn outward_above(value: f64) -> f32 {
    let rounded = value as f32;
    if f64::from(rounded) < value {
        rounded.next_up()
    } else {
        rounded
    }
}

fn outward_below(value: f64) -> f32 {
    let rounded = value as f32;
    if f64::from(rounded) > value {
        rounded.next_down()
    } else {
        rounded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_support_matches_analytic_rotated_planes_and_f32_world_coordinates() {
        for origin in [[0.0, 0.0], [-3000.125, 1000.3], [3000.125, -1000.3]] {
            for gradient in [[0.0_f32, 0.0], [0.25, 0.0], [-0.5, 0.25], [0.5, -0.5]] {
                let heights = (0..4)
                    .flat_map(|z| {
                        (0..4).map(move |x| 10.0 + gradient[0] * x as f32 + gradient[1] * z as f32)
                    })
                    .collect();
                let field = HeightField::new(origin, 1.0, [4, 4], heights).unwrap();
                let center = [origin[0] + 1.25, origin[1] + 1.25];
                let radius = 0.4_f32;
                let support = field.capsule_support(center, radius).unwrap();
                let expected = f64::from(field.height_at(center[0], center[1]).unwrap())
                    + f64::from(radius)
                        * ((1.0 + f64::from(gradient[0]).powi(2) + f64::from(gradient[1]).powi(2))
                            .sqrt()
                            - 1.0);
                assert!(
                    (f64::from(support.height) - expected).abs() < 0.00001,
                    "origin {origin:?} gradient {gradient:?}: {support:?}, expected {expected}"
                );
                let mut triangles = Vec::new();
                for z in 0..3 {
                    for x in 0..3 {
                        triangles.extend(field.cell_triangles(x, z).unwrap())
                    }
                }
                let scene = crate::collision::StaticTriangleScene::new(triangles).unwrap();
                let sphere = Capsule::new(
                    [
                        f64::from(center[0]),
                        f64::from(support.height),
                        f64::from(center[1]),
                    ],
                    0.8_f64,
                    0.4_f64,
                )
                .unwrap();
                assert!(scene.first_overlap_capsule(&sphere).is_none());
                assert!(
                    (support.normal[1]
                        - (1.0 + f64::from(gradient[0]).powi(2) + f64::from(gradient[1]).powi(2))
                            .sqrt()
                            .recip())
                    .abs()
                        < 0.00001
                );
            }
        }
    }

    #[test]
    fn rounded_support_ignores_square_corner_peaks_and_matches_complete_triangle_scene() {
        let mut heights = vec![0.0; 81];
        heights[4 * 9 + 4] = 3.0;
        let field = HeightField::new([0.0; 2], 0.25, [9, 9], heights).unwrap();
        let center = [0.6; 2];
        let radius = 0.4_f32;
        let support = field.capsule_support(center, radius).unwrap();
        let square = field.max_height_in_rect([0.2; 2], [1.0; 2]).unwrap();
        assert!(support.height < square - 0.2);
        let mut triangles = Vec::new();
        for z in 0..8 {
            for x in 0..8 {
                triangles.extend(field.cell_triangles(x, z).unwrap())
            }
        }
        let scene = crate::collision::StaticTriangleScene::new(triangles).unwrap();
        let sphere = Capsule::new(
            [f64::from(center[0]), 4.0, f64::from(center[1])],
            2.0 * f64::from(radius),
            f64::from(radius),
        )
        .unwrap();
        let hit = scene.sweep_capsule(&sphere, [0.0, -4.0, 0.0]).unwrap();
        assert!((f64::from(support.height) - (4.0 - 4.0 * hit.fraction)).abs() < 0.00001);
        let resting = sphere
            .with_feet([
                f64::from(center[0]),
                f64::from(support.height),
                f64::from(center[1]),
            ])
            .unwrap();
        assert!(scene.first_overlap_capsule(&resting).is_none());
        assert!(support.normal[1] > 0.0);
    }

    #[test]
    fn rounded_support_preserves_flat_zero_and_rejects_unbounded_or_outside_queries() {
        let field = HeightField::new([0.0; 2], 1.0, [3, 3], vec![0.0; 9]).unwrap();
        assert_eq!(field.capsule_support([1.0; 2], 0.4).unwrap().height, 0.0);
        for (center, radius) in [
            ([0.0; 2], 0.4),
            ([1.0; 2], 0.0),
            ([f32::NAN, 1.0], 0.4),
            ([1.0; 2], f32::INFINITY),
        ] {
            assert!(field.capsule_support(center, radius).is_none());
        }
    }

    #[test]
    fn grid_validation_rejects_bad_dimensions_coordinates_and_samples() {
        assert!(HeightField::new([0.0; 2], 1.0, [2, 2], vec![0.0; 4]).is_ok());
        for (origin, spacing, dimensions, heights) in [
            ([0.0; 2], 1.0, [usize::MAX, 2], vec![]),
            ([0.0; 2], 1.0, [1, 2], vec![0.0; 2]),
            ([0.0; 2], 1.0, [2, 2], vec![0.0; 3]),
            ([0.0; 2], 0.0, [2, 2], vec![0.0; 4]),
            ([0.0; 2], f32::NAN, [2, 2], vec![0.0; 4]),
            ([f32::NAN, 0.0], 1.0, [2, 2], vec![0.0; 4]),
            ([4095.0, 0.0], 1.0, [2, 2], vec![0.0; 4]),
            ([0.0; 2], 1.0, [2, 2], vec![f32::INFINITY; 4]),
            ([0.0; 2], 1.0, [2, 2], vec![1024.0; 4]),
            ([0.0; 2], 0.25, [2, 2], vec![0.0; 4]),
        ] {
            assert!(HeightField::new(origin, spacing, dimensions, heights).is_err());
        }
    }

    #[test]
    fn triangle_height_is_not_bilinear_and_matches_both_faces() {
        let field = HeightField::new([10.0, -4.0], 4.0, [2, 2], vec![0.0, 0.0, 0.0, 4.0]).unwrap();
        assert_eq!(field.height_at(11.0, -1.0), Some(1.0));
        assert_eq!(field.height_at(13.0, -3.0), Some(1.0));
        assert_eq!(field.height_at(12.0, -2.0), Some(2.0));
        assert_eq!(field.height_at(14.0, 0.0), Some(4.0));
        assert_eq!(field.height_at(10.0, -4.0), Some(0.0));
        assert_eq!(field.height_at(10.0_f32.next_down(), -4.0), None);
        assert_eq!(field.height_at(14.0_f32.next_up(), 0.0), None);
        assert_eq!(field.height_at(f32::NAN, 0.0), None);
        assert_eq!(field.vertex(1, 1), Some([14.0, 4.0, 0.0]));
        assert_eq!(field.cell_triangles(1, 0), None);
        let triangles = field.cell_triangles(0, 0).unwrap();
        for [a, b, c] in triangles {
            let ab = [b[0] - a[0], b[2] - a[2]];
            let ac = [c[0] - a[0], c[2] - a[2]];
            assert!(ab[1] * ac[0] - ab[0] * ac[1] > 0.0);
        }
    }

    #[test]
    fn footprint_checks_internal_ridge_and_grid_vertices_not_only_corners() {
        let ridge = HeightField::new([0.0; 2], 4.0, [2, 2], vec![2.0, 0.0, 0.0, 2.0]).unwrap();
        assert_eq!(ridge.max_height_in_rect([1.0, 0.0], [3.0, 4.0]), Some(2.0));
        let hill = HeightField::new(
            [0.0; 2],
            1.0,
            [3, 3],
            vec![0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0],
        )
        .unwrap();
        assert_eq!(hill.max_height_in_rect([0.25; 2], [1.75; 2]), Some(2.0));
        assert_eq!(hill.max_height_in_rect([-0.01, 0.0], [1.0; 2]), None);
        assert_eq!(
            hill.max_height_in_rect([0.0; 2], [f32::INFINITY, 1.0]),
            None
        );
        assert_eq!(hill.max_height_in_rect([1.0; 2], [0.0; 2]), None);
    }

    #[test]
    fn footprint_rounding_never_places_box_below_exact_plane() {
        let field =
            HeightField::new([-3000.0; 2], 1.0, [2, 2], vec![10.0, 11.0, 11.0, 12.0]).unwrap();
        for x in 0..100 {
            let min = [-3000.0 + x as f32 * 0.001, -3000.0];
            let max = [min[0] + 0.8, -2999.2];
            let support = field.max_height_in_rect(min, max).unwrap();
            let exact = 10.0 + (f64::from(max[0]) + 3000.0) + (f64::from(max[1]) + 3000.0);
            assert!(f64::from(support) >= exact);
        }
    }

    #[test]
    fn distant_nonbinary_spacing_uses_rendered_vertex_coordinates() {
        let field = HeightField::new(
            [2999.7, -2999.7],
            1.3,
            [3, 3],
            (0..9).map(|height| height as f32).collect(),
        )
        .unwrap();
        for z in 0..3 {
            for x in 0..3 {
                let vertex = field.vertex(x, z).unwrap();
                assert_eq!(field.height_at(vertex[0], vertex[2]), Some(vertex[1]));
            }
        }
        let [a, b, c] = field.cell_triangles(1, 0).unwrap()[0];
        let point = [
            a[0] * 0.25 + b[0] * 0.25 + c[0] * 0.5,
            a[2] * 0.25 + b[2] * 0.25 + c[2] * 0.5,
        ];
        let u = (f64::from(point[0]) - f64::from(a[0])) / (f64::from(c[0]) - f64::from(a[0]));
        let v = (f64::from(point[1]) - f64::from(a[2])) / (f64::from(c[2]) - f64::from(a[2]));
        let exact = f64::from(a[1]) + f64::from(c[1] - b[1]) * u + f64::from(b[1] - a[1]) * v;
        assert_eq!(field.height_at(point[0], point[1]), Some(exact as f32));
    }
}
