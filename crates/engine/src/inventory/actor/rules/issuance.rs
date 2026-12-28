//! Bounds for a closed roster. There is no grant command in this mode.
use super::super::craft::Operation;
use super::{DefinitionId, Item, ItemAction, ItemId, Reject, Reward, Rules, Scenario};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(crate) struct GroupIssuance<'a> {
    rules: &'a Rules,
    // Only the original allocation has a prescribed definition per ID.
    // Transfers preserve it. New IDs must be producible by gameplay.
    initial: BTreeMap<ItemId, DefinitionId>,
    first_created: ItemId,
    pristine: bool,
    products: BTreeSet<DefinitionId>,
    can_combine: bool,
    next: ItemId,
    count: usize,
    remaining: usize,
}

impl Rules {
    fn returned_item(&self, kind: DefinitionId) -> Option<DefinitionId> {
        match self.get(kind).and_then(|r| r.action) {
            Some(ItemAction::Consume {
                reward: Some(Reward::Item(item)),
                ..
            }) => Some(item),
            _ => None,
        }
    }

    /// Follow types starting from actual supplies, not all definitions.
    /// The closed group can combine or consume things it has obtained.
    /// Purify changes an existing instance. Cycles add no new work.
    /// This bounds possible kinds, without reconstructing the exact stock
    /// available at each step of the group's history.
    fn issuable_products(
        &self,
        sources: impl Iterator<Item = DefinitionId>,
    ) -> (BTreeSet<DefinitionId>, bool) {
        let mut seen: BTreeSet<_> = sources.collect();
        let mut pending: VecDeque<_> = seen.iter().copied().collect();
        let mut products = BTreeSet::new();
        let mut can_combine = false;
        while let Some(kind) = pending.pop_front() {
            let combined = self
                .book
                .cards
                .get(&kind)
                .and_then(|id| self.book.recipes.get(id))
                .filter(|r| r.operation == Operation::Combine && r.material == kind)
                .map(|r| r.product);
            can_combine |= combined.is_some();
            for id in combined.into_iter().chain(self.returned_item(kind)) {
                products.insert(id);
                if seen.insert(id) {
                    pending.push_back(id);
                }
            }
        }
        (products, can_combine)
    }
}

mod loss;
use loss::OutputCount;

impl GroupIssuance<'_> {
    pub(crate) fn issued(&self, id: ItemId) -> bool {
        id != 0 && id < self.next && (id >= self.first_created || self.initial.contains_key(&id))
    }

    fn account(&mut self, item: Item) -> bool {
        if item.id >= self.first_created {
            item.id < self.next && self.products.contains(&item.kind)
        } else {
            self.initial.remove(&item.id) == Some(item.kind)
        }
    }

    /// Count all seats and the shared ground exactly once. A Combine spends
    /// at least two items to make one, which can return at most one more.
    /// A returned container has no action. Thus for N items and R possible
    /// container returns, next_id + 2*N + R cannot increase. Subtract the
    /// first cursor before doing arithmetic to allow sparse IDs near u32::MAX.
    pub(crate) fn fits(mut self, items: impl Iterator<Item = Item>) -> bool {
        let mut remaining = self.remaining;
        let issued = (self.next - self.first_created) as usize;
        let mut present = 0;
        let mut last_present = false;
        let mut outputs = BTreeMap::<DefinitionId, OutputCount>::new();
        for (i, item) in items.enumerate() {
            let cost = 2 + usize::from(self.rules.returned_item(item.kind).is_some());
            if i >= self.count || remaining < cost || !self.account(item) {
                return false;
            }
            remaining -= cost;
            if item.id >= self.first_created {
                present += 1;
                last_present |= item.id == self.next - 1;
                outputs.entry(item.kind).or_default().present += 1;
            }
        }
        // Only a missing initial item can have supplied the first new ID.
        if self.initial.is_empty() {
            return issued == 0;
        }
        if self.pristine || present > issued {
            return false;
        }
        self.valid_losses(issued, present, last_present, outputs)
    }
}

impl Scenario {
    /// The cursor cannot predate the initial allocation, even after
    /// consuming all the items with the largest instance numbers.
    pub(crate) fn group_issued(
        &self,
        guests: usize,
        next: ItemId,
        tick: u64,
    ) -> Result<GroupIssuance<'_>, Reject> {
        let nearby = self.catalog.nearby_page();
        let mut personal = 0usize;
        let mut returns = 0;
        let spawns = self.rules.spawns().unwrap_or_default();
        for item in &self.items {
            let carried = !item.place.is_some_and(|p| p.page == nearby);
            personal += usize::from(carried);
            if self.rules.returned_item(item.kind).is_some() {
                returns += if carried { 1 + guests } else { 1 };
            }
        }
        let issued = personal
            .checked_mul(guests)
            .and_then(|n| n.checked_add(spawns.len()))
            .ok_or(Reject::Full)?;
        returns += spawns
            .iter()
            .filter(|s| self.rules.returned_item(s.kind).is_some())
            .count();
        if issued > crate::inventory::MAX_LOCAL_ITEMS.saturating_sub(self.items.len()) {
            return Err(Reject::Full);
        }
        let highest = self.items.iter().map(|i| i.id).max().unwrap_or_default();
        let floor = highest
            .checked_add(1 + issued as ItemId)
            .ok_or(Reject::Full)?;
        if next < floor || (tick == 0 && next != floor) {
            return Err(Reject::InvalidData);
        }
        // Follow Session::prepare, Loose::initialize and spawn_guest in
        // their original allocation order. Never index storage by sparse IDs.
        let mut initial: BTreeMap<_, _> = self.items.iter().map(|i| (i.id, i.kind)).collect();
        let personal = || {
            self.items
                .iter()
                .filter(|i| !i.place.is_some_and(|p| p.page == nearby))
                .map(|i| i.kind)
        };
        let assigned = spawns
            .iter()
            .map(|s| s.kind)
            .chain((0..guests).flat_map(|_| personal()));
        initial.extend((highest + 1..floor).zip(assigned));
        let count = self.items.len() + issued;
        let remaining = (2 * count + returns)
            .checked_sub((next - floor) as usize)
            .ok_or(Reject::InvalidData)?;
        let (products, can_combine) = if next > floor {
            let (products, can_combine) = self.rules.issuable_products(initial.values().copied());
            if !can_combine && (next - floor) as usize > returns {
                return Err(Reject::InvalidData);
            }
            (products, can_combine)
        } else {
            (BTreeSet::new(), false)
        };
        Ok(GroupIssuance {
            rules: &self.rules,
            initial,
            first_created: floor,
            pristine: tick == 0,
            products,
            can_combine,
            next,
            count,
            remaining,
        })
    }
}
