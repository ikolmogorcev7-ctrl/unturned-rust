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
pub(super) const MAX_TICKS: u32 = 60 * 60 * 60;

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
    source_sha256: Option<[u8; 32]>,
    pub(super) book: Arc<super::craft::Book>,
    loot_seed: Option<u64>,
    spawns: Option<Arc<[MapSpawn]>>,
    waters: Option<Arc<[WaterVolume]>>,
    physical_ground: bool,
    items: Arc<BTreeMap<DefinitionId, Rule>>,
    gestures: Option<Arc<[crate::gestures::Definition]>>,
}
impl Rules {
    /// Origin of the parsed numeric rules. Hand-built legacy definitions
    /// have no source file and cannot identify a persistent profile.
    pub fn source_sha256(&self) -> Option<[u8; 32]> {
        self.source_sha256
    }
    pub fn loot_seed(&self) -> Option<u64> {
        self.loot_seed
    }
    pub(crate) fn water_sources(&self) -> Option<Arc<[WaterVolume]>> {
        self.waters.clone()
    }
    pub fn waters(&self) -> Option<&[WaterVolume]> {
        self.waters.as_deref()
    }
    pub(crate) fn physical_ground(&self) -> bool {
        self.physical_ground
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
        Self::checked(entries).map_err(|(_, reason)| reason)
    }
    fn checked(entries: impl IntoIterator<Item = Rule>) -> Result<Self, (DefinitionId, Reject)> {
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
                return Err((kind, Reject::InvalidData));
            }
            if let Some(action) = r.action {
                match action {
                    ItemAction::Consume { ticks, .. } if !valid(ticks) => {
                        return Err((kind, Reject::InvalidData));
                    }
                    ItemAction::Flask { drink, transfer } if !valid(drink) || !valid(transfer) => {
                        return Err((kind, Reject::InvalidData));
                    }
                    _ => {}
                }
            }
            if let Some(g) = r.ground {
                g.shape().map_err(|reason| (kind, reason))?;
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
                return Err((kind, Reject::InvalidData));
            }
        }
        Ok(Self {
            source_sha256: None,
            book: Arc::default(),
            loot_seed: None,
            spawns: None,
            waters: None,
            physical_ground: map.values().all(|r| r.ground.is_some()),
            items: Arc::new(map),
            gestures: None,
        })
    }
}

#[derive(Deserialize, PartialEq)]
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

#[derive(Debug)]
pub enum RuleLoadError {
    Json(serde_json::Error),
    Invalid {
        section: &'static str,
        index: Option<usize>,
        id: Option<u32>,
        reason: Reject,
    },
}
impl RuleLoadError {
    fn reason(&self) -> Reject {
        match self {
            Self::Invalid { reason, .. } => *reason,
            Self::Json(_) => Reject::InvalidData,
        }
    }
    fn invalid(section: &'static str) -> Self {
        Self::Invalid {
            section,
            index: None,
            id: None,
            reason: Reject::InvalidData,
        }
    }
    pub(super) fn at(section: &'static str, index: usize, id: u32, reason: Reject) -> Self {
        Self::Invalid {
            section,
            index: Some(index),
            id: Some(id),
            reason,
        }
    }
}
impl std::fmt::Display for RuleLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(e) => write!(f, "schema 1 JSON at {}:{}: {}", e.line(), e.column(), e),
            Self::Invalid {
                section,
                index,
                id,
                reason,
            } => {
                let (name, field) = section.split_once('.').unwrap_or((section, ""));
                write!(f, "schema 1 {name}")?;
                if let Some(i) = index {
                    write!(f, "[{i}]")?;
                }
                if !field.is_empty() {
                    write!(f, ".{field}")?;
                }
                if let Some(id) = id {
                    write!(f, " id={id}")?;
                }
                write!(f, ": {reason:?}")
            }
        }
    }
}
impl std::error::Error for RuleLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            _ => None,
        }
    }
}

/// One parsed profile. The source stamp covers every component, including
/// the starting inventory, shortcuts, rules and geometry.
///
/// ```compile_fail,E0616
/// use native_engine::inventory::actor::Scenario;
/// fn relabel(a: &mut Scenario, b: Scenario) { a.rules = b.rules; }
/// ```
///
/// ```compile_fail,E0616
/// use native_engine::inventory::actor::Scenario;
/// fn move_spawn(a: &mut Scenario) { a.geometry.as_mut().unwrap().spawn = [0.;3]; }
/// ```
pub struct Scenario {
    geometry: Option<crate::simulation::geometry::MapData>,
    rules: Rules,
    catalog: InventoryCatalog,
    items: Vec<Item>,
    shortcuts: [Option<ItemId>; 8],
}
impl Scenario {
    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    pub fn geometry(&self) -> Option<&crate::simulation::geometry::MapData> {
        self.geometry.as_ref()
    }

    /// Hand off the map without cloning it. No scenario remains that could
    /// start a game with the original stamp and a different map.
    pub fn into_geometry(self) -> Option<crate::simulation::geometry::MapData> {
        self.geometry
    }

    /// Each map spawn creates a fresh instance, independently of the starting kit.
    pub fn initial_ground_bodies(&self) -> usize {
        if !self.rules.physical_ground() {
            return 0;
        }
        let nearby = self.catalog.nearby_page();
        self.rules.spawns().unwrap_or_default().len()
            + self
                .items
                .iter()
                .filter(|item| item.place.is_some_and(|p| p.page == nearby))
                .count()
    }

    pub fn load(bytes: &[u8]) -> Result<Self, Reject> {
        Self::load_detailed(bytes).map_err(|e| e.reason())
    }
    fn decode(bytes: &[u8]) -> Result<Input, RuleLoadError> {
        if bytes.len() > MAX_RULES_BYTES {
            return Err(RuleLoadError::invalid("byte limit"));
        }
        serde_json::from_slice(bytes).map_err(RuleLoadError::Json)
    }
    pub fn load_detailed(bytes: &[u8]) -> Result<Self, RuleLoadError> {
        Self::validate_input(bytes, Self::decode(bytes)?)
    }

    /// Check a strictly additive migration. Compare all typed gameplay fields
    /// (including future ones), before constructing either runtime catalog.
    /// Both scenarios keep their own file identity for exact ordinary loads.
    pub fn load_catalog_extension(
        original: &[u8],
        candidate: &[u8],
    ) -> Result<(Self, Self, usize), RuleLoadError> {
        let old = Self::decode(original)?;
        let mut new = Self::decode(candidate)?;
        let incompatible = || RuleLoadError::invalid("incompatible catalog extension");
        if new.catalog.len() <= old.catalog.len() || new.catalog.len() > u16::MAX as usize {
            return Err(incompatible());
        }
        let extra = new.catalog.split_off(old.catalog.len());
        let added = extra.len();
        if old != new {
            return Err(incompatible());
        }
        let before = Self::validate_input(original, old)?;
        // A missing physical description in a single new definition would
        // change how all existing drops work, even with no map spawns.
        // Leave the legacy parser alone. For an explicit extension, report
        // the offending entry before broad scenario checks (e.g. spawns).
        for (i, rule) in extra.iter().enumerate() {
            if rule.ground.is_some() != before.rules.physical_ground() {
                return Err(RuleLoadError::at(
                    "catalog.ground",
                    new.catalog.len() + i,
                    rule.definition.id.into(),
                    Reject::InvalidData,
                ));
            }
        }
        new.catalog.extend(extra);
        let after = Self::validate_input(candidate, new)?;
        if before.rules.physical_ground() != after.rules.physical_ground() {
            return Err(incompatible());
        }
        Ok((before, after, added))
    }

    fn validate_input(bytes: &[u8], raw: Input) -> Result<Self, RuleLoadError> {
        use RuleLoadError as ErrAt;
        if raw.schema != 1 {
            return Err(ErrAt::invalid("unsupported schema"));
        }
        if !InventoryCatalog::player_pages(raw.hands, raw.nearby) {
            return Err(ErrAt::invalid("hands/nearby layout"));
        }
        if raw.catalog.is_empty() || raw.catalog.len() > u16::MAX as usize {
            return Err(ErrAt::invalid("catalog size"));
        }
        let mut ids = std::collections::BTreeSet::new();
        for (i, r) in raw.catalog.iter().enumerate() {
            let id = r.definition.id;
            if !ids.insert(id)
                || r.usable != r.equip_ticks.is_some()
                || (!r.usable && r.definition.slot.allows(0))
                || !InventoryCatalog::player_storage(r.definition)
            {
                return Err(ErrAt::at("catalog", i, id.into(), Reject::InvalidData));
            }
        }
        for (i, it) in raw.items.iter().enumerate() {
            if !ids.contains(&it.kind) {
                return Err(ErrAt::at(
                    "items.kind",
                    i,
                    it.kind.into(),
                    Reject::UnknownDefinition,
                ));
            }
        }
        let mut rules =
            Rules::checked(raw.catalog.iter().copied()).map_err(|(id, reason)| ErrAt::Invalid {
                section: "catalog",
                index: raw.catalog.iter().position(|v| v.definition.id == id),
                id: Some(id.into()),
                reason,
            })?;
        rules.book = Arc::new(super::craft::Book::checked(&rules, raw.recipes)?);
        use sha2::{Digest, Sha256};
        rules.source_sha256 = Some(Sha256::digest(bytes).into());
        rules.loot_seed = raw.loot_seed;
        if let Some(waters) = raw.waters {
            if let Some(i) = waters
                .iter()
                .enumerate()
                .position(|(i, w)| i >= 256 || !w.valid())
            {
                return Err(ErrAt::Invalid {
                    section: "waters",
                    index: Some(i),
                    id: None,
                    reason: Reject::InvalidData,
                });
            }
            rules.waters = Some(waters.into());
        }
        if let Some(spawns) = raw.spawns {
            if spawns.len() > crate::inventory::MAX_LOCAL_ITEMS.saturating_sub(raw.items.len())
                || !rules.physical_ground()
            {
                return Err(ErrAt::invalid("spawns or missing ground rules"));
            }
            for (i, s) in spawns.iter().enumerate() {
                if !s.valid() || rules.get(s.kind).is_none() {
                    return Err(ErrAt::at("spawns", i, s.kind.into(), Reject::InvalidData));
                }
            }
            rules.spawns = Some(spawns.into());
        }
        if let Some(gestures) = raw.gestures {
            if !crate::gestures::Definition::valid(&gestures) {
                return Err(ErrAt::invalid("gestures"));
            }
            rules.gestures = Some(gestures.into());
        }
        let catalog = InventoryCatalog::new_indexed(
            raw.hands,
            raw.nearby,
            raw.catalog.iter().map(|r| r.definition),
        )
        .map_err(|(index, reason)| ErrAt::Invalid {
            section: "catalog",
            index,
            id: index.map(|i| raw.catalog[i].definition.id.into()),
            reason,
        })?;
        let scenario = Self {
            geometry: raw.geometry,
            rules,
            catalog,
            items: raw.items,
            shortcuts: raw.shortcuts,
        };
        scenario.spawn_detailed()?;
        Ok(scenario)
    }

    pub fn spawn(&self) -> Result<Actor, Reject> {
        self.spawn_detailed().map_err(|e| e.reason())
    }
    fn spawn_detailed(&self) -> Result<Actor, RuleLoadError> {
        let state = self
            .catalog
            .instantiate_indexed(self.items.clone())
            .map_err(|(i, reason)| RuleLoadError::at("items", i, self.items[i].id, reason))?
            .with_growing_nearby();
        self.bind(state, self.shortcuts)
    }

    /// Instantiate the rule set without ever allocating the map's
    /// initial instances when installing a player's private snapshot.
    pub(crate) fn for_observation(&self) -> Result<Actor, Reject> {
        self.bind(
            self.catalog.instantiate(Vec::new())?.with_growing_nearby(),
            [None; 8],
        )
        .map_err(|e| e.reason())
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
        .map_err(|e| e.reason())
    }
    fn bind(
        &self,
        mut state: crate::inventory::Inventory,
        shortcuts: [Option<ItemId>; 8],
    ) -> Result<Actor, RuleLoadError> {
        state.ground_overflow = self.rules.physical_ground();
        let mut actor = Actor::new(state, self.rules.clone())
            .map_err(|_| RuleLoadError::invalid("catalog mismatch"))?;
        for (i, &id) in shortcuts.iter().enumerate() {
            if let Some(id) = id {
                let err = |reason| RuleLoadError::at("shortcuts", i, id, reason);
                actor
                    .state
                    .item(id)
                    .ok_or_else(|| err(Reject::UnknownItem))?;
                if !actor.bindable(id) || actor.quick.iter().any(|bound| bound == Some(id)) {
                    return Err(err(Reject::InvalidData));
                }
                actor.quick.assign(i, id);
            }
        }
        Ok(actor)
    }
}

#[cfg(test)]
mod tests;

mod issuance;
