//! Static clothing surfaces and rigid attachments evaluated against the current spine.
//! The existing first-person index prefix remains intact. No I/O during play.
mod packed;
use super::{CaptureMesh, Result, equipment::Gear};
pub(crate) use crate::renderer::Attachment;
use native_engine::rig::Affine;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Equipped {
    pub shirt: bool,
    pub pants: bool,
    pub vest: bool,
    pub pack: bool,
}
impl Equipped {
    pub fn variant(self) -> usize {
        usize::from(self.shirt) + 2 * usize::from(self.pants)
    }
}
pub(crate) struct Clothing<'a> {
    pub layers: [Vec<u8>; 2],
    pub sheet: Option<&'a [u8]>,
    pub parts: [Attachment; 2],
    pub face_origin: [u32; 2],
}

pub(super) struct Outfit {
    pub active: Equipped,
    pub face_origin: [u32; 2],
    pub upload: Option<Upload>,
    pub gear: Gear,
    pub(super) parts: [Vec<[f32; 3]>; 2],
    positions: Vec<[f32; 3]>,
}

pub(super) struct Upload {
    pub table_bytes: usize,
    pub pixels: Vec<u8>,
    pub width: u32,
    pub uv: Vec<u8>,
    pub indices: Vec<u32>,
}
const SIDE: usize = 128;
const IMAGE: usize = SIDE * SIDE * 4;
pub(super) const LAYERS: usize = 4;
const PAGE: usize = 2 * IMAGE;

impl Outfit {
    // Each 128x256 page has body, a bank of 32 face tiles, and material swatches.
    // Four body combinations use 512 KiB independent of the number of faces.
    pub fn new(source: Clothing<'_>, base: &[u8], body_uv: &[u8], mut gear: Gear) -> Result<Self> {
        let [fx, fy] = source.face_origin.map(|n| n as usize);
        if base.is_empty()
            || !base.len().is_multiple_of(IMAGE)
            || base.len() > IMAGE * 32
            || !body_uv.len().is_multiple_of(8)
            || fx > 112
            || fy > 112
            || source.layers.iter().any(|l| {
                l.len() != IMAGE || l.iter().skip(3).step_by(4).any(|&a| a != 0 && a != 255)
            })
        {
            return Err("Invalid outfit surface or face layout".into());
        }
        let mut pixels = vec![255u8; PAGE * LAYERS];
        for (i, page) in pixels.as_chunks_mut::<PAGE>().0.iter_mut().enumerate() {
            page[..IMAGE].copy_from_slice(&base[..IMAGE]);
            for (j, layer) in source.layers.iter().enumerate() {
                if i & (1 << j) == 0 {
                    continue;
                }
                for (dst, src) in page[..IMAGE]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(layer.as_chunks::<4>().0)
                {
                    if src[3] != 0 {
                        *dst = *src;
                    }
                }
            }
            for (n, face) in base.as_chunks::<IMAGE>().0.iter().enumerate() {
                for row in 0..16 {
                    let start = ((fy + row) * SIDE + fx) * 4;
                    let dest = IMAGE + ((n / 8 * 16 + row) * SIDE + (n % 8) * 16) * 4;
                    page[dest..dest + 64].copy_from_slice(&face[start..start + 64]);
                }
            }
        }
        let mut uv = body_uv.to_vec();
        let mut indices = Vec::new();
        let mut palette = std::collections::BTreeMap::new();
        let fixed = source.parts.len() + gear.holsters(false).count();
        let added =
            source.parts.iter().map(|p| p.vertices.len()).sum::<usize>() + gear.pose_vertices();
        for (i, part) in source
            .parts
            .iter()
            .chain(gear.holsters(false).map(|(m, _)| &m.shape))
            .chain(
                gear.models
                    .iter()
                    .filter(|m| gear.packed.is_none() || m.parts.is_none())
                    .map(|m| &m.shape),
            )
            .enumerate()
        {
            let offset = (uv.len() / 8) as u32;
            // The Unity-to-native basis flips Z, so the outside winding flips too.
            for &[a, b, c] in part.indices.as_chunks::<3>().0 {
                if i < source.parts.len() {
                    indices.extend([a + offset, c + offset, b + offset]);
                } else if i >= fixed {
                    // Local indices for a model bound to the shared position range.
                    indices.extend([a, b, c]);
                } else {
                    indices.extend([a + offset, b + offset, c + offset]);
                }
            }
            if !part.uv.is_empty() {
                if source.sheet.is_none() || i < source.parts.len() {
                    return Err("Missing equipment sheet or unexpected clothing UV".into());
                }
                // Coordinates in sheet pixels. X >= 2 selects the textured
                // area, outside the body and palette UV domain.
                for &[x, y] in &part.uv {
                    uv.extend_from_slice(&(x + 2.).to_ne_bytes());
                    uv.extend_from_slice(&y.to_ne_bytes());
                }
                continue;
            }
            if part.indices.as_chunks::<3>().0.iter().any(|&[a, b, c]| {
                part.colors[a as usize] != part.colors[b as usize]
                    || part.colors[b as usize] != part.colors[c as usize]
            }) {
                return Err("Rigid clothing needs a single swatch per triangle".into());
            }
            for &rgba in &part.colors {
                // All three vertices of a flat triangle need the exact same UV,
                // even if its indices cross an atlas row.
                let next = palette.len();
                let swatch = *palette.entry(rgba).or_insert(next);
                if swatch >= SIDE * 64 || rgba[3] != 255 {
                    return Err("Invalid clothing palette".into());
                }
                let at = IMAGE + IMAGE / 2 + swatch * 4;
                for page in pixels.as_chunks_mut::<PAGE>().0 {
                    page[at..at + 4].copy_from_slice(&rgba);
                }
                // UVs in body units. Shirt and pants stay within [0,1].
                let xy = [(swatch % SIDE) as f32 + 0.5, 192.5 + (swatch / SIDE) as f32];
                for v in xy {
                    uv.extend_from_slice(&(v / SIDE as f32).to_ne_bytes());
                }
            }
        }
        let mut width = SIDE as u32;
        if let Some(sheet) = source.sheet {
            pixels = join_sheet(&pixels, sheet)?;
            width += 256;
        }
        let positions = Vec::with_capacity(body_uv.len() / 8 + added);
        let mut upload = Upload {
            pixels,
            width,
            uv,
            indices,
            table_bytes: 0,
        };
        if let Some(pack) = gear.packed.take() {
            upload.append_held(pack)?;
        }
        Ok(Self {
            active: Equipped::default(),
            face_origin: source.face_origin,
            parts: source.parts.map(|a| a.vertices),
            positions,
            gear,
            upload: Some(upload),
        })
    }
    pub fn extend_indices(&mut self, indices: &mut Vec<u32>) -> Result<(usize, Vec<[usize; 2]>)> {
        indices.append(
            &mut self
                .upload
                .as_mut()
                .ok_or("Outfit already installed")?
                .indices,
        );
        let added = self.parts.iter().map(Vec::len).sum::<usize>() + self.gear.pose_vertices();
        let sizes = std::mem::take(&mut self.gear.sizes);
        Ok((added, sizes))
    }
    #[cfg(test)]
    pub fn pose(&mut self, mesh: &CaptureMesh, hands: bool) -> Result<&[[f32; 3]]> {
        self.sample_pose(mesh, hands)?;
        Ok(&self.positions)
    }

    pub(super) fn positions(&self) -> &[[f32; 3]] {
        &self.positions
    }

    pub(super) fn sample_pose(&mut self, mesh: &CaptureMesh, hands: bool) -> Result<()> {
        let transform = mesh.inspect_anchor()?;
        self.positions.clear();
        self.positions.extend_from_slice(mesh.positions()?);
        for (part, enabled) in self.parts.iter().zip([self.active.vest, self.active.pack]) {
            if enabled {
                for &v in part {
                    self.positions.push(place(transform, v)?);
                }
            } else {
                // Degenerate triangles keep index/UV buffers immutable.
                self.positions
                    .resize(self.positions.len() + part.len(), [0.; 3]);
            }
        }
        self.gear.sample(mesh, hands, &mut self.positions)
    }
}
// Widen each body layer by one quadrant. The 512² material sheet is
// resident exactly once, regardless of clothes, face, or holster copies.
fn join_sheet(body: &[u8], sheet: &[u8]) -> Result<Vec<u8>> {
    if sheet.len() != 512 * 512 * 4 || body.len() != PAGE * LAYERS {
        return Err("Invalid material sheet length".into());
    }
    let mut result = Vec::with_capacity(body.len() + sheet.len());
    for (layer, page) in body.as_chunks::<PAGE>().0.iter().enumerate() {
        for (row, data) in page.as_chunks::<{ SIDE * 4 }>().0.iter().enumerate() {
            result.extend_from_slice(data);
            let start = ((row + layer / 2 * 256) * 512 + layer % 2 * 256) * 4;
            result.extend_from_slice(&sheet[start..start + 256 * 4]);
        }
    }
    Ok(result)
}
pub(crate) fn place(spine: Affine, [x, y, z]: [f32; 3]) -> Result<[f32; 3]> {
    Ok(spine.transform_point([x, y, -z])?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sheet_quadrants_preserve_body_and_masked_pixels() {
        let mut sheet = vec![0; 512 * 512 * 4];
        for i in 0..4 {
            let at = ((i / 2 * 256 + 17) * 512 + i % 2 * 256 + 7) * 4;
            sheet[at..at + 4].copy_from_slice(&[
                42 + i as u8,
                17,
                28,
                if i == 2 { 0 } else { 255 },
            ]);
        }
        let pixels = join_sheet(&vec![19; PAGE * 4], &sheet).unwrap();
        for (i, page) in pixels.as_chunks::<{ 384 * 256 * 4 }>().0.iter().enumerate() {
            let at = (17 * 384 + 128 + 7) * 4;
            assert_eq!(page[at], 42 + i as u8);
            assert_eq!(page[at + 3], if i == 2 { 0 } else { 255 });
            assert_eq!(page[(17 * 384 + 127) * 4], 19);
        }
        assert!(join_sheet(&[], &sheet).is_err());
    }
    #[test]
    fn compact_outfit_pages_preserve_skin_faces_and_layer_order() {
        let mut base = vec![255; IMAGE * 32];
        base[IMAGE * 31 + 96 * 4] = 25;
        let mut layers = [vec![0; IMAGE], vec![0; IMAGE]];
        layers[0][..4].copy_from_slice(&[70, 0, 0, 255]);
        layers[1][..4].copy_from_slice(&[90, 0, 0, 255]);
        let parts = std::array::from_fn(|_| Attachment {
            vertices: vec![[0.; 3]],
            colors: vec![[1, 2, 3, 255]],
            uv: vec![],
            indices: vec![0, 0, 0],
        });
        let outfit = Outfit::new(
            Clothing {
                layers,
                sheet: None,
                parts,
                face_origin: [96, 0],
            },
            &base,
            &[0; 8],
            Gear::default(),
        )
        .unwrap();
        let upload = outfit.upload.unwrap();
        assert_eq!(upload.indices, [1, 1, 1, 2, 2, 2]);
        assert_eq!(upload.uv.len(), 24);
        assert_eq!(&upload.uv[8..16], &upload.uv[16..24]);
        for (page, red) in upload
            .pixels
            .as_chunks::<PAGE>()
            .0
            .iter()
            .zip([255, 70, 90, 90])
        {
            assert_eq!(page[0], red);
            assert_eq!(page[4], 255);
            assert_eq!(page[IMAGE + (48 * 128 + 112) * 4], 25);
            assert_eq!(page[IMAGE + IMAGE / 2], 1);
        }
    }
}
