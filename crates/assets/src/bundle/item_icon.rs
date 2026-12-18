//! Read the direct Icon transform used by ItemTool in the supplied U3 SDK.
//! The item model and the camera use the same local space.
use super::*;
use glam::{Quat, Vec2, Vec3};

impl BundleReader {
    /// Discard completed recipes' cache entries, keeping all externally held
    /// textures and the cumulative decoded-byte budget intact.
    pub fn release_unused_icon_textures(&mut self) {
        self.textures.retain(|_, t| Arc::strong_count(&t.rgba) > 1);
    }

    fn child_pose(&self, root: Key, name: &str) -> ImportResult<Option<(Key, Quat, Vec3)>> {
        let (f, o) = self.locate(root)?;
        let root = read_game_object(
            &self.collection.serialized_files()[f].file,
            o,
            scene_limits(),
        )
        .map_err(text_error)?;
        let mut result = None;
        for component in root.components {
            let (fi, oi) = self.locate(self.reference(f, component.component)?)?;
            let file = &self.collection.serialized_files()[fi].file;
            if file.objects[oi].class_id != 4 {
                continue;
            }
            let tr = read_transform(file, oi, scene_limits()).map_err(text_error)?;
            for ptr in tr.children {
                let (t, i) = self.locate(self.reference(fi, ptr)?)?;
                let child = read_transform(
                    &self.collection.serialized_files()[t].file,
                    i,
                    scene_limits(),
                )
                .map_err(text_error)?;
                let (g, o) = self.locate(self.reference(t, child.component.game_object)?)?;
                let game = read_game_object(
                    &self.collection.serialized_files()[g].file,
                    o,
                    scene_limits(),
                )
                .map_err(text_error)?;
                if game.name == name {
                    let q = child.local_rotation;
                    let rotation = [q.x, q.y, q.z, q.w];
                    let p = child.local_position;
                    let origin = Vec3::new(p.x, p.y, p.z);
                    if !(0.99..=1.01).contains(&rotation.iter().map(|x| x * x).sum::<f32>())
                        || !origin.is_finite()
                        || result
                            .replace((
                                self.reference(t, child.component.game_object)?,
                                Quat::from_array(rotation).normalize(),
                                origin,
                            ))
                            .is_some()
                    {
                        return Err("Invalid or ambiguous item transform".into());
                    }
                }
            }
        }
        Ok(result)
    }

    /// The SDK resolves optional caliber overrides under the named hook.
    /// Apply attachment transforms before calculating the shared icon bounds.
    pub fn item_attachment(
        &mut self,
        parent: &str,
        hook: &str,
        caliber: Option<u16>,
        path: &str,
    ) -> ImportResult<Vec<ImportedPrimitive>> {
        let (k, mut rotation, mut position) = self
            .child_pose(self.container(parent, 1)?, hook)?
            .ok_or_else(|| format!("Missing {hook} on {parent}"))?;
        if let Some(id) = caliber
            && let Some((_, q, p)) = self.child_pose(k, &format!("Caliber_{id}"))?
        {
            position += rotation * p;
            rotation *= q;
        }
        let mut parts = self.import_item_prefab(path)?.primitives;
        if parts.is_empty() {
            return Err(format!("Empty attachment {path}"));
        }
        for m in &mut parts {
            for p in &mut m.positions {
                *p = (rotation * Vec3::from(*p) + position).to_array();
            }
            for n in m.normals.iter_mut().flatten() {
                *n = (rotation * Vec3::from(*n)).to_array();
            }
        }
        Ok(parts)
    }
}
// The local model UVs cross both sides of a tile. Resolve the texel in
// bottom-up mesh coordinates before looking up the top-down decoded pixels.
fn repeat_texel(coord: f32, extent: u32) -> usize {
    ((coord.rem_euclid(1.) * extent as f32) as usize).min(extent as usize - 1)
}

pub fn colour(m: &ImportedPrimitive, uv: Vec2, light: f32) -> [u8; 4] {
    let mat = &m.material;
    let mut alpha = mat.color[3].clamp(0., 1.);
    let mut rgb =
        Vec3::from_array([mat.color[0], mat.color[1], mat.color[2]]).clamp(Vec3::ZERO, Vec3::ONE);
    if let Some(t) = &mat.texture {
        let q = uv * Vec2::from(mat.uv_scale) + Vec2::from(mat.uv_offset);
        let x = repeat_texel(q.x, t.width);
        let y = t.height as usize - 1 - repeat_texel(q.y, t.height);
        let start = (y * t.width as usize + x) * 4;
        alpha *= f32::from(t.rgba[start + 3]) / 255.;
        rgb *= Vec3::new(
            t.rgba[start] as f32,
            t.rgba[start + 1] as f32,
            t.rgba[start + 2] as f32,
        ) / 255.;
    }
    let [r, g, b] = (rgb * 255. * light).round().to_array().map(|n| n as u8);
    [r, g, b, (alpha * 255.).round() as u8]
}

/// Offline recipe from the local definition. There is no dependency on item IDs or UI code.
#[derive(Clone, Copy, Debug)]
pub struct IconSpec {
    pub pixels: [u32; 2],
    pub automatic: bool,
    pub half_height: Option<f32>,
}
impl BundleReader {
    /// Load the same prefab, material layers and Icon as ItemTool, then rasterize
    /// all submeshes in one depth buffer. The output is top-down straight RGBA8.
    pub fn bake_inventory_icon(&mut self, path: &str, spec: IconSpec) -> ImportResult<Vec<u8>> {
        let model = self.import_item_prefab(path)?;
        self.bake_item_parts(path, &model.primitives, spec)
    }

    pub fn bake_item_parts(
        &self,
        path: &str,
        parts: &[ImportedPrimitive],
        spec: IconSpec,
    ) -> ImportResult<Vec<u8>> {
        let (_, rotation, origin) = self
            .child_pose(self.container(path, 1)?, "Icon")?
            .ok_or_else(|| format!("Missing Icon on {path}"))?;
        bake(parts, rotation.inverse(), origin, spec)
    }
}

// ItemTool.CalculateOrthographicSize: enclose the 8 corners of the shared bounds,
// use the definition's Size_Z on oblique views and add eight pixels per edge.
fn fit(lo: Vec3, hi: Vec3, view: Quat, origin: Vec3, spec: IconSpec) -> ImportResult<(Vec3, f32)> {
    let [w, h] = spec.pixels.map(|x| x as f32);
    let aligned = [Vec3::X, Vec3::Y, Vec3::Z]
        .iter()
        .all(|v| (view * *v).abs().max_element() > 1f32.to_radians().cos());
    let center = if spec.automatic {
        (lo + hi) * 0.5
    } else {
        origin
    };
    let manual = spec.half_height.filter(|v| v.is_finite() && *v > 0.);
    let height = if !spec.automatic || (!aligned && manual.is_some()) {
        manual.ok_or("Invalid manual icon size")?
    } else {
        let half = (hi - lo) * 0.5;
        let span = (view * Vec3::X).abs() * half.x
            + (view * Vec3::Y).abs() * half.y
            + (view * Vec3::Z).abs() * half.z;
        (span.y * (h + 16.) / h).max(span.x * (w + 16.) / w * h / w)
    };
    let scale = h / (2. * height);
    if !center.is_finite() || !scale.is_finite() || scale <= 0. {
        return Err("Invalid icon projection".into());
    }
    Ok((center, scale))
}
// ItemTool.captureIcon uses a white ambient environment and a camera
// light. This offline approximation keeps albedo at grazing angles. A
// broad diffuse lobe and a narrow reflection follow the mesh normals.
fn icon_light(normal: Vec3, specular: bool) -> f32 {
    let n = normal.normalize_or_zero();
    let facing = n.z.abs();
    let diffuse = ((facing - 0.75) * 5.).clamp(0., 1.);
    let broad = diffuse * diffuse * (3. - 2. * diffuse);
    let highlight = if specular {
        let half = Vec3::new(0., 0.18, -0.9836666);
        n.dot(half).max(0.).powi(384)
    } else {
        0.
    };
    1. + 0.04 * broad + 0.045 * highlight
}

fn bake(
    parts: &[ImportedPrimitive],
    view: Quat,
    origin: Vec3,
    spec: IconSpec,
) -> ImportResult<Vec<u8>> {
    let [w, h] = spec.pixels.map(|x| x as usize);
    if w == 0
        || h == 0
        || w > 512
        || h > 512
        || parts.is_empty()
        || parts.len() > 128
        || parts.iter().map(|m| m.positions.len()).sum::<usize>() > 65536
        || parts.iter().map(|m| m.indices.len()).sum::<usize>() > 196608
    {
        return Err("Invalid icon geometry or dimensions".into());
    }
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    for m in parts {
        if m.uv.len() != m.positions.len()
            || m.normals
                .as_ref()
                .is_some_and(|n| n.len() != m.positions.len())
            || m.indices.len() % 3 != 0
            || m.indices.iter().any(|i| *i as usize >= m.positions.len())
        {
            return Err("Invalid icon channels".into());
        }
        for &p in &m.positions {
            let v = Vec3::from(p);
            if !v.is_finite() {
                return Err("Invalid model position".into());
            }
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    let (center, scale) = fit(lo, hi, view, origin, spec)?;
    let mut depth = vec![f32::INFINITY; w * h];
    let mut rgba = vec![0u8; w * h * 4];
    let mut budget = 64_000_000usize;
    for m in parts {
        let pts: Vec<_> = m
            .positions
            .iter()
            .map(|&v| {
                let p = view * (Vec3::from(v) - center);
                Vec3::new(
                    p.x * scale + w as f32 * 0.5,
                    h as f32 * 0.5 - p.y * scale,
                    p.z,
                )
            })
            .collect();
        let specular = m.material.shader == "Standard (Specular setup)";
        for tri in m.indices.as_chunks::<3>().0 {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| i as usize);
            let [p, q, r] = [pts[a], pts[b], pts[c]];
            let (u, v) = ((q - p).truncate(), (r - p).truncate());
            let area = u.perp_dot(v);
            if area.abs() < 0.0001 {
                continue;
            }
            let low = p.min(q).min(r).floor();
            let high = p.max(q).max(r).ceil();
            let n = (high.x as usize).min(w).saturating_sub(low.x as usize)
                * (high.y as usize).min(h).saturating_sub(low.y as usize);
            budget = budget.checked_sub(n).ok_or("Excessive icon raster cost")?;
            let [na, nb, nc] = if let Some(normals) = &m.normals {
                [a, b, c].map(|i| view * Vec3::from(normals[i]))
            } else {
                let [a3, b3, c3] = [a, b, c].map(|i| Vec3::from(m.positions[i]));
                [view * (b3 - a3).cross(c3 - a3).normalize_or_zero(); 3]
            };
            for y in low.y as usize..(high.y as usize).min(h) {
                for x in low.x as usize..(high.x as usize).min(w) {
                    let e = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - p.truncate();
                    let (s, t) = (e.perp_dot(v) / area, u.perp_dot(e) / area);
                    if s < -0.00001 || t < -0.00001 || s + t > 1.00001 {
                        continue;
                    }
                    let z = (1. - s - t) * p.z + s * q.z + t * r.z;
                    let i = y * w + x;
                    if z >= depth[i] {
                        continue;
                    }

                    let uv = (1. - s - t) * Vec2::from(m.uv[a])
                        + s * Vec2::from(m.uv[b])
                        + t * Vec2::from(m.uv[c]);
                    let light = icon_light((1. - s - t) * na + s * nb + t * nc, specular);
                    let pixel = colour(m, uv, light);
                    if pixel[3] == 0 {
                        continue;
                    }
                    depth[i] = z;
                    rgba[i * 4..i * 4 + 4].copy_from_slice(&pixel);
                }
            }
        }
    }
    if !rgba.iter().skip(3).step_by(4).any(|&a| a > 0) {
        return Err("Invisible item icon".into());
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icon_uv_repeats_instead_of_smearing_the_edge_texel() {
        for u in [-0.06, 0.94, 1.94] {
            assert_eq!(repeat_texel(u, 2), 1);
        }
        for u in [-1., 0., 0.49, 1.] {
            assert_eq!(repeat_texel(u, 2), 0);
        }
        assert_eq!(repeat_texel(-3.1, 1), 0);
    }
    #[test]
    fn smooth_icon_normals_keep_base_colour_and_a_local_highlight() {
        let a = Vec3::new(-0.5, 0., -0.8660254);
        let b = Vec3::new(0.5, 0., -0.8660254);
        assert_eq!(icon_light(Vec3::X, true), 1.);
        assert!(icon_light(a + b, true) > icon_light(a, true));
        let n = Vec3::new(0., 0.18, -0.9836666);
        assert!(icon_light(n, true) > icon_light(n, false));
        assert_eq!(icon_light(n, false), icon_light(n * 2., false));
    }
    #[test]
    fn fit_uses_manual_scale_for_oblique_cameras_and_auto_padding_on_axes() {
        let spec = IconSpec {
            pixels: [100, 50],
            automatic: true,
            half_height: Some(0.5),
        };
        let (center, s) = fit(
            Vec3::ZERO,
            Vec3::new(4., 1., 1.),
            Quat::IDENTITY,
            Vec3::ZERO,
            spec,
        )
        .unwrap();
        assert_eq!(center, Vec3::new(2., 0.5, 0.5));
        assert!((s - 25. / 1.16).abs() < 0.001);
        assert_eq!(
            fit(
                Vec3::ZERO,
                Vec3::ONE,
                Quat::from_rotation_z(0.4),
                Vec3::ZERO,
                spec
            )
            .unwrap()
            .1,
            50.
        );
        assert!(
            fit(
                Vec3::ZERO,
                Vec3::ONE,
                Quat::IDENTITY,
                Vec3::ZERO,
                IconSpec {
                    automatic: false,
                    half_height: None,
                    ..spec
                }
            )
            .is_err()
        );
    }
}
