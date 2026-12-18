//! Offline assembly of the first Tutorial preview, with one explicit coordinate conversion.
//! SDK [x,y,z] becomes native [x,y,-z]. Mesh winding and height rows are reversed.
use crate::{
    bundle::{
        BundleReader, ImportedLadder, ImportedPrefab, ImportedTexture, NormalTransform,
        verify_ladder_contract,
    },
    cache::*,
    import_map, registry,
};
use glam::{Mat3, Quat, Vec3};
use std::{collections::BTreeMap, error::Error, path::Path};

const SIDE: u32 = 512;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[cfg(test)]
#[path = "preview/terrain_grid_tests.rs"]
mod terrain_grid_tests;

pub fn import_tutorial(
    installation: &Path,
    scratch: &Path,
    source_version: &str,
) -> Result<SceneCache> {
    let input = import_map::load_tutorial(&installation.join("Maps/Tutorial"))?;
    let mut guids: Vec<_> = input
        .placements
        .objects
        .iter()
        .filter_map(|p| p.guid.clone())
        .collect();
    guids.extend(
        input
            .tiles
            .iter()
            .flat_map(|t| t.material_guids.iter().flatten().cloned()),
    );
    guids.sort();
    guids.dedup();
    let registry = registry::resolve_tutorial_definitions(installation, &guids)?;
    eprintln!(
        "Tutorial: {} placements; resolving {} original definitions",
        input.placements.objects.len(),
        registry.assets.len()
    );
    let bundle_source = fingerprint(installation, "Bundles/core.masterbundle")?;
    let tag_source = fingerprint(installation, "Unturned_Data/globalgamemanagers")?;
    verify_ladder_contract(&installation.join("Unturned_Data/globalgamemanagers"))?;
    let mut bundle = BundleReader::open(&installation.join("Bundles/core.masterbundle"), scratch)?;
    eprintln!(
        "UnityFS {}: {} objects; {} bytes spooled on selected scratch drive",
        bundle.unity_version, bundle.object_count, bundle.expanded_bytes
    );
    let mut sources = input.sources.clone();
    sources.extend(registry.sources);
    // The compressed bundle is fingerprinted without reading its expanded bytes into memory.
    sources.push(bundle_source.clone());
    sources.push(tag_source.clone());
    let sdk_terrain = &input.terrain;
    let [columns, rows] = sdk_terrain.dimensions;
    let terrain = Terrain {
        origin: [
            sdk_terrain.origin[0],
            -(sdk_terrain.origin[1] + (rows - 1) as f32 * sdk_terrain.spacing),
        ],
        spacing: sdk_terrain.spacing,
        dimensions: sdk_terrain.dimensions,
        heights: sdk_terrain
            .heights
            .chunks_exact(columns)
            .rev()
            .flatten()
            .copied()
            .collect(),
    };
    let spawn = input
        .spawns
        .first()
        .ok_or("Tutorial contains no player spawn")?;
    let mut scene = SceneCache { schema: SCHEMA, map:"Tutorial".into(),
        sdk_revision:"c8f74c43e229e0510f246b17c0650c050ae0d203".into(),source_version:source_version.into(),rights_status:"not_assessed-local-preview-only".into(),
        // Provider.loadPlayerSpawn adds 0.5m exactly once on the new-player path.
        sources, terrain, spawn:mirror([spawn.point[0],spawn.point[1]+0.5,spawn.point[2]]),yaw_degrees:spawn.yaw_degrees,
        vertices:vec![],terrain_vertices:0,texture_side:SIDE,textures:vec![],instances:vec![],box_colliders:vec![],triangle_colliders:vec![],ladders:vec![],
        diagnostics:vec!["Preview: base colours and diffuse textures; original lighting/shader effects, seasonal redirects, foliage and animation are not yet reproduced".into(),
            "Terrain diffuse/splat composition is baked to a 512px preview layer; normal maps and original terrain shader remain pending".into(),
            "Native heightfield triangle diagonal is explicit; Unity TerrainCollider diagonal equivalence remains unverified".into()],
    };
    let definitions: BTreeMap<_, _> = registry
        .assets
        .into_iter()
        .map(|a| (a.guid.clone(), a))
        .collect();
    let mut terrain_images = BTreeMap::new();
    for (guid, def) in &definitions {
        if let Some(path) = &def.texture_path {
            terrain_images.insert(guid.clone(), bundle.decode_texture(path)?);
        }
    }
    let baked = bake_terrain(&input, &terrain_images)?;
    scene.textures.push(TextureLayer {
        id: "Tutorial/terrain-preview".into(),
        rgba: baked,
    });
    append_terrain(&mut scene)?;
    let mut prefabs = BTreeMap::<String, ImportedPrefab>::new();
    let min = sdk_terrain.origin;
    let max = [
        min[0] + (columns - 1) as f32 * 4.,
        min[1] + (rows - 1) as f32 * 4.,
    ];
    for placement in &input.placements.objects {
        if !(min[0]..=max[0]).contains(&placement.point[0])
            || !(min[1]..=max[1]).contains(&placement.point[2])
        {
            continue;
        }
        let guid = placement.guid.as_ref().ok_or("Map object has no GUID")?;
        let definition = definitions.get(guid).ok_or("Map asset GUID not resolved")?;
        if !prefabs.contains_key(guid) {
            let path = definition
                .prefab_path
                .as_deref()
                .ok_or("Map object has no prefab path")?;
            eprintln!("Importing {} ({guid})", definition.name);
            prefabs.insert(
                guid.clone(),
                bundle.import_level_object_prefab(path, definition.rubble_destroy)?,
            );
        }
        let prefab = prefabs.get(guid).ok_or("Prefab cache missing")?;
        let instance_id = format!("original/Tutorial/{}", placement.instance_id);
        let begin = scene.vertices.len();
        let [rx, ry, rz] = placement.euler_degrees.map(f32::to_radians);
        // Unity Quaternion.Euler applies Z, then X, then Y.
        let rotation =
            Quat::from_rotation_y(ry) * Quat::from_rotation_x(rx) * Quat::from_rotation_z(rz);
        let transform = |p: [f32; 3]| {
            mirror(
                (rotation
                    * (Vec3::from_array(p)
                        * if prefab.use_placement_scale {
                            Vec3::from_array(placement.scale)
                        } else {
                            Vec3::ONE
                        })
                    + Vec3::from_array(placement.point))
                .to_array(),
            )
        };
        let normal_transform = placement_normal_transform(
            rotation,
            if prefab.use_placement_scale {
                Vec3::from_array(placement.scale)
            } else {
                Vec3::ONE
            },
        )?;
        for primitive in &prefab.primitives {
            let texture = if let Some(image) = &primitive.material.texture {
                add_texture(&mut scene, image, &bundle_source.sha256)?
            } else {
                -1
            };
            let count = primitive.indices.len();
            if count % 3 != 0
                || scene
                    .vertices
                    .len()
                    .checked_add(count)
                    .is_none_or(|v| v > MAX_VERTICES)
            {
                return Err("Selected map exceeds native vertex budget".into());
            }
            for triangle in primitive.indices.as_chunks::<3>().0 {
                let indices = [
                    triangle[0] as usize,
                    triangle[2] as usize,
                    triangle[1] as usize,
                ];
                let points = indices.map(|i| {
                    primitive
                        .positions
                        .get(i)
                        .copied()
                        .map(transform)
                        .ok_or("Mesh index out of bounds")
                });
                let points = [points[0]?, points[1]?, points[2]?];
                let face_normal = (Vec3::from_array(points[1]) - Vec3::from_array(points[0]))
                    .cross(Vec3::from_array(points[2]) - Vec3::from_array(points[0]))
                    .normalize_or_zero();
                for (i, p) in indices.into_iter().zip(points) {
                    let normal = vertex_normal(
                        primitive.normals.as_deref(),
                        i,
                        normal_transform,
                        face_normal,
                    )?;
                    let light =
                        0.65 + 0.35 * normal.dot(Vec3::new(0.3, 1., 0.2).normalize()).max(0.);
                    let uv = primitive.uv.get(i).copied().ok_or("Missing UV vertex")?;
                    let color = primitive
                        .colors
                        .get(i)
                        .copied()
                        .ok_or("Missing colour vertex")?;
                    scene.vertices.push(RenderVertex {
                        position: p,
                        color: std::array::from_fn(|axis| {
                            color[axis] * primitive.material.color[axis] * light
                        }),
                        uv: [
                            uv[0] * primitive.material.uv_scale[0]
                                + primitive.material.uv_offset[0],
                            1. - (uv[1] * primitive.material.uv_scale[1]
                                + primitive.material.uv_offset[1]),
                        ],
                        texture,
                    });
                }
            }
        }
        for corners in &prefab.boxes {
            let points = corners.map(transform);
            if let Some(bounds) = exact_axis_aligned_box(points) {
                scene.box_colliders.push(bounds);
            } else {
                // Preserve the actual rotated box as a closed triangle surface.
                // Its larger world AABB is only useful for broad-phase queries.
                for face in [
                    [0, 4, 6, 2],
                    [1, 3, 7, 5],
                    [0, 1, 5, 4],
                    [2, 6, 7, 3],
                    [0, 2, 3, 1],
                    [4, 5, 7, 6],
                ] {
                    for tri in [[face[0], face[1], face[2]], [face[0], face[2], face[3]]] {
                        scene.triangle_colliders.push(tri.map(|i| points[i]));
                    }
                }
            }
        }
        if scene.triangle_colliders.len() + prefab.triangles.len() > 100_000 {
            return Err("Triangle collider budget exceeded".into());
        }
        scene.triangle_colliders.extend(
            prefab
                .triangles
                .iter()
                .map(|tri| [transform(tri[0]), transform(tri[2]), transform(tri[1])]),
        );
        for ladder in &prefab.ladders {
            scene
                .ladders
                .push(transform_ladder(ladder, &instance_id, transform)?);
        }
        scene.diagnostics.extend(
            prefab
                .diagnostics
                .iter()
                .map(|d| format!("{}: {d}", definition.name)),
        );
        if placement.material_palette_guid.is_some() {
            scene.diagnostics.push(format!(
                "{}: original material palette override remains pending",
                placement.instance_id
            ));
        }
        scene.instances.push(Instance {
            id: instance_id,
            asset_guid: guid.clone(),
            asset_name: definition.name.clone(),
            vertices: [begin, scene.vertices.len()],
        });
    }
    scene.diagnostics.sort();
    scene.diagnostics.dedup();
    if fingerprint(installation, "Bundles/core.masterbundle")?.sha256 != bundle_source.sha256 {
        return Err("Original bundle changed during import; cache was not published".into());
    }
    if fingerprint(installation, "Unturned_Data/globalgamemanagers")?.sha256 != tag_source.sha256 {
        return Err("Original TagManager changed during import; cache was not published".into());
    }
    scene.validate()?;
    Ok(scene)
}

fn transform_ladder(
    ladder: &ImportedLadder,
    instance_id: &str,
    transform: impl Fn([f32; 3]) -> [f32; 3],
) -> Result<Ladder> {
    let corners = ladder.corners.map(&transform);
    let center = (Vec3::from_array(corners[0]) + Vec3::from_array(corners[7])) * 0.5;
    let edges = [1, 2, 4].map(|i| Vec3::from_array(corners[i]) - Vec3::from_array(corners[0]));
    let lengths = edges.map(Vec3::length);
    if lengths.iter().any(|v| !v.is_finite() || *v < 0.0002) {
        return Err("Ladder trigger is degenerate after placement".into());
    }
    let axes = std::array::from_fn(|i| edges[i] / lengths[i]);
    let half = lengths.map(|v| v * 0.5);
    for (bits, actual) in corners.into_iter().enumerate() {
        let expected = (0..3).fold(center, |point, axis| {
            point + axes[axis] * half[axis] * if bits & (1 << axis) == 0 { -1. } else { 1. }
        });
        if (expected - Vec3::from_array(actual)).abs().max_element() > 0.001 {
            return Err("Ladder trigger corners do not form an oriented box".into());
        }
    }
    Ok(Ladder {
        id: format!("{instance_id}/ladder/{}", ladder.source_path_id),
        instance_id: instance_id.into(),
        anchor: transform(ladder.anchor),
        center: center.to_array(),
        half_extents: half,
        axes: axes.map(|axis| axis.to_array()),
    })
}

fn mirror([x, y, z]: [f32; 3]) -> [f32; 3] {
    [x, y, -z]
}

fn placement_normal_transform(rotation: Quat, scale: Vec3) -> Result<NormalTransform> {
    let linear = Mat3::from_quat(rotation) * Mat3::from_diagonal(scale);
    Ok(NormalTransform::from_columns(linear.to_cols_array_2d())?)
}

fn vertex_normal(
    normals: Option<&[[f32; 3]]>,
    index: usize,
    transform: NormalTransform,
    face: Vec3,
) -> Result<Vec3> {
    match normals {
        Some(normals) => {
            let normal = *normals.get(index).ok_or("Missing original normal vertex")?;
            Ok(Vec3::from_array(mirror(transform.apply(normal)?)))
        }
        None => Ok(face),
    }
}

fn add_texture(scene: &mut SceneCache, image: &ImportedTexture, source_hash: &str) -> Result<i32> {
    let id = format!("sha256:{source_hash}/{}", image.id);
    if let Some(index) = scene.textures.iter().position(|t| t.id == id) {
        return Ok(index as i32);
    }
    if scene.textures.len() >= 32 {
        return Err("Preview texture layer budget exceeded".into());
    }
    let mut rgba = vec![0; SIDE as usize * SIDE as usize * 4];
    for y in 0..SIDE {
        for x in 0..SIDE {
            let src = (((y as u64 * image.height as u64 / SIDE as u64) * image.width as u64)
                + (x as u64 * image.width as u64 / SIDE as u64)) as usize
                * 4;
            let dst = (y * SIDE + x) as usize * 4;
            rgba[dst..dst + 4].copy_from_slice(
                image
                    .rgba
                    .get(src..src + 4)
                    .ok_or("Invalid decoded image")?,
            );
        }
    }
    let index = scene.textures.len() as i32;
    scene.textures.push(TextureLayer { id, rgba });
    Ok(index)
}

fn append_terrain(scene: &mut SceneCache) -> Result<()> {
    let t = &scene.terrain;
    t.validate()?;
    let [columns, rows] = t.dimensions;
    let vertex_count = (columns - 1) * (rows - 1) * 6;
    if !scene.vertices.is_empty() || scene.terrain_vertices != 0 {
        return Err("Terrain must precede object geometry in the native cache".into());
    }
    if vertex_count > MAX_VERTICES {
        return Err("Terrain mesh exceeds native vertex budget".into());
    }
    scene.vertices.try_reserve_exact(vertex_count)?;
    let point = |x: usize, z: usize| -> Result<[f32; 3]> {
        t.vertex(x, z)
            .ok_or_else(|| "Invalid imported terrain grid sample".into())
    };
    for z in 0..rows - 1 {
        for x in 0..columns - 1 {
            for tri in [
                [point(x, z)?, point(x, z + 1)?, point(x + 1, z + 1)?],
                [point(x, z)?, point(x + 1, z + 1)?, point(x + 1, z)?],
            ] {
                for p in tri {
                    // The same shared grid vertex always gets the same normal.
                    // Interpolated lighting avoids visible triangle seams on slopes.
                    let gx = ((p[0] - t.origin[0]) / t.spacing).round() as usize;
                    let gz = ((p[2] - t.origin[1]) / t.spacing).round() as usize;
                    let x0 = gx.saturating_sub(1);
                    let x1 = (gx + 1).min(columns - 1);
                    let z0 = gz.saturating_sub(1);
                    let z1 = (gz + 1).min(rows - 1);
                    let dx = (t.heights[gz * columns + x1] - t.heights[gz * columns + x0])
                        / ((x1 - x0) as f32 * t.spacing);
                    let dz = (t.heights[z1 * columns + gx] - t.heights[z0 * columns + gx])
                        / ((z1 - z0) as f32 * t.spacing);
                    let normal = Vec3::new(-dx, 1., -dz).normalize();
                    let light =
                        0.65 + 0.35 * normal.dot(Vec3::new(0.3, 1., 0.2).normalize()).max(0.);
                    scene.vertices.push(RenderVertex {
                        position: p,
                        color: [light; 3],
                        uv: [
                            (p[0] - t.origin[0]) / ((columns - 1) as f32 * t.spacing),
                            (p[2] - t.origin[1]) / ((rows - 1) as f32 * t.spacing),
                        ],
                        texture: 0,
                    });
                }
            }
        }
    }
    scene.terrain_vertices = scene.vertices.len();
    Ok(())
}

fn bake_terrain(
    input: &import_map::TutorialInputs,
    images: &BTreeMap<String, ImportedTexture>,
) -> Result<Vec<u8>> {
    let t = &input.terrain;
    let span = [
        (t.dimensions[0] - 1) as f32 * t.spacing,
        (t.dimensions[1] - 1) as f32 * t.spacing,
    ];
    let mut out = vec![255; SIDE as usize * SIDE as usize * 4];
    for py in 0..SIDE {
        for px in 0..SIDE {
            let p = [
                t.origin[0] + (px as f32 + 0.5) / SIDE as f32 * span[0],
                t.origin[1] + span[1] - (py as f32 + 0.5) / SIDE as f32 * span[1],
            ];
            let coord = p.map(|v| (v / 1024.).floor() as i32);
            let tile = input
                .tiles
                .iter()
                .find(|t| t.coord == coord)
                .ok_or("Terrain tile definition missing")?;
            let splat = input
                .splatmaps
                .iter()
                .find(|t| t.coord == coord)
                .ok_or("Terrain splatmap missing")?;
            let sx = ((p[0] - coord[0] as f32 * 1024.) / 4.).floor() as usize;
            let sz = ((p[1] - coord[1] as f32 * 1024.) / 4.).floor() as usize;
            let weights = splat
                .weights
                .get(sz * 256 + sx)
                .ok_or("Splat sample outside tile")?;
            let total: u32 = weights.iter().map(|v| u32::from(*v)).sum();
            if total == 0 {
                return Err("Terrain splat weights have no active material".into());
            }
            let mut color = [0f32; 3];
            for (layer, weight) in weights.iter().enumerate().filter(|(_, w)| **w > 0) {
                let guid = tile
                    .material_guids
                    .get(layer)
                    .and_then(Option::as_ref)
                    .ok_or("Weighted terrain layer has no GUID")?;
                let image = images
                    .get(guid)
                    .ok_or("Terrain diffuse texture not resolved")?;
                // Vanilla SDK's unreadable texture fallback is a 16m repeat period.
                let u = (p[0] / 16.).rem_euclid(1.);
                let v = 1. - (p[1] / 16.).rem_euclid(1.);
                let x = (u * image.width as f32) as u32 % image.width;
                let y = (v * image.height as f32) as u32 % image.height;
                let i = (y * image.width + x) as usize * 4;
                for (axis, component) in color.iter_mut().enumerate() {
                    *component +=
                        image.rgba[i + axis] as f32 * u32::from(*weight) as f32 / total as f32;
                }
            }
            let i = (py * SIDE + px) as usize * 4;
            for axis in 0..3 {
                out[i + axis] = color[axis].round().clamp(0., 255.) as u8;
            }
        }
    }
    Ok(out)
}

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
    if (0..3).any(|axis| max[axis] - min[axis] <= epsilon) {
        return None;
    }
    if points.iter().any(|p| {
        (0..3).any(|axis| {
            (p[axis] - min[axis]).abs() > epsilon && (p[axis] - max[axis]).abs() > epsilon
        })
    }) {
        return None;
    }
    Some([min, max])
}

fn fingerprint(root: &Path, relative: &str) -> Result<SourceFile> {
    use sha2::{Digest, Sha256};
    use std::{fs, io::Read};
    let path = root.join(relative);
    let before = fs::metadata(&path)?;
    let mut file = fs::File::open(&path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 65536];
    let mut bytes = 0;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        bytes += n as u64;
    }
    let after = fs::metadata(&path)?;
    if bytes != before.len()
        || before.len() != after.len()
        || before.modified()? != after.modified()?
    {
        return Err("Bundle changed during import".into());
    }
    Ok(SourceFile {
        path: relative.into(),
        sha256: format!("{:x}", hasher.finalize()),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_normal_uses_inverse_scale_rotation_and_one_world_reflection() {
        let transform = placement_normal_transform(
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(2., 1., 4.),
        )
        .unwrap();
        let actual = vertex_normal(Some(&[[1., 1., 1.]]), 0, transform, Vec3::ZERO).unwrap();
        // Inverse scale gives (.5,1,.25), Y90 gives (.25,1,-.5),
        // and the SDK-to-native Z reflection gives (.25,1,.5).
        let expected = Vec3::new(1., 4., 2.) / 21_f32.sqrt();
        assert!((actual - expected).abs().max_element() < 1e-6);
    }

    #[test]
    fn face_fallback_is_only_used_when_original_normals_are_absent() {
        let transform = placement_normal_transform(Quat::IDENTITY, Vec3::ONE).unwrap();
        let face = Vec3::new(0., 1., 0.);
        assert_eq!(vertex_normal(None, 0, transform, face).unwrap(), face);
        let actual = vertex_normal(Some(&[[1., 0., 0.]]), 0, transform, face).unwrap();
        assert_eq!(actual, Vec3::X);
        assert!(vertex_normal(Some(&[[0.; 3]]), 0, transform, face).is_err());
        assert!(vertex_normal(Some(&[[f32::NAN; 3]]), 0, transform, face).is_err());
        assert!(vertex_normal(Some(&[]), 0, transform, face).is_err());
    }
}
