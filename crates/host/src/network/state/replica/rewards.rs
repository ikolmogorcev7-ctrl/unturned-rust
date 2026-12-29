//! Only a completed consumable grants a quest flag in this session.
//! The general flag table also supports signed values from other systems.
use super::{LocalSeat, Mirror, Scenario};
use native_engine::{
    inventory::{
        actor::{ItemAction, Rule},
        use_action::Reward,
    },
    life::Life,
    simulation::VisibleItem,
};
use std::collections::BTreeSet;

fn reward(rule: &Rule) -> Option<(u32, (u16, i16))> {
    match rule.action? {
        ItemAction::Consume {
            ticks,
            reward: Some(Reward::Flag { id, value }),
            ..
        } => Some((ticks, (id, i16::from(value)))),
        _ => None,
    }
}

/// One pass per connection. Movement updates do not rescan the catalog.
pub(super) fn catalog(scenario: &Scenario) -> BTreeSet<(u16, i16)> {
    scenario
        .rules()
        .entries()
        .filter_map(|r| reward(r).map(|p| p.1))
        .collect()
}

impl Mirror {
    pub(super) fn valid_rewards(
        &self,
        old: &LocalSeat,
        next: &LocalSeat,
        changed: &[VisibleItem],
        edits: u64,
    ) -> bool {
        let before = old.actor();
        let after = next.actor();
        let turns = next.tick - old.tick;
        let limit = turns.min(edits);
        // On adjacent ticks a use blocks moves of its own instance. A
        // missing active dose with a flag must have completed, whereas a
        // cancellation keeps the item. This is not implied across a gap.
        if turns == 1 && edits != 0 {
            use native_engine::inventory::use_action::Completion;
            let completion = before.using.as_ref().and_then(|u| {
                let Completion::Consume(_, Some(Reward::Flag { id, value })) = u.completion()
                else {
                    return None;
                };
                after
                    .state
                    .item(u.id())
                    .is_none()
                    .then_some((u, *id, i16::from(*value)))
            });
            match completion {
                Some((u, key, value)) => {
                    if !next.life.equipment_frame()
                        || next.life.input_frame() < u.finish_frame()
                        || changed
                            .binary_search_by_key(&u.id(), |it| it.pose.id)
                            .is_ok()
                        || after.flags.revision() != before.flags.revision().wrapping_add(1)
                        || !after.flags.can_follow_by_set(&before.flags, 1, |id, val| {
                            (id, val) == (key, value)
                        })
                    {
                        return false;
                    }
                }
                None if before.flags.revision() != after.flags.revision() => return false,
                None => {}
            }
        }
        if edits != 1 || before.flags.revision() == after.flags.revision() {
            return after
                .flags
                .can_follow_by_set(&before.flags, limit, |id, val| {
                    self.accepted_flags.contains(&(id, val))
                });
        }

        // The entire edit budget is a single consumption. A flag does not
        // also return a container. All other IDs preserve their order, even
        // when an identical copy moves to the vacated cell.
        let previous = before.state.items();
        let current = after.state.items();
        if previous.len() != current.len() + 1
            || (old.ack != next.ack && next.ack.is_some_and(|a| a.2))
        {
            return false;
        }
        let position = previous
            .iter()
            .zip(current)
            .position(|(a, b)| a.id != b.id)
            .unwrap_or(current.len());
        let item = previous[position];
        let Some((duration, pair)) = self.scenario.rules().get(item.kind).and_then(reward) else {
            return false;
        };
        if changed
            .binary_search_by_key(&item.id, |body| body.pose.id)
            .is_ok()
            || !after
                .flags
                .can_follow_by_set(&before.flags, limit, |id, val| pair == (id, val))
        {
            return false;
        }
        // A use already underway can finish on the next equipment frame.
        // Otherwise at least one frame to start and its use duration must fit.
        let frames = u32::try_from(turns).map_or(u64::MAX, Life::equip_frames);
        let underway = before.using.as_ref().is_some_and(|u| {
            u.id() == item.id && u.finish_frame() <= old.life.input_frame().saturating_add(frames)
        });
        if !underway && frames <= Life::use_frames(duration) {
            return false;
        }
        if turns == 1 && !next.life.equipment_frame() {
            return false;
        }
        // Reuse the inventory placement rule on a private copy. No life
        // effect, hand action, item allocation or sound is executed again.
        let mut state = before.state.clone();
        state.consume(item.id, item.kind).is_ok() && state.items() == current
    }
}
