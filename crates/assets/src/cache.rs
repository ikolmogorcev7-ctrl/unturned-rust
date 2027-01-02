//! Versioned local preview cache. Original content stays outside the repository.
/// Native PCM and source sound bindings; independent of the scene schema.
pub mod audio;
/// Presentation metadata is independent of the number of carried objects.
pub const MAX_DEFINITIONS: usize = 16_384;
/// A geometry package is separately limited by vertex/index and stream budgets.
pub const MAX_HELD_MODELS: usize = 512;

/// Bounded position-only character data; no source proof or native pose evaluation.
pub mod character;
/// Shared neutral material inputs. This does not change the scene-cache schema.
pub mod materials;
/// Scene-bound physical collider metadata, independent of movement and rendering.
pub mod surfaces;

use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fs,
    io::{Read, Write},
    path::Path,
};

pub const SCHEMA: u32 = 2;
pub const MAX_CACHE_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_VERTICES: usize = 220_000;
pub const MAX_TEXTURE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceFile {
    /// Path relative to the selected original installation, never an output path.
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terrain {
    pub origin: [f32; 2],
    pub spacing: f32,
    pub dimensions: [usize; 2],
    pub heights: Vec<f32>,
}

impl Terrain {
    /// Validate the cache grid's shape, finite samples and world bounds. The
    /// engine applies additional controller constraints when constructing its
    /// HeightField; a small renderable grid need not fit a standing capsule.
    pub fn validate(&self) -> Result<(), Box<dyn Error>> {
        let count = self.dimensions[0]
            .checked_mul(self.dimensions[1])
            .ok_or("Terrain dimensions overflow")?;
        if self.dimensions.iter().any(|&v| !(2..=1025).contains(&v))
            || count != self.heights.len()
            || !self.spacing.is_finite()
            || !(0.25..=64.).contains(&self.spacing)
            || self
                .origin
                .iter()
                .chain(&self.heights)
                .any(|v| !v.is_finite() || v.abs() > 8192.)
        {
            return Err("Invalid cached terrain".into());
        }
        if (0..2).any(|axis| {
            (f64::from(self.origin[axis])
                + (self.dimensions[axis] - 1) as f64 * f64::from(self.spacing))
            .abs()
                > 8192.
        }) {
            return Err("Cached terrain extent exceeds world bounds".into());
        }
        Ok(())
    }

    /// One native grid sample, using the same single f32 rounding as
    /// engine::terrain::HeightField::vertex. Separate f32 multiply/add can
    /// disagree at distant origins with fractional spacing. This accessor
    /// allocates nothing and remains checked even before envelope validation.
    pub fn vertex(&self, x: usize, z: usize) -> Option<[f32; 3]> {
        if x >= self.dimensions[0]
            || z >= self.dimensions[1]
            || !self.spacing.is_finite()
            || self.spacing <= 0.
        {
            return None;
        }
        let index = z.checked_mul(self.dimensions[0])?.checked_add(x)?;
        let position = [
            (f64::from(self.origin[0]) + x as f64 * f64::from(self.spacing)) as f32,
            *self.heights.get(index)?,
            (f64::from(self.origin[1]) + z as f64 * f64::from(self.spacing)) as f32,
        ];
        position.iter().all(|v| v.is_finite()).then_some(position)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderVertex {
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub uv: [f32; 2],
    /// -1 for vertex colour; otherwise an index into texture layers.
    pub texture: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureLayer {
    pub id: String,
    /// RGBA8, top row first. Each layer has texture_side squared pixels.
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub id: String,
    pub asset_guid: String,
    pub asset_name: String,
    pub vertices: [usize; 2],
}

/// A separate gameplay trigger, never a solid wall. Coordinates use the same
/// native world frame as visual geometry. Axes may have either handedness after
/// the SDK-to-native reflection, but must remain orthonormal (no sheared boxes).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ladder {
    pub id: String,
    pub instance_id: String,
    /// Original collider Transform position. SDK attachment uses this anchor,
    /// which is not generally the BoxCollider's translated center.
    pub anchor: [f32; 3],
    pub center: [f32; 3],
    pub half_extents: [f32; 3],
    pub axes: [[f32; 3]; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneCache {
    pub schema: u32,
    pub map: String,
    pub sdk_revision: String,
    pub source_version: String,
    pub rights_status: String,
    pub sources: Vec<SourceFile>,
    pub terrain: Terrain,
    pub spawn: [f32; 3],
    pub yaw_degrees: f32,
    pub vertices: Vec<RenderVertex>,
    pub terrain_vertices: usize,
    pub texture_side: u32,
    pub textures: Vec<TextureLayer>,
    pub instances: Vec<Instance>,
    /// Exact imported axis-aligned box colliders only. Other shapes are diagnostics.
    pub box_colliders: Vec<[[f32; 3]; 2]>,
    pub triangle_colliders: Vec<[[f32; 3]; 3]>,
    pub ladders: Vec<Ladder>,
    pub diagnostics: Vec<String>,
}

impl SceneCache {
    pub fn validate(&self) -> Result<(), Box<dyn Error>> {
        if self.schema != SCHEMA {
            return Err("Unsupported native scene cache schema; reimport Tutorial with the current native-assets tool".into());
        }
        let t = &self.terrain;
        t.validate()?;
        if self.vertices.len() > MAX_VERTICES
            || !self.vertices.len().is_multiple_of(3)
            || self.terrain_vertices > self.vertices.len()
            || self.terrain_vertices != (t.dimensions[0] - 1) * (t.dimensions[1] - 1) * 6
        {
            return Err("Invalid cached vertex count".into());
        }
        if !self.texture_side.is_power_of_two()
            || self.texture_side > 1024
            || self.textures.len() > 32
        {
            return Err("Invalid cache texture dimensions".into());
        }
        let layer_bytes = self.texture_side as usize * self.texture_side as usize * 4;
        if layer_bytes * self.textures.len() > MAX_TEXTURE_BYTES
            || self
                .textures
                .iter()
                .any(|t| t.rgba.len() != layer_bytes || t.id.len() > 1024)
        {
            return Err("Cache texture byte budget or length exceeded".into());
        }
        for v in &self.vertices {
            if v.position
                .iter()
                .chain(&v.color)
                .chain(&v.uv)
                .any(|v| !v.is_finite())
                || v.position.iter().any(|v| v.abs() > 8192.)
                || v.texture < -1
                || v.texture >= self.textures.len() as i32
            {
                return Err("Invalid cached render vertex or texture reference".into());
            }
        }
        if self
            .vertices
            .as_chunks::<3>()
            .0
            .iter()
            .any(|tri| tri.iter().any(|v| v.texture != tri[0].texture))
        {
            return Err("A triangle must have exactly one texture layer".into());
        }
        // A cache cannot display one ground while the controller samples another.
        let point = |x: usize, z: usize| t.vertex(x, z);
        let mut index = 0;
        for z in 0..t.dimensions[1] - 1 {
            for x in 0..t.dimensions[0] - 1 {
                for p in [
                    point(x, z),
                    point(x, z + 1),
                    point(x + 1, z + 1),
                    point(x, z),
                    point(x + 1, z + 1),
                    point(x + 1, z),
                ] {
                    if Some(self.vertices[index].position) != p {
                        return Err(
                            "Cached terrain geometry does not match canonical collision samples; reimport with the current native-assets tool".into()
                        );
                    }
                    index += 1;
                }
            }
        }
        if self.spawn.iter().any(|v| !v.is_finite() || v.abs() > 8192.)
            || !self.yaw_degrees.is_finite()
            || self.box_colliders.len() > 10_000
            || self.box_colliders.iter().any(|b| {
                (0..3).any(|i| !b[0][i].is_finite() || !b[1][i].is_finite() || b[0][i] >= b[1][i])
            })
        {
            return Err("Invalid cached spawn or collider".into());
        }
        if self.triangle_colliders.len() > 100_000
            || self
                .triangle_colliders
                .iter()
                .flatten()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 8192.)
        {
            return Err("Invalid cached triangle collider or budget exceeded".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        if self.instances.len() > 10_000 {
            return Err("Instance budget exceeded".into());
        }
        for instance in &self.instances {
            if instance.vertices[0] > instance.vertices[1]
                || instance.vertices[1] > self.vertices.len()
                || instance.vertices.iter().any(|v| v % 3 != 0)
                || instance.id.is_empty()
                || instance.id.len() > 1024
                || !ids.insert(&instance.id)
            {
                return Err("Invalid instance ID or vertex range".into());
            }
        }
        if self.ladders.len() > 10_000 {
            return Err("Ladder trigger budget exceeded".into());
        }
        let mut ladder_ids = std::collections::BTreeSet::new();
        for ladder in &self.ladders {
            if ladder.id.is_empty()
                || ladder.id.len() > 1024
                || !ladder_ids.insert(&ladder.id)
                || !ids.contains(&ladder.instance_id)
                || ladder
                    .anchor
                    .iter()
                    .chain(&ladder.center)
                    .any(|v| !v.is_finite() || v.abs() > 8192.)
                || ladder
                    .half_extents
                    .iter()
                    .any(|v| !v.is_finite() || !(0.0001..=1024.).contains(v))
            {
                return Err("Invalid ladder identity, anchor or extents".into());
            }
            for (i, axis) in ladder.axes.iter().enumerate() {
                if axis.iter().any(|v| !v.is_finite())
                    || (dot(*axis, *axis) - 1.).abs() > 0.0001
                    || (0..i).any(|j| dot(*axis, ladder.axes[j]).abs() > 0.0001)
                {
                    return Err(
                        "Ladder trigger axes must be orthonormal; sheared boxes are unsupported"
                            .into(),
                    );
                }
            }
        }
        if self.sources.len() > 10_000
            || self.sources.iter().any(|s| {
                s.sha256.len() != 64
                    || !s.sha256.bytes().all(|v| v.is_ascii_hexdigit())
                    || s.path.contains('\\')
                    || s.path.contains(':')
                    || s.path.split('/').any(|p| p == ".." || p.is_empty())
            })
        {
            return Err("Invalid source provenance".into());
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, Box<dyn Error>> {
        let file = fs::File::open(path)?;
        if file.metadata()?.len() > MAX_CACHE_BYTES {
            return Err("Scene cache exceeds 128 MiB".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_CACHE_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_CACHE_BYTES {
            return Err("Scene cache grew beyond budget".into());
        }
        Self::from_json(&bytes)
    }

    /// Validate the same bounded bytes used by scene-bound native companions.
    pub fn from_json(bytes: &[u8]) -> Result<Self, Box<dyn Error>> {
        if bytes.len() as u64 > MAX_CACHE_BYTES {
            return Err("Scene cache exceeds 128 MiB".into());
        }
        #[derive(Deserialize)]
        struct Version {
            schema: u32,
        }
        let version: Version = serde_json::from_slice(bytes)?;
        if version.schema != SCHEMA {
            return Err("Unsupported native scene cache schema; reimport Tutorial with the current native-assets tool".into());
        }
        let scene: Self = serde_json::from_slice(bytes)?;
        scene.validate()?;
        Ok(scene)
    }

    pub fn save_new(&self, path: &Path) -> Result<(), Box<dyn Error>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > MAX_CACHE_BYTES {
            return Err("Scene cache exceeds 128 MiB".into());
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(())
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> SceneCache {
        let mut scene = SceneCache {
            schema: SCHEMA,
            map: "synthetic".into(),
            sdk_revision: "test".into(),
            source_version: "test".into(),
            rights_status: "synthetic".into(),
            sources: vec![],
            terrain: Terrain {
                origin: [0.; 2],
                spacing: 4.,
                dimensions: [2; 2],
                heights: vec![0.; 4],
            },
            spawn: [1., 0., 1.],
            yaw_degrees: 0.,
            vertices: vec![
                RenderVertex {
                    position: [0.; 3],
                    color: [1.; 3],
                    uv: [0.; 2],
                    texture: -1
                };
                6
            ],
            terrain_vertices: 6,
            texture_side: 1,
            textures: vec![],
            instances: vec![],
            box_colliders: vec![],
            triangle_colliders: vec![],
            ladders: vec![],
            diagnostics: vec![],
        };
        for (v, p) in scene.vertices.iter_mut().zip([
            [0., 0., 0.],
            [0., 0., 4.],
            [4., 0., 4.],
            [0., 0., 0.],
            [4., 0., 4.],
            [4., 0., 0.],
        ]) {
            v.position = p;
        }
        scene
    }
    #[test]
    fn cache_roundtrip_is_atomic_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preview.json");
        let scene = example();
        scene.save_new(&path).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(
            SceneCache::load(&path).unwrap().terrain.heights,
            scene.terrain.heights
        );
        assert!(scene.save_new(&path).is_err());
        assert_eq!(bytes, fs::read(&path).unwrap());
    }
    #[test]
    fn rejects_invalid_lengths_references_versions_and_source_paths() {
        let mut scene = example();
        scene.schema += 1;
        assert!(scene.validate().is_err());
        scene = example();
        scene.terrain.heights.pop();
        assert!(scene.validate().is_err());
        scene = example();
        scene.vertices[0].texture = 0;
        assert!(scene.validate().is_err());
        scene = example();
        scene.vertices[0].uv[0] = f32::NAN;
        assert!(scene.validate().is_err());
        scene = example();
        scene.sources.push(SourceFile {
            path: "../original".into(),
            sha256: "0".repeat(64),
            bytes: 0,
        });
        assert!(scene.validate().is_err());
        scene = example();
        scene.textures.push(TextureLayer {
            id: "test".into(),
            rgba: vec![255; 4],
        });
        scene.vertices[0].texture = 0;
        assert!(scene.validate().is_err());
    }

    #[test]
    fn ladder_triggers_keep_reflected_axes_and_require_stable_instance_references() {
        let mut scene = example();
        scene.instances.push(Instance {
            id: "map/1".into(),
            asset_guid: "1".repeat(32),
            asset_name: "ladder".into(),
            vertices: [0, 6],
        });
        scene.ladders.push(Ladder {
            id: "map/1/trigger/42".into(),
            instance_id: "map/1".into(),
            anchor: [1., 2., 1.],
            center: [1., 2., 1.01],
            half_extents: [0.5, 0.075, 1.],
            axes: [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
        });
        scene.validate().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ladder.json");
        scene.save_new(&path).unwrap();
        let decoded = SceneCache::load(&path).unwrap();
        assert_eq!(decoded.ladders[0].axes, scene.ladders[0].axes);
        let mut malformed = scene.clone();
        malformed.ladders[0].instance_id = "map/missing".into();
        assert!(malformed.validate().is_err());
        malformed = scene.clone();
        malformed.ladders[0].axes[1] = [0.2, 0., 1.];
        assert!(malformed.validate().is_err());
        malformed = scene.clone();
        malformed.ladders[0].half_extents[0] = 0.;
        assert!(malformed.validate().is_err());
        malformed = scene.clone();
        malformed.ladders.push(scene.ladders[0].clone());
        assert!(malformed.validate().is_err());
    }

    #[test]
    fn schema_one_requests_reimport_without_silently_dropping_ladders() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.json");
        fs::write(&path, br#"{"schema":1}"#).unwrap();
        assert!(
            SceneCache::load(&path)
                .unwrap_err()
                .to_string()
                .contains("reimport")
        );
    }
}
