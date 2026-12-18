//! Immutable per-material storage records for the matching HeldSurface.
//! UV scale and offset are baked into SurfaceVertex::uv_px, never applied here.
use super::held_surface::{HeldSurface, SurfaceMaterial};
use std::fmt;

#[cfg(test)]
#[path = "held_material/tests.rs"]
mod tests;

pub const SAMPLE_WGSL: &str = include_str!("held_material/sample.wgsl");

// Same resource bound as HeldSurface. One 48 KiB storage buffer at most.
const MAX_RECORDS: usize = 1024;
const TEXTURED: u32 = 1;
const SRGB: u32 = 2;
const BILINEAR: u32 = 4;
const CLAMP_U: u32 = 8;
const CLAMP_V: u32 = 16;
const HAS_MIPS: u32 = 32;

const SPECULAR: &str = "{fileID: 45, guid: 0000000000000000f000000000000000, type: 0}";
const METALLIC: &str = "{fileID: 46, guid: 0000000000000000f000000000000000, type: 0}";

// Preserve the distinction from built-in Specular for future stencil passes.
// The high bit of the low word belongs to our wire format, not a Unity fileID.
pub(crate) const DECAL_CUTOUT: u32 = 0x802d;

/// Storage buffer element. Family zero is unclassified, not a Standard fallback.
/// The original shader reference and texture transform stay in HeldSurface.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldMaterial {
    pub rect: [u32; 4],
    pub color: [f32; 4],
    pub flags: u32,
    pub mode: u32,
    pub cutoff: f32,
    pub family: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Count,
    Allocation,
    Material(usize),
    Region(usize),
    Sampling(usize),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "held material: {self:?}")
    }
}
impl std::error::Error for Error {}

pub struct HeldMaterials {
    records: Vec<HeldMaterial>,
}

impl HeldMaterials {
    /// Upload once with the same surface's sheet and vertex stream. The flat
    /// material index is unchanged, including on a selection of the bank.
    pub fn prepare(surface: &HeldSurface) -> Result<Self, Error> {
        Self::pack(surface.materials(), surface.side())
    }

    fn pack(source: &[SurfaceMaterial], side: u16) -> Result<Self, Error> {
        if !(1..=MAX_RECORDS).contains(&source.len()) {
            return Err(Error::Count);
        }
        let mut records = Vec::new();
        records
            .try_reserve_exact(source.len())
            .map_err(|_| Error::Allocation)?;
        if records.capacity() > MAX_RECORDS {
            return Err(Error::Allocation);
        }
        for (i, material) in source.iter().enumerate() {
            records.push(HeldMaterial::pack(material, side, i)?);
        }
        Ok(Self { records })
    }

    pub fn records(&self) -> &[HeldMaterial] {
        &self.records
    }

    /// Check once at installation. Mixed sheets require a UNORM view and
    /// per-texel decoding in held_sample. The alpha channel is always linear.
    pub fn supports_srgb_view(&self) -> bool {
        self.records
            .iter()
            .all(|m| m.flags & TEXTURED == 0 || m.flags & SRGB != 0)
    }
}

impl HeldMaterial {
    fn pack(m: &SurfaceMaterial, side: u16, index: usize) -> Result<Self, Error> {
        if m.mode > 1
            || !(0.0..=1.0).contains(&m.cutoff)
            || !m.color.iter().all(|v| (0.0..=1.0).contains(v))
            || m.shader.is_empty()
        {
            return Err(Error::Material(index));
        }
        let mut record = Self {
            rect: [0; 4],
            color: m.color,
            flags: 0,
            mode: m.mode.into(),
            cutoff: m.cutoff,
            family: match m.shader.as_str() {
                SPECULAR => 45,
                METALLIC => 46,
                _ if m.decal_cutout => DECAL_CUTOUT,
                _ => 0,
            },
        };
        if let Some(t) = m.texture {
            let [x, y] = t.origin.map(u32::from);
            let [w, h] = t.size.map(u32::from);
            // Widen first, so even two u16::MAX values cannot wrap.
            if w == 0 || h == 0 || x + w > u32::from(side) || y + h > u32::from(side) {
                return Err(Error::Region(index));
            }
            if t.filter_mode > 1 || t.wrap_u > 1 || t.wrap_v > 1 {
                return Err(Error::Sampling(index));
            }
            record.rect = [x, y, w, h];
            record.flags = TEXTURED;
            for (enabled, bit) in [
                (t.srgb, SRGB),
                (t.filter_mode == 1, BILINEAR),
                (t.wrap_u == 1, CLAMP_U),
                (t.wrap_v == 1, CLAMP_V),
                (t.mipmaps, HAS_MIPS),
            ] {
                if enabled {
                    record.flags |= bit;
                }
            }
        }
        Ok(record)
    }
}
