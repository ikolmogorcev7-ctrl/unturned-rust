//! Inventory-only camera. PlayerLook.cs:1614-1616 and Inspect.prefab (FOV 45).
//! HumanClothes.cs:1004-1062,1196-1280. Attachments are authored in Unity spine space.
#[cfg(test)]
pub(crate) mod icon_probe;
mod icons;
#[cfg(test)]
mod pick_tests;
#[cfg(test)]
mod residency;
use super::*;
use crate::inspect_projection::{Camera, Ray};
use crate::{
    character_capture::{
        equipment::{InspectParts, Section},
        world::InspectMesh,
    },
    gesture_menu::theme::{Region, SIDE, Theme},
};
use glam::Vec3;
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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Pick {
    Remove(ItemId),
    Dequip,
}

pub(super) struct Portrait {
    authored: bool,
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
            if entry.paged {
                let [w, h] = entry.definition.size.map(|v| v * 50);
                return Ok((
                    id,
                    [crate::renderer::catalog::REGION + u32::from(id), 0, w, h],
                ));
            }
            let art = entry.art_id();
            let &[x, y, w, h] = regions
                .get(&format!("item_{art}"))
                .ok_or_else(|| format!("Missing inventory art for {id}"))?;
            if entry.definition.size.map(|v| v * 50) != [w, h] {
                return Err(format!("Incorrect inventory icon dimensions for {id}").into());
            }
            if let Some(tile) = regions.get(&format!("hud_{art}"))
                && tile[2..] != entry.definition.size.map(|v| v * 25)
            {
                return Err(format!("Incorrect hotbar icon dimensions for {id}").into());
            }
            Ok((id, [x, y, w, h]))
        })
        .collect()
}
fn portrait_light(normal: Vec3) -> f32 {
    0.57 + 0.30 * normal.z.abs() + 0.13 * normal.y.abs()
}

// The existing triangle packet has one lighting word. The high byte tags
// three UNORM8 intensities as a positive value >= 2. Rigid items retain
// negative float lighting and the same material/UV fields.
fn portrait_lights(vertices: [[i8; 4]; 3]) -> u32 {
    let [a, b, c] = vertices.map(|[x, y, z, _]| {
        let n = Vec3::new(x as f32, y as f32, z as f32).normalize_or_zero();
        (portrait_light(n) * 255.).round() as u32
    });
    0x4000_0000 | a | (b << 8) | (c << 16)
}

impl Portrait {
    pub fn update_pose(&mut self, preview: &crate::Preview) -> Result<()> {
        preview.inspect_pose(&mut self.body, &mut self.art.attachments)
    }
    pub(super) fn release_equipment(&mut self) {
        self.body.equipment.clear();
        self.body.hits.clear();
        self.body.steam = None;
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
        if self.items.get(&id)?[0] >= crate::renderer::catalog::REGION {
            return None;
        }
        Some(self.icons.as_ref()?.items.get(&id)?.card)
    }
    pub fn preview_region(&self, id: DefinitionId) -> Option<Region> {
        if self.items.get(&id)?[0] >= crate::renderer::catalog::REGION {
            return Some(self.items[&id]);
        }
        self.art.regions.get(&format!("preview_{id}")).copied()
    }
    pub fn hud_region(&self, id: DefinitionId) -> Region {
        if self.items[&id][0] >= crate::renderer::catalog::REGION {
            return self.items[&id];
        }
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
        let authored = equipment.as_ref().is_some_and(|(bank, _)| bank.authored());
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
        for (&id, entry) in catalog
            .iter()
            .filter(|(_, e)| e.art_source.is_some() && !e.paged)
        {
            let source = entry.art_id();
            for name in ["hud", "preview"] {
                if let Some(tile) = art.regions.get(&format!("{name}_{source}")).copied() {
                    art.regions.insert(format!("{name}_{id}"), tile);
                }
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
        drop(pixels);
        let sheet = if let Some(&[x, y, w, h]) = art.regions.get("equipment") {
            if [x, w, h] != [0, SIDE, SIDE] || y != art.height {
                return Err("Invalid equipment sheet".into());
            }
            Some(&theme.rgba[(y * SIDE * 4) as usize..])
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
                sheet.unwrap_or_default(),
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
            authored,
            ground_models,
            held,
            icons,
            body,
            masks,
            art,
            items,
        })
    }
    pub(super) fn pick(&self, p: &Panel, point: [f32; 2]) -> Option<Pick> {
        use crate::character_capture::equipment::picking::{Target, nearest};
        let ray = camera(p.layout.portrait(), p)?.ray(point.into())?;
        if !self.authored {
            return self.legacy_pick(p, ray).map(Pick::Remove);
        }
        let worn = |kind| {
            p.state
                .worn()
                .find_map(|(i, _)| (p.catalog[&i.kind].art_id() == kind).then_some(i.id))
        };
        let icon = match nearest(&self.body.hits, ray, |kind| worn(kind).is_some())? {
            Target::Block => return None,
            Target::Item => return Some(Pick::Dequip),
            Target::Worn(k) => return worn(k).map(Pick::Remove),
            Target::Shirt => Icon::Shirt,
            Target::Pants => Icon::Pants,
        };
        p.state
            .worn()
            .find_map(|(i, _)| (p.catalog[&i.kind].icon == icon).then_some(Pick::Remove(i.id)))
    }

    fn legacy_pick(&self, p: &Panel, ray: Ray) -> Option<ItemId> {
        let equipped = p.equipped();
        let mut nearest = 8.;
        let mut hit = None;
        let mut test = |vertices: &[[f32; 3]], indices: &[u32], icon: Option<Icon>| {
            for ids in indices.as_chunks::<3>().0 {
                let triangle = ids.map(|i| Vec3::from(vertices[i as usize]));
                let Some((depth, weights)) = intersect(&ray, triangle, nearest) else {
                    continue;
                };
                nearest = depth;
                hit = icon.or_else(|| {
                    let [a, b, c] = ids.map(|i| glam::Vec2::from(self.body.uv[i as usize]));
                    let uv = (a * weights.x + b * weights.y + c * weights.z)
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
    pub fn draw(
        &self,
        list: &mut Vec<[u32; 32]>,
        theme: &Theme,
        r: Rect,
        p: &Panel,
        face: usize,
    ) -> Option<crate::renderer::inspect::PortraitRun> {
        let flags = |icon| p.state.worn().any(|(i, _)| p.catalog[&i.kind].icon == icon);
        let layer = |icon, name| {
            if flags(icon) {
                self.region(name)
            } else {
                [0; 4]
            }
        };
        let shirt = layer(Icon::Shirt, "layer_shirt");
        let pants = layer(Icon::Pants, "layer_pants");
        let camera = camera(r, p)?;
        let mut pass = crate::renderer::inspect::PortraitRun {
            source: self.body.steam,
            camera,
            mesh: Default::default(),
        };
        let [x, y, w, h] = camera.square();
        let projection = camera.wgsl_matrix();
        let face = theme.style.faces[face];
        let mut packet = [0u32; 32];
        packet[2] = (shirt[0] as f32).to_bits();
        packet[3] = (shirt[1] as f32).to_bits();
        packet[7] = (pants[0] as f32).to_bits();
        packet[27] = (pants[1] as f32).to_bits();
        packet[0..2].copy_from_slice(&[x, y].map(f32::to_bits));
        packet[8..10].copy_from_slice(&[w, h].map(f32::to_bits));
        packet[11] = (-3f32).to_bits();
        packet[28..30].copy_from_slice(&theme.face_origin);
        packet[30..].copy_from_slice(&face[..2]);
        let skin = Vec3::new(theme.swatch[0], theme.swatch[1], theme.swatch[2]);
        let mut emit = |vertices: &[[f32; 3]],
                        indices: &[u32],
                        worn: Option<&Garment>,
                        held: Option<(&Section, usize)>,
                        page: Option<u16>| {
            let mut packet = packet;
            if let Some(id) = page {
                packet[11] = crate::renderer::catalog::PAGE_TRIANGLE;
                packet[31] = u32::from(id)
            }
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
                // Keep homogeneous coordinates. Vulkan clips partially
                // visible triangles against all six planes before division.
                let screen = world.map(|v| projection * v.extend(1.));
                if !screen.iter().all(|v| v.is_finite()) {
                    continue;
                }
                packet[10] = if worn.is_none() && held.is_none() {
                    portrait_lights(ids.map(|i| self.body.normals[i]))
                } else {
                    let normal = (world[1] - world[0])
                        .cross(world[2] - world[0])
                        .normalize_or_zero();
                    (-portrait_light(normal)).to_bits()
                };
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
                        if page.is_some() {
                            [x, y]
                        } else {
                            [x, y + self.art.height as f32]
                        }
                    } else if worn.is_some() {
                        [0., 0.]
                    } else {
                        self.body.uv[ids[j]]
                    };
                    let start = 12 + j * 4;
                    packet[start..start + 4]
                        .copy_from_slice(&[point.x, point.y, point.w, u].map(f32::to_bits));
                    packet[24 + j] = v.to_bits();
                }
                pass.mesh.observe(list.len(), &packet);
                list.push(packet);
            }
        };
        emit(&self.body.positions, &self.body.indices, None, None, None);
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
                        None,
                    );
                }
            } else {
                let page = self
                    .items
                    .get(kind)
                    .is_some_and(|r| r[0] >= crate::renderer::catalog::REGION)
                    .then_some(*kind);
                emit(
                    &part.vertices,
                    &part.surface.indices,
                    Some(&part.surface),
                    None,
                    page,
                );
            }
        }
        for (icon, name) in [(Icon::Vest, "vest"), (Icon::Pack, "pack")] {
            if flags(icon) {
                let part = &self.art.attachments[name];
                emit(&part.vertices, &part.indices, Some(part), None, None);
            }
        }
        Some(pass)
    }
}

impl Panel {
    // The internal image can extend past the left and right panel edges.
    // Use the entire square for the ray even when another widget clips it.
    pub(super) fn on_image(&self, c: [f32; 2]) -> bool {
        if !(0. ..self.layout.size[0]).contains(&c[0]) || self.layout.covers_image(c) {
            return false;
        }
        let Some(cam) = camera(self.layout.portrait(), self) else {
            return false;
        };
        let [x, y, w, h] = cam.square();
        (x..x + w).contains(&c[0]) && (y..y + h).contains(&c[1])
    }
}

fn camera(r: Rect, p: &Panel) -> Option<Camera> {
    Camera::new([r.x, r.y, r.width, r.height], p.yaw, p.inspect_height, true)
}

// Profiles without Inspect boxes use their legacy clothing mesh. Work in model space so a triangle crossing the near plane
// remains selectable and UVs have the same perspective as the rasterizer.
fn intersect(ray: &Ray, [a, b, c]: [Vec3; 3], nearest: f32) -> Option<(f32, Vec3)> {
    let edge1 = b - a;
    let edge2 = c - a;
    let normal = ray.direction().cross(edge2);
    let det = edge1.dot(normal);
    if det.abs() <= f32::EPSILON * edge1.length() * edge2.length() {
        return None;
    }
    let from = ray.origin() - a;
    let side = from.cross(edge1);
    let u = normal.dot(from) / det;
    let v = ray.direction().dot(side) / det;
    let distance = edge2.dot(side) / det;
    (u >= 0. && v >= 0. && u + v <= 1. && (0. ..=nearest).contains(&distance))
        .then_some((distance, Vec3::new(1. - u - v, u, v)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portrait_normal_word_preserves_corner_order_and_stays_outside_flat_range() {
        let w = super::portrait_lights([[127, 0, 0, 0], [0, -127, 0, 0], [0, 0, 127, 0]]);
        assert_eq!(w.to_le_bytes(), [145, 179, 222, 64]);
        assert!(f32::from_bits(w) >= 2.);
    }

    #[test]
    fn orbit_advances_offscreen_and_uses_previous_height() {
        use native_engine::stance::PlayerStance::*;
        let mut p = super::super::tests::panel();
        p.mode = Mode::Closed;
        p.turntable = 1.;
        p.dirty = false;
        p.orbit(Some(Stand), 0.125);
        assert_eq!((p.yaw, p.inspect_height), (0.5, 0.));
        assert!(!p.dirty);
        p.orbit(Some(Crouch), 0.25);
        assert_eq!((p.yaw, p.inspect_height), (1., 0.525));
        p.mode = Mode::Inventory;
        p.turntable = 0.;
        p.orbit(Some(Prone), 0.125);
        assert_eq!((p.yaw, p.inspect_height), (0.5, 0.95));
        assert!(p.dirty);
        p.orbit(None, 0.25);
        assert!((p.inspect_height - 0.625).abs() < 1e-6);
        p.dirty = false;
        p.orbit(Some(Stand), 0.);
        assert!(!p.dirty);
        assert_eq!(p.inspect_height, p.next_height);
    }

    #[test]
    fn pointer_matches_interpolated_uv_even_with_one_corner_behind_eye() {
        let camera = Camera::new([20., 140., 410., 1080.], 0., 1.05, true).unwrap();
        let pointer = glam::Vec2::new(220., 690.);
        let ray = camera.ray(pointer).unwrap();
        let point = ray.origin() + ray.direction() * 2.;
        let right = Vec3::X;
        let up = ray.direction().cross(right);
        let tri = [
            point - right - up - 3. * ray.direction(),
            point + right - up,
            point + up + 1.5 * ray.direction(),
        ];
        assert!(camera.project(tri[0]).is_none());
        let (distance, weights) = intersect(&ray, tri, 8.).unwrap();
        assert!((distance - 2.).abs() < 1e-5);
        assert!(weights.distance(Vec3::new(0.25, 0.25, 0.5)) < 1e-5);
        assert!(intersect(&ray, tri, 1.99).is_none());
        assert!(intersect(&ray, [point; 3], 8.).is_none());
        assert!(intersect(&ray, tri.map(|a| a + 7. * ray.direction()), 8.).is_none());
        assert!(intersect(&ray, tri.map(|a| a - 3. * ray.direction()), 8.).is_none());
        assert!(camera.ray(glam::Vec2::new(225., 269.9)).is_none());
    }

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
        let r = [20., 140., 410., 1080.];
        let a = Camera::new(r, 0., 1.05, true).unwrap();
        let b = Camera::new(r, 1., 1.05, true).unwrap();
        assert!(
            a.project(Vec3::Y)
                .unwrap()
                .pixel
                .distance(b.project(Vec3::Y).unwrap().pixel)
                < 0.01
        );
        assert!(a.project(Vec3::Y).unwrap().pixel.y < a.project(Vec3::ZERO).unwrap().pixel.y);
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
