//! Player-held flasks. SDK c8f74c43, UseableRefill.cs 112–439, 468–652.
//! Plan against the first hit on a press. Commit only after the presentation
//! layer accepts the action. Drinking spends the contents now and pays out
//! the saved effect later. The same instance stays equipped throughout.
use super::{Inventory, Item, ItemId, Reject};
use crate::life::{Effect, WaterKind};
use serde::Deserialize;

pub const REACH: f32 = 3.;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Flask {
    pub clean_water: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Barrel,
    Tank,
    Object { intact: bool },
}

/// Units of water in a reserve. Fuel tanks and other resources are solid hits
/// without a water reserve. Capacity is fixed by the object definition.
#[derive(Debug)]
pub struct Reserve {
    kind: Store,
    capacity: u16,
    amount: u16,
}

impl Reserve {
    pub fn new(kind: Store, capacity: u16, amount: u16) -> Result<Self, Reject> {
        if capacity == 0
            || amount > capacity
            || (kind == Store::Barrel && capacity != 1)
            || (matches!(kind, Store::Object { .. }) && capacity > u16::from(u8::MAX))
        {
            return Err(Reject::InvalidData);
        }
        Ok(Self {
            kind,
            capacity,
            amount,
        })
    }
    pub fn amount(&self) -> u16 {
        self.amount
    }
    pub fn capacity(&self) -> u16 {
        self.capacity
    }

    fn exchange(&self, button: Button, water: WaterKind) -> Option<(WaterKind, u16)> {
        use WaterKind::*;
        let object = match self.kind {
            Store::Object { intact: false } => return None,
            Store::Object { intact: true } => true,
            Store::Tank | Store::Barrel => false,
        };
        match button {
            Button::Primary
                if self.amount < self.capacity
                    && (water == Clean || (object && water != Empty)) =>
            {
                Some((Empty, self.amount + 1))
            }
            Button::Secondary
                if self.amount > 0 && water != Clean && !(object && water == Dirty) =>
            {
                Some((if object { Dirty } else { Clean }, self.amount - 1))
            }
            _ => None,
        }
    }
}

pub struct Hit<'a> {
    pub distance: f32,
    /// Water at the actual surface hit takes precedence over that object's store.
    pub submerged: WaterKind,
    pub reserve: Option<&'a mut Reserve>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Action {
    Drink { saved: WaterKind, effect: Effect },
    Transfer,
}

pub enum Attempt<'a> {
    /// Retry a held secondary button on the next equipment frame.
    Rejected,
    /// A primary press with no contents is acknowledged without starting Use.
    Empty,
    Start(Plan<'a>),
}

/// A short-lived exclusive borrow of both endpoints prevents a stale commit
/// or a second transfer if animation startup fails.
pub struct Plan<'a> {
    item: &'a mut Item,
    revision: &'a mut u64,
    next: u64,
    water: WaterKind,
    storage: Option<(&'a mut Reserve, u16)>,
    action: Action,
}

impl Plan<'_> {
    pub fn action(&self) -> Action {
        self.action
    }

    pub fn commit(self) -> WaterKind {
        if let Some((store, amount)) = self.storage {
            store.amount = amount;
        }
        self.item.water = self.water;
        self.item.quality = if self.water == WaterKind::Dirty {
            0
        } else {
            100
        };
        *self.revision = self.next;
        self.water
    }
}

impl Inventory {
    pub fn plan_refill<'a>(
        &'a mut self,
        id: ItemId,
        button: Button,
        hit: Option<Hit<'a>>,
    ) -> Result<Attempt<'a>, Reject> {
        let index = self.index(id)?;
        let item = self.items[index];
        let flask = self.definitions[&item.kind]
            .flask
            .ok_or(Reject::InvalidData)?;
        if !item
            .place
            .is_some_and(|p| p.page >= 2 && p.page != self.nearby.page)
        {
            return Err(Reject::InvalidData);
        }

        let mut storage = None;
        let mut water = item.water;
        let mut transfer = false;
        if let Some(hit) = hit.filter(|h| (0.0..=REACH).contains(&h.distance)) {
            if hit.submerged != WaterKind::Empty {
                if button == Button::Secondary && water == WaterKind::Empty {
                    water = hit.submerged;
                    transfer = true;
                }
            } else if let Some(store) = hit.reserve
                && let Some((new_type, amount)) = store.exchange(button, water)
            {
                storage = Some((store, amount));
                water = new_type;
                transfer = true;
            }
        }
        let action = if transfer {
            Action::Transfer
        } else if button == Button::Secondary {
            return Ok(Attempt::Rejected);
        } else if let Some(effect) = water.take_drink(flask.clean_water) {
            Action::Drink {
                saved: item.water,
                effect,
            }
        } else {
            return Ok(Attempt::Empty);
        };
        let next = self.next_revision(self.revision)?;
        Ok(Attempt::Start(Plan {
            item: &mut self.items[index],
            revision: &mut self.revision,
            next,
            water,
            storage,
            action,
        }))
    }
}

#[cfg(test)]
mod tests;
