//! Single-use items and the optional return of an empty container.
//! Inventory placement is resolved before removal, in a single revision.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Consumption {
    pub item: Item,
    pub replacement: Option<ItemId>,
    /// A new instance, independent of the quality and orientation of the meal.
    /// World returns are reported by ground_items before they appear in Nearby.
    pub reward: Option<Item>,
}

impl Inventory {
    /// Consume exactly the carried instance whose action started earlier.
    /// Unrelated pickup revisions cannot redirect this to another copy.
    /// PlayerEquipment.use then finds the first matching carried item by
    /// page and inventory order and moves it to the vacated cell, keeping
    /// the spent item's rotation. Ground items are outside the search.
    pub fn consume(
        &mut self,
        id: ItemId,
        kind: DefinitionId,
    ) -> Result<(Item, Option<ItemId>), Reject> {
        let result = self.consume_with_return(id, kind, None)?;
        Ok((result.item, result.replacement))
    }

    /// The caller supplies the linked definition after checking the action.
    /// A reward never auto-equips and never spills into open storage.
    pub fn consume_with_return(
        &mut self,
        id: ItemId,
        kind: DefinitionId,
        return_kind: Option<DefinitionId>,
    ) -> Result<Consumption, Reject> {
        let idx = self.index(id)?;
        let item = self.items[idx];
        if item.kind != kind
            || return_kind == Some(kind)
            || self.definitions[&item.kind].flask.is_some()
            || !item.place.is_some_and(|p| self.personal(p.page))
        {
            return Err(Reject::InvalidData);
        }
        let next = self.next_revision(self.revision)?;
        // Find space while the meal is still present. A spent item and
        // its return share one item-budget slot, but never an instance ID.
        let reward = return_kind.map(|k| self.prepare_return(k)).transpose()?;
        self.items.remove(idx);
        if let Some(new_item) = reward {
            self.next_id += 1;
            if self.is_ground(&new_item) {
                self.distant.insert(new_item.id, new_item);
            } else {
                self.items.push(new_item);
            }
        }
        let replacement = self.move_replacement(item);
        self.revision = next;
        Ok(Consumption {
            item,
            replacement,
            reward,
        })
    }

    // PlayerEquipment.use calls ReceiveDragItem after removing the
    // consumed item. The moved copy becomes the last entry on that page.
    fn move_replacement(&mut self, spent: Item) -> Option<ItemId> {
        let to = spent.place?;
        if self.turn_rules != super::TurnRules::ThroughV3 && !self.accepts_entry(to.page) {
            return None;
        }
        let (index, _) = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, other)| {
                other.kind == spent.kind && other.place.is_some_and(|p| self.personal(p.page))
            })
            .min_by_key(|(_, other)| other.place.map(|p| p.page))?;
        let id = self.items[index].id;
        self.items[index].place = Some(to);
        if self.turn_rules != super::TurnRules::ThroughV3 {
            self.items[index..].rotate_left(1);
        }
        Some(id)
    }

    // Items.tryAddItem limits the record count before trying either
    // orientation. Each personal page gets both scans before the next page.
    fn prepare_return(&self, kind: DefinitionId) -> Result<Item, Reject> {
        self.next_id.checked_add(1).ok_or(Reject::Full)?;
        let def = self.definition(kind).ok_or(Reject::UnknownDefinition)?;
        if !def.can_return() {
            return Err(Reject::InvalidData);
        }
        let mut counts = [0usize; 7];
        for p in self.items.iter().filter_map(|i| i.place) {
            if let Some(n) = counts.get_mut(usize::from(p.page)) {
                *n += 1;
            }
        }
        let at = self
            .personal_pages()
            .filter(|&p| counts[usize::from(p)] < 200)
            .find_map(|p| self.space(kind, p).ok())
            .or_else(|| {
                self.ground_overflow.then_some(Place {
                    page: self.nearby.page,
                    cell: [0, 0],
                    turn: 0,
                })
            })
            .ok_or(Reject::Full)?;
        Ok(Item {
            id: self.next_id,
            kind,
            quality: pristine(),
            water: WaterKind::Empty,
            fill_percent: pristine(),
            place: Some(at),
        })
    }
}
