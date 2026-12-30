//! Immutable, validated grid rules for inventories in one session.
//! Instances and mutable Nearby dimensions belong to the individual owner.
use super::*;

#[derive(Clone, Debug)]
pub struct InventoryCatalog {
    hands: Grid,
    nearby: Grid,
    weapon_pages: bool,
    definitions: Arc<BTreeMap<DefinitionId, Definition>>,
}

impl InventoryCatalog {
    pub(super) fn nearby_page(&self) -> Page {
        self.nearby.page
    }

    /// Both profile layouts refer to the same personal and world pages.
    /// Generic grids can still be used separately from a player.
    pub fn player_pages(hands: Grid, nearby: Grid) -> bool {
        hands.page == *PERSONAL_PAGES.start() && nearby.page == 8
    }
    pub fn player_storage(def: Definition) -> bool {
        def.storage
            .is_none_or(|g| g.page != *PERSONAL_PAGES.start() && PERSONAL_PAGES.contains(&g.page))
    }

    pub fn new(
        hands: Grid,
        nearby: Grid,
        definitions: impl IntoIterator<Item = Definition>,
    ) -> Result<Self, Reject> {
        Self::new_indexed(hands, nearby, definitions).map_err(|(_, reason)| reason)
    }
    pub(super) fn new_indexed(
        hands: Grid,
        nearby: Grid,
        definitions: impl IntoIterator<Item = Definition>,
    ) -> Result<Self, (Option<usize>, Reject)> {
        use Reject::InvalidData;
        if hands.page == nearby.page || !valid_size(hands.size) || !valid_size(nearby.size) {
            return Err((None, InvalidData));
        }
        let mut by_id = BTreeMap::new();
        let mut weapon_pages = false;
        let mut pages = std::collections::BTreeSet::from([hands.page, nearby.page]);
        for (index, def) in definitions.into_iter().enumerate() {
            if def.id == 0
                || !valid_size(def.size)
                || (def.initial_state != InitialState::Empty && !def.can_return())
                || by_id.insert(def.id, def).is_some()
            {
                return Err((Some(index), InvalidData));
            }
            if def.flask.is_some() && (def.storage.is_some() || def.slot != Slot::None) {
                return Err((Some(index), InvalidData));
            }
            if def.slot != Slot::None {
                if def.storage.is_some() {
                    return Err((Some(index), InvalidData));
                }
                weapon_pages = true;
            }
            if let Some(grid) = def.storage {
                if !valid_size(grid.size) || [hands.page, nearby.page].contains(&grid.page) {
                    return Err((Some(index), InvalidData));
                }
                pages.insert(grid.page);
            }
        }
        if weapon_pages && (!pages.insert(0) || !pages.insert(1)) {
            return Err((None, InvalidData));
        }
        if pages.len() > MAX_PAGES {
            return Err((None, InvalidData));
        }
        Ok(Self {
            hands,
            nearby,
            weapon_pages,
            definitions: Arc::new(by_id),
        })
    }

    pub fn instantiate(&self, items: Vec<Item>) -> Result<Inventory, Reject> {
        self.instantiate_indexed(items)
            .map_err(|(_, reason)| reason)
    }
    pub(super) fn instantiate_indexed(
        &self,
        items: Vec<Item>,
    ) -> Result<Inventory, (usize, Reject)> {
        use Reject::InvalidData;
        if items.len() > MAX_ITEMS {
            return Err((MAX_ITEMS, InvalidData));
        }
        let mut this = Inventory {
            hands: self.hands,
            nearby: self.nearby,
            ground_overflow: true,
            turn_rules: TurnRules::Grid,
            item_limit: MAX_ITEMS,
            weapon_pages: self.weapon_pages,
            definitions: Arc::clone(&self.definitions),
            items: Vec::with_capacity(items.len()),
            distant: BTreeMap::new(),
            revision: 0,
            projection_changes: 0,
            next_id: 1,
        };
        // Resolve worn containers before any contents, regardless of record order.
        for (index, item) in items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.place.is_none())
            .chain(items.iter().enumerate().filter(|(_, i)| i.place.is_some()))
        {
            if item.id == 0
                || item.quality > 100
                || item.fill_percent > 100
                || this.item(item.id).is_some()
            {
                return Err((index, InvalidData));
            }
            let def = this
                .definition(item.kind)
                .ok_or((index, Reject::UnknownDefinition))?;
            if item.water != WaterKind::Empty && def.flask.is_none() {
                return Err((index, InvalidData));
            }
            if let Some(p) = item.place {
                this.check(None, def, p).map_err(|reason| (index, reason))?;
            } else {
                let grid = def.storage.ok_or((index, Reject::NotWearable))?;
                if this.grid(grid.page).is_some() {
                    return Err((index, Reject::Occupied));
                }
            }
            this.items.push(*item);
            this.next_id = this
                .next_id
                .max(item.id.checked_add(1).ok_or((index, InvalidData))?);
        }
        Ok(this)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_and_drafts_share_rules_without_sharing_items_or_nearby_limits() {
        let grid = |page| Grid { page, size: [5, 3] };
        let def: Definition = serde_json::from_str(r#"{"id":13,"size":[1,1]}"#).unwrap();
        let rules = InventoryCatalog::new(grid(2), grid(8), [def]).unwrap();
        let mut a = rules.instantiate(vec![]).unwrap().with_growing_nearby();
        let b = rules.instantiate(vec![]).unwrap();
        a.give_or_drop(0, 13, 1).unwrap();
        let copy = a.clone();
        assert!(Arc::ptr_eq(&a.definitions, &b.definitions));
        assert!(Arc::ptr_eq(&a.definitions, &copy.definitions));
        assert_ne!(a.nearby(), b.nearby());
        assert_eq!(a.items().len(), 1);
        assert!(b.items().is_empty());
        assert_eq!(b.revision(), 0);
        let mut bad = a.items()[0];
        bad.kind = 42;
        assert_eq!(rules.instantiate(vec![bad]), Err(Reject::UnknownDefinition));
    }
}
