//! A single completed use may spend one instance, return an empty
//! container and move a spare, all within one inventory revision.
use super::{Item, LocalSeat, Mirror, bindings};
use native_engine::inventory::{
    actor::ItemAction,
    use_action::{Completion, Reward},
};

impl Mirror {
    pub(super) fn valid_consumption(
        &self,
        old: &LocalSeat,
        next: &LocalSeat,
        spent: Item,
        changed: &[super::super::VisibleItem],
        reported: bool,
    ) -> bool {
        let before = old.actor();
        let after = next.actor();
        let adjacent = next.tick - old.tick == 1;
        // An active instance cannot be moved on its completion tick.
        // Over a gap it may have been cancelled and moved later. Only
        // infer consumption then if a flag or a dose proves it occurred.
        let active = before
            .using
            .as_ref()
            .filter(|u| u.id() == spent.id && matches!(u.completion(), Completion::Consume(..)));
        if !(reported || adjacent && active.is_some()) {
            return true;
        }
        if adjacent
            && (!next.life.equipment_frame()
                || active.is_none_or(|u| next.life.input_frame() < u.finish_frame()))
        {
            return false;
        }
        let Some(ItemAction::Consume { reward, .. }) =
            self.scenario.rules().get(spent.kind).and_then(|r| r.action)
        else {
            return false;
        };
        let returned = match reward {
            Some(Reward::Item(kind)) => Some(kind),
            _ => None,
        };
        // Apply only the inventory rule, on a private copy. Neither the
        // position nor the shortcut in the incoming image chooses the spare.
        let mut layout = before.state.clone();
        let Ok(result) = layout.consume_with_return(spent.id, spent.kind, returned) else {
            return false;
        };
        // A private cursor covers carried items only. Other seats may
        // have allocated IDs too, so require a fresh ID, not a specific one.
        let fresh = |id, minimum| {
            id >= minimum
                && self
                    .ground
                    .last_key_value()
                    .is_none_or(|(&old, _)| id > old)
        };
        if adjacent
            && let Some(item) = result.reward
            && layout.ground_item(item.id).is_some()
            && !changed.iter().any(|entry| {
                let pose = &entry.pose;
                entry.appeared == next.tick
                    && fresh(pose.id, item.id)
                    && pose.kind == item.kind
                    && pose.quality == item.quality
                    && pose.fill_percent == item.fill_percent
                    && pose.water == item.water
            })
        {
            // Overflow is placed nearby after all seats have acted.
            // Two players may return identical containers. On a later
            // tick a neighbour may already have taken this one.
            return false;
        }
        let issued = result.reward.map(|i| i.id);
        let matches = layout
            .items()
            .iter()
            .zip(after.state.items())
            .all(|(&expected, &actual)| {
                if Some(expected.id) == issued {
                    fresh(actual.id, expected.id)
                        && (Item {
                            id: actual.id,
                            ..expected
                        }) == actual
                } else {
                    expected == actual
                }
            });
        layout.items().len() == after.state.items().len()
            && matches
            && bindings::after_use(old, next, spent.id, result.replacement)
    }
}
