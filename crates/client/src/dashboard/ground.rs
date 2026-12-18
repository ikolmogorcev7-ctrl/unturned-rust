//! Bind map and prefab data once. Only spatial metadata lives here, never a
//! second copy of item condition or ownership. Rebuild on committed changes.
use super::*;
use crate::renderer::{GroundItem, GroundModels, GroundShape};
use glam::Vec3;
use native_engine::ground::{Body, Shape, scatter};
use std::collections::{BTreeSet, HashMap};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Collider {
    kind: DefinitionId,
    center: [f32; 3],
    size: [f32; 3],
    #[serde(default)]
    model_offset: [f32; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spawn {
    kind: DefinitionId,
    position: [f32; 3],
    // A saved instance or an explicitly authored spawn overrides the roll.
    quality: Option<u8>,
    fill_percent: u8,
    yaw: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Map {
    schema: u8,
    scene_sha256: String,
    shapes: Vec<GroundShape>,
    colliders: Vec<Collider>,
    spawns: Vec<Spawn>,
}

impl Collider {
    fn shape(&self, models: &GroundModels) -> Result<Shape> {
        let kind = self.kind;
        let (orientation, root) = models.local_pose(kind).ok_or("Missing ground model")?;
        let half = Vec3::from_array(self.size) * 0.5;
        if !half.is_finite()
            || half.min_element() <= 0.
            || half.max_element() > 4.
            || self
                .center
                .iter()
                .chain(&self.model_offset)
                .any(|v| !v.is_finite() || v.abs() > 4.)
        {
            return Err("Invalid ground collider".into());
        }
        let pivot = Vec3::from_array(root) - orientation * Vec3::from_array(self.model_offset);
        Ok(Shape {
            half,
            orientation,
            center: pivot + orientation * Vec3::from_array(self.center),
            pivot,
            height: models.half_extents(kind).ok_or("Missing mesh bounds")?[1],
        })
    }
}

pub(super) struct Ground {
    pub models: Option<GroundModels>,
    scene: String,
    shapes: BTreeMap<DefinitionId, Shape>,
    pub bodies: BTreeMap<ItemId, Body>,
    pub render: Vec<GroundItem>,
    revision: Option<u64>,
    eyes: Option<Vec3>,
    // Only the overflow portion of a /i transaction scatters around the feet.
    pub overflow: Vec<std::ops::Range<ItemId>>,
}

impl Ground {
    pub fn load(
        path: &std::path::Path,
        checksum: &str,
        panel: &mut Panel,
        seed: Option<u64>,
    ) -> Result<Self> {
        let data = read_input(
            &path.with_file_name("ground.json"),
            "ground",
            4 * 1024 * 1024,
            Some(parse_generation(checksum)?),
        )?;
        let map: Map = serde_json::from_slice(&data)?;
        if map.schema != 1 || map.spawns.len() > native_engine::inventory::MAX_LOCAL_ITEMS {
            return Err("Invalid ground item profile".into());
        }
        let mut models = panel
            .portrait
            .as_mut()
            .and_then(|p| p.ground_models.take())
            .ok_or("World items require inventory art")?;
        models.extend(&map.shapes, &[])?;
        let mut shapes = BTreeMap::new();
        for c in map.colliders {
            if !panel.catalog.contains_key(&c.kind)
                || shapes.insert(c.kind, c.shape(&models)?).is_some()
            {
                return Err("Unknown or duplicate ground collider".into());
            }
        }
        // New compatible definitions can start with the mesh bounds. Only
        // supply a collider when the source has authored a different shape.
        for &kind in panel.catalog.keys() {
            if let std::collections::btree_map::Entry::Vacant(slot) = shapes.entry(kind) {
                let half = Vec3::from_array(models.half_extents(kind).ok_or("Missing item model")?)
                    .max(Vec3::splat(0.01));
                let (_, pivot) = models.local_pose(kind).ok_or("Missing item pose")?;
                slot.insert(Shape {
                    half,
                    orientation: glam::Quat::IDENTITY,
                    center: Vec3::Y * half.y,
                    pivot: Vec3::from_array(pivot),
                    height: half.y,
                });
            }
        }
        let mut rng = quality::stream(seed);
        let mut bodies = BTreeMap::new();
        for spawn in map.spawns {
            let position = Vec3::from_array(spawn.position);
            if !position.is_finite()
                || !spawn.yaw.is_finite()
                || spawn.quality.is_some_and(|q| q > 100)
                || spawn.fill_percent > 100
                || position
                    .abs()
                    .cmpgt(Vec3::from_array(native_engine::POSITION_LIMITS))
                    .any()
            {
                return Err("Invalid world spawn".into());
            }
            // Keep the map table intact even in a partial content build.
            let Some(shape) = shapes.get(&spawn.kind) else {
                continue;
            };
            let id = panel
                .state
                .spawn_ground(
                    panel.state.revision(),
                    spawn.kind,
                    panel.catalog[&spawn.kind]
                        .world_quality
                        .spawn(spawn.quality, &mut rng),
                    spawn.fill_percent,
                )
                .map_err(|why| format!("Cannot spawn map item: {why:?}"))?;
            bodies.insert(id, shape.at(id, position, spawn.yaw));
        }
        Ok(Self {
            models: Some(models),
            scene: map.scene_sha256,
            shapes,
            bodies,
            render: Vec::new(),
            revision: None,
            eyes: None,
            overflow: Vec::new(),
        })
    }

    fn reconcile(
        &mut self,
        state: &Inventory,
        feet: Vec3,
        yaw: f32,
        support: impl Fn(Vec3, Vec3, f32) -> Vec3,
    ) {
        let mut previous = std::mem::take(&mut self.bodies);
        self.render.clear();
        let mut cache = HashMap::new();
        for item in state.ground_items() {
            let id = item.id;
            let body = previous.remove(&id).unwrap_or_else(|| {
                let spilled = self.overflow.iter().any(|ids| ids.contains(&id));
                let (offset, angle) = scatter(id, state.revision(), yaw, spilled);
                let shape = self.shapes[&item.kind];
                let key = (offset.to_array().map(f32::to_bits), item.kind);
                let base = *cache
                    .entry(key)
                    .or_insert_with(|| support(feet, offset, shape.half.max_element()));
                shape.at(id, base, angle)
            });
            self.render.push(GroundItem {
                id,
                kind: item.kind,
                position: body.base.to_array(),
                yaw: body.yaw,
            });
            self.bodies.insert(id, body);
        }
        self.overflow.clear();
        self.eyes = None;
        self.revision = Some(state.revision());
    }
}

impl Dashboard {
    pub fn verify_map(&self, scene: Option<&[u8]>) -> Result<()> {
        if let Some(g) = self.ground()
            && native_assets::source::sha256(scene.ok_or("Missing ground scene")?) != g.scene
        {
            return Err("World spawn data belongs to another scene".into());
        }
        Ok(())
    }

    pub fn take_models(&mut self) -> Option<GroundModels> {
        self.active.as_deref_mut()?.0.ground.as_mut()?.models.take()
    }

    fn ground(&self) -> Option<&Ground> {
        self.active.as_deref()?.0.ground.as_ref()
    }

    pub fn drops(&self) -> impl Iterator<Item = &Body> {
        self.ground().into_iter().flat_map(|g| g.bodies.values())
    }

    pub fn drop_body(&self, id: ItemId) -> Option<&Body> {
        self.ground()?.bodies.get(&id)
    }

    pub fn ground_instances(&self) -> &[GroundItem] {
        self.ground().map_or(&[], |g| g.render.as_slice())
    }

    pub fn ground_item(&self, id: ItemId) -> Option<Item> {
        self.active.as_deref()?.0.state.ground_item(id)
    }

    pub fn highlight(&self, kind: DefinitionId) -> [f32; 3] {
        match self.active.as_deref().expect("active catalog").0.catalog[&kind].rarity() {
            Rarity::Common => [1.; 3],
            Rarity::Uncommon => [0., 1., 0.],
            Rarity::Rare => [0., 0., 1.],
            Rarity::Epic => [0.33, 0., 1.],
            Rarity::Legendary => [1., 0., 1.],
            Rarity::Mythical => [1., 0., 0.],
        }
    }

    pub fn pickup(&mut self, id: ItemId, can_draw: bool) {
        if let Some((p, _)) = self.active.as_deref_mut() {
            p.commit_action(p.state.revision(), Action::Pickup(id), can_draw);
        }
    }

    pub fn sync_ground(
        &mut self,
        feet: Vec3,
        eyes: Vec3,
        yaw: f32,
        climbing: bool,
        support: impl Fn(Vec3, Vec3, f32) -> Vec3,
        clear: impl Fn(Vec3, Vec3) -> bool,
    ) -> Result<()> {
        let Some((p, _)) = self.active.as_deref_mut() else {
            return Ok(());
        };
        p.climbing = climbing;
        let Some(g) = p.ground.as_mut() else {
            return Ok(());
        };
        if g.revision != Some(p.state.revision()) {
            g.reconcile(&p.state, feet, yaw, support);
        }
        // Do not raycast thousands of drops when the UI is hidden.
        if p.mode != Mode::Inventory {
            g.eyes = None;
        } else if g.eyes != Some(eyes) {
            let mut seen = BTreeSet::new();
            let mut rays = HashMap::new();
            for body in g.bodies.values() {
                if body.nearby(eyes, |from, to| {
                    *rays
                        .entry(to.to_array().map(f32::to_bits))
                        .or_insert_with(|| clear(from, to))
                }) {
                    seen.insert(body.id);
                }
            }
            if p.state
                .refresh_nearby(|id| seen.contains(&id))
                .map_err(|why| format!("Nearby: {why:?}"))?
            {
                g.revision = Some(p.state.revision());
                p.layout.rebuild(&p.state);
                p.drag = None;
                p.context = p.context.filter(|(id, _)| p.state.item(*id).is_some());
                p.item_hint = None;
                p.hint_visible = false;
                p.dirty = true;
            }
            g.eyes = Some(eyes);
        }
        Ok(())
    }
}
