//! CPU geometry cache. Static and dynamic storage is retained across frames.
use native_engine::{Aabb, World};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
pub const FLOOR_VERTICES: usize = 64 * 64 * 6;
/// Shared CPU/GPU budget for this prototype's one resident vertex buffer.
pub const VERTEX_BUFFER_BYTES: u64 = 8 * 1024 * 1024;

fn checked_vertex_count(bodies: usize, obstacles: usize) -> Result<usize, &'static str> {
    let vertices = bodies
        .checked_add(obstacles)
        .and_then(|objects| objects.checked_mul(36))
        .and_then(|vertices| vertices.checked_add(FLOOR_VERTICES))
        .ok_or("Scene vertex count overflow")?;
    let bytes = vertices
        .checked_mul(std::mem::size_of::<Vertex>())
        .ok_or("Scene vertex byte count overflow")?;
    if bytes as u64 > VERTEX_BUFFER_BYTES {
        return Err("Scene exceeds the prototype's 8 MiB vertex budget");
    }
    Ok(vertices)
}

#[derive(Default)]
pub struct SceneGeometry {
    static_vertices: Vec<Vertex>,
    dynamic_vertices: Vec<Vertex>,
    obstacles: Vec<Aabb>,
    revision: u64,
    imported: bool,
    base_vertices: usize,
    pub static_builds: u64,
    pub dynamic_builds: u64,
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
        Ok(Self {
            static_vertices,
            base_vertices: cache.terrain_vertices,
            imported: true,
            revision: NEXT_REVISION.fetch_add(1, Ordering::Relaxed),
            static_builds: 1,
            ..Self::default()
        })
    }
    pub fn floor_vertices(&self) -> usize {
        if self.imported {
            self.base_vertices
        } else {
            FLOOR_VERTICES
        }
    }
    pub fn update(&mut self, world: &World) -> Result<(), &'static str> {
        if self.imported {
            // This preview scene is immutable. Collision proxies must not appear as grey cubes.
            if !world.bodies.is_empty() {
                return Err("Imported preview does not accept demo bodies");
            }
            self.dynamic_vertices.clear();
            return Ok(());
        }
        // Check before allocating or modifying the cached scene. A rejected world
        // leaves the previous geometry and its GPU cache revision intact.
        checked_vertex_count(world.bodies.len(), world.obstacles.len())?;
        if self.revision == 0 || self.obstacles != world.obstacles {
            if self.revision == 0 {
                append_floor(&mut self.static_vertices);
            }
            self.static_vertices.truncate(FLOOR_VERTICES);
            for obstacle in &world.obstacles {
                let center =
                    std::array::from_fn(|axis| (obstacle.min[axis] + obstacle.max[axis]) * 0.5);
                let size = std::array::from_fn(|axis| obstacle.max[axis] - obstacle.min[axis]);
                cube(&mut self.static_vertices, center, size, [0.42, 0.44, 0.48]);
            }
            self.obstacles.clone_from(&world.obstacles);
            self.revision = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
            self.static_builds += 1;
        }
        self.dynamic_vertices.clear();
        for (i, body) in world.bodies.iter().enumerate() {
            let color = if i % 3 == 0 {
                [0.55, 0.65, 0.30]
            } else {
                [0.62, 0.40, 0.22]
            };
            cube(&mut self.dynamic_vertices, body.position, [1.; 3], color);
        }
        self.dynamic_builds += 1;
        Ok(())
    }
    pub fn static_vertices(&self) -> &[Vertex] {
        &self.static_vertices
    }
    pub fn dynamic_vertices(&self) -> &[Vertex] {
        &self.dynamic_vertices
    }
    pub fn static_revision(&self) -> u64 {
        self.revision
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

    fn original_order(geometry: &SceneGeometry) -> Vec<Vertex> {
        let mut vertices = geometry.static_vertices[..FLOOR_VERTICES].to_vec();
        vertices.extend_from_slice(&geometry.dynamic_vertices);
        vertices.extend_from_slice(&geometry.static_vertices[FLOOR_VERTICES..]);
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
        let dynamic_storage = geometry.dynamic_vertices.as_ptr();
        let previous = geometry.dynamic_vertices.clone();
        world.bodies[0].position[0] += 1.;
        geometry.update(&world).unwrap();
        assert_eq!(geometry.static_revision(), revision);
        assert_eq!(geometry.static_builds, 1);
        assert_eq!(geometry.dynamic_builds, 2);
        assert_eq!(geometry.static_vertices.as_ptr(), static_storage);
        assert_eq!(geometry.dynamic_vertices.as_ptr(), dynamic_storage);
        assert_ne!(geometry.dynamic_vertices, previous);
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
        assert_eq!(geometry.static_vertices.len(), FLOOR_VERTICES + 36);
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
        let previous_dynamic = geometry.dynamic_vertices.clone();
        let previous_builds = (geometry.static_builds, geometry.dynamic_builds);
        let max_objects =
            (VERTEX_BUFFER_BYTES as usize / std::mem::size_of::<Vertex>() - FLOOR_VERTICES) / 36;
        assert!(checked_vertex_count(max_objects, 0).is_ok());
        assert!(checked_vertex_count(max_objects + 1, 0).is_err());
        assert!(checked_vertex_count(usize::MAX, 1).is_err());
        world
            .bodies
            .resize(max_objects + 1, world.bodies[0].clone());

        assert!(geometry.update(&world).is_err());
        assert_eq!(geometry.static_revision(), revision);
        assert_eq!(geometry.static_vertices, previous_static);
        assert_eq!(geometry.dynamic_vertices, previous_dynamic);
        assert_eq!(
            (geometry.static_builds, geometry.dynamic_builds),
            previous_builds
        );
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
            black_box(geometry.dynamic_vertices());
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
