use super::{
    Error, Hook, Result,
    load::{Loader, lookup, read},
    manifest::{self, Item, bounded, label, unit},
    require,
};
use glam::{Mat4, Quat};
use std::sync::Arc;

/// Indices are local to this mesh. Winding, Z and UV already match the native kit.
pub struct Mesh {
    pub vertices: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub colors_unorm8: Option<Vec<[u8; 4]>>,
}
pub struct Texture {
    pub width: usize,
    pub height: usize,
    /// Row zero corresponds to V=0.
    pub rgba: Vec<u8>,
    pub srgb: bool,
    pub mipmaps: bool,
    pub filter_mode: u8,
    pub wrap_u: u8,
    pub wrap_v: u8,
}
pub struct Material {
    pub texture: Option<Arc<Texture>>,
    pub color: [f32; 4],
    pub scale: [f32; 2],
    pub offset: [f32; 2],
    pub mode: u8,
    pub cutoff: f32,
    pub shader: String,
    pub(crate) decal_cutout: bool,
}
pub struct Part {
    pub node: u8,
    /// Add this base once when constructing a combined LOD0 index buffer.
    pub first_vertex: usize,
    pub mesh: Arc<Mesh>,
    pub material: Arc<Material>,
}
pub(super) struct Node {
    pub name: String,
    pub parent: Option<u8>,
    pub rest: Mat4,
}
/// One authored emitter per held prefab. Only models with an emitter keep
/// the path of local rotations, in child-to-root order, alongside the mesh.
pub struct ParticleAnchor {
    pub model_guid: String,
    /// Prefab path before the runtime root is renamed for animation.
    pub prefab_path: String,
    pub node: u8,
    pub parent: u8,
    pub(super) chain: Vec<(u8, Quat)>,
}

pub(super) struct Model {
    pub anchor: Option<Arc<ParticleAnchor>>,
    pub nodes: Vec<Node>,
    pub parts: Vec<Part>,
    pub vertex_count: usize,
}

impl Model {
    /// Walk actual child names. A foreign instance or missing child yields a
    /// diagnostic null. Rig paths and cross-hand tracks are rejected.
    pub fn resolve(&self, item: &Item, path: &str) -> Result<Option<u8>> {
        let prefix = match item.hook {
            Hook::LeftHook => "Skeleton/Spine/Left_Shoulder/Left_Arm/Left_Hand/Left_Hook/",
            Hook::RightHook => "Skeleton/Spine/Right_Shoulder/Right_Arm/Right_Hand/Right_Hook/",
        };
        let mut words = path
            .strip_prefix(prefix)
            .ok_or(Error::Invalid("held hook path"))?
            .split('/');
        if words.next() != Some(item.instance_name.as_str()) {
            return Ok(None);
        }
        let mut id = 0;
        for word in words {
            let Some(j) = self
                .nodes
                .iter()
                .position(|n| n.parent == Some(id) && n.name == word)
            else {
                return Ok(None);
            };
            id = j as u8;
        }
        Ok(Some(id))
    }
}
impl Loader<'_> {
    fn texture(&mut self, key: &str) -> Result<Arc<Texture>> {
        let (j, r) = lookup(&self.index.textures, key)?;
        if let Some(t) = &self.textures[j] {
            return Ok(t.clone());
        }
        // Image extents and exact byte count were checked in index preflight.
        self.budget.check(r.bytes)?;
        let rgba = read(self.root, &r.file, r.bytes, &r.sha256, &mut self.usage)?;
        self.budget.vec(&rgba)?;
        let t = self.budget.shared(Texture {
            width: r.width,
            height: r.height,
            rgba,
            srgb: r.srgb == 1,
            mipmaps: r.mip == 1,
            filter_mode: r.filter,
            wrap_u: r.wrap_u,
            wrap_v: r.wrap_v,
        })?;
        self.textures[j] = Some(t.clone());
        Ok(t)
    }
    fn material(&mut self, key: &str) -> Result<Arc<Material>> {
        let (j, m) = lookup(&self.index.materials, key)?;
        if let Some(p) = &self.materials[j] {
            return Ok(p.clone());
        }
        let texture = m.texture.as_deref().map(|g| self.texture(g)).transpose()?;
        self.budget.charge(m.shader.len())?;
        let a = self.budget.shared(Material {
            texture,
            color: m.color,
            scale: m.scale,
            offset: m.offset,
            mode: m.mode,
            cutoff: m.cutoff,
            decal_cutout: m.forward.is_some(),
            shader: m.shader.clone(),
        })?;
        self.materials[j] = Some(a.clone());
        Ok(a)
    }
    fn mesh(&mut self, key: &str) -> Result<Arc<Mesh>> {
        let (j, r) = lookup(&self.index.meshes, key)?;
        if let Some(p) = &self.meshes[j] {
            return Ok(p.clone());
        }
        let m: manifest::Shape = self.decode(r)?;
        let count = m.vertices.len();
        require(
            count > 0
                && count == m.uv.len()
                && m.colors_unorm8.as_ref().is_none_or(|v| v.len() == count)
                && !m.indices.is_empty()
                && m.indices.len().is_multiple_of(3)
                && m.indices.iter().all(|&x| (x as usize) < count)
                && m.vertices.iter().all(|x| bounded(x, 1024.))
                && m.uv.iter().all(|x| bounded(x, 1024.)),
            "held mesh",
        )?;
        self.budget.vec(&m.vertices.0)?;
        self.budget.vec(&m.indices.0)?;
        self.budget.vec(&m.uv.0)?;
        if let Some(colors) = &m.colors_unorm8 {
            self.budget.vec(&colors.0)?;
        }
        let mesh = self.budget.shared(Mesh {
            vertices: m.vertices.0,
            indices: m.indices.0,
            uv: m.uv.0,
            colors_unorm8: m.colors_unorm8.map(|v| v.0),
        })?;
        self.meshes[j] = Some(mesh.clone());
        Ok(mesh)
    }
    pub fn model(&mut self, key: &str) -> Result<Arc<Model>> {
        let (j, r) = lookup(&self.index.models, key)?;
        if let Some(m) = &self.models[j] {
            return Ok(m.clone());
        }
        let model: manifest::Tree = self.decode(r)?;
        require(
            !model.nodes.is_empty() && model.empty_lod_slots <= 64,
            "held model size",
        )?;
        let mut nodes: Vec<Node> = self.budget.reserve(model.nodes.len())?;
        let mut parts = self
            .budget
            .reserve(model.nodes.iter().filter(|n| n.lod == Some(0)).count())?;
        let mut vertex_count = 0;
        let mut depths = [0usize; manifest::NODES];
        let mut local_rotations = [Quat::IDENTITY; manifest::NODES];
        let mut anchor = None;
        for (i, n) in model.nodes.0.into_iter().enumerate() {
            require(
                label(&n.name) && bounded(&n.t, 1024.) && bounded(&n.s, 8.) && unit(&n.r),
                "held node transform",
            )?;
            if let Some(parent) = n.parent {
                let p = usize::from(parent);
                require(
                    p < i
                        && depths[p] < 15
                        && !nodes
                            .iter()
                            .any(|a| a.parent == n.parent && a.name == n.name),
                    "held parent, depth or sibling",
                )?;
                depths[i] = depths[p] + 1;
            } else {
                let z = std::f32::consts::FRAC_1_SQRT_2;
                require(
                    i == 0 && n.t == [0.; 3] && n.s == [1.; 3] && n.r == [0., 0., z, z],
                    "held installation root",
                )?;
            }
            local_rotations[i] = Quat::from_array(n.r).normalize();
            if n.particle_anchor {
                let parent = n
                    .parent
                    .ok_or(Error::Invalid("held emitter without parent"))?;
                require(
                    anchor.is_none() && n.mesh.is_none(),
                    "ambiguous held emitter",
                )?;
                let mut chain = self.budget.reserve(depths[i] + 1)?;
                chain.push((i as u8, local_rotations[i]));
                let mut cursor = Some(parent);
                while let Some(index) = cursor {
                    let j = usize::from(index);
                    chain.push((index, local_rotations[j]));
                    cursor = nodes[j].parent;
                }
                let mut prefab_path = String::new();
                for &(index, _) in chain[1..].iter().rev() {
                    prefab_path.push_str(&nodes[usize::from(index)].name);
                    prefab_path.push('/');
                }
                prefab_path.push_str(&n.name);
                self.budget.charge(key.len() + prefab_path.capacity())?;
                anchor = Some(self.budget.shared(ParticleAnchor {
                    model_guid: key.to_owned(),
                    prefab_path,
                    node: i as u8,
                    parent,
                    chain,
                })?);
            }
            self.budget.charge(n.name.capacity())?;
            nodes.push(Node {
                name: n.name,
                parent: n.parent,
                rest: Mat4::from_scale_rotation_translation(
                    n.s.into(),
                    local_rotations[i],
                    n.t.into(),
                ),
            });
            match (n.mesh, n.material, n.lod, n.threshold) {
                (None, None, None, None) => (),
                (Some(g), Some(m), Some(level @ 0..=1), Some(limit))
                    if limit > 0. && limit <= 1. =>
                {
                    // Check both LODs, even when only the first will be exposed.
                    let mesh = self.mesh(&g)?;
                    let material = self.material(&m)?;
                    if level == 0 {
                        let first_vertex = vertex_count;
                        vertex_count += mesh.vertices.len();
                        require(vertex_count <= 65536, "held instance vertex limit")?;
                        parts.push(Part {
                            node: i as u8,
                            first_vertex,
                            mesh,
                            material,
                        });
                    }
                }
                _ => return Err(Error::Invalid("held part references")),
            }
        }
        require(vertex_count > 0, "empty held LOD0")?;
        let model = self.budget.shared(Model {
            anchor,
            nodes,
            parts,
            vertex_count,
        })?;
        self.models[j] = Some(model.clone());
        Ok(model)
    }
}
