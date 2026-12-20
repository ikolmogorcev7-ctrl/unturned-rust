//! One immutable installation for a fixed held-model selection. Dynamic XYZ,
//! outfit prefixes and device allocations belong to the caller.
use super::{
    held_material::{self, HeldMaterial, HeldMaterials},
    held_mips::{self, HeldMips, MipRecord},
    held_parts::HeldBank,
    held_surface::{self, HeldSurface, ItemRange, PartRange},
};
use std::{
    fmt,
    mem::{self, size_of, size_of_val},
};

#[cfg(test)]
#[path = "held_upload/tests.rs"]
mod tests;

pub const VERTEX_WGSL: &str = include_str!("held_upload/vertex.wgsl");

// CharacterPlan::set_held_ranges operates on unique models, not definitions.
// These are necessary limits before adding the caller's mesh prefix.
const MAX_SLOTS: usize = native_assets::cache::MAX_HELD_MODELS;
const MAX_VERTICES: usize = 100_000;
const MAX_ACTIVE: usize = 50_000;
const MAX_INDICES: usize = 150_000;
const MAX_RETAINED: usize = 4 << 20;
const MAX_PREPARE: usize = 13 << 20;

#[derive(Clone, Copy)]
pub enum Levels<'a> {
    BaseOnly,
    /// Pin the digest independently and limit reads to held_mips::MAX_PACK_BYTES.
    Packed {
        bytes: &'a [u8],
        sha256: &'a str,
    },
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldVertex {
    pub uv_px: [f32; 2],
    pub color: [u8; 4],
    pub material: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Surface(held_surface::Error),
    Materials(held_material::Error),
    Levels(held_mips::Error),
    Missing(u16),
    UnknownShader { id: u16, material: u32 },
    IndicesTaken,
    Budget,
    Allocation,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "held upload: {self:?}")
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;

/// Byte counts at installation, including the index stream before transfer.
/// Bounds cover charged capacities, not OS/allocator overhead or device memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    pub vertex_bytes: usize,
    pub index_bytes: usize,
    pub material_bytes: usize,
    pub address_bytes: usize,
    pub rgba_bytes: usize,
    pub payload_bytes: usize,
    pub retained_bound: usize,
    pub prepare_bound: usize,
    pub with_inputs_bound: usize,
    pub max_vertices: usize,
}

fn sum(parts: &[usize], limit: usize) -> Result<usize> {
    parts.iter().try_fold(0usize, |total, n| {
        total
            .checked_add(*n)
            .filter(|v| *v <= limit)
            .ok_or(Error::Budget)
    })
}
fn bytes<T>(n: usize) -> Result<usize> {
    n.checked_mul(size_of::<T>()).ok_or(Error::Budget)
}

fn reserve<T>(count: usize) -> Result<Vec<T>> {
    let mut dst = Vec::new();
    dst.try_reserve_exact(count)
        .map_err(|_| Error::Allocation)?;
    if dst.capacity() > count {
        return Err(Error::Budget);
    }
    Ok(dst)
}
fn copy<T: Copy>(src: &[T]) -> Result<Vec<T>> {
    let mut dst = reserve(src.len())?;
    dst.extend_from_slice(src);
    Ok(dst)
}

fn check_limits(models: usize, active: usize, vertices: usize, indices: usize) -> Result<()> {
    if !(1..=MAX_SLOTS).contains(&models)
        || !(1..=MAX_ACTIVE).contains(&active)
        || !(active..=MAX_VERTICES).contains(&vertices)
        || !(3..=MAX_INDICES).contains(&indices)
        || !indices.is_multiple_of(3)
    {
        return Err(Error::Budget);
    }
    Ok(())
}

impl Usage {
    fn plan(
        s: &HeldSurface,
        m: &HeldMaterials,
        levels: &HeldMips<'_>,
        inputs: usize,
    ) -> Result<Self> {
        let vertex_bytes = bytes::<HeldVertex>(s.vertices().len())?;
        let index_bytes = size_of_val(s.indices());
        let material_bytes = size_of_val(m.records());
        let address_bytes = size_of_val(levels.records());
        let rgba_bytes = s.rgba().len();
        let payload_bytes = sum(
            &[
                vertex_bytes,
                index_bytes,
                material_bytes,
                address_bytes,
                rgba_bytes,
            ],
            MAX_RETAINED,
        )?;
        // GPU-053 owns its Vec and bounds its capacity to 1024. Keep that
        // owner and conservatively charge all unused slots as well.
        let material_slack = bytes::<HeldMaterial>(1024)?
            .checked_sub(material_bytes)
            .ok_or(Error::Budget)?;
        let retained_bound = sum(
            &[
                size_of::<HeldUpload>(),
                payload_bytes,
                material_slack,
                size_of_val(s.ranges()),
                size_of_val(s.parts()),
                bytes::<Entry>(s.ranges().len())?,
                bytes::<[usize; 2]>(s.usage().models)?,
            ],
            MAX_RETAINED,
        )?;
        // Charge overlapping owners. 128 KiB covers GPU-052's temporary
        // shelf entries, model and material refs, GPU-054's fixed arrays,
        // digest formatting and small headers. The largest base scratch
        // and both GPU-054 vectors are charged even during final packing.
        let scratch = s
            .materials()
            .iter()
            .filter_map(|src| src.texture)
            .map(|r| 4 * usize::from(r.size[0]) * usize::from(r.size[1]))
            .max()
            .unwrap_or(0);
        let prepare_bound = sum(
            &[
                s.usage().retained_bytes,
                retained_bound,
                128 << 10,
                scratch,
                address_bytes,
                bytes::<u32>(levels.uploads().len())?,
            ],
            MAX_PREPARE,
        )?;
        Ok(Self {
            vertex_bytes,
            index_bytes,
            material_bytes,
            address_bytes,
            rgba_bytes,
            payload_bytes,
            retained_bound,
            prepare_bound,
            with_inputs_bound: sum(&[inputs, prepare_bound], usize::MAX)?,
            max_vertices: s.usage().max_vertices,
        })
    }
}

struct Entry {
    id: u16,
    // Ok = physical slot, Err = first unsupported material in the model.
    slot: std::result::Result<u16, u32>,
}

/// Keep only this map once all static streams have been installed.
pub struct HeldSelection(Vec<Entry>);
impl HeldSelection {
    pub fn slot(&self, id: u16) -> Result<usize> {
        let i = self
            .0
            .binary_search_by_key(&id, |e| e.id)
            .map_err(|_| Error::Missing(id))?;
        self.0[i]
            .slot
            .map(usize::from)
            .map_err(|material| Error::UnknownShader { id, material })
    }
    pub fn unknown_ids(&self) -> impl Iterator<Item = u16> + '_ {
        self.0.iter().filter(|e| e.slot.is_err()).map(|e| e.id)
    }
}

pub struct HeldUpload {
    vertices: Vec<HeldVertex>,
    indices: Vec<u32>,
    materials: HeldMaterials,
    addresses: Vec<MipRecord>,
    rgba: Vec<u8>,
    side: u16,
    ranges: Vec<ItemRange>,
    parts: Vec<PartRange>,
    sizes: Vec<[usize; 2]>,
    selection: HeldSelection,
    usage: Usage,
}

impl HeldUpload {
    /// Build once for this bank, selection, sheet and level policy. All
    /// source borrows end here. An error never mutates a prior installation.
    /// Unsupported models retain their geometry for diagnostics. Only use
    /// slot(id) for drawing: it rejects the entire affected model.
    pub fn prepare(
        bank: &HeldBank,
        ids: Option<&[u16]>,
        side: u16,
        levels: Levels<'_>,
    ) -> Result<Self> {
        let pack_bytes = match levels {
            Levels::Packed { bytes, .. } => bytes.len(),
            Levels::BaseOnly => 0,
        };
        if pack_bytes > held_mips::MAX_PACK_BYTES {
            return Err(Error::Levels(held_mips::Error::Length));
        }
        let inputs = sum(&[bank.usage().retained_bytes, pack_bytes], usize::MAX)?;
        let surface = HeldSurface::prepare(bank, ids, side).map_err(Error::Surface)?;
        let used = surface.usage();
        check_limits(
            used.models,
            used.max_vertices,
            surface.vertices().len(),
            surface.indices().len(),
        )?;
        let materials = HeldMaterials::prepare(&surface).map_err(Error::Materials)?;
        let mips = match levels {
            Levels::BaseOnly => HeldMips::base_only(&materials),
            Levels::Packed { bytes, sha256 } => {
                HeldMips::prepare(&surface, &materials, bytes, sha256)
            }
        }
        .map_err(Error::Levels)?;
        let usage = Usage::plan(&surface, &materials, &mips, inputs)?;

        let ranges = copy(surface.ranges())?;
        let mut sizes = reserve(used.models)?;
        let mut entries: Vec<Entry> = reserve(ranges.len())?;
        for (i, r) in ranges.iter().enumerate() {
            // GPU-052 packs a model at first use. Later aliases share its
            // complete range, including the unknown-shader decision.
            let slot = if let Some(j) = ranges[..i]
                .iter()
                .position(|old| old.first_vertex == r.first_vertex)
            {
                entries[j].slot
            } else {
                let slot = sizes.len();
                sizes.push([r.vertex_count as usize, r.index_count as usize]);
                let start = r.first_part as usize;
                let parts = &surface.parts()[start..start + r.part_count as usize];
                match parts
                    .iter()
                    .find(|p| materials.records()[p.material as usize].family == 0)
                {
                    Some(p) => Err(p.material),
                    None => Ok(slot as u16),
                }
            };
            entries.push(Entry { id: r.id, slot });
        }
        let mut vertices = reserve(surface.vertices().len())?;
        vertices.extend(surface.vertices().iter().map(|v| HeldVertex {
            uv_px: v.uv_px,
            color: v.color,
            material: v.material,
        }));
        let mut rgba = copy(surface.rgba())?;
        for level in mips.uploads() {
            let [x, y, w, _] = level.rect.map(|n| n as usize);
            for (row, data) in level.rgba.chunks_exact(4 * w).enumerate() {
                let start = 4 * ((row + y) * usize::from(side) + x);
                rgba[start..start + data.len()].copy_from_slice(data);
            }
        }
        Ok(Self {
            vertices,
            indices: copy(surface.indices())?,
            materials,
            addresses: copy(mips.records())?,
            rgba,
            side,
            ranges,
            parts: copy(surface.parts())?,
            sizes,
            selection: HeldSelection(entries),
            usage,
        })
    }

    pub fn usage(&self) -> Usage {
        self.usage
    }
    pub fn side(&self) -> u16 {
        self.side
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
    pub fn vertices(&self) -> &[HeldVertex] {
        &self.vertices
    }
    pub fn materials(&self) -> &[HeldMaterial] {
        self.materials.records()
    }
    pub fn supports_srgb_view(&self) -> bool {
        self.materials.supports_srgb_view()
    }
    pub fn addresses(&self) -> &[MipRecord] {
        &self.addresses
    }
    pub fn ranges(&self) -> &[ItemRange] {
        &self.ranges
    }
    pub fn parts(&self) -> &[PartRange] {
        &self.parts
    }
    /// Each index is relative to the model's first vertex. Empty after transfer.
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }
    pub fn take_indices(&mut self) -> Result<Vec<u32>> {
        if self.indices.is_empty() {
            return Err(Error::IndicesTaken);
        }
        Ok(mem::take(&mut self.indices))
    }
    /// One pair per distinct model in upload order. Never use an ID's
    /// ordinal as its slot. Use slot(id) for CharacterFrame::with_held.
    pub fn sizes(&self) -> &[[usize; 2]] {
        &self.sizes
    }
    pub fn slot(&self, id: u16) -> Result<usize> {
        self.selection.slot(id)
    }
    pub fn unknown_ids(&self) -> impl Iterator<Item = u16> + '_ {
        self.selection.unknown_ids()
    }
    pub fn into_selection(self) -> HeldSelection {
        self.selection
    }
}
