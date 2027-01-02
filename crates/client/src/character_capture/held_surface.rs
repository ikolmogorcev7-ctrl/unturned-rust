//! Static LOD0 companion to held_parts. Prepare once, reuse slices for every
//! pose. No joint transforms, shader interpretation or graphics device here.
#[path = "held_surface/atlas.rs"]
mod atlas;
#[cfg(test)]
#[path = "held_surface/tests.rs"]
mod tests;

use super::held_parts::{HeldBank, HeldItem, Material, Texture};
use atlas::Layout;
pub use atlas::Region;
use std::{fmt, mem::size_of, ptr};

const MAX_IDS: usize = native_assets::cache::MAX_HELD_MODELS;
const MAX_RESOURCES: usize = 1024;
const MAX_PARTS: usize = 8192;
const MAX_VERTICES: usize = 262_144;
const MAX_INDICES: usize = 1_048_576;
const MAX_BYTES: usize = 8 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Side,
    Selection,
    Missing(u16),
    Geometry,
    Texture,
    DoesNotFit,
    Limit,
    Allocation,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "held surface: {self:?}")
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;

/// One-to-one with the local positions returned by HeldItem::sample.
/// Keep both the authored UV and the transformed, unwrapped local coordinate.
/// Do not interpolate a wrapped UV or a coordinate rounded to a sheet texel.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceVertex {
    pub uv: [f32; 2],
    pub uv_px: [f32; 2],
    pub color: [u8; 4],
    pub material: u32,
}

#[derive(Debug, PartialEq)]
pub struct SurfaceMaterial {
    pub texture: Option<Region>,
    pub color: [f32; 4],
    pub scale: [f32; 2],
    pub offset: [f32; 2],
    pub mode: u8,
    pub cutoff: f32,
    /// Opaque source identity, including shaders without a known implementation.
    pub shader: String,
    pub(crate) decal_cutout: bool,
}

/// Both offsets are relative to the owning item. The indices already
/// include first_vertex. Never add it again for a per-part draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartRange {
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub material: u32,
    pub node: u8,
    pub has_vertex_color: bool,
}

/// Global starts into the three packed slices. Two definitions using the
/// same model share their ranges. Each index starts from the item's origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemRange {
    pub id: u16,
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub first_part: u32,
    pub part_count: u32,
}
impl ItemRange {
    pub fn xyz_bytes(&self) -> usize {
        self.vertex_count as usize * size_of::<[f32; 3]>()
    }
}
pub struct ItemView<'a> {
    pub range: &'a ItemRange,
    pub vertices: &'a [SurfaceVertex],
    pub indices: &'a [u32],
    pub parts: &'a [PartRange],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    /// Owned capacities and inline data. Excludes HeldBank and temporary planning.
    pub retained_bytes: usize,
    pub models: usize,
    pub textures: usize,
    pub texels: usize,
    pub max_vertices: usize,
    pub max_indices: usize,
}

pub struct HeldSurface {
    side: u16,
    rgba: Vec<u8>,
    materials: Vec<SurfaceMaterial>,
    ranges: Vec<ItemRange>,
    parts: Vec<PartRange>,
    vertices: Vec<SurfaceVertex>,
    indices: Vec<u32>,
    usage: Usage,
}

impl HeldSurface {
    /// None selects every loaded ID. For Some, the set must be nonempty,
    /// unique and present. The requested order does not affect layout.
    pub fn prepare(bank: &HeldBank, ids: Option<&[u16]>, side: u16) -> Result<Self> {
        let mut plan = Plan::new(bank, ids, side)?;
        plan.layout.place()?;
        plan.build()
    }
    pub fn side(&self) -> u16 {
        self.side
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
    pub fn materials(&self) -> &[SurfaceMaterial] {
        &self.materials
    }
    pub fn ranges(&self) -> &[ItemRange] {
        &self.ranges
    }
    pub fn parts(&self) -> &[PartRange] {
        &self.parts
    }
    pub fn vertices(&self) -> &[SurfaceVertex] {
        &self.vertices
    }
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }
    pub fn usage(&self) -> Usage {
        self.usage
    }
    pub fn item(&self, id: u16) -> Option<ItemView<'_>> {
        let i = self.ranges.binary_search_by_key(&id, |x| x.id).ok()?;
        let r = &self.ranges[i];
        let slice = |first: u32, n: u32| first as usize..(first + n) as usize;
        Some(ItemView {
            range: r,
            vertices: &self.vertices[slice(r.first_vertex, r.vertex_count)],
            indices: &self.indices[slice(r.first_index, r.index_count)],
            parts: &self.parts[slice(r.first_part, r.part_count)],
        })
    }
}

fn reserved<T>(count: usize) -> Result<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(count).map_err(|_| Error::Allocation)?;
    Ok(v)
}
fn add(a: usize, b: usize, limit: usize) -> Result<usize> {
    a.checked_add(b).filter(|&n| n <= limit).ok_or(Error::Limit)
}
fn charge<T>(bytes: usize, count: usize) -> Result<usize> {
    add(
        bytes,
        count.checked_mul(size_of::<T>()).ok_or(Error::Limit)?,
        MAX_BYTES,
    )
}
fn allocate<T>(bytes: &mut usize, count: usize) -> Result<Vec<T>> {
    charge::<T>(*bytes, count)?;
    let v = reserved(count)?;
    *bytes = charge::<T>(*bytes, v.capacity())?;
    Ok(v)
}

struct Plan<'a> {
    layout: Layout<'a>,
    materials: Vec<&'a Material>,
    models: Vec<(&'a HeldItem, ItemRange)>,
    ranges: Vec<ItemRange>,
    parts: usize,
    vertices: usize,
    indices: usize,
    strings: usize,
}

impl<'a> Plan<'a> {
    fn new(bank: &'a HeldBank, ids: Option<&[u16]>, side: u16) -> Result<Self> {
        let count = ids.map_or(bank.items().len(), <[u16]>::len);
        if count == 0 || count > MAX_IDS {
            return Err(Error::Selection);
        }
        if let Some(ids) = ids {
            for (j, &id) in ids.iter().enumerate() {
                if ids[..j].contains(&id) {
                    return Err(Error::Selection);
                }
                if bank.item(id).is_none() {
                    return Err(Error::Missing(id));
                }
            }
        }
        let mut plan = Self {
            layout: Layout::new(side)?,
            models: reserved(count)?,
            ranges: reserved(count)?,
            materials: reserved(MAX_RESOURCES)?,
            parts: 0,
            vertices: 0,
            indices: 0,
            strings: 0,
        };
        for item in bank
            .items()
            .iter()
            .filter(|i| ids.is_none_or(|ids| ids.contains(&i.id)))
        {
            plan.include(item)?;
        }
        Ok(plan)
    }

    fn material_id(&self, m: &Material) -> Option<usize> {
        self.materials.iter().position(|&a| ptr::eq(a, m))
    }

    fn include(&mut self, item: &'a HeldItem) -> Result<()> {
        if let Some((_, range)) = self
            .models
            .iter()
            .find(|(i, _)| ptr::eq(i.parts(), item.parts()))
        {
            self.ranges.push(ItemRange {
                id: item.id,
                ..*range
            });
            return Ok(());
        }
        let first_vertex = self.vertices;
        let first_index = self.indices;
        let first_part = self.parts;
        self.parts = add(self.parts, item.parts().len(), MAX_PARTS)?;
        for p in item.parts() {
            let mesh = &p.mesh;
            // GPU-051 validates each local index. Count the concatenated
            // stream separately; there can be multiple instances per mesh.
            if p.first_vertex != self.vertices - first_vertex {
                return Err(Error::Geometry);
            }
            self.vertices = add(self.vertices, mesh.vertices.len(), MAX_VERTICES)?;
            self.indices = add(self.indices, mesh.indices.len(), MAX_INDICES)?;
            let m = &*p.material;
            if self.material_id(m).is_none() {
                if self.materials.len() >= MAX_RESOURCES {
                    return Err(Error::Limit);
                }
                if let Some(t) = &m.texture {
                    self.layout.add(t)?;
                }
                self.strings = add(self.strings, m.shader.len(), MAX_BYTES)?;
                self.materials.push(m);
            }
        }
        if self.vertices - first_vertex != item.vertex_count() {
            return Err(Error::Geometry);
        }
        // All counts were bounded by MAX_* before narrowing.
        let range = ItemRange {
            id: item.id,
            first_vertex: first_vertex as u32,
            vertex_count: item.vertex_count() as u32,
            first_index: first_index as u32,
            index_count: (self.indices - first_index) as u32,
            first_part: first_part as u32,
            part_count: item.parts().len() as u32,
        };
        self.models.push((item, range));
        self.ranges.push(range);
        Ok(())
    }

    fn build(self) -> Result<HeldSurface> {
        // Check the entire candidate before allocating the sheet or streams.
        // Recheck actual capacities as each reservation succeeds.
        let base = charge::<ItemRange>(size_of::<HeldSurface>(), self.ranges.capacity())?;
        let mut expected = charge::<u8>(base, self.layout.bytes())?;
        expected = charge::<SurfaceMaterial>(expected, self.materials.len())?;
        expected = charge::<PartRange>(expected, self.parts)?;
        expected = charge::<SurfaceVertex>(expected, self.vertices)?;
        expected = charge::<u32>(expected, self.indices)?;
        charge::<u8>(expected, self.strings)?;

        let mut bytes = base;
        let mut rgba = allocate(&mut bytes, self.layout.bytes())?;
        rgba.resize(self.layout.bytes(), 0);
        self.layout.write(&mut rgba);
        let mut materials = allocate(&mut bytes, self.materials.len())?;
        for m in &self.materials {
            let texture = m
                .texture
                .as_ref()
                .map(|t| self.layout.region(t).ok_or(Error::Texture))
                .transpose()?;
            let mut shader = String::new();
            shader
                .try_reserve_exact(m.shader.len())
                .map_err(|_| Error::Allocation)?;
            bytes = charge::<u8>(bytes, shader.capacity())?;
            shader.push_str(&m.shader);
            materials.push(SurfaceMaterial {
                texture,
                color: m.color,
                scale: m.scale,
                offset: m.offset,
                mode: m.mode,
                cutoff: m.cutoff,
                decal_cutout: m.decal_cutout,
                shader,
            });
        }
        let mut parts = allocate(&mut bytes, self.parts)?;
        let mut vertices = allocate(&mut bytes, self.vertices)?;
        let mut indices = allocate(&mut bytes, self.indices)?;
        let mut usage = Usage {
            retained_bytes: bytes,
            models: self.models.len(),
            textures: self.layout.len(),
            texels: self.layout.texels,
            max_vertices: 0,
            max_indices: 0,
        };
        for (item, range) in &self.models {
            usage.max_vertices = usage.max_vertices.max(item.vertex_count());
            usage.max_indices = usage.max_indices.max(range.index_count as usize);
            for p in item.parts() {
                let mesh = &p.mesh;
                let material = self.material_id(&p.material).ok_or(Error::Geometry)?;
                let a = &materials[material];
                // No fabricated white texel. Without a texture the unit scale
                // keeps the transformed UV available to the material.
                let dims = a.texture.map_or([1, 1], |t| t.size);
                let first_vertex = p.first_vertex as u32;
                parts.push(PartRange {
                    node: p.node,
                    material: material as u32,
                    has_vertex_color: mesh.colors_unorm8.is_some(),
                    first_vertex,
                    vertex_count: mesh.vertices.len() as u32,
                    first_index: indices.len() as u32 - range.first_index,
                    index_count: mesh.indices.len() as u32,
                });
                for (j, &uv) in mesh.uv.iter().enumerate() {
                    let uv_px = std::array::from_fn(|k| {
                        (uv[k] * a.scale[k] + a.offset[k]) * f32::from(dims[k])
                    });
                    let color = mesh.colors_unorm8.as_ref().map_or([255; 4], |c| c[j]);
                    vertices.push(SurfaceVertex {
                        uv,
                        uv_px,
                        color,
                        material: material as u32,
                    });
                }
                for &index in &mesh.indices {
                    let i = first_vertex
                        .checked_add(index)
                        .filter(|&x| x < range.vertex_count)
                        .ok_or(Error::Geometry)?;
                    indices.push(i);
                }
            }
        }
        Ok(HeldSurface {
            side: self.layout.side,
            rgba,
            materials,
            ranges: self.ranges,
            vertices,
            indices,
            parts,
            usage,
        })
    }
}
