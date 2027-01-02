//! Bind map and prefab data once. Only spatial metadata lives here, never a
//! second copy of item condition or ownership. Rebuild on committed changes.
use super::*;
use crate::renderer::{GroundItem, GroundModels, GroundShape};
use glam::Vec3;
use native_engine::ground::{Body, DropWorld, LooseSpawn, PickupTarget, Shape};
#[cfg(test)]
use native_engine::ground::{GroundAction, GroundRequest};
use native_engine::simulation::{
    BodyUpdate, GroundTick, ItemSession, PlayerTick, Session, TickOutcome,
};
use native_engine::{Player, gestures::HeldActions, life::Life};
use std::collections::{BTreeSet, HashMap};

use crate::renderer::ground::GroundWindow;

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

// Optional standalone world textures. The original shapes always use
// equipment UVs, even when a separate page is present.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    sha256: String,
    shapes: Vec<GroundShape>,
    particles: Option<Vec<crate::renderer::ground::GroundAnchor>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Map {
    schema: u8,
    scene_sha256: String,
    page: Option<Page>,
    shapes: Vec<GroundShape>,
    colliders: Vec<Collider>,
    spawns: Vec<Spawn>,
    #[serde(default)]
    waters: Vec<refill::WaterVolume>,
}

impl Map {
    fn install(
        &self,
        path: &std::path::Path,
        catalog: &Catalog,
        models: &mut GroundModels,
    ) -> Result<()> {
        let mut ids = BTreeSet::new();
        let other = self.page.iter().flat_map(|p| p.shapes.iter());
        for entry in self.shapes.iter().chain(other) {
            if !catalog.contains_key(&entry.kind) || !ids.insert(entry.kind) {
                return Err("Unknown or duplicate ground model".into());
            }
        }
        models.extend(&self.shapes, &[])?;
        if let Some(page) = &self.page {
            if page.shapes.is_empty() {
                return Err("Empty ground texture page".into());
            }
            const PAGE_BYTES: usize = 512 * 512 * 4;
            let bytes = read_input(
                &path.with_file_name("ground.rgba"),
                "ground texture",
                PAGE_BYTES,
                Some(parse_generation(&page.sha256)?),
            )?;
            if bytes.len() != PAGE_BYTES {
                return Err("Invalid ground texture length".into());
            }
            models.extend(&page.shapes, bytes)?;
            if let Some(anchors) = &page.particles {
                if anchors.is_empty() || anchors.len() > crate::item_emitters::MAX_SOURCES {
                    return Err("Invalid ground particle count".into());
                }
                let mut anchors = anchors.clone();
                for a in &mut anchors {
                    if !page.shapes.iter().any(|m| m.kind == a.kind) {
                        return Err("Particle marker outside world page".into());
                    }
                    a.model_offset = self
                        .colliders
                        .iter()
                        .find(|c| c.kind == a.kind)
                        .ok_or("Missing ground particle collider")?
                        .model_offset
                        .into();
                }
                models.particles = Some(anchors);
            }
        }
        Ok(())
    }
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

fn require_colliders(
    ids: impl Iterator<Item = DefinitionId>,
    shapes: &BTreeMap<DefinitionId, Shape>,
) -> Result<()> {
    for id in ids {
        if !shapes.contains_key(&id) {
            return Err(format!("Missing prefab collider for ground item {id}").into());
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum GroundLoad {
    Local,
    Save,
    Resume,
}

impl GroundLoad {
    // In a bound scene an omitted table means empty, exactly as it does
    // on the host. A legacy launch may still source it from ground.json.
    fn entries<T>(self, records: Option<&[T]>) -> Option<&[T]> {
        records.or_else(|| (self != Self::Local).then_some(&[][..]))
    }
}

pub(super) struct Ground {
    pub models: Option<GroundModels>,
    scene: String,
    pub(super) waters: Vec<refill::WaterVolume>,
    pub(super) shapes: BTreeMap<DefinitionId, Shape>,
    pub bodies: ItemSession,
    updates: Vec<BodyUpdate>,
    rebuild_pending: bool,
    slots: HashMap<ItemId, usize>,
    pub render: Vec<GroundItem>,
    window: GroundWindow,
    #[cfg(test)]
    ground_revision: Option<u64>,
    eyes: Option<Vec3>,
    // The first committed ownership update since the last grid display.
    releases_from: Option<u64>,
}

impl Ground {
    fn rebuild_from_bodies(&mut self, state: &Inventory, catalog: &Catalog) -> Result<()> {
        self.render.clear();
        self.slots.clear();
        for item in state.ground_items() {
            let body = self
                .bodies
                .get(item.id)
                .ok_or("Missing committed physical item")?;
            self.slots.insert(item.id, self.render.len());
            self.render
                .push(instance(catalog[&item.kind].ground_id(), body));
        }
        self.window.rebuild(&self.render);
        Ok(())
    }

    pub(super) fn bind(
        path: &std::path::Path,
        checksum: &str,
        panel: &mut Panel,
        seed: Option<u64>,
        mode: GroundLoad,
    ) -> Result<Self> {
        let data = read_input(
            &path.with_file_name("ground.json"),
            "ground",
            MAX_GROUND_BYTES,
            Some(parse_generation(checksum)?),
        )?;
        let map: Map = serde_json::from_slice(&data)?;
        if map.waters.len() > 256 || !map.waters.iter().all(refill::WaterVolume::valid) {
            return Err("Invalid water volumes".into());
        }
        if map.schema != 1 || map.spawns.len() > native_engine::inventory::MAX_LOCAL_ITEMS {
            return Err("Invalid ground item profile".into());
        }
        let mut models = panel
            .portrait
            .as_mut()
            .and_then(|p| p.ground_models.take())
            .ok_or("World items require inventory art")?;
        map.install(path, &panel.catalog, &mut models)?;
        let mut shapes = BTreeMap::new();
        for c in map.colliders {
            let expected = c.shape(&models)?;
            let shape =
                if let Some(physical) = panel.actor.rules().get(c.kind).and_then(|r| r.ground) {
                    let shape = physical
                        .shape()
                        .map_err(|e| format!("Bad gameplay collider {e:?}"))?;
                    if !shape.pivot.abs_diff_eq(expected.pivot, 0.000002)
                        || !shape.center.abs_diff_eq(expected.center, 0.000002)
                        || !shape.half.abs_diff_eq(expected.half, 0.000002)
                        || (shape.height - expected.height).abs() > 0.000002
                    {
                        return Err("Ground model and gameplay bounds disagree".into());
                    }
                    shape
                } else {
                    expected
                };
            if !panel.catalog.contains_key(&c.kind) || shapes.insert(c.kind, shape).is_some() {
                return Err("Unknown or duplicate ground collider".into());
            }
        }
        // A missing physical shape is a content error. The visible mesh can
        // include attachments and often has different bounds from the prefab.
        for (&id, entry) in panel.catalog.iter().filter(|(_, e)| e.art_source.is_some()) {
            if entry.paged {
                let shape = panel
                    .actor
                    .rules()
                    .get(id)
                    .and_then(|r| r.ground)
                    .ok_or("Missing page collider")?
                    .shape()
                    .map_err(|e| format!("Invalid page collider {e:?}"))?;
                if shapes.insert(id, shape).is_some() {
                    return Err("Duplicate page collider".into());
                }
                continue;
            }
            let source = entry.art_id();
            let shape = *shapes.get(&source).ok_or("Missing art source collider")?;
            let rules = panel.actor.rules();
            if rules.get(id).and_then(|r| r.ground) != rules.get(source).and_then(|r| r.ground)
                || shapes.insert(id, shape).is_some()
            {
                return Err("Shared object has incompatible physical bounds".into());
            }
        }
        require_colliders(panel.catalog.keys().copied(), &shapes)?;
        let mut rng = quality::stream(seed);
        let mut render = Vec::new();
        let mut bodies = ItemSession::default();
        let mut slots = HashMap::new();
        let rules = panel.actor.rules().clone();
        if mode
            .entries(rules.waters())
            .is_some_and(|w| w != map.waters)
        {
            return Err("Mismatched gameplay water volumes".into());
        }
        let expected = mode.entries(rules.spawns());
        let mut matched = 0;
        for spawn in map.spawns {
            let Some(shape) = shapes.get(&spawn.kind) else {
                if !(LooseSpawn {
                    kind: spawn.kind,
                    position: spawn.position,
                    yaw: spawn.yaw,
                    quality: spawn.quality.unwrap_or(100),
                    fill_percent: spawn.fill_percent,
                })
                .valid()
                {
                    return Err("Invalid world spawn".into());
                }
                continue;
            };
            let spawn = native_engine::ground::MapSpawn {
                kind: spawn.kind,
                position: spawn.position,
                yaw: spawn.yaw,
                quality: spawn.quality,
                fill_percent: spawn.fill_percent,
                world_quality: panel.catalog[&spawn.kind].world_quality,
            };
            if expected.is_some_and(|s| s.get(matched) != Some(&spawn)) {
                return Err("Mismatched physical spawn".into());
            }
            matched += 1;
            // Keep validating the source table. Its authored instances are
            // superseded by the slot, including items already picked up.
            if mode == GroundLoad::Resume {
                continue;
            }
            let body = bodies
                .place(&mut panel.actor.inventory, spawn, *shape, &mut rng)
                .map_err(|why| format!("Invalid map body: {why:?}"))?;
            let id = body.id;
            slots.insert(id, render.len());
            render.push(instance(panel.catalog[&spawn.kind].ground_id(), &body));
        }
        if expected.is_some_and(|s| s.len() != matched) {
            return Err("Missing physical spawns".into());
        }
        let mut window = GroundWindow::default();
        window.rebuild(&render);
        Ok(Self {
            window,
            models: Some(models),
            scene: map.scene_sha256,
            waters: map.waters,
            shapes,
            bodies,
            render,
            slots,
            #[cfg(test)]
            ground_revision: None,
            updates: Vec::new(),
            rebuild_pending: false,
            eyes: None,
            releases_from: None,
        })
    }

    #[cfg(test)]
    fn advance(
        &mut self,
        sim: Option<&native_engine::Simulator>,
        world: DropWorld<'_>,
        focus: Vec3,
    ) {
        if self.bodies.step(sim, world, focus, |body| {
            let index = self.slots[&body.id];
            let slot = &mut self.render[index];
            let next = instance(slot.kind, body);
            self.window.moved(index, slot, &next);
            *slot = next;
        }) != 0
        {
            self.eyes = None;
        }
    }

    #[cfg(test)]
    fn reconcile(
        &mut self,
        state: &Inventory,
        sounds: &mut sounds::Pending,
        feet: Vec3,
        yaw: f32,
        support: impl Fn(Vec3, Vec3, f32) -> Vec3,
    ) -> Result<()> {
        self.slots.clear();
        self.render.clear();
        self.bodies
            .reconcile(
                state,
                feet,
                yaw,
                |id| self.shapes.get(&id).copied(),
                support,
                |item, body, cue| {
                    if cue {
                        sounds.queue(item.kind, Cue::World(body.anchor));
                    }
                    self.slots.insert(item.id, self.render.len());
                    self.render.push(instance(item.kind, &body));
                },
            )
            .map_err(|why| format!("Invalid released body: {why:?}"))?;
        self.window.rebuild(&self.render);
        self.eyes = None;
        Ok(())
    }
}

fn instance(kind: DefinitionId, body: &Body) -> GroundItem {
    GroundItem {
        id: body.id,
        kind,
        position: body.base.to_array(),
        rotation: body.rotation,
    }
}

impl Dashboard {
    pub fn initialize_ground(
        &mut self,
        player: &native_engine::Player,
        world: DropWorld<'_>,
    ) -> Result<()> {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            panel.initialize_ground(player, world)?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn step_drops(&mut self, world: DropWorld<'_>) {
        self.advance_drops(None, world, Vec3::ZERO);
    }

    /// Picking, Nearby, silhouette and mesh share the same committed transform.
    #[cfg(test)]
    pub fn advance_drops(
        &mut self,
        sim: Option<&native_engine::Simulator>,
        world: DropWorld<'_>,
        focus: Vec3,
    ) {
        let Some(g) = self
            .active
            .as_deref_mut()
            .and_then(|(p, _)| p.ground.as_mut())
        else {
            return;
        };
        g.advance(sim, world, focus);
    }

    pub fn verify_map(&self, scene: Option<&[u8]>) -> Result<()> {
        if let Some(g) = self.ground()
            && native_assets::source::sha256(scene.ok_or("Missing ground scene")?) != g.scene
        {
            return Err("World spawn data belongs to another scene".into());
        }
        Ok(())
    }

    pub(crate) fn bind_slot(
        &mut self,
        gestures: &native_engine::gestures::HeldActions,
    ) -> Result<native_host::session_save::imported::Binding> {
        if self.gesture_rules().is_none() && gestures.has_holds() {
            return Err("Scene save requires matching gesture rules for held actions".into());
        }
        let (profile, rules) = self
            .slot_rules
            .take()
            .ok_or("Scene save requires independent gameplay rules")?;
        let ground = self
            .ground()
            .ok_or("Scene save requires a physical ground profile")?;
        if self.geometry.is_none() {
            return Err("Scene save requires a physical map in gameplay rules".into());
        }
        Ok(native_host::session_save::imported::Binding::new(
            parse_generation(&ground.scene)?,
            profile,
            rules,
        ))
    }

    /// Startup only. Transfer the validated actor and all physical bodies
    /// together. A rebuild produces no pickup, drop or equipment event.
    pub(crate) fn resume_items(
        &mut self,
        actor: native_engine::simulation::InventoryPlayer,
        bodies: Option<ItemSession>,
        seed: Option<u64>,
    ) -> Result<()> {
        let (panel, _) = self
            .active
            .as_deref_mut()
            .ok_or("Missing saved inventory")?;
        panel.install_items(actor, bodies.ok_or("Missing saved ground")?)?;
        self.loot_seed = seed;
        Ok(())
    }

    pub fn take_models(&mut self) -> Option<GroundModels> {
        self.active.as_deref_mut()?.0.ground.as_mut()?.models.take()
    }

    fn ground(&self) -> Option<&Ground> {
        self.active.as_deref()?.0.ground.as_ref()
    }

    pub fn item_session(&self) -> Option<&ItemSession> {
        self.ground().map(|g| &g.bodies)
    }
    pub fn candidates(&self, eye: Vec3) -> impl Iterator<Item = &Body> {
        self.item_session()
            .into_iter()
            .flat_map(move |b| b.candidates(eye))
    }
    #[cfg(test)]
    pub fn drops(&self) -> impl Iterator<Item = &Body> {
        self.ground().into_iter().flat_map(|g| g.bodies.values())
    }

    pub fn drop_body(&self, id: ItemId) -> Option<&Body> {
        self.ground()?.bodies.get(id)
    }

    pub fn local_ground_instances(&mut self, feet: [f32; 3]) -> &[GroundItem] {
        let Some(g) = self
            .active
            .as_deref_mut()
            .and_then(|(p, _)| p.ground.as_mut())
        else {
            return &[];
        };
        g.window.get(&g.render, feet)
    }

    #[cfg(test)]
    pub fn ground_instances(&self) -> &[GroundItem] {
        self.ground().map_or(&[], |g| g.render.as_slice())
    }

    pub fn ground_item(&self, id: ItemId) -> Option<Item> {
        self.active.as_deref()?.0.state.ground_item(id)
    }

    pub fn highlight(&self, kind: DefinitionId) -> [f32; 3] {
        let Some(entry) = self
            .active
            .as_deref()
            .and_then(|(p, _)| p.catalog.get(&kind))
        else {
            return [1.; 3];
        };
        match entry.rarity() {
            Rarity::Common => [1.; 3],
            Rarity::Uncommon => [0., 1., 0.],
            Rarity::Rare => [0., 0., 1.],
            Rarity::Epic => [0.33, 0., 1.],
            Rarity::Legendary => [1., 0., 1.],
            Rarity::Mythical => [1., 0., 0.],
        }
    }

    pub(crate) fn pick_at_tick(&mut self, item: Item, view: ItemView<'_>) {
        let Some((panel, _)) = self.active.as_deref_mut() else {
            return;
        };
        panel.pick_at_tick(item, view);
    }

    #[cfg(test)]
    pub fn pickup(&mut self, id: ItemId, can_draw: bool) {
        if let Some((p, _)) = self.active.as_deref_mut() {
            p.commit_action(p.state.revision(), Action::Pickup(id), can_draw);
        }
    }

    #[cfg(test)]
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
        p.set_climbing(climbing);
        p.sync_ground(feet, eyes, yaw, support, clear)
    }
}

impl Panel {
    fn install_items(
        &mut self,
        actor: native_engine::simulation::InventoryPlayer,
        bodies: ItemSession,
    ) -> Result<()> {
        let g = self.ground.as_mut().ok_or("Missing physical ground")?;
        if g.bodies.initialized() || !bodies.initialized() {
            return Err("Inconsistent scene startup".into());
        }
        g.bodies = bodies;
        self.actor = actor;
        self.addresses = hotkeys::Addresses::new(&self.actor);
        g.rebuild_from_bodies(&self.actor.state, &self.catalog)?;
        #[cfg(test)]
        {
            g.ground_revision = Some(self.actor.ground_revision());
        }
        self.layout.rebuild(&self.actor.state);
        self.dirty = true;
        Ok(())
    }

    fn initialize_ground(
        &mut self,
        player: &native_engine::Player,
        world: DropWorld<'_>,
    ) -> Result<()> {
        let Some(g) = self.ground.as_mut() else {
            return Ok(());
        };
        if g.bodies.initialized() {
            return Ok(());
        }
        g.render.clear();
        g.slots.clear();
        g.bodies
            .initialize(
                &self.actor,
                Vec3::from_array(player.position),
                world,
                |id| g.shapes.get(&id).copied(),
                |item, body| {
                    g.slots.insert(item.id, g.render.len());
                    g.render
                        .push(instance(self.catalog[&item.kind].ground_id(), &body));
                },
            )
            .map_err(|why| format!("Invalid initial ground item: {why:?}"))?;
        g.window.rebuild(&g.render);
        #[cfg(test)]
        {
            g.ground_revision = Some(self.actor.ground_revision());
        }
        Ok(())
    }

    fn pick_at_tick(&mut self, item: Item, view: ItemView<'_>) {
        if self.actor.state.ground_item(item.id) != Some(item) {
            return;
        }
        let rev = self.actor.state.revision();
        let Some(body) = self.ground.as_ref().and_then(|g| g.bodies.get(item.id)) else {
            return;
        };
        let req = body.take(self.actor.state.gameplay_revision(), PickupTarget::Aim);
        let event = self.item_command(ItemCommand::Ground(req, Some(view)));
        self.present_edit(rev, event);
    }

    #[cfg(test)]
    fn sync_ground(
        &mut self,
        feet: Vec3,
        eyes: Vec3,
        yaw: f32,
        support: impl Fn(Vec3, Vec3, f32) -> Vec3,
        clear: impl Fn(Vec3, Vec3) -> bool,
    ) -> Result<()> {
        let Some(g) = self.ground.as_mut() else {
            return Ok(());
        };
        if g.ground_revision != Some(self.actor.ground_revision()) {
            g.reconcile(&self.actor.state, &mut self.sounds, feet, yaw, support)?;
            g.ground_revision = Some(self.actor.ground_revision());
            for instance in &mut g.render {
                instance.kind = self.catalog[&instance.kind].ground_id();
            }
        }
        self.project_nearby(eyes, clear)
    }

    fn project_nearby(&mut self, eyes: Vec3, clear: impl Fn(Vec3, Vec3) -> bool) -> Result<()> {
        let Some(g) = self.ground.as_mut() else {
            return Ok(());
        };
        // The dashboard can still be open over Craft, Skills or Map.
        if self.mode != Mode::Inventory || self.motion.selected != 0 {
            g.eyes = None;
        } else if self.reopen_nearby || g.eyes != Some(eyes) {
            let seen = g.bodies.nearby(eyes, clear);
            let revision = self.actor.state.revision();
            let scroll = self.layout.scroll;
            let changed = if self.reopen_nearby {
                self.actor.inventory.reopen_nearby(&seen)
            } else if let Some(since) = g.releases_from {
                self.actor
                    .inventory
                    .project_releases(&seen, &g.bodies, since)
            } else {
                self.actor.inventory.project_nearby(&seen)
            }
            .map_err(|why| format!("Nearby: {why:?}"))?;
            let opening = self.reopen_nearby;
            self.dirty |= opening;
            self.reopen_nearby = false;
            g.releases_from = None;
            g.eyes = Some(eyes);
            if changed || opening {
                self.layout.refresh_open(&self.actor.state);
            }
            if changed {
                // Only Nearby changed, including when the first projection
                // arrived between the press and the release of a button.
                self.retain_personal_click(revision, scroll);
                self.retain_personal_edit(revision);
                self.context = self
                    .context
                    .filter(|(id, _)| self.actor.state.item(*id).is_some());
                self.item_hint = None;
                self.hint_visible = false;
                self.dirty = true;
            }
        }
        Ok(())
    }
}

mod extension;
mod phase;
const MAX_GROUND_BYTES: usize = 4 * 1024 * 1024;

#[cfg(test)]
mod parity;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_launch_inherits_missing_gameplay_tables() {
        for mode in [GroundLoad::Save, GroundLoad::Resume] {
            assert_eq!(mode.entries::<u8>(None), Some(&[][..]));
            assert_eq!(mode.entries(Some(&[1, 2])), Some(&[1, 2][..]));
        }
        assert_eq!(GroundLoad::Local.entries::<u8>(None), None);
        assert!(!native_engine::gestures::HeldActions::default().has_holds());
        assert!(!native_engine::gestures::HeldActions::new(vec![None]).has_holds());
    }
    #[test]
    fn local_ground_page_is_pinned_and_must_not_shadow_the_primary_page() {
        let panel = crate::dashboard::tests::panel();
        let dir = tempfile::tempdir().unwrap();
        let rgba = dir.path().join("ground.rgba");
        let path = dir.path().join("ground.json");
        let shape = serde_json::json!({"kind":21, "shape": {
            "vertices": [[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],
            "indices": [0,1,2], "uv": [[1.,1.],[2.,1.],[2.,2.]]
        }});
        let bytes = vec![255; 512 * 512 * 4];
        let mut doc = serde_json::json!({
            "schema": 1, "scene_sha256":"", "colliders":[], "spawns":[], "shapes":[],
            "page": {"sha256":native_assets::source::sha256(&bytes),"shapes":[shape.clone()]}
        });
        let install = |source: &serde_json::Value| {
            let map: Map = serde_json::from_value(source.clone()).unwrap();
            map.install(&path, &panel.catalog, &mut GroundModels::default())
        };
        assert!(install(&doc).is_err());
        std::fs::write(&rgba, &bytes).unwrap();
        install(&doc).unwrap();
        doc["shapes"] = serde_json::json!([shape]);
        assert!(install(&doc).unwrap_err().to_string().contains("duplicate"));
        doc["shapes"] = serde_json::json!([]);
        std::fs::write(&rgba, &bytes[..4]).unwrap();
        assert!(install(&doc).is_err());
        doc["page"]["sha256"] = native_assets::source::sha256(&bytes[..4]).into();
        assert!(install(&doc).unwrap_err().to_string().contains("length"));
        doc["page"]["shapes"] = serde_json::json!([]);
        assert!(install(&doc).unwrap_err().to_string().contains("Empty"));
    }

    #[test]
    fn automatic_return_falls_silently_once_and_preserves_its_anchor() {
        let panel = crate::dashboard::tests::panel();
        let original = panel.actor.state.item(2).unwrap();
        let mut state = Inventory::new(
            Grid {
                page: 2,
                size: [1, 1],
            },
            Grid {
                page: 8,
                size: [8, 3],
            },
            panel.catalog.values().map(|e| e.definition),
            vec![Item {
                place: Some(Place {
                    page: 2,
                    cell: [0, 0],
                    turn: 0,
                }),
                ..original
            }],
        )
        .unwrap();
        let reward = state
            .consume_with_return(2, 22, Some(21))
            .unwrap()
            .reward
            .unwrap();
        let shape = Shape {
            half: Vec3::splat(0.125),
            orientation: glam::Quat::IDENTITY,
            center: Vec3::ZERO,
            pivot: Vec3::ZERO,
            height: 0.125,
        };
        let mut ground = Ground {
            models: None,
            scene: String::new(),
            waters: Vec::new(),
            shapes: BTreeMap::from([(21, shape)]),
            bodies: ItemSession::default(),
            slots: HashMap::new(),
            render: Vec::new(),
            window: Default::default(),
            ground_revision: None,
            updates: Vec::new(),
            rebuild_pending: false,
            eyes: None,
            releases_from: None,
        };
        let feet = Vec3::new(10., 4., -12.);
        let mut sounds = sounds::Pending::default();
        ground
            .reconcile(&state, &mut sounds, feet, 0., |base, offset, _| {
                assert_eq!(base, feet);
                assert_eq!(offset.y, 0.);
                assert!(offset.abs().max_element() <= 0.75);
                base + offset
            })
            .unwrap();
        let body = *ground.bodies.get(reward.id).unwrap();
        assert_eq!(body.base, body.anchor + Vec3::Y * 0.75);
        assert!(state.refresh_nearby(|_| true).unwrap());
        ground
            .reconcile(&state, &mut sounds, Vec3::ZERO, 1., |_, _, _| {
                panic!("existing drop respawned")
            })
            .unwrap();
        assert_eq!(ground.bodies.get(reward.id).unwrap().anchor, body.anchor);
        assert_eq!((ground.bodies.awake(), ground.render.len()), (1, 1));
        // Recreate the same physics input with an extra view refresh before
        // the first reconcile. Both scatter and orientation must agree.
        ground.bodies = ItemSession::default();
        ground
            .reconcile(&state, &mut sounds, feet, 0., |base, offset, _| {
                base + offset
            })
            .unwrap();
        let other = ground.bodies.get(reward.id).unwrap();
        assert_eq!(other.anchor, body.anchor);
        assert_eq!(other.rotation, body.rotation);
        assert!(sounds.events.is_empty());
    }

    #[test]
    fn new_kind_needs_its_own_collider_even_with_a_visible_mesh() {
        let shape = Shape {
            half: Vec3::ONE,
            orientation: glam::Quat::IDENTITY,
            center: Vec3::ZERO,
            pivot: Vec3::ZERO,
            height: 1.,
        };
        let mut shapes = BTreeMap::from([(1001, shape)]);
        let required = [1001, 40001];
        assert!(
            require_colliders(required.into_iter(), &shapes)
                .unwrap_err()
                .to_string()
                .contains("40001")
        );
        shapes.insert(40001, shape);
        require_colliders(required.into_iter(), &shapes).unwrap();
    }
}
