//! One simulation lifetime per physical drop. Camera culling never advances
//! time. The opaque draw list determines which retained models can contribute.
use super::{BTreeMap, DefinitionId, GroundItem, GroundModels, ItemId, Result, Vec3};
use crate::{
    item_billboards::{Light, Projection, Quad, Vertex},
    item_emitters::{Emitters, Group, Key, MAX_OUTPUT, MAX_SOURCES, Step},
    item_particles::{Forces, GroundRecipe, LIMIT, Node, ParticleBank, Source, View, Visibility},
};
use glam::Mat4;
use native_client::ground_particles::{self as ground, Binding, Effect, Item, Pose};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroundAnchor {
    pub kind: DefinitionId,
    asset_guid: String,
    prefab: String,
    model_guid: String,
    root: i64,
    anchor: String,
    node: i64,
    #[serde(skip)]
    pub model_offset: Vec3,
}

impl GroundAnchor {
    fn resolve(
        &self,
        models: &GroundModels,
        bank: &ParticleBank,
    ) -> Result<(Binding, GroundRecipe)> {
        let item = Item {
            id: self.kind,
            asset_guid: &self.asset_guid,
            prefab: &self.prefab,
            model_guid: &self.model_guid,
            root: self.root,
            marker: Some((&self.anchor, self.node)),
            model_offset: self.model_offset,
        };
        let source = Source {
            id: self.kind,
            asset_guid: &self.asset_guid,
            model_guid: &self.model_guid,
            anchor: &self.anchor,
            node: Node::Item(self.node),
            view: View::Ground,
        };
        let (prefab, root, offset_native, recipe) = bank.ground(source)?;
        let effect = Effect {
            source,
            prefab,
            root,
            offset_native,
        };
        let (_, binding) = ground::bind(item, Some(effect), models.local_pose(self.kind))?
            .ok_or("Missing ground emitter")?;
        Ok((binding, recipe))
    }
}

struct Live {
    item: ItemId,
    kind: DefinitionId,
    key: Key,
    pose: Pose,
}

/// All vectors persist for the lifetime of the scene. When oversubscribed,
/// keep the focused item and then the nearest models, with stable ID ties.
pub(super) struct GroundSteam {
    definitions: BTreeMap<DefinitionId, (Binding, GroundRecipe)>,
    live: Vec<Live>,
    emitters: Emitters,
    sequence: u64,
    time: Option<f64>,
    frame: u64,
    nearest: Vec<(f32, GroundItem)>,
    overflow: bool,
    groups: Vec<Group>,
    quads: Vec<Quad>,
}

impl GroundSteam {
    pub(super) fn install(
        models: &GroundModels,
        bank: Option<&ParticleBank>,
    ) -> Result<Option<Self>> {
        let Some(list) = &models.particles else {
            return Ok(None);
        };
        let bank = bank.ok_or("Missing particle bank for ground markers")?;
        if bank.definitions().len() != list.len() {
            return Err("Incomplete ground particle catalog".into());
        }
        let mut definitions = BTreeMap::new();
        for row in list {
            if definitions
                .insert(row.kind, row.resolve(models, bank)?)
                .is_some()
            {
                return Err("Duplicate ground particle marker".into());
            }
        }
        Ok(Some(Self {
            definitions,
            live: Vec::with_capacity(MAX_SOURCES),
            emitters: Emitters::new(None),
            sequence: 0,
            time: None,
            frame: 0,
            nearest: Vec::with_capacity(2 * MAX_SOURCES),
            overflow: false,
            groups: Vec::with_capacity(MAX_SOURCES),
            quads: vec![[Vertex::default(); 4]; MAX_OUTPUT],
        }))
    }

    fn trim(&mut self) {
        if self.nearest.len() > MAX_SOURCES {
            self.overflow = true;
            self.nearest
                .select_nth_unstable_by(MAX_SOURCES, |(da, a), (db, b)| {
                    da.total_cmp(db).then(a.id.cmp(&b.id))
                });
            self.nearest.truncate(MAX_SOURCES);
        }
    }

    fn reconcile(&mut self, drops: &[GroundItem], feet: Vec3, focus: Option<ItemId>) -> Result<()> {
        self.nearest.clear();
        self.overflow = false;
        for &drop in drops.iter().take(native_engine::inventory::MAX_LOCAL_ITEMS) {
            if self.definitions.contains_key(&drop.kind) {
                let score = if Some(drop.id) == focus {
                    -1.
                } else {
                    feet.distance_squared(drop.position.into())
                };
                self.nearest.push((score, drop));
                if self.nearest.len() == 2 * MAX_SOURCES {
                    self.trim();
                }
            }
        }
        self.trim();
        self.nearest.sort_unstable_by_key(|(_, d)| d.id);
        if self.nearest.windows(2).any(|p| p[0].1.id == p[1].1.id) {
            return Err("Duplicate ground particle instance".into());
        }
        for i in (0..self.live.len()).rev() {
            let old = &self.live[i];
            if !self
                .nearest
                .binary_search_by_key(&old.item, |(_, d)| d.id)
                .is_ok_and(|j| self.nearest[j].1.kind == old.kind)
            {
                self.emitters.remove(self.live.swap_remove(i).key)?;
            }
        }
        for (_, drop) in &self.nearest {
            let (binding, recipe) = &self.definitions[&drop.kind];
            let pose = binding.pose(drop.kind, drop.position, drop.rotation)?;
            if let Some(live) = self.live.iter_mut().find(|l| l.item == drop.id) {
                live.pose = pose;
            } else {
                self.sequence = self
                    .sequence
                    .checked_add(1)
                    .ok_or("Ground particle key exhausted")?;
                let key = Key(self.sequence);
                let forces = Forces {
                    world_rotation: pose.world_rotation,
                    external_world: Vec3::ZERO,
                };
                let seed = key.0 ^ (u64::from(drop.id) << 32);
                self.emitters.attach_ground(key, *recipe, seed, forces)?;
                self.live.push(Live {
                    item: drop.id,
                    kind: drop.kind,
                    key,
                    pose,
                });
            }
        }
        Ok(())
    }

    pub(super) fn update(
        &mut self,
        drops: &[GroundItem],
        feet: Vec3,
        focus: Option<ItemId>,
        changed: bool,
        time: f64,
    ) -> Result<()> {
        let dt = self.time.map_or(0., |last| time - last);
        if !time.is_finite() || !(0. ..=10.).contains(&dt) {
            return Err("Invalid ground particle clock".into());
        }
        self.time = Some(time);
        let previous = self.sequence;
        if changed || self.overflow {
            self.reconcile(drops, feet, focus)?;
        }
        if dt > 0. {
            self.frame += 1;
            // A new drop is already prewarmed at this instant.
            for live in self.live.iter().filter(|l| l.key.0 <= previous) {
                let forces = Forces {
                    world_rotation: live.pose.world_rotation,
                    external_world: Vec3::ZERO,
                };
                self.emitters.step(
                    live.key,
                    self.frame,
                    Step::Advance {
                        seconds: dt,
                        time_scale: 1.,
                        forces,
                    },
                )?;
            }
        }
        Ok(())
    }

    pub(super) fn project(
        &mut self,
        drawn: impl Iterator<Item = GroundItem>,
        view: WorldView,
        held: &[Quad],
        depth: f32,
    ) -> Result<&[Quad]> {
        self.groups.clear();
        if self.live.is_empty() && held.is_empty() {
            return Ok(&[]);
        }
        let (camera, axis) = ground::camera(
            view.vp,
            Projection::Perspective,
            view.extent.map(|s| s as f32),
        )?;
        // Default graphics profile: normalized draw distance 1, extra bias 0.
        let height_scale = 0.5 * view.vp.row(1).truncate().length() * 5.;
        for drop in drawn {
            let Some(l) = self
                .live
                .iter()
                .find(|l| l.item == drop.id && l.kind == drop.kind)
            else {
                continue;
            };
            let lod = self
                .emitters
                .get(l.key)
                .ok_or("Stale ground particle")?
                .lod();
            let distance = view.eye.distance(l.pose.lod_reference(lod)?);
            if distance * lod.lod0 >= height_scale * lod.group_size {
                continue;
            }
            let visibility = Visibility {
                model_active: true,
                camera_open: true,
                layer_mask: 1 << 13,
                lod: 0,
            };
            self.groups.push(l.pose.group(l.key, visibility, axis)?);
        }
        // Leave one complete group for the third-person model if needed.
        if self.groups.len() == MAX_SOURCES && !held.is_empty() {
            let far = self
                .groups
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.depth.total_cmp(&b.1.depth))
                .unwrap()
                .0;
            self.groups.remove(far);
        }
        debug_assert!(self.groups.len() * LIMIT + held.len() <= MAX_OUTPUT);
        let n = self.emitters.collect_world(
            &camera,
            view.light,
            &self.groups,
            held,
            depth,
            &mut self.quads,
        )?;
        Ok(&self.quads[..n])
    }
}

pub(super) struct WorldView {
    pub vp: Mat4,
    pub eye: Vec3,
    pub extent: [u32; 2],
    pub light: Light,
}

#[cfg(test)]
#[path = "steam_tests.rs"]
mod tests;
