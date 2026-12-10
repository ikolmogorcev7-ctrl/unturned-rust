//! Read-only geometry probe for local-character sound surfaces.
//!
//! Query shape from pinned U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203,
//! Player/PlayerMovement.cs:732-735: radius is PlayerStance.RADIUS-0.001f;
//! the sphere centre is feet+(0,radius,0), and its downward travel is 0.125m.
//! Raw PlayerMovement blob SHA-256:
//! 4c05367ddfc99f08700c4b851a43b766d0981627bd737d6bd9d47c137420c7b4.
//! See repository LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! This native query only identifies supplied geometry. Source layer/trigger/tag
//! filtering, MeshCollider backface policy, physical-material names, effective
//! terrain context and the source pre/post-move query phase belong to the caller.
//! Triangles here are two-sided, including the native heightfield topology;
//! neither Unity/PhysX initial-touch nor terrain-triangulation parity is implied.
//! The native capsule adds feet+radius in f64; source Vector3 adds in f32.
//! Translated exact-touch parity therefore remains a separate integration test.
//! This observer requires positive box extents and rejects degenerate AABBs;
//! callers must handle those explicitly even if another query accepts them.
//! Player movement and its solver are not modified by this observer.

use crate::{
    Aabb,
    collision::{
        Capsule, StaticTriangleScene, SweepHit, sweep_capsule_aabb, sweep_capsule_triangle,
    },
    player::PLAYER_HALF_WIDTH,
    terrain::HeightField,
};
use std::fmt;

/// Preserve the source f32 subtraction before constructing the native f64 shape.
pub const CAST_RADIUS: f32 = PLAYER_HALF_WIDTH - 0.001_f32;
pub const CHECK_LENGTH: f32 = 0.1_f32 + 0.025_f32;
/// Same box-count limit as the current native scene cache.
pub const MAX_BOXES: usize = 10_000;
/// At present HeightField's minimum spacing bounds this probe to at most25 cells.
/// Keep an explicit independent work limit if that storage constraint changes.
pub const MAX_TERRAIN_CELLS: usize = 64;

/// Stable indices refer to the caller's arrays, never a BVH's internal ordering.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum GroundKind {
    Box {
        index: usize,
    },
    Mesh {
        triangle_index: usize,
    },
    Terrain {
        cell_x: usize,
        cell_z: usize,
        triangle: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundHit {
    pub kind: GroundKind,
    /// Parametric time in 0..=1 along CHECK_LENGTH, rather than world metres.
    pub fraction: f64,
    pub normal: [f64; 3],
    /// Actual geometry plane normal; this is not used as a slope filter.
    pub surface_normal: [f64; 3],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GroundProbeError {
    InvalidFeet,
    InvalidBox { index: usize },
    BoxBudgetExceeded,
    TerrainBudgetExceeded,
    InvalidTerrainWindow,
}

impl fmt::Display for GroundProbeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFeet => {
                formatter.write_str("ground probe feet are nonfinite or out of bounds")
            }
            Self::InvalidBox { index } => write!(formatter, "ground probe box {index} is invalid"),
            Self::BoxBudgetExceeded => formatter.write_str("ground probe exceeds 10000 boxes"),
            Self::TerrainBudgetExceeded => {
                formatter.write_str("ground probe exceeds 64 terrain cells")
            }
            Self::InvalidTerrainWindow => {
                formatter.write_str("ground probe terrain window is invalid")
            }
        }
    }
}
impl std::error::Error for GroundProbeError {}

/// Find the earliest contact with a short downward sphere sweep.
///
/// No allocation, locks, triangle-array copies or new BVHs occur during a query.
/// Strict initial overlaps are ignored by the existing native sweep primitives;
/// initial touching while moving inward can return fraction 0. No implicit plane
/// or distant terrain support substitutes for a miss within 0.125m.
///
/// Exact-time ties first prefer the plane more opposed to downward motion, as
/// the mesh BVH already does. Remaining ties use Box/index, Mesh/source index,
/// then Terrain/cellX/cellZ/triangle order. This deterministic native rule is not
/// a claim about Unity's ordering of coincident colliders.
pub fn probe(
    feet: [f32; 3],
    boxes: &[Aabb],
    meshes: &StaticTriangleScene,
    terrain: Option<&HeightField>,
) -> Result<Option<GroundHit>, GroundProbeError> {
    if boxes.len() > MAX_BOXES {
        return Err(GroundProbeError::BoxBudgetExceeded);
    }
    let radius = f64::from(CAST_RADIUS);
    let sphere = Capsule::new(feet.map(f64::from), radius * 2.0, radius)
        .map_err(|_| GroundProbeError::InvalidFeet)?;
    // Validate every supplied box, even if an earlier box would give fraction0.
    // A malformed candidate must not silently disappear from material selection.
    for (index, obstacle) in boxes.iter().enumerate() {
        if obstacle
            .min
            .iter()
            .zip(&obstacle.max)
            .any(|(&min, &max)| !min.is_finite() || !max.is_finite() || min >= max)
        {
            return Err(GroundProbeError::InvalidBox { index });
        }
    }
    let window = terrain
        .map(|field| {
            let min = [f64::from(feet[0]) - radius, f64::from(feet[2]) - radius];
            let max = [f64::from(feet[0]) + radius, f64::from(feet[2]) + radius];
            candidate_window(
                field.origin(),
                field.spacing(),
                field.dimensions(),
                min,
                max,
            )
        })
        .transpose()?
        .flatten();
    let delta = [0.0, -f64::from(CHECK_LENGTH), 0.0];
    let mut nearest = None;
    for (index, obstacle) in boxes.iter().enumerate() {
        if let Some(hit) = sweep_capsule_aabb(&sphere, obstacle, delta) {
            consider(&mut nearest, GroundKind::Box { index }, hit);
        }
    }
    if let Some(hit) = meshes.sweep_capsule(&sphere, delta) {
        consider(
            &mut nearest,
            GroundKind::Mesh {
                triangle_index: hit.triangle_index,
            },
            hit,
        );
    }
    if let (Some(field), Some(window)) = (terrain, window) {
        for cell_z in window.first[1]..=window.last[1] {
            for cell_x in window.first[0]..=window.last[0] {
                // The window only contains valid cells from the immutable grid.
                let triangles = field
                    .cell_triangles(cell_x, cell_z)
                    .ok_or(GroundProbeError::InvalidTerrainWindow)?;
                for (triangle, vertices) in triangles.iter().enumerate() {
                    if let Some(hit) = sweep_capsule_triangle(&sphere, vertices, delta) {
                        consider(
                            &mut nearest,
                            GroundKind::Terrain {
                                cell_x,
                                cell_z,
                                triangle,
                            },
                            hit,
                        );
                    }
                }
            }
        }
    }
    Ok(nearest)
}

fn consider(nearest: &mut Option<GroundHit>, kind: GroundKind, hit: SweepHit) {
    let candidate = GroundHit {
        kind,
        fraction: hit.fraction,
        normal: hit.normal,
        surface_normal: hit.surface_normal,
    };
    if nearest.is_none_or(|old| {
        candidate.fraction < old.fraction
            || (candidate.fraction == old.fraction
                && (candidate.surface_normal[1] > old.surface_normal[1]
                    || (candidate.surface_normal[1] == old.surface_normal[1]
                        && candidate.kind < old.kind)))
    }) {
        *nearest = Some(candidate);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CellWindow {
    first: [usize; 2],
    last: [usize; 2],
}

fn candidate_window(
    origin: [f32; 2],
    spacing: f32,
    dimensions: [usize; 2],
    min: [f64; 2],
    max: [f64; 2],
) -> Result<Option<CellWindow>, GroundProbeError> {
    if !spacing.is_finite()
        || spacing <= 0.0
        || dimensions.iter().any(|&count| count < 2)
        || origin.iter().any(|coordinate| !coordinate.is_finite())
        || (0..2)
            .any(|axis| !min[axis].is_finite() || !max[axis].is_finite() || min[axis] > max[axis])
    {
        return Err(GroundProbeError::InvalidTerrainWindow);
    }
    let mut first = [0; 2];
    let mut last = [0; 2];
    for axis in 0..2 {
        // HeightField's vertex coordinates round to f32. Binary searches use
        // those exact coordinates, including distant origins and odd spacing,
        // rather than assuming an ideal f64 grid near a cell boundary.
        let coordinate = |index: usize| {
            f64::from((f64::from(origin[axis]) + index as f64 * f64::from(spacing)) as f32)
        };
        let end = coordinate(dimensions[axis] - 1);
        if !end.is_finite() {
            return Err(GroundProbeError::InvalidTerrainWindow);
        }
        if min[axis] > end || max[axis] < coordinate(0) {
            return Ok(None);
        }
        let lower = partition_point(dimensions[axis], |index| coordinate(index) < min[axis]);
        let upper = partition_point(dimensions[axis], |index| coordinate(index) <= max[axis]);
        // Closed candidate bounds include both cells at an exact vertex. Sweep
        // primitives decide whether a merely tangent horizontal contact is a hit.
        first[axis] = lower.saturating_sub(1).min(dimensions[axis] - 2);
        last[axis] = upper.saturating_sub(1).min(dimensions[axis] - 2);
    }
    let cells = (last[0] - first[0] + 1)
        .checked_mul(last[1] - first[1] + 1)
        .ok_or(GroundProbeError::TerrainBudgetExceeded)?;
    if cells > MAX_TERRAIN_CELLS {
        return Err(GroundProbeError::TerrainBudgetExceeded);
    }
    Ok(Some(CellWindow { first, last }))
}

fn partition_point(count: usize, mut before: impl FnMut(usize) -> bool) -> usize {
    let mut low = 0;
    let mut high = count;
    while low < high {
        let middle = low + (high - low) / 2;
        if before(middle) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> StaticTriangleScene {
        StaticTriangleScene::new(vec![]).unwrap()
    }
    fn floor_box(height: f32) -> Aabb {
        Aabb {
            min: [-2., height - 1., -2.],
            max: [2., height, 2.],
        }
    }
    fn plane(height: f32) -> Vec<[[f32; 3]; 3]> {
        vec![
            [[-2., height, -2.], [-2., height, 2.], [2., height, 2.]],
            [[-2., height, -2.], [2., height, 2.], [2., height, -2.]],
        ]
    }
    fn flat(height: f32) -> HeightField {
        HeightField::new([-2.; 2], 1., [5; 2], vec![height; 25]).unwrap()
    }
    fn close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-7, "{actual} != {expected}");
    }

    #[test]
    fn source_sphere_has_exact_f32_radius_and_short_finite_travel() {
        assert_eq!(
            CAST_RADIUS.to_bits(),
            (PLAYER_HALF_WIDTH - 0.001_f32).to_bits()
        );
        assert_eq!(CHECK_LENGTH, 0.125);
        let boxes = [floor_box(0.)];
        let meshes = empty();
        let hit = probe([0., 0.0625, 0.], &boxes, &meshes, None)
            .unwrap()
            .unwrap();
        assert_eq!(hit.kind, GroundKind::Box { index: 0 });
        close(hit.fraction, 0.5);
        close(
            probe([0., CHECK_LENGTH, 0.], &boxes, &meshes, None)
                .unwrap()
                .unwrap()
                .fraction,
            1.,
        );
        assert!(
            probe([0., CHECK_LENGTH + 0.001, 0.], &boxes, &meshes, None)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn nearest_surface_wins_across_box_mesh_and_terrain() {
        let field = flat(0.);
        let meshes = StaticTriangleScene::new(plane(0.03125)).unwrap();
        let feet = [0., 0.09375, 0.];
        let hit = probe(feet, &[floor_box(0.0625)], &meshes, Some(&field))
            .unwrap()
            .unwrap();
        assert_eq!(hit.kind, GroundKind::Box { index: 0 });
        close(hit.fraction, 0.25);
        let hit = probe(feet, &[floor_box(-0.0625)], &meshes, Some(&field))
            .unwrap()
            .unwrap();
        assert_eq!(hit.kind, GroundKind::Mesh { triangle_index: 0 });
        close(hit.fraction, 0.5);
        let hit = probe(feet, &[floor_box(-0.0625)], &empty(), Some(&field))
            .unwrap()
            .unwrap();
        assert!(matches!(hit.kind, GroundKind::Terrain { .. }));
        close(hit.fraction, 0.75);
    }

    #[test]
    fn exact_ties_use_documented_native_geometry_order() {
        let field = flat(0.);
        let meshes = StaticTriangleScene::new(plane(0.)).unwrap();
        let feet = [0., 0.0625, 0.];
        assert_eq!(
            probe(feet, &[floor_box(0.), floor_box(0.)], &meshes, Some(&field))
                .unwrap()
                .unwrap()
                .kind,
            GroundKind::Box { index: 0 }
        );
        assert_eq!(
            probe(feet, &[], &meshes, Some(&field))
                .unwrap()
                .unwrap()
                .kind,
            GroundKind::Mesh { triangle_index: 0 }
        );
        assert_eq!(
            probe(feet, &[], &empty(), Some(&field))
                .unwrap()
                .unwrap()
                .kind,
            GroundKind::Terrain {
                cell_x: 1,
                cell_z: 1,
                triangle: 0
            }
        );
    }

    #[test]
    fn native_initial_touch_hits_but_strict_initial_overlap_is_ignored() {
        let field = flat(0.);
        let meshes = StaticTriangleScene::new(plane(0.)).unwrap();
        for (boxes, mesh, terrain) in [
            (vec![floor_box(0.)], empty(), None),
            (vec![], meshes, None),
            (vec![], empty(), Some(&field)),
        ] {
            close(
                probe([0.; 3], &boxes, &mesh, terrain)
                    .unwrap()
                    .unwrap()
                    .fraction,
                0.,
            );
            assert!(
                probe([0., -0.01, 0.], &boxes, &mesh, terrain)
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[test]
    fn no_walkability_filter_removes_a_vertical_faces_rounded_edge_hit() {
        let meshes =
            StaticTriangleScene::new(vec![[[0., 0., -1.], [0., 0., 1.], [0., -1., 0.]]]).unwrap();
        let hit = probe([0.2, 0.01, 0.], &[], &meshes, None).unwrap().unwrap();
        assert_eq!(hit.kind, GroundKind::Mesh { triangle_index: 0 });
        assert_eq!(hit.surface_normal[1], 0.);
        assert!(hit.normal[1] > 0.);
        assert!(hit.fraction > 0. && hit.fraction < 1.);
    }

    #[test]
    fn mesh_indices_keep_constructor_order_after_skipped_and_reordered_triangles() {
        let mut triangles = vec![[[0.; 3]; 3]];
        for x in [-15., -10., 10., 15.] {
            triangles.push([[x, 0., 0.], [x, 1., 0.], [x, 0., 1.]]);
        }
        triangles.extend(plane(0.));
        triangles.extend(plane(0.));
        let meshes = StaticTriangleScene::new(triangles).unwrap();
        assert_eq!(meshes.skipped_degenerate_count(), 1);
        let hit = probe([0., 0.0625, 0.], &[], &meshes, None)
            .unwrap()
            .unwrap();
        assert_eq!(hit.kind, GroundKind::Mesh { triangle_index: 5 });
    }

    #[test]
    fn terrain_has_finite_length_and_keeps_real_edges_without_infinite_ground() {
        let field = HeightField::new([-1.; 2], 1., [3; 2], vec![0.; 9]).unwrap();
        assert!(
            probe([0., 0.126, 0.], &[], &empty(), Some(&field))
                .unwrap()
                .is_none()
        );
        // The circular footprint may extend outside a finite patch; contact
        // with its actual border remains possible, without extrapolating a plane.
        assert!(
            probe([-1.2, 0.01, 0.], &[], &empty(), Some(&field))
                .unwrap()
                .is_some()
        );
        assert!(
            probe(
                [-1. - CAST_RADIUS - 0.01, 0.01, 0.],
                &[],
                &empty(),
                Some(&field)
            )
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn negative_and_distant_terrain_origins_use_rendered_f32_coordinates() {
        for origin in [[-2., -3.], [-3000.125, 1000.3], [3000.125, -1000.3]] {
            let field = HeightField::new(origin, 0.3, [5; 2], vec![10.; 25]).unwrap();
            let vertex = field.vertex(2, 2).unwrap();
            let hit = probe([vertex[0], 10.0625, vertex[2]], &[], &empty(), Some(&field))
                .unwrap()
                .unwrap();
            assert!(matches!(hit.kind, GroundKind::Terrain { .. }));
            close(hit.fraction, 0.5);
            let point = [f64::from(vertex[0]), f64::from(vertex[2])];
            assert_eq!(
                candidate_window(origin, 0.3, [5; 2], point, point).unwrap(),
                Some(CellWindow {
                    first: [1; 2],
                    last: [2; 2]
                })
            );
        }
    }

    #[test]
    fn malformed_query_inputs_are_errors_even_behind_an_earlier_hit() {
        for feet in [[f32::NAN, 0., 0.], [0., f32::INFINITY, 0.], [8193., 0., 0.]] {
            assert_eq!(
                probe(feet, &[], &empty(), None),
                Err(GroundProbeError::InvalidFeet)
            );
        }
        for obstacle in [
            Aabb {
                min: [0.; 3],
                max: [0.; 3],
            },
            Aabb {
                min: [1.; 3],
                max: [0.; 3],
            },
            Aabb {
                min: [f32::NEG_INFINITY; 3],
                max: [0.; 3],
            },
        ] {
            assert_eq!(
                probe([0.; 3], &[floor_box(0.), obstacle], &empty(), None),
                Err(GroundProbeError::InvalidBox { index: 1 })
            );
        }
        assert_eq!(
            probe([0.; 3], &vec![floor_box(0.); MAX_BOXES + 1], &empty(), None),
            Err(GroundProbeError::BoxBudgetExceeded)
        );
    }

    #[test]
    fn candidate_work_cap_is_checked_before_fine_spacing_triangle_queries() {
        // Such spacing is currently rejected by HeightField::new. Exercise the
        // independent query guard so relaxing storage later cannot create a
        // million-triangle audio lookup or a silent false miss.
        assert_eq!(
            candidate_window([-0.5; 2], 0.001, [1024; 2], [-0.399; 2], [0.399; 2]),
            Err(GroundProbeError::TerrainBudgetExceeded)
        );
        let field = HeightField::new([-1.; 2], 0.25, [9; 2], vec![0.; 81]).unwrap();
        let window = candidate_window(
            field.origin(),
            field.spacing(),
            field.dimensions(),
            [-0.399; 2],
            [0.399; 2],
        )
        .unwrap()
        .unwrap();
        assert!(
            (window.last[0] - window.first[0] + 1) * (window.last[1] - window.first[1] + 1) <= 25
        );
        assert!(
            probe([0., 0.0625, 0.], &[], &empty(), Some(&field))
                .unwrap()
                .is_some()
        );
    }
}
