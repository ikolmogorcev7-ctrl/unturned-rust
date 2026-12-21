//! Personal recipes. Wire requests name a result. Only the server-side book
//! determines the cost, affected instances, output quality and operation.
use super::{Actor, DefinitionId, ItemId, MoveResult, Reject, WaterKind};
use crate::inventory::{Inventory, Item, Place};
use serde::Deserialize;
use std::collections::BTreeMap;

const MAX_BATCH: usize = 64;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Combine,
    Purify,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub product: DefinitionId,
    pub material: DefinitionId,
    pub count: u8,
    pub operation: Operation,
}

#[derive(Debug, Default)]
pub(super) struct Book {
    pub recipes: BTreeMap<DefinitionId, Recipe>,
    pub cards: BTreeMap<DefinitionId, DefinitionId>,
}

impl Book {
    pub fn checked(
        rules: &super::Rules,
        recipes: Vec<Recipe>,
    ) -> Result<Self, super::RuleLoadError> {
        let mut book = Self::default();
        for (index, r) in recipes.into_iter().enumerate() {
            let at = |field, id: DefinitionId, reason| {
                super::RuleLoadError::at(field, index, id.into(), reason)
            };
            let input = rules
                .get(r.material)
                .ok_or_else(|| at("recipes.material", r.material, Reject::UnknownDefinition))?
                .definition;
            let output = rules
                .get(r.product)
                .ok_or_else(|| at("recipes.product", r.product, Reject::UnknownDefinition))?
                .definition;
            if !input.can_return() || r.product == r.material {
                return Err(at("recipes.material", r.material, Reject::InvalidData));
            }
            if match r.operation {
                Operation::Combine => r.count < 2,
                Operation::Purify => r.count != 1,
            } {
                return Err(at("recipes.count", r.product, Reject::InvalidData));
            }
            // Combining produces one small object, guaranteed to fit a freed cell.
            // Larger outputs need a separate placement/overflow policy.
            let card = match r.operation {
                Operation::Combine if output.can_return() && output.size == [1, 1] => r.material,
                Operation::Purify if output.can_return() || output.flask.is_some() => r.product,
                _ => return Err(at("recipes.product", r.product, Reject::InvalidData)),
            };
            // Unique, known products bound the book by the catalogue size.
            if book.recipes.insert(r.product, r).is_some() {
                return Err(at("recipes.product", r.product, Reject::InvalidData));
            }
            if book.cards.insert(card, r.product).is_some() {
                return Err(at("recipes", card, Reject::InvalidData));
            }
        }
        Ok(book)
    }
}

#[derive(Clone, Copy, Default)]
struct Stock {
    count: usize,
    lowest: Option<u8>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub recipe: Recipe,
    pub available: usize,
    pub quality: Option<u8>,
}
impl Offer {
    /// A specific name search may include recipes without their target.
    pub fn relevant(self) -> bool {
        match self.recipe.operation {
            Operation::Combine => self.available > 0,
            Operation::Purify => self.quality.is_some(),
        }
    }

    pub fn ready(self) -> bool {
        self.relevant() && self.available >= usize::from(self.recipe.count)
    }
}

fn personal(inv: &Inventory, item: &Item) -> bool {
    item.place.is_some_and(|p| inv.personal(p.page))
}

impl Actor {
    pub fn has_recipes(&self) -> bool {
        !self.rules.book.recipes.is_empty()
    }
    pub fn card_recipe(&self, id: ItemId) -> Option<Recipe> {
        let item = self.view.state.item(id)?;
        if !personal(&self.view.state, &item) {
            return None;
        }
        let book = &self.rules.book;
        let r = book.recipes.get(book.cards.get(&item.kind)?)?;
        (r.operation == Operation::Combine || item.quality < 100).then_some(*r)
    }

    /// Build a projection only on inventory changes. Never cache a target address.
    pub fn offers(&self) -> Vec<Offer> {
        let mut stock = BTreeMap::<DefinitionId, Stock>::new();
        for item in self
            .view
            .state
            .items()
            .iter()
            .filter(|i| personal(&self.view.state, i))
        {
            let s = stock.entry(item.kind).or_default();
            s.count += 1;
            s.lowest = Some(s.lowest.unwrap_or(100).min(item.quality));
        }
        self.rules
            .book
            .recipes
            .values()
            .map(|&recipe| Offer {
                recipe,
                available: stock.get(&recipe.material).map_or(0, |s| s.count),
                quality: match recipe.operation {
                    Operation::Combine => None,
                    Operation::Purify => stock
                        .get(&recipe.product)
                        .and_then(|s| s.lowest)
                        .filter(|&q| q < 100),
                },
            })
            .collect()
    }

    pub(super) fn craft(&mut self, product: DefinitionId, all: bool) -> Result<MoveResult, Reject> {
        if self.view.using.is_some() {
            return Err(Reject::InvalidData);
        }
        let r = self
            .rules
            .book
            .recipes
            .get(&product)
            .ok_or(Reject::UnknownDefinition)?;
        let id = self.view.state.craft(*r, all)?;
        self.quick.reconcile(&self.view.state);
        let held_survives = self
            .in_hand
            .is_some_and(|id| self.view.state.item(id).is_some());
        if r.operation == Operation::Combine
            && !self.view.climbing
            && self.quick.selected.is_none()
            && !held_survives
        {
            self.draw_acquired(id);
        }
        Ok(MoveResult {
            id,
            picked_up: false,
            draw_requested: false,
            sent_to_ground: false,
        })
    }
}

impl Inventory {
    fn craft(&mut self, recipe: Recipe, all: bool) -> Result<ItemId, Reject> {
        let next = self.next_revision(self.revision)?;
        let mut materials = Vec::new();
        let mut target = None;
        for (index, item) in self
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| personal(self, i))
        {
            let rank = (item.quality, index);
            if item.kind == recipe.material {
                materials.push(rank);
            } else if item.kind == recipe.product
                && item.quality < 100
                && target.is_none_or(|t| rank < t)
            {
                target = Some(rank);
            }
        }
        // Equal qualities use the stable order on entry, including on replay.
        let batch = (materials.len() / usize::from(recipe.count)).min(
            if all && recipe.operation == Operation::Combine {
                MAX_BATCH
            } else {
                1
            },
        );
        if batch == 0 {
            return Err(Reject::UnknownItem);
        }
        let total = batch * usize::from(recipe.count);
        if materials.len() > total {
            materials.select_nth_unstable(total);
            materials.truncate(total);
        }
        let id = match recipe.operation {
            Operation::Purify => {
                let (_, i) = target.ok_or(Reject::UnknownItem)?;
                let item = &mut self.items[i];
                item.quality = 100;
                if item.water == WaterKind::Dirty {
                    item.water = WaterKind::Clean;
                }
                let id = item.id;
                self.items.remove(materials[0].1);
                id
            }
            Operation::Combine => {
                let start = self.next_id;
                let end = start.checked_add(batch as u32).ok_or(Reject::Full)?;
                // Plan the entire batch before changing inventory. No speculative
                // ground spawn, new ID or revision on any failure path.
                let places = self.product_cells(&materials, batch)?;
                materials.sort_unstable_by_key(|m| m.1);
                let mut consumed = materials.iter().peekable();
                let mut index = 0;
                self.items.retain(|_| {
                    let remove = consumed.next_if(|m| m.1 == index).is_some();
                    index += 1;
                    !remove
                });
                for (id, place) in (start..end).zip(places) {
                    self.items.push(Item {
                        id,
                        kind: recipe.product,
                        place: Some(place),
                        quality: 100,
                        fill_percent: 100,
                        water: WaterKind::Empty,
                    });
                }
                self.next_id = end;
                start
            }
        };
        self.revision = next;
        Ok(id)
    }

    fn product_cells(&self, consumed: &[(u8, usize)], count: usize) -> Result<Vec<Place>, Reject> {
        let mut removed = vec![false; self.items.len()];
        for &(_, i) in consumed {
            removed[i] = true;
        }
        let mut result = Vec::with_capacity(count);
        for page in self.personal_pages() {
            let Some(grid) = self.grid(page) else {
                continue;
            };
            let [w, h] = grid.size;
            let mut used =
                [false; (crate::inventory::MAX_SIDE * crate::inventory::MAX_SIDE) as usize];
            let mut capacity = 200usize;
            for (i, item) in self.items.iter().enumerate() {
                let Some(place) = item.place.filter(|p| p.page == page && !removed[i]) else {
                    continue;
                };
                capacity = capacity.saturating_sub(1);
                let [x, y] = place.cell;
                let [width, height] = self.definitions[&item.kind].footprint(place.turn);
                for dy in y..y + height {
                    used[(dy * w + x) as usize..(dy * w + x + width) as usize].fill(true);
                }
            }
            for (i, _) in used[..(w * h) as usize]
                .iter()
                .enumerate()
                .filter(|(_, busy)| !**busy)
                .take(capacity)
            {
                let i = i as u32;
                result.push(Place {
                    page,
                    cell: [i % w, i / w],
                    turn: 0,
                });
                if result.len() == count {
                    return Ok(result);
                }
            }
        }
        Err(Reject::Full)
    }
}

#[cfg(test)]
mod tests;
