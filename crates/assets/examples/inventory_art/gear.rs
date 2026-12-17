use super::{BTreeMap, ImportedPrimitive, Result, SIDE, Value, Vec2, json};

const PAGE: usize = SIDE / 2;

#[derive(Default)]
pub(super) struct Sheet {
    pub pixels: Vec<u8>,
    used: Vec<[usize; 4]>,
}

impl Sheet {
    // Pack the sampled rectangle of each UV set, including repeated border
    // texels. Keep UV seams even when two faces share the same position.
    fn reserve(&mut self, w: usize, h: usize) -> Result<[usize; 2]> {
        if w == 0 || h == 0 || w > PAGE || h > PAGE || self.used.len() >= 512 {
            return Err("Invalid material extent or count".into());
        }
        let mut rows = vec![0, PAGE];
        rows.extend(self.used.iter().map(|r| r[3]));
        rows.sort_unstable();
        rows.dedup();
        for y in rows {
            if y + h > SIDE || y % PAGE + h > PAGE {
                continue;
            }
            for start in [0, PAGE] {
                let mut x = start;
                for &[left, top, right, bottom] in &self.used {
                    if x + w <= left {
                        break;
                    }
                    if y < bottom && y + h > top {
                        x = x.max(right);
                    }
                }
                if x + w <= start + PAGE {
                    let i = self.used.partition_point(|r| r[0] < x);
                    self.used.insert(i, [x, y, x + w, y + h]);
                    return Ok([x, y]);
                }
            }
        }
        Err("Equipment texture sheet full".into())
    }

    fn tile(&mut self, m: &ImportedPrimitive) -> Result<Vec<Vec2>> {
        let mat = &m.material;
        let size = mat.texture.as_ref().map_or([1, 1], |t| [t.width, t.height]);
        let span = Vec2::new(size[0] as f32, size[1] as f32);
        let mut mapped = Vec::with_capacity(m.uv.len());
        let mut lo = Vec2::splat(f32::INFINITY);
        let mut hi = Vec2::splat(f32::NEG_INFINITY);
        for &raw in &m.uv {
            let v = if mat.texture.is_none() {
                Vec2::splat(0.5)
            } else {
                (Vec2::from(raw) * Vec2::from(mat.uv_scale) + Vec2::from(mat.uv_offset)) * span
            };
            if !v.is_finite() || v.abs().max_element() > 65536. {
                return Err("Invalid equipment UV".into());
            }
            mapped.push(v);
        }
        for &idx in &m.indices {
            let v = *mapped.get(idx as usize).ok_or("Invalid material index")?;
            lo = lo.min(v.floor());
            hi = hi.max(v.floor());
        }
        let [w, h] = (hi - lo + Vec2::ONE).to_array().map(|a| a as usize);
        let [left, top] = self.reserve(w, h)?;
        self.pixels.resize(4 * SIDE * SIDE, 255);
        for y in 0..h {
            for x in 0..w {
                let mut tint = mat.color.map(|c| c.clamp(0., 1.));
                if let Some(t) = &mat.texture {
                    let tx = (lo.x as i64 + x as i64).rem_euclid(i64::from(t.width)) as usize;
                    let ty = (lo.y as i64 + y as i64).rem_euclid(i64::from(t.height)) as usize;
                    let at = ((t.height as usize - 1 - ty) * t.width as usize + tx) * 4;
                    for (dst, src) in tint.iter_mut().zip(&t.rgba[at..at + 4]) {
                        *dst *= f32::from(*src) / 255.;
                    }
                }
                let at = ((y + top) * SIDE + left + x) * 4;
                let rgba = tint.map(|c| (c * 255.).round() as u8);
                self.pixels[at..at + 4].copy_from_slice(&rgba);
            }
        }
        let origin = Vec2::new(left as f32, top as f32);
        for v in &mut mapped {
            *v = origin + (*v - lo);
        }
        Ok(mapped)
    }

    pub fn rigid(&mut self, parts: &[ImportedPrimitive]) -> Result<Value> {
        let mut ids = BTreeMap::new();
        let mut vertices = Vec::new();
        let mut uv = Vec::new();
        let mut indices = Vec::new();
        for m in parts {
            if m.uv.len() != m.positions.len()
                || m.indices.is_empty()
                || !m.indices.len().is_multiple_of(3)
                || indices.len() + m.indices.len() > 24576
            {
                return Err("Invalid primitive".into());
            }
            let tex = self.tile(m)?;
            for &[a, b, c] in m.indices.as_chunks::<3>().0 {
                // Reflection into native forward -Z also reverses winding.
                for k in [a, c, b].map(|v| v as usize) {
                    let [x, y, z] = m.positions[k];
                    let p = [x, y, -z];
                    let t = tex[k].to_array();
                    let id = *ids
                        .entry((p.map(f32::to_bits), t.map(f32::to_bits)))
                        .or_insert_with(|| {
                            vertices.push(p);
                            uv.push(t);
                            vertices.len() - 1
                        });
                    indices.push(id);
                }
            }
        }
        if vertices.is_empty() || vertices.len() > 8192 {
            return Err("Invalid equipment size".into());
        }
        Ok(json!({"vertices":vertices,"uv":uv,"indices":indices}))
    }
}

#[test]
fn material_tiles_never_cross_a_page_or_overlap() {
    let mut sheet = Sheet::default();
    for size in [2, 8, 128, 256, 32, 128, 256, 128, 32, 16] {
        let before = sheet.used.clone();
        let [x, y] = sheet.reserve(size, size).unwrap();
        assert_eq!(x / PAGE, (x + size - 1) / PAGE);
        assert_eq!(y / PAGE, (y + size - 1) / PAGE);
        assert!(
            before
                .iter()
                .all(|&[l, t, r, b]| x >= r || y >= b || x + size <= l || y + size <= t)
        );
    }
    assert!(sheet.reserve(PAGE + 1, 1).is_err());
    let mut full = Sheet::default();
    for origin in [[0, 0], [PAGE, 0], [0, PAGE], [PAGE, PAGE]] {
        assert_eq!(full.reserve(PAGE, PAGE).unwrap(), origin);
    }
    assert!(full.reserve(1, 1).is_err());
}

#[test]
fn one_face_retains_interior_texels_and_wraps_negative_uv() {
    use native_assets::bundle::{ImportedMaterial, ImportedTexture};
    // All three corners sample the same texel, while a marking lies inside.
    let mut rgba = vec![255; 4 * 4 * 4];
    rgba[36..40].copy_from_slice(&[200, 30, 40, 255]);
    let face = ImportedPrimitive {
        name: String::new(),
        normals: None,
        authored: Default::default(),
        colors: vec![],
        positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        uv: vec![[0.125, 0.125], [0.875, 0.125], [0.125, 0.875]],
        indices: vec![0, 1, 2],
        material: ImportedMaterial {
            name: String::new(),
            shader: String::new(),
            color: [0.5, 1., 1., 1.],
            uv_scale: [1., 1.],
            uv_offset: [-1., 0.],
            texture: Some(ImportedTexture {
                id: String::new(),
                width: 4,
                height: 4,
                rgba: rgba.into(),
            }),
        },
    };
    let mut sheet = Sheet::default();
    let result = sheet.rigid(&[face]).unwrap();
    assert_eq!(result["uv"], json!([[0.5, 0.5], [0.5, 3.5], [3.5, 0.5]]));
    let inside = 4 * (SIDE + 1);
    assert_eq!(&sheet.pixels[inside..inside + 4], &[100, 30, 40, 255]);
    assert_eq!(&sheet.pixels[..4], &[128, 255, 255, 255]);
}
