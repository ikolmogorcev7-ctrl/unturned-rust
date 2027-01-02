//! Committed private item results. A picture may be presented zero or
//! several times. Its list of visible objects never drives one-shot cues.
mod validation;

use super::ItemId;
use native_engine::{
    inventory::{DefinitionId, Reject, actor::Control, equipment::Change},
    simulation::{BindingAck, Command, Events, PlayerId, Roster},
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

// One action per seat and turn. Bound both the backlog after a frozen
// picture and the history retained for a slow window. Count every omitted
// action separately from a new connection or a deliberate life reset.
pub const HISTORY: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    pub tick: u64,
    pub effect: Effect,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    Ground {
        id: ItemId,
        result: Transfer,
    },
    Binding {
        index: u8,
        item: Option<ItemId>,
        error: Option<Reject>,
    },
    /// A draw request may dismiss the issuing screen even when the
    /// previous hand still blocks an immediate equipment change.
    Changed {
        id: ItemId,
        wear: Option<DefinitionId>,
        draw_requested: bool,
    },
    /// Move to the original cell, same-page transfer or repeated wear.
    Unchanged(ItemId),
    Draw(ItemId),
    Stowed(ItemId),
    Refused(Reject),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Transfer {
    Pickup {
        kind: DefinitionId,
        appeared: u64,
        anchor: [f32; 3],
        gesture: bool,
        worn: bool,
    },
    Drop {
        kind: DefinitionId,
        anchor: [f32; 3],
    },
    Rejected(Reject),
    Ignored,
}

impl Transfer {
    pub fn success(self) -> bool {
        matches!(self, Self::Pickup { .. } | Self::Drop { .. })
    }
}

impl Notice {
    pub(super) fn committed(
        game: &Roster,
        player: PlayerId,
        cmd: &Command,
        turn: &Events,
    ) -> Option<Self> {
        let tick = game.tick();
        let worn = |id| {
            let item = game.seat_inventory(player)?.state.item(id)?;
            item.place.is_none().then_some(item.kind)
        };
        let effect = if let Some(BindingAck(at, index, item, error)) = turn.binding {
            debug_assert_eq!(at, tick);
            Effect::Binding { index, item, error }
        } else if let Some(id) = turn.ground_request {
            let result = match &turn.inventory {
                Some(Ok(moved)) if moved.picked_up => {
                    let pickup = turn
                        .pickup
                        .as_ref()
                        .expect("committed pickup has a source body");
                    debug_assert_eq!(pickup.id, id);
                    Transfer::Pickup {
                        kind: pickup.kind,
                        appeared: pickup.appeared,
                        anchor: pickup.anchor.to_array(),
                        gesture: pickup.gesture
                            && turn.equipment == Change::Apply
                            && game
                                .seat_inventory(player)
                                .is_some_and(|actor| !actor.hands_busy()),
                        worn: worn(id).is_some(),
                    }
                }
                Some(Ok(moved)) => {
                    debug_assert!(moved.sent_to_ground);
                    let body = game
                        .just_released(id)
                        .expect("committed drop was published this turn");
                    Transfer::Drop {
                        kind: body.pose.kind,
                        anchor: body.anchor,
                    }
                }
                Some(Err(e)) => Transfer::Rejected(*e),
                None => Transfer::Ignored,
            };
            Effect::Ground { id, result }
        } else if let Some(edit) = turn.inventory {
            match edit {
                Ok(m) if !turn.edit_changed => Effect::Unchanged(m.id),
                Ok(m) => Effect::Changed {
                    id: m.id,
                    wear: worn(m.id),
                    draw_requested: m.draw_requested || turn.draw_requested,
                },
                Err(error) => Effect::Refused(error),
            }
        } else if let Some((_, control)) = cmd.control {
            match control {
                Control::Holster(id) | Control::CancelDraw(id) | Control::Activate(id)
                    if turn.stow == Some(Ok(())) =>
                {
                    Effect::Stowed(id)
                }
                Control::Draw(id) | Control::Activate(id) if turn.draw_requested => {
                    Effect::Draw(id)
                }
                _ => return None,
            }
        } else {
            return None;
        };
        Some(Self { tick, effect })
    }
}

// One queue behind one immutable image. On successful encoding only
// the unfrozen tail starts afresh. A later ack cannot erase that tail.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Log {
    pub total: u64,
    entries: VecDeque<Notice>,
}
impl Log {
    fn append(&mut self, notice: Notice) {
        if self.entries.len() == HISTORY {
            self.entries.pop_front();
        }
        self.entries.push_back(notice);
    }

    pub fn push(&mut self, notice: Notice) {
        // No more than one notice per turn, so the tick bounds the count.
        self.total += 1;
        self.append(notice);
    }

    pub fn pending(&self) -> Option<&Self> {
        (!self.entries.is_empty()).then_some(self)
    }
    pub fn frozen(&mut self) {
        self.entries.clear()
    }

    pub fn install(&mut self, add: Self) {
        self.total = add.total;
        for entry in add.entries {
            self.append(entry)
        }
    }
    pub fn last(&self, after: u64) -> impl ExactSizeIterator<Item = &Notice> {
        let wanted = self.total.saturating_sub(after).min(HISTORY as u64) as usize;
        self.entries
            .iter()
            .skip(self.entries.len().saturating_sub(wanted))
    }
}
