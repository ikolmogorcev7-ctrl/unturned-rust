//! Item changes follow simulation time. No skeleton, window or animation clock.
use super::ItemId;
use crate::life::Life;

/// Existing prototype holster interval at 60 Hz. Climbing cancels it.
pub const RELEASE_TICKS: u64 = 12;

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    applied: Option<(u64, Option<ItemId>)>,
    releasing: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Unchanged,
    Releasing,
    Apply,
}

impl Selection {
    /// The held ID is the last application, even if the request changed
    /// again during release. A newly imported world can start on any tick.
    pub(super) fn valid_at(
        &self,
        tick: u64,
        revision: u64,
        held: Option<ItemId>,
        selected: Option<ItemId>,
        changing: bool,
        climbing: bool,
    ) -> bool {
        if changing != self.releasing.is_some()
            || (climbing && (held.is_some() || selected.is_some()))
        {
            return false;
        }
        if self.applied.is_none() {
            return !changing && held.is_none() && selected.is_none();
        }
        self.applied == Some((revision, held))
            && match self.releasing {
                None => held == selected,
                Some(start) => {
                    held.is_some() && start > 0 && start <= tick && tick - start < RELEASE_TICKS
                }
            }
    }
    pub(super) fn release_start(&self) -> Option<u64> {
        self.releasing
    }

    pub(super) fn releasing(&self, revision: u64, id: ItemId) -> bool {
        self.releasing.is_some() && self.applied == Some((revision, Some(id)))
    }

    /// A removal or replacement in the inventory takes precedence over
    /// holstering the previous instance. Never defer a ladder transition.
    pub fn step(
        &mut self,
        tick: u64,
        revision: u64,
        requested: Option<ItemId>,
        climbing: bool,
    ) -> Change {
        let next = (revision, if climbing { None } else { requested });
        if self.applied == Some(next) && self.releasing.is_none() {
            return Change::Unchanged;
        }
        if !climbing && matches!(self.applied, Some((r, Some(_))) if r == revision) {
            let start = *self.releasing.get_or_insert(tick);
            if tick.saturating_sub(start) < RELEASE_TICKS {
                return Change::Releasing;
            }
        }
        self.releasing = None;
        self.applied = Some(next);
        Change::Apply
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct EquipClock {
    drawn: u64,
    ready_frame: u64,
}

impl EquipClock {
    pub(crate) fn valid_at(&self, tick: u64, life: &Life, maximum: u32) -> bool {
        self.drawn <= tick
            && (self.ready_frame == u64::MAX
                || self.ready_frame
                    <= life
                        .input_frame()
                        .saturating_add(Life::equip_frames(maximum)))
    }
    pub(crate) fn matches_draw(&self, tick: u64, life: &Life, duration: u32) -> bool {
        if self.drawn == 0 {
            // A respawn resets the equipment clock for retained items.
            return self.ready_frame == 0 && life.frames_ago(tick).is_none();
        }
        tick.checked_sub(self.drawn)
            .and_then(|elapsed| life.frames_ago(elapsed))
            .is_some_and(|base| {
                self.ready_frame == base.saturating_add(Life::equip_frames(duration))
            })
    }
    pub fn equip(&mut self, life: &Life, tick: u64, duration: Option<u32>) {
        self.drawn = tick;
        self.ready_frame = duration.map_or(u64::MAX, |ticks| {
            life.input_frame().saturating_add(Life::equip_frames(ticks))
        });
    }

    pub(super) fn draw_start(&self) -> u64 {
        self.drawn
    }

    /// Legacy panels without a clip have no completion time. They can
    /// replace a selection without ever allowing a ready use or holster.
    pub(super) fn has_duration(&self) -> bool {
        self.ready_frame != u64::MAX
    }

    pub fn ready(&self, life: &Life) -> bool {
        life.alive() && life.input_frame() >= self.ready_frame
    }

    pub(super) fn allowed_at(&self, life: &Life, tick: u64, start: u64) -> bool {
        // Commands sample readiness before Life advances the input frame.
        start > self.ready_frame
            && life
                .input_tick(tick, start)
                .is_some_and(|t| self.can_start(t))
    }

    pub fn can_start(&self, tick: u64) -> bool {
        tick.saturating_sub(self.drawn) >= 6
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holstering_has_a_fixed_deadline_unless_inventory_or_ladder_intervenes() {
        let mut selection = Selection::default();
        assert_eq!(selection.step(0, 5, Some(1), false), Change::Apply);
        for t in 1..13 {
            assert_eq!(selection.step(t, 5, Some(2), false), Change::Releasing);
        }
        assert_eq!(selection.step(13, 5, Some(2), false), Change::Apply);
        assert_eq!(selection.step(14, 5, Some(2), false), Change::Unchanged);
        assert_eq!(selection.step(15, 5, Some(1), false), Change::Releasing);
        assert_eq!(selection.step(16, 6, Some(3), false), Change::Apply);
        assert_eq!(selection.step(17, 6, None, false), Change::Releasing);
        assert_eq!(selection.step(18, 6, Some(3), true), Change::Apply);
        assert_eq!(selection.step(19, 6, Some(3), true), Change::Unchanged);
        assert_eq!(selection.step(20, 6, Some(1), false), Change::Apply);
    }
}
