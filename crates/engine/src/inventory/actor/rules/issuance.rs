//! Bounds for a closed roster. There is no grant command in this mode.
use super::{DefinitionId, Item, ItemAction, ItemId, Reject, Reward, Rules, Scenario};
use std::collections::BTreeSet;

pub(crate) struct GroupIssuance<'a> {
    rules: &'a Rules,
    highest: ItemId,
    sparse: Option<BTreeSet<ItemId>>,
    next: ItemId,
    count: usize,
    remaining: usize,
}

impl Rules {
    fn returns_item(&self, kind: DefinitionId) -> bool {
        matches!(
            self.get(kind).and_then(|r| r.action),
            Some(ItemAction::Consume {
                reward: Some(Reward::Item(_)),
                ..
            })
        )
    }
}

impl GroupIssuance<'_> {
    pub(crate) fn issued(&self, id: ItemId) -> bool {
        id != 0
            && id < self.next
            && (id > self.highest || self.sparse.as_ref().is_none_or(|ids| ids.contains(&id)))
    }

    /// Count all seats and the shared ground exactly once. A Combine spends
    /// at least two items to make one, which can return at most one more.
    /// A returned container has no action. Thus for N items and R possible
    /// container returns, next_id + 2*N + R cannot increase. Subtract the
    /// first cursor before doing arithmetic to allow sparse IDs near u32::MAX.
    pub(crate) fn fits(self, items: impl Iterator<Item = Item>) -> bool {
        let mut remaining = self.remaining;
        for (i, item) in items.enumerate() {
            let cost = 2 + usize::from(self.rules.returns_item(item.kind));
            if i >= self.count || remaining < cost {
                return false;
            }
            remaining -= cost;
        }
        true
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
            if self.rules.returns_item(item.kind) {
                returns += if carried { 1 + guests } else { 1 };
            }
        }
        let issued = personal
            .checked_mul(guests)
            .and_then(|n| n.checked_add(spawns.len()))
            .ok_or(Reject::Full)?;
        returns += spawns
            .iter()
            .filter(|s| self.rules.returns_item(s.kind))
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
        // The initial kit may use sparse IDs. The shared allocator issues
        // every subsequent number, including ones no longer in inventory.
        let sparse = (highest as usize != self.items.len()).then(|| {
            self.items
                .iter()
                .map(|item| item.id)
                .collect::<std::collections::BTreeSet<_>>()
        });
        let count = self.items.len() + issued;
        let remaining = (2 * count + returns)
            .checked_sub((next - floor) as usize)
            .ok_or(Reject::InvalidData)?;
        // No Combine recipe means only initial consumed containers could
        // ever have minted an ID, even if other items were destroyed.
        if (next - floor) as usize > returns
            && !self
                .rules
                .book
                .recipes
                .values()
                .any(|r| r.operation == super::super::craft::Operation::Combine)
        {
            return Err(Reject::InvalidData);
        }
        Ok(GroupIssuance {
            rules: &self.rules,
            highest,
            sparse,
            next,
            count,
            remaining,
        })
    }
}
