//! Inventory view of schema 4 geometry. Only part descriptors survive setup.
//! The pose stays in the hand stream. Keep only the shared UVs and indices
//! needed by the dashboard, never the positions, colors or animation data.
use super::{Gear, Result};
use crate::{held_material::HeldMaterial, held_parts::HeldBank, held_upload::HeldUpload};
use std::{collections::BTreeMap, sync::Arc};

const SIDE: usize = 512;
const ROW: usize = SIDE * 4;

pub(crate) struct InspectParts {
    pub items: BTreeMap<u16, Vec<Section>>,
    pixels: Vec<u8>,
    pub row: usize,
}

pub(crate) struct PortraitMesh {
    pub vertices: Box<[[f32; 2]]>,
    pub indices: Box<[u32]>,
}

pub(crate) struct Section {
    pub first: usize,
    pub mesh: Arc<PortraitMesh>,
    pub material: HeldMaterial,
    pub address: u32,
    scale: [f32; 2],
    offset: [f32; 2],
}

impl Section {
    pub fn uv(&self, index: usize) -> [f32; 2] {
        let v = self.mesh.vertices[index];
        std::array::from_fn(|i| {
            (v[i] * self.scale[i] + self.offset[i]) * self.material.rect[i + 2].max(1) as f32
        })
    }
}

// One 32-bit lane in the triangle packet. Bit 31 is clear for a legacy
// garment (a nonnegative atlas ordinate). Preserve the source family.
fn address(m: HeldMaterial, [first, count, _, _]: [u32; 4]) -> Result<u32> {
    let family = match m.family {
        45 => 0,
        46 => 1,
        crate::held_material::DECAL_CUTOUT => 2,
        _ => return Err("Unknown inventory surface".into()),
    };
    if m.flags >= 64 || m.mode > 1 || first >= 16384 || count > 8 {
        return Err("Inventory material outside packet range".into());
    }
    Ok(1 << 31 | family << 25 | m.mode << 24 | count << 20 | first << 6 | m.flags)
}

impl InspectParts {
    pub(crate) fn prepare(gear: &Gear) -> Result<Option<Self>> {
        let prepared = gear.inspect_parts.take();
        if prepared.is_none() && gear.models.iter().any(|m| m.compact.is_some()) {
            return Err("Missing inventory part descriptors".into());
        }
        Ok(prepared)
    }

    pub(super) fn build(bank: &HeldBank, pack: &HeldUpload) -> Result<Self> {
        let mut meshes = BTreeMap::new();
        if usize::from(pack.side()) != SIDE || !pack.supports_srgb_view() {
            return Err("Incompatible inventory material atlas".into());
        }
        let mut items = BTreeMap::new();
        for range in pack.ranges() {
            let item = bank.item(range.id).ok_or("Missing inventory model")?;
            let start = range.first_part as usize;
            let parts = &pack.parts()[start..start + range.part_count as usize];
            if parts.len() != item.parts().len() {
                return Err("Inventory part count mismatch".into());
            }
            let mut sections = Vec::with_capacity(parts.len());
            for (p, r) in item.parts().iter().zip(parts) {
                if p.first_vertex != r.first_vertex as usize
                    || p.mesh.vertices.len() != r.vertex_count as usize
                    || p.mesh.indices.len() != r.index_count as usize
                    || p.node != r.node
                {
                    return Err("Inventory mesh range mismatch".into());
                }
                let index = r.material as usize;
                let material = pack.materials()[index];
                sections.push(Section {
                    first: p.first_vertex,
                    mesh: meshes
                        .entry(Arc::as_ptr(&p.mesh))
                        .or_insert_with(|| {
                            Arc::new(PortraitMesh {
                                vertices: p.mesh.uv.as_slice().into(),
                                indices: p.mesh.indices.as_slice().into(),
                            })
                        })
                        .clone(),
                    material,
                    address: address(material, pack.addresses()[index].0)?,
                    scale: p.material.scale,
                    offset: p.material.offset,
                });
                #[cfg(test)]
                {
                    let section = sections.last().unwrap();
                    for i in 0..section.mesh.vertices.len() {
                        let actual =
                            pack.vertices()[range.first_vertex as usize + p.first_vertex + i];
                        assert_eq!(actual.uv_px, section.uv(i));
                        assert_eq!(actual.material, r.material);
                    }
                }
            }
            items.insert(range.id, sections);
        }

        // Copy only for installation into the existing left side of the
        // overlay. The address directory uses linear alpha on the sRGB image.
        let rows = (pack.addresses().len() * 8).div_ceil(SIDE);
        let mut pixels = Vec::new();
        pixels.try_reserve_exact((SIDE + rows) * ROW)?;
        pixels.extend_from_slice(pack.rgba());
        pixels.resize((SIDE + rows) * ROW, 0);
        let alpha = pixels[SIDE * ROW..].iter_mut().skip(3).step_by(4);
        for (dst, value) in alpha.zip(
            pack.addresses()
                .iter()
                .flat_map(|r| r.0)
                .flat_map(|n| (n as u16).to_le_bytes()),
        ) {
            *dst = value;
        }
        Ok(Self {
            items,
            pixels,
            row: 0,
        })
    }

    pub fn install(&mut self, left: &mut Vec<u8>) -> Result<()> {
        self.row = left.len() / ROW;
        if self.pixels.is_empty()
            || !left.len().is_multiple_of(ROW)
            || self.row + self.pixels.len() / ROW > 8192
        {
            return Err("Inventory surface exceeds overlay".into());
        }
        left.try_reserve_exact(self.pixels.len())?;
        left.extend(std::mem::take(&mut self.pixels));
        Ok(())
    }
}

#[test]
fn overlay_material_fields_have_independent_ranges() {
    let mut m = HeldMaterial {
        rect: [0; 4],
        flags: 59,
        mode: 1,
        color: [1.; 4],
        cutoff: 0.2,
        family: crate::held_material::DECAL_CUTOUT,
    };
    let code = address(m, [9215, 8, 0, 0]).unwrap();
    assert_eq!(code >> 31, 1);
    assert_eq!(code >> 25 & 3, 2);
    assert_eq!(code >> 24 & 1, 1);
    assert_eq!(code >> 20 & 15, 8);
    assert_eq!(code >> 6 & 16383, 9215);
    assert_eq!(code & 63, 59);
    for header in [[16384, 1, 0, 0], [1, 9, 0, 0]] {
        assert!(address(m, header).is_err());
    }
    m.flags = 64;
    assert!(address(m, [0; 4]).is_err());
    m.flags = 0;
    m.family = 0;
    assert!(address(m, [0; 4]).is_err());
}
