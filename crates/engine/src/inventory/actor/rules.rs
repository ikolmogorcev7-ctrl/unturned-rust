//! Bounded, presentation-free rules. No path, font, mesh, clip or sound names.
//! The client can additionally verify a presentation against this numeric input.
use super::{Actor, ItemAction, Reward};
use crate::{
    ground::{MapSpawn, Shape, WaterVolume},
    inventory::{Definition, DefinitionId, Grid, InventoryCatalog, Item, ItemId, Reject},
};
use glam::{Quat, Vec3};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

pub const MAX_RULES_BYTES: usize = 16 * 1024 * 1024;
const MAX_TICKS: u32 = 60 * 60 * 60;

/// Transform in the physical local basis. Bounds are authored at import time.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GroundRule {
    pub half: [f32; 3],
    pub center: [f32; 3],
    pub pivot: [f32; 3],
    pub height: f32,
}
impl GroundRule {
    pub fn shape(self) -> Result<Shape, Reject> {
        let half = Vec3::from_array(self.half);
        let pivot = Vec3::from_array(self.pivot);
        let center = Vec3::from_array(self.center);
        if !half.is_finite()
            || half.min_element() <= 0.
            || half.max_element() > 4.
            || !pivot.is_finite()
            || pivot.abs().max_element() > 12.
            || !center.is_finite()
            || center.abs().max_element() > 16.
            || !(0.0..=4.0).contains(&self.height)
        {
            return Err(Reject::InvalidData);
        }
        Ok(Shape {
            half,
            center,
            pivot,
            height: self.height,
            orientation: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub definition: Definition,
    pub usable: bool,
    pub equip_ticks: Option<u32>,
    pub action: Option<ItemAction>,
    pub ground: Option<GroundRule>,
}

#[derive(Clone, Debug)]
pub struct Rules {
    pub(super) book: Arc<super::craft::Book>,
    loot_seed: Option<u64>,
    spawns: Option<Arc<[MapSpawn]>>,
    waters: Option<Arc<[WaterVolume]>>,
    items: Arc<BTreeMap<DefinitionId, Rule>>,
    gestures: Option<Arc<[crate::gestures::Definition]>>,
}
impl Rules {
    pub fn loot_seed(&self) -> Option<u64> {
        self.loot_seed
    }
    pub(crate) fn water_sources(&self) -> Option<Arc<[WaterVolume]>> {
        self.waters.clone()
    }
    pub fn waters(&self) -> Option<&[WaterVolume]> {
        self.waters.as_deref()
    }
    pub fn spawns(&self) -> Option<&[MapSpawn]> {
        self.spawns.as_deref()
    }
    pub fn gestures(&self) -> Option<&[crate::gestures::Definition]> {
        self.gestures.as_deref()
    }
    pub fn get(&self, kind: DefinitionId) -> Option<&Rule> {
        self.items.get(&kind)
    }
    pub fn entries(&self) -> impl ExactSizeIterator<Item = &Rule> {
        self.items.values()
    }
    /// Legacy profiles may omit all timing or all physical data, but cannot
    /// start an unfinished equip or use a collider inferred from an icon.
    pub fn new(entries: impl IntoIterator<Item = Rule>) -> Result<Self, Reject> {
        let mut map = BTreeMap::new();
        let valid = |t: u32| (1..=MAX_TICKS).contains(&t);
        for r in entries {
            let kind = r.definition.id;
            if kind == 0
                || map.insert(kind, r).is_some()
                || r.equip_ticks.is_some_and(|t| !valid(t) || !r.usable)
                || (r.action.is_some() && (!r.usable || r.definition.slot.allows(0)))
                || (r.definition.flask.is_some()
                    != matches!(r.action, Some(ItemAction::Flask { .. })))
            {
                return Err(Reject::InvalidData);
            }
            if let Some(action) = r.action {
                match action {
                    ItemAction::Consume { ticks, .. } if !valid(ticks) => {
                        return Err(Reject::InvalidData);
                    }
                    ItemAction::Flask { drink, transfer } if !valid(drink) || !valid(transfer) => {
                        return Err(Reject::InvalidData);
                    }
                    _ => {}
                }
            }
            if let Some(g) = r.ground {
                g.shape()?;
            }
        }
        for (&kind, r) in &map {
            if let Some(ItemAction::Consume {
                reward: Some(Reward::Item(id)),
                ..
            }) = r.action
                && !map
                    .get(&id)
                    .is_some_and(|t| id != kind && t.definition.can_return() && t.action.is_none())
            {
                return Err(Reject::InvalidData);
            }
        }
        Ok(Self {
            book: Arc::default(),
            loot_seed: None,
            spawns: None,
            waters: None,
            items: Arc::new(map),
            gestures: None,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    geometry: Option<crate::simulation::geometry::MapData>,
    schema: u8,
    hands: Grid,
    nearby: Grid,
    catalog: Vec<Rule>,
    #[serde(default)]
    recipes: Vec<super::Recipe>,
    loot_seed: Option<u64>,
    spawns: Option<Vec<MapSpawn>>,
    waters: Option<Vec<WaterVolume>>,
    gestures: Option<Vec<crate::gestures::Definition>>,
    items: Vec<Item>,
    shortcuts: [Option<ItemId>; 8],
}

pub struct Scenario {
    pub geometry: Option<crate::simulation::geometry::MapData>,
    pub rules: Rules,
    catalog: InventoryCatalog,
    items: Vec<Item>,
    shortcuts: [Option<ItemId>; 8],
}
impl Scenario {
    pub fn load(bytes: &[u8]) -> Result<Self, Reject> {
        if bytes.len() > MAX_RULES_BYTES {
            return Err(Reject::InvalidData);
        }
        let raw: Input = serde_json::from_slice(bytes).map_err(|_| Reject::InvalidData)?;
        if raw.schema != 1
            || raw.catalog.is_empty()
            || raw.catalog.len() > u16::MAX as usize
            || raw.catalog.iter().any(|r| {
                r.usable != r.equip_ticks.is_some() || (!r.usable && r.definition.slot.allows(0))
            })
        {
            return Err(Reject::InvalidData);
        }
        let mut rules = Rules::new(raw.catalog)?;
        rules.book = Arc::new(super::craft::Book::checked(&rules, raw.recipes)?);
        rules.loot_seed = raw.loot_seed;
        if let Some(waters) = raw.waters {
            if waters.len() > 256 || !waters.iter().all(WaterVolume::valid) {
                return Err(Reject::InvalidData);
            }
            rules.waters = Some(waters.into());
        }
        if let Some(spawns) = raw.spawns {
            if spawns.len() > crate::inventory::MAX_LOCAL_ITEMS.saturating_sub(raw.items.len())
                || rules.entries().any(|r| r.ground.is_none())
                || spawns
                    .iter()
                    .any(|s| !s.valid() || rules.get(s.kind).is_none())
            {
                return Err(Reject::InvalidData);
            }
            rules.spawns = Some(spawns.into());
        }
        if let Some(gestures) = raw.gestures {
            if !crate::gestures::Definition::valid(&gestures) {
                return Err(Reject::InvalidData);
            }
            rules.gestures = Some(gestures.into());
        }
        let catalog =
            InventoryCatalog::new(raw.hands, raw.nearby, rules.entries().map(|r| r.definition))?;
        let scenario = Self {
            geometry: raw.geometry,
            rules,
            catalog,
            items: raw.items,
            shortcuts: raw.shortcuts,
        };
        scenario.spawn()?;
        Ok(scenario)
    }

    pub fn spawn(&self) -> Result<Actor, Reject> {
        let state = self
            .catalog
            .instantiate(self.items.clone())?
            .with_growing_nearby();
        self.bind(state, self.shortcuts)
    }

    /// The initial carried layout is a template. Never replicate the map
    /// or share an instance identifier between seats, even after a drop.
    pub(crate) fn spawn_guest(
        &self,
        first: &mut crate::inventory::Inventory,
    ) -> Result<Actor, Reject> {
        let mut items = self.items.clone();
        let mut shortcuts = self.shortcuts;
        items.retain(|i| !i.place.is_some_and(|p| p.page == first.nearby().page));
        let mut remap = BTreeMap::new();
        for item in &mut items {
            remap.insert(item.id, first.next_id);
            item.id = first.next_id;
            first.next_id = first.next_id.checked_add(1).ok_or(Reject::Full)?;
        }
        for slot in &mut shortcuts {
            *slot = slot.and_then(|id| remap.get(&id).copied());
        }
        self.bind(
            self.catalog.instantiate(items)?.with_growing_nearby(),
            shortcuts,
        )
    }
    fn bind(
        &self,
        state: crate::inventory::Inventory,
        shortcuts: [Option<ItemId>; 8],
    ) -> Result<Actor, Reject> {
        let mut actor = Actor::new(state, self.rules.clone());
        for (i, &id) in shortcuts.iter().enumerate() {
            if let Some(id) = id {
                actor.state.item(id).ok_or(Reject::UnknownItem)?;
                if !actor.bindable(id) || actor.quick.iter().any(|bound| bound == Some(id)) {
                    return Err(Reject::InvalidData);
                }
                actor.quick.assign(i, id);
            }
        }
        Ok(actor)
    }
}

#[cfg(test)]
mod tests;
