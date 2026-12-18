//! Profile-specific overlay format. The renderer only sees opaque texture layers.
use super::{CharacterPlan, Result};
use native_assets::{
    character_surface::SrgbTopLeftRgba8,
    surface_layers::{ClothingLayer, compose},
};

const SIDE: u32 = 16;
const ROW: usize = SIDE as usize * 4;
const BYTES: usize = ROW * SIDE as usize;

pub(super) struct FaceBank {
    pub(super) count: usize,
    pub(super) selected: usize,
    /// Absent for one layer and released after a successful installation.
    pub(super) pixels: Option<Vec<u8>>,
}

impl FaceBank {
    /// Source faces are straight-alpha sRGB, tightly packed top row first.
    /// The caller supplies the region and clean opaque skin from the profile.
    pub(super) fn prepare(
        base: SrgbTopLeftRgba8<'_>,
        faces: &[Vec<u8>],
        [x, y]: [u32; 2],
        skin: [u8; 4],
    ) -> Result<Self> {
        let count = faces.len();
        if !(1..=CharacterPlan::MAX_SURFACE_LAYERS).contains(&count)
            || faces.iter().any(|face| face.len() != BYTES)
            || skin[3] != 255
            || x.checked_add(SIDE).is_none_or(|end| end > base.width)
            || y.checked_add(SIDE).is_none_or(|end| end > base.height)
        {
            return Err("Invalid face set, skin colour or surface region".into());
        }
        let bytes = (base.width as usize)
            .checked_mul(base.height as usize)
            .and_then(|n| n.checked_mul(4))
            .filter(|&n| n == base.pixels.len())
            .ok_or("Invalid base texture dimensions")?;
        let total = bytes
            .checked_mul(count)
            .filter(|&n| n <= CharacterPlan::MAX_VARIANT_BYTES)
            .ok_or("Face variants exceed the character texture budget")?;
        let clean = [skin; BYTES / 4];
        let mut pixels = Vec::new();
        for (index, face) in faces.iter().enumerate() {
            // Always start on clean skin so transparent texels erase the old face.
            let patch = compose(
                SrgbTopLeftRgba8 {
                    width: SIDE,
                    height: SIDE,
                    pixels: clean.as_flattened(),
                },
                &[ClothingLayer {
                    width: SIDE,
                    height: SIDE,
                    pixels: face,
                }],
            )?;
            if index != 0 {
                pixels.extend_from_slice(base.pixels);
            }
            for (row, src) in patch.image().pixels.as_chunks::<ROW>().0.iter().enumerate() {
                let start = ((y as usize + row) * base.width as usize + x as usize) * 4;
                if index == 0 {
                    if &base.pixels[start..start + ROW] != src {
                        return Err("Face zero does not match the admitted surface".into());
                    }
                } else {
                    let offset = index * bytes + start;
                    pixels[offset..offset + ROW].copy_from_slice(src);
                }
            }
            if index == 0 && count > 1 {
                pixels.try_reserve_exact(total)?;
                if pixels.capacity() > CharacterPlan::MAX_VARIANT_BYTES {
                    return Err("Face variant allocation exceeds budget".into());
                }
                pixels.extend_from_slice(base.pixels);
            }
        }
        Ok(Self {
            count,
            selected: 0,
            pixels: (count > 1).then_some(pixels),
        })
    }

    pub(super) fn select(&mut self, index: usize) -> Result<()> {
        if index >= self.count {
            return Err("Face index outside the installed set".into());
        }
        self.selected = index;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_original_then_clean_top_down_replacement_and_checked_selection() {
        let skin = [79, 120, 158, 255];
        let mut atlas = [skin; 19 * 18];
        atlas[0] = [1, 2, 3, 255];
        atlas[19 + 2] = [0, 0, 0, 255];
        let base = SrgbTopLeftRgba8 {
            width: 19,
            height: 18,
            pixels: atlas.as_flattened(),
        };
        let mut faces = vec![vec![0; BYTES]; 2];
        faces[0][3] = 255;
        faces[1][BYTES - 4..].copy_from_slice(&[21, 22, 23, 255]);
        let mut bank = FaceBank::prepare(base, &faces, [2, 1], skin).unwrap();
        assert_eq!(bank.selected, 0);
        let (first, second) = bank.pixels.as_deref().unwrap().split_at(base.pixels.len());
        assert_eq!(first, base.pixels);
        let mut expected = atlas;
        expected[19 + 2] = skin;
        expected[16 * 19 + 17] = [21, 22, 23, 255];
        assert_eq!(second, expected.as_flattened());
        bank.pixels = None;
        bank.select(1).unwrap();
        assert!(bank.select(2).is_err());
        assert_eq!(bank.selected, 1);
        let one = FaceBank::prepare(base, &faces[..1], [2, 1], skin).unwrap();
        assert!(one.pixels.is_none());
        faces[0][3] = 0;
        assert!(FaceBank::prepare(base, &faces, [2, 1], skin).is_err());
    }

    #[test]
    fn rejects_bad_faces_coordinates_and_capacity() {
        let skin = [255; 4];
        let base = SrgbTopLeftRgba8 {
            width: SIDE,
            height: SIDE,
            pixels: &[255; BYTES],
        };
        let faces = vec![vec![0; BYTES]; 33];
        assert!(FaceBank::prepare(base, &faces, [0, 0], skin).is_err());
        assert!(FaceBank::prepare(base, &[], [0, 0], skin).is_err());
        assert!(FaceBank::prepare(base, &[vec![0; BYTES - 1]], [0, 0], skin).is_err());
        for pos in [[1, 0], [0, 1], [u32::MAX, 0], [0, u32::MAX]] {
            assert!(FaceBank::prepare(base, &faces[..2], pos, skin).is_err());
        }
        let oversized = SrgbTopLeftRgba8 {
            width: 257,
            height: 128,
            pixels: &vec![255; 257 * 128 * 4],
        };
        assert!(FaceBank::prepare(oversized, &faces[..32], [0, 0], skin).is_err());
    }
}
