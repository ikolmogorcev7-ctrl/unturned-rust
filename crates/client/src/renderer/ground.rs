//! Inventory definitions own the shapes. World items only contribute a position,
//! rotation and instance id. The renderer never moves items or decides eligibility.
use super::{Attachment, Renderer, Result};
use glam::{Quat, Vec3};
use native_engine::inventory::{DefinitionId, ItemId};
use serde::Deserialize;
use std::collections::BTreeMap;

#[path = "ground/gpu.rs"]
mod gpu;
#[path = "ground/steam.rs"]
mod steam;
pub(crate) use steam::GroundAnchor;
#[path = "ground/visibility.rs"]
mod visibility;
pub(super) use gpu::GroundGpu;
pub(super) use visibility::Instance;
#[path = "ground/window.rs"]
mod window;
pub(crate) use window::GroundWindow;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GroundItem {
    pub id: ItemId,
    pub kind: DefinitionId,
    /// Origin of the pre-rotated mesh, in native world metres.
    pub position: [f32; 3],
    pub rotation: Quat,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroundShape {
    pub kind: DefinitionId,
    pub shape: Attachment,
}

// Independent of the 8 MiB immutable scene buffer. At most 2.25 MiB of
// triangle lists and four 1 MiB RGBA sheets before mip generation.
const MAX_VERTICES: usize = 65_536;
const SIDE: usize = 512;
const MAX_SHEETS: usize = 4;
type Vertex = [f32; 9];

struct Mesh {
    half: Vec3,
    rotation: Quat,
    pivot: Vec3,
    vertices: Vec<Vertex>,
}

#[derive(Default)]
pub(crate) struct GroundModels {
    pub pages: Option<super::catalog::Index>,
    meshes: BTreeMap<DefinitionId, Mesh>,
    sheets: Vec<Vec<u8>>,
    pub light: Option<[f32; 4]>,
    pub particles: Option<Vec<GroundAnchor>>,
}

impl GroundModels {
    pub fn new<'a>(
        entries: impl Iterator<Item = (DefinitionId, &'a Attachment)>,
        sheet: &[u8],
    ) -> Result<Self> {
        let mut models = Self::default();
        models.add(entries, sheet.into())?;
        Ok(models)
    }

    /// A world prefab can override the held shape, or define the only model
    /// for a material without an Equip action. When no sheet is supplied,
    /// reuse the first sheet for textured shapes. Colours require no sheet.
    pub fn extend<'a>(
        &mut self,
        shapes: &[GroundShape],
        sheet: impl Into<std::borrow::Cow<'a, [u8]>>,
    ) -> Result<()> {
        self.add(shapes.iter().map(|m| (m.kind, &m.shape)), sheet.into())
    }

    fn add<'a>(
        &mut self,
        entries: impl Iterator<Item = (DefinitionId, &'a Attachment)>,
        sheet: std::borrow::Cow<'_, [u8]>,
    ) -> Result<()> {
        let layer = if sheet.is_empty() {
            (!self.sheets.is_empty()).then_some(0.)
        } else {
            if sheet.len() != SIDE * SIDE * 4 || self.sheets.len() >= MAX_SHEETS {
                return Err("Invalid ground texture sheet or too many layers".into());
            }
            Some(self.sheets.len() as f32)
        };
        let mut count: usize = self.meshes.values().map(|m| m.vertices.len()).sum();
        let mut additions = BTreeMap::new();
        for (kind, shape) in entries {
            if additions.contains_key(&kind) {
                return Err("Duplicate ground model".into());
            }
            count -= self.meshes.get(&kind).map_or(0, |m| m.vertices.len());
            if shape.indices.len() > MAX_VERTICES - count {
                return Err("Ground model vertex limit".into());
            }
            count += shape.indices.len();
            additions.insert(kind, Mesh::new(shape, layer)?);
        }
        if !sheet.is_empty() {
            // Shared dashboard pages require one owned copy. A standalone
            // page transfers its authenticated allocation directly.
            self.sheets.push(sheet.into_owned());
        }
        self.meshes.append(&mut additions);
        Ok(())
    }

    /// The same root pose drives the world mesh and its interaction shapes.
    pub fn local_pose(&self, kind: DefinitionId) -> Option<(Quat, [f32; 3])> {
        self.meshes
            .get(&kind)
            .map(|m| (m.rotation, m.pivot.to_array()))
    }

    pub fn half_extents(&self, kind: DefinitionId) -> Option<[f32; 3]> {
        self.meshes.get(&kind).map(|m| m.half.to_array())
    }
}

impl Mesh {
    fn new(shape: &Attachment, layer: Option<f32>) -> Result<Self> {
        let textured = !shape.uv.is_empty();
        let n = shape.vertices.len();
        if n == 0
            || n > MAX_VERTICES
            || shape.indices.is_empty()
            || !shape.indices.len().is_multiple_of(3)
            || shape.indices.iter().any(|&i| i as usize >= n)
            || shape
                .vertices
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 4.)
            || if textured {
                layer.is_none()
                    || !shape.colors.is_empty()
                    || shape.uv.len() != n
                    || shape
                        .uv
                        .iter()
                        .flatten()
                        .any(|v| !(0.0..SIDE as f32).contains(v))
            } else {
                shape.colors.len() != n
            }
        {
            return Err("Invalid ground mesh, indices, texture coordinates or colours".into());
        }

        // ItemManager.spawnItem uses Unity -90 X before rigid body motion.
        // Bake only the common coordinate basis. The rigid body determines
        // which face actually rests on the scene.
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for &idx in &shape.indices {
            let [x, y, z] = shape.vertices[idx as usize];
            let p = Vec3::new(x, -z, y);
            min = min.min(p);
            max = max.max(p);
        }
        let size = max - min;
        let center = 0.5 * (min + max);
        let half = size * 0.5;
        let pivot = Vec3::Y * half.y - center;
        let rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let mut vertices = Vec::with_capacity(shape.indices.len());
        for &index in &shape.indices {
            let i = index as usize;
            let [x, y, z] = shape.vertices[i];
            let p = Vec3::new(x, -z, y) + pivot;
            let (rgb, uv, texture) = if textured {
                (
                    [1.; 3],
                    shape.uv[i].map(|x| x / SIDE as f32),
                    layer.unwrap(),
                )
            } else {
                let [r, g, b, _] = shape.colors[i];
                ([r, g, b].map(super::linear_channel), [0.; 2], -1.)
            };
            vertices.push([p.x, p.y, p.z, rgb[0], rgb[1], rgb[2], uv[0], uv[1], texture]);
        }
        Ok(Self {
            half,
            rotation,
            pivot,
            vertices,
        })
    }
}

impl Renderer {
    pub(crate) fn install_ground(
        &mut self,
        mut models: GroundModels,
        bank: Option<&crate::item_particles::ParticleBank>,
    ) -> Result<()> {
        if self.ground.is_some() || self.material.is_some() || self.textures.is_none() {
            return Err("Ground models require one installation on a scene renderer".into());
        }
        if !models.meshes.is_empty() {
            let steam = steam::GroundSteam::install(&models, bank)?;
            let pages = models
                .pages
                .take()
                .map(super::catalog::Stream::new)
                .transpose()?;
            let mut gpu = GroundGpu::new(self, models, steam)?;
            if let Some(s) = &pages {
                gpu.add_ranges(s);
            }
            self.ground = Some(Box::new(gpu));
            self.pages = pages.map(Box::new);
        }
        Ok(())
    }

    pub(crate) fn set_ground(
        &mut self,
        items: &[GroundItem],
        feet: [f32; 3],
        selected: Option<(ItemId, [f32; 3])>,
        time: f64,
    ) -> Result<()> {
        if let Some(gpu) = &mut self.ground {
            gpu.set(items, feet, selected, time)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "ground/tests.rs"]
mod tests;
