//! Offline replay of legacy prefab collisions into exact scene-cache indices.
//!
//! The caller supplies already selected placements in legacy scene order and
//! prefabs imported from the asserted original container. This pure helper does
//! not read/re-hash source files or prove that provenance assertion. It verifies
//! every final collision coordinate by its f32 bits before returning a validated
//! companion bound to the exact supplied scene bytes. Render vertices, terrain
//! surface selection and source query parity are outside this collision proof.

pub mod import;
mod query;
pub mod runtime;
pub mod terrain;

use crate::{
    bundle::{
        ImportedPrefab,
        surfaces::{self, ColliderSurface, CollisionRange, MaterialStatus, SurfaceObject},
    },
    cache::{
        SceneCache,
        materials::{SourceObjectId, SourceOrigin},
        surfaces::{
            ColliderKind, ColliderRecord, CollisionSurfaces, GeometryRange, MAX_COLLIDERS,
            MAX_JSON_BYTES, PhysicalMaterial, QueryFacts, SceneBinding,
        },
    },
};
use glam::{Quat, Vec3};
use std::mem::size_of;

const MAX_PLACEMENTS: usize = 10_000;
const MAX_PREFAB_BOXES: usize = 10_000;
const MAX_PREFAB_TRIANGLES: usize = 200_000;
const QUERY_PENDING: &str = "Source collider query companion unavailable";
const BOX_FACES: [[usize; 4]; 6] = [
    [0, 4, 6, 2],
    [1, 3, 7, 5],
    [0, 1, 5, 4],
    [2, 6, 7, 3],
    [0, 2, 3, 1],
    [4, 5, 7, 6],
];

/// A selected original placement, with the same ID/GUID/order as SceneCache.
/// Prefab points already include the authored prefab hierarchy transforms.
pub struct PlacementInput<'a> {
    pub instance_id: &'a str,
    pub asset_guid: &'a str,
    pub position: [f32; 3],
    pub euler_degrees: [f32; 3],
    pub scale: [f32; 3],
    pub prefab: &'a ImportedPrefab,
}

/// Build source-index mappings only if a full legacy collision replay matches.
///
/// Selection of the Tutorial slice and verification of source file hashes are
/// caller obligations. No implicit default material/query facts are supplied.
/// Empty accepted MeshCollider ranges are rejected explicitly: the companion
/// cannot assign an empty geometry range to a runtime contact.
pub fn build_companion(
    scene_bytes: &[u8],
    placements: &[PlacementInput<'_>],
    container_sha256: &str,
) -> Result<CollisionSurfaces, String> {
    require(
        lowercase_hex(container_sha256, 64),
        "invalid original container SHA-256",
    )?;
    let binding = SceneBinding::from_cache_bytes(scene_bytes)?;
    // Both parses use the same immutable bytes; this is offline import work,
    // never a reopen of a potentially replaced path or a per-frame operation.
    let scene: SceneCache = serde_json::from_slice(scene_bytes).map_err(text_error)?;
    let record_count = preflight(&scene, placements)?;

    // Validate/retain bounded source metadata before doing geometry replay.
    let mut records = Vec::new();
    records
        .try_reserve_exact(record_count)
        .map_err(text_error)?;
    let mut offsets = Vec::new();
    offsets
        .try_reserve_exact(placements.len() + 1)
        .map_err(text_error)?;
    let mut metadata_bytes = 0usize;
    for placement in placements {
        offsets.push(records.len());
        surfaces::validate_ranges(
            &placement.prefab.collider_surfaces,
            placement.prefab.boxes.len(),
            placement.prefab.triangles.len(),
        )?;
        let queries = &placement.prefab.collider_queries;
        // Empty is an explicit legacy/source-unavailable case, used by callers
        // that only have C005 metadata. A supplied companion must join exactly;
        // partial/reordered facts must never reach an unrelated collider.
        if !queries.is_empty() {
            surfaces::query::validate_query_links(&placement.prefab.collider_surfaces, queries)?;
        }
        for (index, surface) in placement.prefab.collider_surfaces.iter().enumerate() {
            let mut record = source_record(placement.instance_id, surface, container_sha256)?;
            if let Some(source_query) = queries.get(index) {
                record.query = query::authored_query_facts(&source_query.query);
            }
            metadata_bytes = metadata_bytes
                .checked_add(retained_bytes(&record))
                .filter(|&bytes| bytes <= MAX_JSON_BYTES)
                .ok_or("collision mapping metadata exceeds8MiB before geometry replay")?;
            records.push(record);
        }
    }
    offsets.push(records.len());

    let mut box_index = 0usize;
    let mut triangle_index = 0usize;
    for (placement_ordinal, placement) in placements.iter().enumerate() {
        let [rx, ry, rz] = placement.euler_degrees.map(f32::to_radians);
        // Keep the f32 evaluation order from preview.rs, including its world
        // reflection. An affine/f64 rewrite would invalidate this exact proof.
        let rotation =
            Quat::from_rotation_y(ry) * Quat::from_rotation_x(rx) * Quat::from_rotation_z(rz);
        let transform = |point: [f32; 3]| {
            let [x, y, z] = (rotation
                * (Vec3::from_array(point)
                    * if placement.prefab.use_placement_scale {
                        Vec3::from_array(placement.scale)
                    } else {
                        Vec3::ONE
                    })
                + Vec3::from_array(placement.position))
            .to_array();
            [x, y, -z]
        };
        let mut box_targets = Vec::new();
        box_targets
            .try_reserve_exact(placement.prefab.boxes.len())
            .map_err(text_error)?;
        // Legacy output processes every box before any MeshCollider triangle,
        // regardless of the mixed order of source collider metadata records.
        for corners in &placement.prefab.boxes {
            let points = corners.map(transform);
            require(
                points.iter().flatten().all(|value| value.is_finite()),
                "nonfinite transformed source box corners",
            )?;
            if let Some(bounds) = exact_axis_aligned_box(points) {
                let expected = scene
                    .box_colliders
                    .get(box_index)
                    .ok_or("replayed box exceeds native scene box count")?;
                require(
                    equal_bits(&bounds, expected),
                    "native box geometry differs from source placement replay",
                )?;
                box_targets.push(GeometryRange::Box { index: box_index });
                box_index += 1;
            } else {
                let start = triangle_index;
                for face in BOX_FACES {
                    for indices in [[face[0], face[1], face[2]], [face[0], face[2], face[3]]] {
                        compare_triangle(&scene, &mut triangle_index, indices.map(|i| points[i]))?;
                    }
                }
                box_targets.push(GeometryRange::Triangles {
                    range: [start, triangle_index],
                });
            }
        }
        let mesh_base = triangle_index;
        for triangle in &placement.prefab.triangles {
            compare_triangle(
                &scene,
                &mut triangle_index,
                [
                    transform(triangle[0]),
                    transform(triangle[2]),
                    transform(triangle[1]),
                ],
            )?;
        }
        let output = &mut records[offsets[placement_ordinal]..offsets[placement_ordinal + 1]];
        for (surface, record) in placement.prefab.collider_surfaces.iter().zip(output) {
            record.geometry = match surface.collision {
                CollisionRange::Box { ordinal } => box_targets[ordinal].clone(),
                CollisionRange::Mesh {
                    triangles: [start, end],
                } => GeometryRange::Triangles {
                    range: [mesh_base + start, mesh_base + end],
                },
            };
        }
    }
    require(
        box_index == scene.box_colliders.len() && triangle_index == scene.triangle_colliders.len(),
        "source placement replay does not cover every native collider",
    )?;
    CollisionSurfaces::new(binding, records)
}

fn preflight(scene: &SceneCache, placements: &[PlacementInput<'_>]) -> Result<usize, String> {
    require(
        placements.len() <= MAX_PLACEMENTS && placements.len() == scene.instances.len(),
        "selected placement count differs from scene instances or exceeds10000",
    )?;
    let mut source_boxes = 0usize;
    let mut source_triangles = 0usize;
    let mut records = 0usize;
    // Each source box must consume either one native box or twelve triangles.
    // This bounds total input work without rejecting legal all-axis-aligned
    // scenes just because their hypothetical rotated-box count would be larger.
    let max_source_boxes = scene.box_colliders.len() + scene.triangle_colliders.len() / 12;
    for (placement, instance) in placements.iter().zip(&scene.instances) {
        require(
            placement.instance_id == instance.id && placement.asset_guid == instance.asset_guid,
            "placement instance ID/GUID/order differs from scene",
        )?;
        require(
            placement
                .position
                .iter()
                .chain(&placement.euler_degrees)
                .chain(&placement.scale)
                .all(|value| value.is_finite()),
            "nonfinite placement transform",
        )?;
        require(
            placement.prefab.boxes.len() <= MAX_PREFAB_BOXES
                && placement.prefab.triangles.len() <= MAX_PREFAB_TRIANGLES
                && placement.prefab.collider_surfaces.len() <= MAX_COLLIDERS,
            "prefab collision mapping input exceeds source budgets",
        )?;
        source_boxes = source_boxes
            .checked_add(placement.prefab.boxes.len())
            .filter(|&count| count <= max_source_boxes)
            .ok_or("source box work exceeds possible scene collision coverage")?;
        source_triangles = source_triangles
            .checked_add(placement.prefab.triangles.len())
            .filter(|&count| count <= scene.triangle_colliders.len())
            .ok_or("source mesh triangle work exceeds scene triangle count")?;
        records = records
            .checked_add(placement.prefab.collider_surfaces.len())
            .filter(|&count| count <= MAX_COLLIDERS)
            .ok_or("collision mapping exceeds16384 source collider records")?;
    }
    Ok(records)
}

fn source_record(
    instance_id: &str,
    surface: &ColliderSurface,
    container: &str,
) -> Result<ColliderRecord, String> {
    let source_kind = match surface.collision {
        CollisionRange::Box { .. } => {
            require(
                surface.collider.class_id == 65,
                "box range is not a source BoxCollider65",
            )?;
            ColliderKind::Box
        }
        CollisionRange::Mesh {
            triangles: [start, end],
        } => {
            require(
                surface.collider.class_id == 64,
                "mesh range is not a source MeshCollider64",
            )?;
            require(
                start < end,
                "empty MeshCollider range has no runtime geometry binding",
            )?;
            ColliderKind::Mesh
        }
    };
    let source_collider = source_object(&surface.collider, container)?;
    Ok(ColliderRecord {
        instance_id: instance_id.into(),
        source_collider,
        collider_object_sha256: surface.collider.object_sha256.clone(),
        source_kind,
        // Internal placeholder only. All target ranges are replaced after the
        // full bitwise replay, before constructing the validated public wrapper.
        geometry: GeometryRange::Triangles { range: [0, 0] },
        material: physical_material(surface, container),
        query: QueryFacts::Pending {
            reason: QUERY_PENDING.into(),
        },
    })
}

fn physical_material(surface: &ColliderSurface, container: &str) -> PhysicalMaterial {
    let material = &surface.material;
    if material.status == MaterialStatus::Resolved
        && let (Some(target), Some(name)) = (&material.target, &material.name)
        && target.class_id == 134
        && !name.is_empty()
        && name.len() <= 128
        && !name.chars().any(char::is_control)
        && let Ok(source_material) = source_object(target, container)
    {
        return PhysicalMaterial::Resolved {
            name: name.clone(),
            source_material,
            material_object_sha256: target.object_sha256.clone(),
        };
    }
    PhysicalMaterial::Pending {
        reason: format!(
            "Source PhysicMaterial {:?}: valid resolved class134 identity/name/hash unavailable",
            material.status
        ),
    }
}

fn source_object(object: &SurfaceObject, container: &str) -> Result<SourceObjectId, String> {
    require(
        lowercase_hex(&object.object_sha256, 64),
        "invalid source object SHA-256",
    )?;
    require(
        object.path_id.len() <= 20,
        "source path ID exceeds canonical i64 length",
    )?;
    let id = object.path_id.parse::<i64>().map_err(text_error)?;
    require(
        id != 0 && id.to_string() == object.path_id,
        "source path ID is not a nonzero canonical i64",
    )?;
    let path = object
        .serialized_file
        .strip_prefix("archive:/")
        .unwrap_or(&object.serialized_file);
    require(
        path.len() <= 1024,
        "source logical path exceeds1024bytes before retention",
    )?;
    SourceObjectId::new(SourceOrigin::Original, container.into(), path.into(), id)
        .map_err(text_error)
}

/// Logical retained metadata budget; the companion separately bounds its exact
/// serialized JSON. Geometry tables are bounded by native scene counts.
fn retained_bytes(record: &ColliderRecord) -> usize {
    let source = |id: &SourceObjectId| id.source_sha256().len() + id.serialized_file().len();
    let material = match &record.material {
        PhysicalMaterial::Pending { reason } => reason.len(),
        PhysicalMaterial::Resolved {
            name,
            source_material,
            material_object_sha256,
        } => name.len() + source(source_material) + material_object_sha256.len(),
    };
    let query_bytes = match &record.query {
        QueryFacts::Pending { reason } => reason.len(),
        QueryFacts::Resolved { tag, .. } => tag.len(),
    };
    size_of::<ColliderRecord>()
        + record.instance_id.len()
        + source(&record.source_collider)
        + record.collider_object_sha256.len()
        + material
        + query_bytes
}

fn compare_triangle(
    scene: &SceneCache,
    index: &mut usize,
    triangle: [[f32; 3]; 3],
) -> Result<(), String> {
    let expected = scene
        .triangle_colliders
        .get(*index)
        .ok_or("replayed triangle exceeds native scene triangle count")?;
    require(
        equal_bits(&triangle, expected),
        "native triangle geometry differs from source placement replay",
    )?;
    *index += 1;
    Ok(())
}

fn equal_bits<const N: usize>(actual: &[[f32; 3]; N], expected: &[[f32; 3]; N]) -> bool {
    actual
        .iter()
        .flatten()
        .zip(expected.iter().flatten())
        .all(|(actual, expected)| actual.to_bits() == expected.to_bits())
}

// Deliberate replay of preview::exact_axis_aligned_box. Source/scene bitwise
// comparison fails closed if the legacy importer changes this classification.
fn exact_axis_aligned_box(points: [[f32; 3]; 8]) -> Option<[[f32; 3]; 2]> {
    let min =
        std::array::from_fn(|axis| points.iter().map(|p| p[axis]).fold(f32::INFINITY, f32::min));
    let max = std::array::from_fn(|axis| {
        points
            .iter()
            .map(|p| p[axis])
            .fold(f32::NEG_INFINITY, f32::max)
    });
    let epsilon = 0.0001;
    if (0..3).any(|axis| max[axis] - min[axis] <= epsilon)
        || points.iter().any(|point| {
            (0..3).any(|axis| {
                (point[axis] - min[axis]).abs() > epsilon
                    && (point[axis] - max[axis]).abs() > epsilon
            })
        })
    {
        None
    } else {
        Some([min, max])
    }
}

fn lowercase_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
fn require(valid: bool, message: &str) -> Result<(), String> {
    valid.then_some(()).ok_or_else(|| message.into())
}
fn text_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests;
