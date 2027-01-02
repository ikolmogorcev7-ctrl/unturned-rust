//! CPU geometry cache. Static and dynamic storage is retained across frames.
#[cfg(test)]
use native_engine::Aabb;
use native_engine::World;
#[path = "scene/feed.rs"]
pub(crate) mod feed;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
pub const FLOOR_VERTICES: usize = 64 * 64 * 6;
/// Shared CPU/GPU budget for this prototype's one resident vertex buffer.
pub const VERTEX_BUFFER_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) const BODY_VERTICES: usize = 36;

/// At the end of the static stream, one unit cube stores the original
/// triangle order and face lighting. Only translation and tint change.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyInstance {
    origin: [f32; 3],
    tint: [f32; 3],
}

fn storage_bytes(bodies: usize, obstacles: usize) -> Result<usize, &'static str> {
    let bytes = obstacles
        .checked_add(1)
        .and_then(|n| n.checked_mul(BODY_VERTICES))
        .and_then(|n| n.checked_add(FLOOR_VERTICES))
        .and_then(|n| n.checked_mul(size_of::<Vertex>()))
        .and_then(|n| n.checked_add(bodies.checked_mul(size_of::<BodyInstance>())?))
        .ok_or("Scene buffer size overflow")?;
    if bytes as u64 > VERTEX_BUFFER_BYTES {
        return Err("Scene exceeds the prototype's 8 MiB vertex budget");
    }
    Ok(bytes)
}

#[derive(Default)]
pub struct SceneGeometry {
    static_vertices: Vec<Vertex>,
    front: feed::Snapshot,
    read: Option<native_host::exchange::Reader<feed::Snapshot>>,
    obstacles: native_engine::Obstacles,
    revision: u64,
    imported: bool,
    base_vertices: usize,
    static_objects: Option<Vec<StaticObject>>,
    pub(crate) object_tree: Option<crate::renderer::culling::Tree>,
    // Only explicit render selections are outlined. Physics trigger indices
    // are not indices into the drawable object list.
    pub(crate) outlined_object: Option<usize>,
    pub(crate) highlight: crate::highlight::Highlight,
    imported_objects: usize,
    pub static_builds: u64,
    pub dynamic_builds: u64,
}

/// Render-only metadata, derived once from immutable vertices. These bounds
/// deliberately have no connection to collision proxies or the serialized DTO.
pub(crate) struct StaticObject {
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub bounds: [[f32; 3]; 2],
}

fn static_objects(cache: &native_assets::cache::SceneCache) -> Option<Vec<StaticObject>> {
    let mut objects = Vec::new();
    let mut cursor = cache.terrain_vertices;
    for instance in &cache.instances {
        let [start, end] = instance.vertices;
        // Splitting a triangle or changing primitive order can change pixels.
        // Schema2 does not require a partition: preserve the old full-tail draw
        // for gaps, overlaps, reordering and terrain-crossing ranges.
        if start != cursor
            || end < start
            || end > cache.vertices.len()
            || !start.is_multiple_of(3)
            || !end.is_multiple_of(3)
        {
            return None;
        }
        if start != end {
            let mut bounds = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
            for vertex in &cache.vertices[start..end] {
                for (axis, &coordinate) in vertex.position.iter().enumerate() {
                    bounds[0][axis] = bounds[0][axis].min(coordinate);
                    bounds[1][axis] = bounds[1][axis].max(coordinate);
                }
            }
            objects.push(StaticObject {
                first_vertex: start as u32,
                vertex_count: (end - start) as u32,
                bounds,
            });
        }
        cursor = end;
    }
    (cursor == cache.vertices.len()).then_some(objects)
}

impl SceneGeometry {
    pub fn from_cache(
        cache: &native_assets::cache::SceneCache,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        cache.validate()?;
        let static_vertices: Vec<_> = cache
            .vertices
            .iter()
            .map(|v| Vertex {
                position: v.position,
                color: v.color,
                uv: v.uv,
                texture: v.texture as f32,
            })
            .collect();
        if std::mem::size_of_val(static_vertices.as_slice()) as u64 > VERTEX_BUFFER_BYTES {
            return Err("Imported scene exceeds 8 MiB vertex budget".into());
        }
        let objects = static_objects(cache);
        Ok(Self {
            static_vertices,
            base_vertices: cache.terrain_vertices,
            object_tree: objects
                .as_deref()
                .and_then(crate::renderer::culling::Tree::build),
            static_objects: objects,
            imported_objects: cache
                .instances
                .iter()
                .filter(|i| i.vertices[0] != i.vertices[1])
                .count(),
            imported: true,
            revision: NEXT_REVISION.fetch_add(1, Ordering::Relaxed),
            static_builds: 1,
            ..Self::default()
        })
    }
    pub(crate) fn outline_range(&self) -> Option<std::ops::Range<u32>> {
        let object = self.static_objects.as_ref()?.get(self.outlined_object?)?;
        Some(object.first_vertex..object.first_vertex + object.vertex_count)
    }

    pub fn floor_vertices(&self) -> usize {
        if self.imported {
            self.base_vertices
        } else {
            FLOOR_VERTICES
        }
    }
    #[cfg(test)]
    pub fn update(&mut self, world: &World) -> Result<(), &'static str> {
        if self.imported {
            // This preview scene is immutable. Collision proxies must not appear as grey cubes.
            if !world.bodies.is_empty() {
                return Err("Imported preview does not accept demo bodies");
            }
            self.front.bodies.clear();
            return Ok(());
        }
        // Check before allocating or modifying the cached scene. A rejected world
        // leaves the previous geometry and its GPU cache revision intact.
        storage_bytes(world.bodies.len(), world.obstacles.len())?;
        self.front.fill(world);
        self.update_static();
        self.dynamic_builds += 1;
        Ok(())
    }
    fn update_static(&mut self) {
        if self.revision == 0 || self.obstacles != self.front.obstacles {
            if self.revision == 0 {
                append_floor(&mut self.static_vertices);
            }
            self.static_vertices.truncate(FLOOR_VERTICES);
            for obstacle in &self.front.obstacles {
                let center =
                    std::array::from_fn(|axis| (obstacle.min[axis] + obstacle.max[axis]) * 0.5);
                let size = std::array::from_fn(|axis| obstacle.max[axis] - obstacle.min[axis]);
                cube(&mut self.static_vertices, center, size, [0.42, 0.44, 0.48]);
            }
            cube(&mut self.static_vertices, [0.; 3], [1.; 3], [1.; 3]);
            self.obstacles.clone_from(&self.front.obstacles);
            self.revision = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
            self.static_builds += 1;
        }
    }
    /// Only scene geometry participates in the static culling fallback.
    pub fn static_vertices(&self) -> &[Vertex] {
        let template = if self.imported { 0 } else { BODY_VERTICES };
        &self.static_vertices[..self.static_vertices.len().saturating_sub(template)]
    }
    pub fn upload_vertices(&self) -> &[Vertex] {
        &self.static_vertices
    }
    pub fn body_instances(&self) -> &[BodyInstance] {
        &self.front.bodies
    }
    pub fn static_revision(&self) -> u64 {
        self.revision
    }
    pub(crate) fn static_objects(&self) -> Option<&[StaticObject]> {
        self.static_objects.as_deref()
    }
    pub(crate) fn imported_object_count(&self) -> Option<usize> {
        self.imported.then_some(self.imported_objects)
    }
}

fn append_floor(vertices: &mut Vec<Vertex>) {
    vertices.reserve(FLOOR_VERTICES);
    for x in -32..32 {
        for z in -32..32 {
            let color = if (x + z) % 2 == 0 {
                [0.19, 0.35, 0.12]
            } else {
                [0.23, 0.40, 0.14]
            };
            for p in [
                [0., 0., 0.],
                [1., 0., 0.],
                [1., 0., 1.],
                [0., 0., 0.],
                [1., 0., 1.],
                [0., 0., 1.],
            ] {
                vertices.push(Vertex {
                    position: [x as f32 + p[0], 0., z as f32 + p[2]],
                    color,
                    uv: [0.; 2],
                    texture: -1.,
                });
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    position: [f32; 3],
    color: [f32; 3],
    uv: [f32; 2],
    texture: f32,
}

#[cfg(test)]
fn reference_scene(world: &native_engine::World) -> Vec<Vertex> {
    let mut vertices = Vec::with_capacity(4096);
    for x in -32..32 {
        for z in -32..32 {
            let color = if (x + z) % 2 == 0 {
                [0.19, 0.35, 0.12]
            } else {
                [0.23, 0.40, 0.14]
            };
            for p in [
                [0., 0., 0.],
                [1., 0., 0.],
                [1., 0., 1.],
                [0., 0., 0.],
                [1., 0., 1.],
                [0., 0., 1.],
            ] {
                vertices.push(Vertex {
                    position: [x as f32 + p[0], 0., z as f32 + p[2]],
                    color,
                    uv: [0.; 2],
                    texture: -1.,
                });
            }
        }
    }
    for (i, body) in world.bodies.iter().enumerate() {
        let color = if i % 3 == 0 {
            [0.55, 0.65, 0.30]
        } else {
            [0.62, 0.40, 0.22]
        };
        cube(&mut vertices, body.position, [1.; 3], color);
    }
    for obstacle in &world.obstacles {
        let center = std::array::from_fn(|axis| (obstacle.min[axis] + obstacle.max[axis]) * 0.5);
        let size = std::array::from_fn(|axis| obstacle.max[axis] - obstacle.min[axis]);
        cube(&mut vertices, center, size, [0.42, 0.44, 0.48]);
    }
    vertices
}

fn cube(out: &mut Vec<Vertex>, center: [f32; 3], size: [f32; 3], color: [f32; 3]) {
    let corners = [
        [-0.5, -0.5, -0.5],
        [0.5, -0.5, -0.5],
        [0.5, 0.5, -0.5],
        [-0.5, 0.5, -0.5],
        [-0.5, -0.5, 0.5],
        [0.5, -0.5, 0.5],
        [0.5, 0.5, 0.5],
        [-0.5, 0.5, 0.5],
    ];
    for (face, light) in [
        ([0, 1, 2, 3], 0.65),
        ([5, 4, 7, 6], 0.8),
        ([4, 0, 3, 7], 0.7),
        ([1, 5, 6, 2], 0.9),
        ([3, 2, 6, 7], 1.0),
        ([4, 5, 1, 0], 0.5),
    ] {
        for index in [face[0], face[1], face[2], face[0], face[2], face[3]] {
            out.push(Vertex {
                position: std::array::from_fn(|j| center[j] + corners[index][j] * size[j]),
                color: color.map(|v| v * light),
                uv: [0.; 2],
                texture: -1.,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn imported_cache(ranges: &[[usize; 2]]) -> native_assets::cache::SceneCache {
        use native_assets::cache::{Instance, RenderVertex, SCHEMA, SceneCache, Terrain};
        let mut vertices = vec![
            RenderVertex {
                position: [0.; 3],
                color: [1.; 3],
                uv: [0.; 2],
                texture: -1,
            };
            6
        ];
        for (vertex, position) in vertices.iter_mut().zip([
            [0., 0., 0.],
            [0., 0., 1.],
            [1., 0., 1.],
            [0., 0., 0.],
            [1., 0., 1.],
            [1., 0., 0.],
        ]) {
            vertex.position = position;
        }
        for x in [0_f32, 3., 0.25, -3.] {
            for position in [[x, 0., 0.5], [x + 0.1, 0., 0.5], [x, 0.1, 0.5]] {
                vertices.push(RenderVertex {
                    position,
                    color: [1.; 3],
                    uv: [0.; 2],
                    texture: -1,
                });
            }
        }
        SceneCache {
            schema: SCHEMA,
            map: "synthetic-render-bounds".into(),
            sdk_revision: "synthetic".into(),
            source_version: "synthetic".into(),
            rights_status: "synthetic".into(),
            sources: vec![],
            terrain: Terrain {
                origin: [0.; 2],
                spacing: 1.,
                dimensions: [2; 2],
                heights: vec![0.; 4],
            },
            spawn: [0.; 3],
            yaw_degrees: 0.,
            vertices,
            terrain_vertices: 6,
            texture_side: 1,
            textures: vec![],
            instances: ranges
                .iter()
                .enumerate()
                .map(|(i, &vertices)| Instance {
                    id: format!("synthetic/{i}"),
                    asset_guid: "1".repeat(32),
                    asset_name: "synthetic".into(),
                    vertices,
                })
                .collect(),
            // Deliberately unrelated to render bounds. Culling must never use it.
            box_colliders: vec![[[100.; 3], [101.; 3]]],
            triangle_colliders: vec![],
            ladders: vec![],
            diagnostics: vec![],
        }
    }

    #[test]
    fn ladder_triggers_do_not_select_or_reorder_drawable_objects() {
        let mut cache = imported_cache(&[[6, 9], [9, 12], [12, 15], [15, 18], [18, 18]]);
        cache.ladders = [2, 0, 4]
            .map(|i| native_assets::cache::Ladder {
                id: format!("trigger/{i}"),
                instance_id: format!("synthetic/{i}"),
                anchor: [0.; 3],
                center: [0.; 3],
                half_extents: [1.; 3],
                axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            })
            .into();
        let mut geometry = SceneGeometry::from_cache(&cache).unwrap();
        assert_eq!(geometry.outline_range(), None);
        for (index, range) in [Some(6..9), Some(9..12), Some(12..15), Some(15..18), None]
            .into_iter()
            .enumerate()
        {
            geometry.outlined_object = Some(index);
            assert_eq!(geometry.outline_range(), range);
        }
        cache.instances[1].vertices = [9, 15];
        let mut overlapping = SceneGeometry::from_cache(&cache).unwrap();
        overlapping.outlined_object = Some(0);
        assert!(overlapping.outline_range().is_none());
        cache.instances[1].id = cache.instances[2].id.clone();
        assert!(SceneGeometry::from_cache(&cache).is_err());
    }

    #[test]
    fn imported_culling_preserves_order_terrain_storage_and_revision() {
        use crate::renderer::culling::for_each_object_draw;
        use glam::Mat4;
        let cache = imported_cache(&[[6, 9], [9, 12], [12, 15], [15, 18]]);
        let mut geometry = SceneGeometry::from_cache(&cache).unwrap();
        let objects = geometry.static_objects().unwrap();
        assert_eq!(objects[0].bounds, [[0., 0., 0.5], [0.1, 0.1, 0.5]]);
        let revision = geometry.static_revision();
        let storage = geometry.static_vertices().as_ptr();
        let mut draws = Vec::new();
        let stats = for_each_object_draw(&geometry, Mat4::IDENTITY, true, |r| draws.push(r));
        assert_eq!(draws, [6..9, 12..15]);
        assert_eq!((stats.submitted_objects, stats.culled_objects), (2, 2));
        assert_eq!(
            (
                stats.submitted_vertices,
                stats.culled_vertices,
                stats.draw_calls
            ),
            (12, 6, 3)
        );
        assert!(!stats.range_fallback);
        draws.clear();
        let stats = for_each_object_draw(&geometry, Mat4::IDENTITY, false, |r| draws.push(r));
        assert_eq!(draws.as_slice(), std::slice::from_ref(&(6..18)));
        assert_eq!(
            (
                stats.submitted_vertices,
                stats.culled_objects,
                stats.draw_calls
            ),
            (18, 0, 2)
        );
        draws.clear();
        let stats = for_each_object_draw(
            &geometry,
            Mat4::from_scale(glam::Vec3::new(0.01, 0.01, 1.)),
            true,
            |r| draws.push(r),
        );
        assert_eq!(
            draws.as_slice(),
            std::slice::from_ref(&(6..18)),
            "adjacent visible ranges coalesce in primitive order"
        );
        assert_eq!(stats.draw_calls, 2);
        for matrix in [Mat4::ZERO, Mat4::from_cols_array(&[f32::NAN; 16])] {
            draws.clear();
            let stats = for_each_object_draw(&geometry, matrix, true, |r| draws.push(r));
            assert_eq!(draws.as_slice(), std::slice::from_ref(&(6..18)));
            assert_eq!(stats.culled_objects, 0);
        }
        draws.clear();
        let stats = for_each_object_draw(
            &geometry,
            Mat4::from_translation(glam::Vec3::new(10., 0., 0.)),
            true,
            |r| draws.push(r),
        );
        assert!(draws.is_empty());
        assert_eq!(
            (
                stats.submitted_vertices,
                stats.culled_objects,
                stats.draw_calls
            ),
            (6, 4, 1)
        );
        geometry.update(&World::demo(42, 0)).unwrap();
        assert_eq!(geometry.static_revision(), revision);
        assert_eq!(geometry.static_vertices().as_ptr(), storage);
        assert_eq!((geometry.static_builds, geometry.dynamic_builds), (1, 0));
    }

    #[test]
    fn schema2_valid_unusual_ranges_fall_back_to_the_complete_original_tail() {
        use crate::renderer::culling::for_each_object_draw;
        for ranges in [
            vec![[6, 9], [12, 18]],  // gap
            vec![[6, 12], [9, 18]],  // overlap
            vec![[12, 18], [6, 12]], // reversed metadata order
            vec![[0, 18]],           // includes terrain
            vec![[3, 9], [9, 18]],   // crosses terrain boundary
            vec![],                  // unassigned geometry
            vec![[0, 0], [6, 18]],   // empty range away from cursor
        ] {
            let cache = imported_cache(&ranges);
            cache.validate().unwrap();
            let geometry = SceneGeometry::from_cache(&cache).unwrap();
            assert!(geometry.static_objects().is_none(), "{ranges:?}");
            let mut draws = Vec::new();
            let stats =
                for_each_object_draw(&geometry, glam::Mat4::IDENTITY, true, |r| draws.push(r));
            assert_eq!(
                draws.as_slice(),
                std::slice::from_ref(&(6..18)),
                "{ranges:?}"
            );
            assert_eq!(
                (
                    stats.submitted_vertices,
                    stats.culled_vertices,
                    stats.draw_calls
                ),
                (18, 0, 2)
            );
            assert!(stats.range_fallback);
        }
        let geometry =
            SceneGeometry::from_cache(&imported_cache(&[[6, 6], [6, 18], [18, 18]])).unwrap();
        assert_eq!(geometry.static_objects().unwrap().len(), 1);
        assert_eq!(geometry.imported_object_count(), Some(1));
        let mut terrain_only = imported_cache(&[]);
        terrain_only.vertices.truncate(6);
        let geometry = SceneGeometry::from_cache(&terrain_only).unwrap();
        let stats = for_each_object_draw(&geometry, glam::Mat4::IDENTITY, true, |_| {
            panic!("terrain has no object tail")
        });
        assert_eq!(
            (
                stats.submitted_vertices,
                stats.draw_calls,
                stats.culled_objects
            ),
            (6, 1, 0)
        );
        assert!(!stats.range_fallback);
    }

    fn original_order(geometry: &SceneGeometry) -> Vec<Vertex> {
        let mut vertices = geometry.static_vertices[..FLOOR_VERTICES].to_vec();
        let n = geometry.static_vertices().len();
        let prototype = &geometry.upload_vertices()[n..];
        assert_eq!(prototype.len(), BODY_VERTICES);
        for b in &geometry.front.bodies {
            vertices.extend(prototype.iter().map(|v| Vertex {
                position: std::array::from_fn(|i| b.origin[i] + v.position[i]),
                color: std::array::from_fn(|i| b.tint[i] * v.color[i]),
                ..*v
            }));
        }
        vertices.extend_from_slice(&geometry.static_vertices()[FLOOR_VERTICES..]);
        vertices
    }

    #[test]
    fn cached_geometry_matches_previous_renderer_order_after_world_changes() {
        let mut geometry = SceneGeometry::default();
        let mut world = World::demo(42, 64);
        for change in 0..5 {
            match change {
                1 => world.obstacles.push(Aabb {
                    min: [-2., 0., 1.],
                    max: [2., 0.5, 4.],
                }),
                2 => {
                    world.bodies[0].position = [1., 8., -3.];
                    world.obstacles[0].max[1] = 2.;
                }
                3 => world.bodies.clear(),
                4 => world.obstacles.clear(),
                _ => {}
            }
            geometry.update(&world).unwrap();
            assert_eq!(
                original_order(&geometry),
                reference_scene(&world),
                "world change {change}"
            );
        }
    }

    #[test]
    fn moving_bodies_reuses_storage_and_does_not_invalidate_static_geometry() {
        let mut world = World::demo(12, 64);
        let mut geometry = SceneGeometry::default();
        geometry.update(&world).unwrap();
        let revision = geometry.static_revision();
        let static_storage = geometry.static_vertices.as_ptr();
        let dynamic_storage = geometry.front.bodies.as_ptr();
        let previous = geometry.front.bodies.clone();
        world.bodies[0].position[0] += 1.;
        geometry.update(&world).unwrap();
        assert_eq!(geometry.static_revision(), revision);
        assert_eq!(geometry.static_builds, 1);
        assert_eq!(geometry.dynamic_builds, 2);
        assert_eq!(geometry.static_vertices.as_ptr(), static_storage);
        assert_eq!(geometry.front.bodies.as_ptr(), dynamic_storage);
        assert_ne!(geometry.front.bodies, previous);
    }

    #[test]
    fn loaded_obstacle_changes_and_replacing_the_scene_invalidate_gpu_cache_key() {
        let world = World::demo(4, 1);
        let mut geometry = SceneGeometry::default();
        geometry.update(&world).unwrap();
        let previous = geometry.static_revision();
        let mut loaded = World::from_json(&world.to_json().unwrap()).unwrap();
        loaded.obstacles.push(Aabb {
            min: [0.; 3],
            max: [1.; 3],
        });
        geometry.update(&loaded).unwrap();
        assert_ne!(geometry.static_revision(), previous);
        assert_eq!(geometry.static_vertices().len(), FLOOR_VERTICES + 36);
        assert_eq!(geometry.static_builds, 2);
        let mut replacement = SceneGeometry::default();
        replacement.update(&loaded).unwrap();
        assert_ne!(geometry.static_revision(), replacement.static_revision());
    }

    #[test]
    fn oversized_scene_is_rejected_before_replacing_valid_geometry() {
        let mut world = World::demo(42, 1);
        let mut geometry = SceneGeometry::default();
        geometry.update(&world).unwrap();
        let revision = geometry.static_revision();
        let previous_static = geometry.static_vertices.clone();
        let previous_dynamic = geometry.front.bodies.clone();
        let previous_builds = (geometry.static_builds, geometry.dynamic_builds);
        let max_objects = (VERTEX_BUFFER_BYTES as usize
            - storage_bytes(0, world.obstacles.len()).unwrap())
            / size_of::<BodyInstance>();
        assert!(storage_bytes(max_objects, world.obstacles.len()).is_ok());
        assert!(storage_bytes(max_objects + 1, world.obstacles.len()).is_err());
        assert!(storage_bytes(usize::MAX, 1).is_err());
        assert!(storage_bytes(1, usize::MAX).is_err());
        world
            .bodies
            .resize(max_objects + 1, world.bodies[0].clone());

        assert!(geometry.update(&world).is_err());
        assert_eq!(geometry.static_revision(), revision);
        assert_eq!(geometry.static_vertices, previous_static);
        assert_eq!(geometry.front.bodies, previous_dynamic);
        assert_eq!(
            (geometry.static_builds, geometry.dynamic_builds),
            previous_builds
        );
    }

    #[test]
    fn one_template_plus_one_translation_and_tint_per_body() {
        let mut g = SceneGeometry::default();
        for n in [0, 1, 16, 4096, 16384] {
            let w = World::demo(42, n);
            g.update(&w).unwrap();
            assert_eq!(g.body_instances().len(), n);
            assert_eq!(size_of_val(g.body_instances()), n * 24);
            assert_eq!(
                g.upload_vertices().len(),
                g.static_vertices().len() + BODY_VERTICES
            );
            assert_eq!(
                size_of_val(g.upload_vertices()) + size_of_val(g.body_instances()),
                storage_bytes(n, w.obstacles.len()).unwrap()
            );
        }
    }

    /// The reference builds only dynamic geometry and reuses its Vec.
    #[test]
    #[ignore = "manual release comparison of per-frame dynamic data"]
    fn measure_body_instances() {
        use std::{hint::black_box, time::Instant};
        for n in [1, 64, 1024, 4096] {
            let world = World::demo(42, n);
            let mut geometry = SceneGeometry::default();
            geometry.update(&world).unwrap();
            let mut expanded = Vec::with_capacity(n * BODY_VERTICES);
            let mut pairs = [Vec::new(), Vec::new()];
            for trial in 0..202 {
                for version in [trial % 2, 1 - trial % 2] {
                    let start = Instant::now();
                    if version == 0 {
                        expanded.clear();
                        for (i, b) in black_box(&world.bodies).iter().enumerate() {
                            let color = if i % 3 == 0 {
                                [0.55, 0.65, 0.30]
                            } else {
                                [0.62, 0.40, 0.22]
                            };
                            cube(&mut expanded, b.position, [1.; 3], color);
                        }
                        black_box(expanded.as_slice());
                    } else {
                        geometry.update(black_box(&world)).unwrap();
                        black_box(geometry.body_instances());
                    }
                    if trial >= 2 {
                        pairs[version].push(start.elapsed().as_nanos());
                    }
                }
            }
            assert_eq!(original_order(&geometry), reference_scene(&world));
            let times = pairs.map(|mut t| {
                t.sort_unstable();
                [t[99], t[189], t[197]]
            });
            eprintln!(
                "bodies={n}, bytes={}/{}, expanded/instance p50 p95 p99 ns={times:?}",
                size_of_val(expanded.as_slice()),
                size_of_val(geometry.body_instances())
            );
        }
    }

    /// Isolates CPU geometry construction; this is not a full-game FPS benchmark.
    #[test]
    #[ignore = "manual release-profile CPU geometry benchmark"]
    fn benchmark_geometry_cache() {
        use std::{hint::black_box, time::Instant};
        const ITERATIONS: usize = 4000;
        let mut world = World::demo(42, 64);
        world.obstacles.push(Aabb {
            min: [-2., 0., 1.],
            max: [2., 0.5, 4.],
        });
        let started = Instant::now();
        for _ in 0..ITERATIONS {
            black_box(reference_scene(black_box(&world)));
        }
        let previous = started.elapsed();
        let mut geometry = SceneGeometry::default();
        geometry.update(&world).unwrap();
        let started = Instant::now();
        for _ in 0..ITERATIONS {
            geometry.update(black_box(&world)).unwrap();
            black_box(geometry.body_instances());
        }
        let cached = started.elapsed();
        println!(
            "CPU geometry iterations={ITERATIONS}; previous_ns_per_frame={:.1}; cached_ns_per_frame={:.1}; ratio={:.2}; static_builds={}",
            previous.as_nanos() as f64 / ITERATIONS as f64,
            cached.as_nanos() as f64 / ITERATIONS as f64,
            previous.as_secs_f64() / cached.as_secs_f64(),
            geometry.static_builds
        );
    }
}
