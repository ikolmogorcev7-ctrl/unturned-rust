//! Inventory-only camera. PlayerLook.cs:1614-1616 and Inspect.prefab (FOV 45).
//! HumanClothes.cs:1004-1062,1196-1280. Attachments are authored in Unity spine space.
#[cfg(test)]
pub(crate) mod icon_probe;
mod icons;
use super::*;
use crate::{
    character_capture::{
        equipment::{InspectParts, Section},
        world::InspectMesh,
    },
    gesture_menu::theme::{Region, SIDE, Theme},
};
use glam::{Quat, Vec3};
use std::path::Path;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Art {
    icons_sha256: Option<String>,
    height: u32,
    schema: u8,
    sha256: String,
    regions: BTreeMap<String, Region>,
    attachments: BTreeMap<String, Garment>,
}
use crate::character_capture::outfit::{self, Attachment as Garment};
pub(super) struct Portrait {
    held: Option<InspectParts>,
    icons: Option<icons::Sheet>,
    pub(super) ground_models: Option<crate::renderer::GroundModels>,
    body: InspectMesh,
    masks: Vec<u8>,
    art: Art,
    items: BTreeMap<DefinitionId, Region>,
}
use crate::renderer::linear_channel as linear;
pub(super) fn ink(rgb: [u8; 3]) -> [f32; 4] {
    let [r, g, b] = rgb.map(linear);
    [r, g, b, 1.]
}
fn fits([x, y, w, h]: Region, height: u32) -> bool {
    w > 0
        && h > 0
        && y >= SIDE
        && x.checked_add(w).is_some_and(|end| end <= SIDE)
        && y.checked_add(h).is_some_and(|end| end <= SIDE + height)
}
fn resolve_tiles(
    regions: &BTreeMap<String, Region>,
    catalog: &Catalog,
) -> Result<BTreeMap<DefinitionId, Region>> {
    catalog
        .iter()
        .map(|(&id, entry)| {
            let &[x, y, w, h] = regions
                .get(&format!("item_{id}"))
                .ok_or_else(|| format!("Missing inventory art for {id}"))?;
            if entry.definition.size.map(|v| v * 50) != [w, h] {
                return Err(format!("Incorrect inventory icon dimensions for {id}").into());
            }
            if let Some(tile) = regions.get(&format!("hud_{id}"))
                && tile[2..] != entry.definition.size.map(|v| v * 25)
            {
                return Err(format!("Incorrect hotbar icon dimensions for {id}").into());
            }
            Ok((id, [x, y, w, h]))
        })
        .collect()
}
impl Portrait {
    pub fn update_pose(&mut self, preview: &crate::Preview) -> Result<()> {
        preview.inspect_pose(&mut self.body, &mut self.art.attachments)
    }
    pub(super) fn install_icons(&mut self, path: &Path, theme: &mut Theme) -> Result<()> {
        if let Some(parts) = &mut self.held {
            parts.install(&mut theme.rgba)?;
        }
        if let Some(sheet) = &self.icons {
            sheet.extend(path, &mut theme.rgba)?;
            theme.width = SIDE * 2;
        }
        Ok(())
    }
    pub(super) fn packed_card(&self, id: DefinitionId) -> Option<icons::Card> {
        Some(self.icons.as_ref()?.items.get(&id)?.card)
    }
    pub fn preview_region(&self, id: DefinitionId) -> Option<Region> {
        self.art.regions.get(&format!("preview_{id}")).copied()
    }
    pub fn hud_region(&self, id: DefinitionId) -> Region {
        self.art
            .regions
            .get(&format!("hud_{id}"))
            .copied()
            .unwrap_or_else(|| self.item_region(id))
    }
    pub fn item_region(&self, id: DefinitionId) -> Region {
        self.items[&id]
    }
    pub fn load(
        path: &Path,
        key: &str,
        theme: &mut Theme,
        body: InspectMesh,
        preview: &mut crate::Preview,
        catalog: &Catalog,
        equipment: Option<(crate::character_capture::equipment::Bank, bool)>,
    ) -> Result<Self> {
        let mut art: Art = serde_json::from_slice(&read_input(
            &path.with_file_name("dashboard.json"),
            "dashboard art",
            256 * 1024,
            Some(parse_generation(key)?),
        )?)?;
        if art.schema != 1
            || art.regions.len() > 320
            || !(SIDE..=super::MAX_ART_ROWS).contains(&art.height)
            || !art.height.is_multiple_of(SIDE)
            || !art.regions.values().copied().all(|r| fits(r, art.height))
            || art.attachments.len() > 4
        {
            return Err("Invalid inventory art".into());
        }
        for (name, size) in [
            ("neutral", 32),
            ("pro", 20),
            ("inventory", 40),
            ("crafting", 40),
            ("skills", 40),
            ("information", 40),
            ("grid_sprite", 50),
            ("slot_sprite", 50),
            ("quality_0", 20),
            ("quality_1", 10),
            ("swap_cosmetics", 20),
            ("swap_skins", 20),
            ("swap_mythics", 20),
            ("layer_shirt", 128),
            ("layer_pants", 128),
        ] {
            if art.regions.get(name).is_none_or(|r| r[2..] != [size, size]) {
                return Err(format!("Missing or malformed {name}").into());
            }
        }
        for id in 1..=10 {
            if art
                .regions
                .get(&format!("skillset_{id}"))
                .is_none_or(|r| r[2..] != [20, 20])
            {
                return Err("Missing skillset icon".into());
            }
        }
        let heating = catalog.values().any(|entry| {
            entry
                .details
                .treatment
                .as_ref()
                .is_some_and(|t| t.warmth > 0)
        });
        paint::life::validate(&art.regions, heating)
            .map_err(|name| format!("Missing or malformed {name}"))?;
        let icons = art
            .icons_sha256
            .as_deref()
            .map(|pin| icons::Sheet::load(path, pin, catalog))
            .transpose()?;
        if let Some(sheet) = &icons {
            for (id, tiles) in &sheet.items {
                art.regions.insert(format!("item_{id}"), tiles.grid);
                art.regions.insert(format!("hud_{id}"), tiles.hud);
            }
        }
        let items = resolve_tiles(&art.regions, catalog)?;
        let mut parts = Vec::new();
        for name in ["vest", "pack"] {
            let part = art.attachments.get_mut(name).ok_or("Missing worn mesh")?;
            if part.vertices.is_empty()
                || part.vertices.len() > 2048
                || part.vertices.len() != part.colors.len()
                || part.indices.is_empty()
                || part.indices.len() > 3072
                || part.indices.len() % 3 != 0
                || part
                    .indices
                    .iter()
                    .any(|&i| i as usize >= part.vertices.len())
            {
                return Err("Invalid worn model".into());
            }
            parts.push(part.clone());
            for p in &mut part.vertices {
                if p.iter().any(|x| !x.is_finite() || x.abs() > 4.) {
                    return Err("Invalid worn vertex".into());
                }
                *p = outfit::place(body.spine, *p)?;
            }
        }
        let bytes = (SIDE * art.height * 4) as usize;
        let pixels = read_input(
            &path.with_file_name("dashboard.rgba"),
            "dashboard atlas",
            bytes,
            Some(parse_generation(&art.sha256)?),
        )?;
        if pixels.len() != bytes || theme.rgba.len() != (SIDE * SIDE * 4) as usize {
            return Err("Invalid inventory atlas length".into());
        }
        theme.rgba.extend_from_slice(&pixels);
        let sheet = if let Some(&[x, y, w, h]) = art.regions.get("equipment") {
            if [x, w, h] != [0, SIDE, SIDE] || y != art.height {
                return Err("Invalid equipment sheet".into());
            }
            Some(theme.rgba[(y * SIDE * 4) as usize..].to_vec())
        } else {
            None
        };
        let layers = ["layer_shirt", "layer_pants"].map(|name| {
            let [x, y, _, _] = art.regions[name];
            let mut layer = Vec::with_capacity(128 * 128 * 4);
            for row in y..y + 128 {
                let i = ((row * SIDE + x) * 4) as usize;
                layer.extend_from_slice(&theme.rgba[i..i + 128 * 4]);
            }
            layer
        });
        let masks = (0..128 * 128)
            .map(|i| {
                u8::from(layers[0][i * 4 + 3] != 0) | (u8::from(layers[1][i * 4 + 3] != 0) << 1)
            })
            .collect();
        let ground_models = match &equipment {
            Some((db, true)) => Some(crate::renderer::GroundModels::new(
                db.models
                    .iter()
                    .filter(|m| db.schema != 4 || m.parts.is_none())
                    .map(|m| (m.kind, &m.shape)),
                sheet.as_deref().unwrap_or_default(),
            )?),
            _ => None,
        };
        let bank = equipment.map(|(db, _)| db);
        let held = preview.prepare_outfit(
            outfit::Clothing {
                layers,
                sheet,
                parts: parts.try_into().map_err(|_| "Invalid clothing parts")?,
                face_origin: theme.face_origin,
            },
            bank,
            path,
        )?;
        Ok(Self {
            ground_models,
            held,
            icons,
            body,
            masks,
            art,
            items,
        })
    }
    // Use the nearest visible triangle. Empty space and bare skin must not
    // remove an attachment behind the player. Called only on a left press.
    pub fn pick(&self, p: &Panel, point: [f32; 2]) -> Option<ItemId> {
        if !p.show_outfit {
            return None;
        }
        let equipped = p.equipped();
        let camera = Camera::new(p.layout.portrait(), p.yaw);
        let mut nearest = 1.;
        let mut hit = None;
        let mut test = |vertices: &[[f32; 3]], indices: &[u32], icon: Option<Icon>| {
            for ids in indices.as_chunks::<3>().0 {
                let [a, b, c] = ids.map(|i| camera.project(Vec3::from(vertices[i as usize])));
                let u = (b - a).truncate();
                let v = (c - a).truncate();
                let area = u.perp_dot(v);
                if area.abs() < 0.0001 {
                    continue;
                }
                let e = glam::Vec2::from(point) - a.truncate();
                let s = e.perp_dot(v) / area;
                let t = u.perp_dot(e) / area;
                if s < 0. || t < 0. || s + t > 1. {
                    continue;
                }
                // Match overlay clip W. Screen barycentrics alone give the
                // wrong mask texel on an oblique sleeve.
                if [a, b, c]
                    .iter()
                    .any(|p| !p.is_finite() || p.z <= 0. || p.z >= 1.)
                {
                    continue;
                }
                let weights = Vec3::new((1. - s - t) / a.z, s / b.z, t / c.z);
                let depth = weights.element_sum().recip();
                if !depth.is_finite() || depth < 0.01 / 16. || depth >= nearest {
                    continue;
                }
                nearest = depth;
                hit = icon.or_else(|| {
                    let [a, b, c] = ids.map(|i| glam::Vec2::from(self.body.uv[i as usize]));
                    let uv = ((a * weights.x + b * weights.y + c * weights.z) * depth)
                        .clamp(glam::Vec2::ZERO, glam::Vec2::splat(0.99999))
                        * 128.;
                    let mask = self.masks[uv.y as usize * 128 + uv.x as usize];
                    if equipped.pants && mask & 2 != 0 {
                        Some(Icon::Pants)
                    } else if equipped.shirt && mask & 1 != 0 {
                        Some(Icon::Shirt)
                    } else {
                        None
                    }
                });
            }
        };
        test(&self.body.positions, &self.body.indices, None);
        for (icon, name, enabled) in [
            (Icon::Vest, "vest", equipped.vest),
            (Icon::Pack, "pack", equipped.pack),
        ] {
            if enabled {
                let part = &self.art.attachments[name];
                test(&part.vertices, &part.indices, Some(icon));
            }
        }
        let icon = hit?;
        p.state
            .worn()
            .find_map(|(i, _)| (p.catalog[&i.kind].icon == icon).then_some(i.id))
    }
    pub fn has_life(&self) -> bool {
        self.art.regions.contains_key("life_health")
    }
    pub(super) fn optional_region(&self, name: &str) -> Option<Region> {
        self.art.regions.get(name).copied()
    }
    pub fn region(&self, name: &str) -> Region {
        self.art.regions[name]
    }
    pub fn draw(&self, list: &mut Vec<[u32; 32]>, theme: &Theme, r: Rect, p: &Panel, face: usize) {
        let flags =
            |icon| p.show_outfit && p.state.worn().any(|(i, _)| p.catalog[&i.kind].icon == icon);
        let layer = |icon, name| {
            if flags(icon) {
                self.region(name)
            } else {
                [0; 4]
            }
        };
        let shirt = layer(Icon::Shirt, "layer_shirt");
        let pants = layer(Icon::Pants, "layer_pants");
        let camera = Camera::new(r, p.yaw);
        let face = theme.style.faces[face];
        let mut packet = [0u32; 32];
        packet[2] = (shirt[0] as f32).to_bits();
        packet[3] = (shirt[1] as f32).to_bits();
        packet[7] = (pants[0] as f32).to_bits();
        packet[27] = (pants[1] as f32).to_bits();
        packet[8..10].copy_from_slice(&p.layout.size.map(f32::to_bits));
        packet[11] = (-3f32).to_bits();
        packet[28..30].copy_from_slice(&theme.face_origin);
        packet[30..].copy_from_slice(&face[..2]);
        let skin = Vec3::new(theme.swatch[0], theme.swatch[1], theme.swatch[2]);
        let mut emit = |vertices: &[[f32; 3]],
                        indices: &[u32],
                        worn: Option<&Garment>,
                        held: Option<(&Section, usize)>| {
            let mut packet = packet;
            if let Some((part, row)) = held {
                packet[2] = part.material.cutoff.to_bits();
                packet[3] = (row as f32).to_bits();
                packet[4..8].copy_from_slice(&part.material.color.map(f32::to_bits));
                packet[27] = part.address;
                packet[28..].copy_from_slice(&part.material.rect);
            }
            for ids in indices.as_chunks::<3>().0 {
                let ids = [ids[0], ids[1], ids[2]].map(|i| i as usize);
                let world = ids.map(|i| Vec3::from(vertices[i]));
                let screen = world.map(|v| camera.project(v));
                if screen
                    .iter()
                    .any(|v| !v.is_finite() || v.z <= 0. || v.z >= 1.)
                {
                    continue;
                }
                let normal = (world[1] - world[0])
                    .cross(world[2] - world[0])
                    .normalize_or_zero();
                let lighting = 0.57 + 0.30 * normal.z.abs() + 0.13 * normal.y.abs();
                packet[10] = if worn.is_some() || held.is_some() {
                    -lighting
                } else {
                    lighting
                }
                .to_bits();
                let textured = worn.filter(|part| !part.uv.is_empty());
                let rgb = worn.filter(|part| part.uv.is_empty()).map_or(skin, |part| {
                    let [a, b, c, _] = part.colors[ids[0]];
                    Vec3::new(linear(a), linear(b), linear(c))
                });
                if held.is_none() {
                    packet[4..7].copy_from_slice(&rgb.to_array().map(f32::to_bits));
                }
                for (j, point) in screen.into_iter().enumerate() {
                    let [u, v] = if let Some((part, _)) = held {
                        part.uv(ids[j])
                    } else if let Some(part) = textured {
                        let [x, y] = part.uv[ids[j]];
                        [x, y + self.art.height as f32]
                    } else if worn.is_some() {
                        [0., 0.]
                    } else {
                        self.body.uv[ids[j]]
                    };
                    let start = 12 + j * 4;
                    packet[start..start + 4]
                        .copy_from_slice(&[point.x, point.y, point.z, u].map(f32::to_bits));
                    packet[24 + j] = v.to_bits();
                }
                list.push(packet);
            }
        };
        emit(&self.body.positions, &self.body.indices, None, None);
        for (kind, part) in &self.body.equipment {
            if let Some(sheet) = &self.held
                && let Some(parts) = sheet.items.get(kind)
            {
                for piece in parts {
                    let vertices =
                        &part.vertices[piece.first..piece.first + piece.mesh.vertices.len()];
                    emit(
                        vertices,
                        &piece.mesh.indices,
                        None,
                        Some((piece, sheet.row)),
                    );
                }
            } else {
                emit(&part.vertices, &part.indices, Some(part), None);
            }
        }
        for (icon, name) in [(Icon::Vest, "vest"), (Icon::Pack, "pack")] {
            if flags(icon) {
                let part = &self.art.attachments[name];
                emit(&part.vertices, &part.indices, Some(part), None);
            }
        }
    }
}

struct Camera {
    center: glam::Vec2,
    lens: f32,
    view: Quat,
}
impl Camera {
    fn new(r: Rect, yaw: f32) -> Self {
        let side = r.height.min(r.width * 2.);
        Self {
            center: glam::Vec2::new(r.x + r.width * 0.5, r.y + r.height * 0.5),
            lens: 0.5 * side / (22.5f32.to_radians()).tan(),
            view: Quat::from_rotation_x(-20f32.to_radians())
                * Quat::from_rotation_y(yaw * std::f32::consts::TAU),
        }
    }
    fn project(&self, v: Vec3) -> Vec3 {
        let p = self.view * (v - Vec3::Y * 1.05);
        let depth = 3.5 + p.z;
        let screen = self.center - p.truncate() * (self.lens / depth);
        screen.extend(depth / 16.)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_item_uses_its_catalog_id_and_validated_region() {
        let entry:Entry=serde_json::from_str(r#"{"definition":{"id":4222,"size":[2,1]},"name":"New fruit","icon":"fruit","rarity":"rare"}"#).unwrap();
        let db = BTreeMap::from([(4222, entry)]);
        let mut tiles = BTreeMap::new();
        assert!(resolve_tiles(&tiles, &db).is_err());
        tiles.insert("item_4222".to_string(), [5, 1030, 50, 100]);
        assert!(resolve_tiles(&tiles, &db).is_err());
        tiles.insert("item_4222".to_string(), [5, 1030, 100, 50]);
        let tile = resolve_tiles(&tiles, &db).unwrap()[&4222];
        assert!(fits(tile, 2 * SIDE));
        assert!(!fits(tile, SIDE));
    }
    #[test]
    fn orbit_returns_and_invalid_tiles_are_rejected() {
        let r = layout::rect(20., 140., 410., 1080.);
        let a = Camera::new(r, 0.);
        let b = Camera::new(r, 1.);
        assert!(a.project(Vec3::Y).distance(b.project(Vec3::Y)) < 0.01);
        assert!(a.project(Vec3::Y).y < a.project(Vec3::ZERO).y);
        assert!(fits([0, 512, 512, 512], SIDE));
        for bad in [
            [0, 511, 1, 1],
            [0, 1024, 10, 10],
            [u32::MAX, 512, 2, 2],
            [9, 512, 0, 20],
        ] {
            assert!(!fits(bad, SIDE));
        }
    }
}
