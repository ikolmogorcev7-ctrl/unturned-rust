//! One visual history per connection. Only the installed image can
//! provide both the personal state and the referenced ground bodies.
use super::{ItemId, SeatImage};
use native_engine::{
    ground::VisibleBodies,
    inventory::{NearbyGrid, Reject, actor::ShortcutAddresses},
    simulation::InventoryPlayer,
};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct PanelHistory {
    previous: Option<SeatImage>,
    grid: NearbyGrid,
}

pub struct PanelState {
    pub actor: InventoryPlayer,
    /// Drop any uncommitted pointer state even if the counters happen
    /// to match those of the previous life or the previous connection.
    pub reset: bool,
    shortcuts: std::sync::Arc<super::History>,
    previous_tick: u64,
    effects: std::sync::Arc<super::super::feedback::Log>,
    after: u64,
    muted: bool,
}

impl PanelState {
    /// Only results which followed the previous presentation on this
    /// particular display. No replay on repeated frames or a new life.
    pub fn notices(&self) -> impl ExactSizeIterator<Item = &super::super::Notice> {
        let after = if self.muted {
            self.effects.total
        } else {
            self.after
        };
        self.effects.last(after)
    }

    /// The window missed these results because it was behind the bounded
    /// delivery or display history. Never guess their sounds from the kit.
    pub fn missed(&self) -> u64 {
        if self.muted {
            0
        } else {
            self.effects.total - self.after - self.notices().len() as u64
        }
    }
    /// Earlier results deliberately suppressed on the first frame, while dead or after a life change.
    pub fn suppressed(&self) -> u64 {
        if self.muted {
            self.effects.total - self.after
        } else {
            0
        }
    }

    /// Apply only writes newer than the previous *display*. A local Tab
    /// can remove an obsolete address without sending an edit to the
    /// host. Re-reading the same image must not resurrect that address.
    pub fn update_shortcuts(&self, addresses: &mut ShortcutAddresses) {
        if self.reset {
            *addresses = ShortcutAddresses::new(&self.actor);
        } else {
            self.shortcuts.display(addresses, self.previous_tick);
        }
    }
}

impl PanelHistory {
    pub fn image(&self) -> Option<&SeatImage> {
        self.previous.as_ref()
    }
    /// Input which belongs to this history must not be resubmitted on
    /// another link. Reconnection requires a fresh history.
    pub fn check(&self, next: &SeatImage) -> Result<(), Reject> {
        if let Some(old) = self.image()
            && (old.link != next.link
                || old.seat.tick > next.seat.tick
                || (old.seat.tick == next.seat.tick
                    && !std::sync::Arc::ptr_eq(&old.seat, &next.seat)))
        {
            return Err(Reject::Stale);
        }
        Ok(())
    }
}

impl SeatImage {
    pub fn project_panel(
        &self,
        history: &mut PanelHistory,
        seen: &BTreeSet<ItemId>,
    ) -> Result<PanelState, Reject> {
        history.check(self)?;
        let reset = history.image().is_none_or(|old| {
            let next = self.local();
            let before = old.local();
            if next.life.alive() {
                !next.continues_live_input(before)
            } else {
                before.life.alive()
            }
        });
        let mut fresh = NearbyGrid::default();
        let grid = if reset { &mut fresh } else { &mut history.grid };
        let actor = self.seat.projected(grid, &self.ground, seen)?;
        if reset {
            history.grid = fresh;
        }
        let previous_tick = history.image().map_or(0, |old| old.seat.tick);
        let after = history.image().map_or(0, |old| old.effects.total);
        history.previous = Some(self.clone());
        Ok(PanelState {
            actor,
            reset,
            shortcuts: self.shortcuts.clone(),
            previous_tick,
            after,
            muted: reset || !self.local().life.alive(),
            effects: self.effects.clone(),
        })
    }
}

/// One immutable seat and a local interaction index. The visible set
/// belongs only to the open inventory, not to an item's eligibility for F.
#[derive(Default)]
pub struct PanelFeed {
    history: PanelHistory,
    bodies: VisibleBodies,
}
impl PanelFeed {
    pub fn image(&self) -> Option<&SeatImage> {
        self.history.image()
    }
    pub fn bodies(&self) -> &VisibleBodies {
        &self.bodies
    }

    fn populate(next: &SeatImage) -> Result<VisibleBodies, Reject> {
        let mut bodies = VisibleBodies::default();
        for entry in next.ground().values() {
            bodies.put(entry.body(next.local().actor().rules())?);
        }
        Ok(bodies)
    }

    fn update(&mut self, next: &SeatImage) -> Result<(), Reject> {
        let Some(diff) = self
            .history
            .image()
            .and_then(|old| next.ground_changes_since(old))
        else {
            self.bodies = Self::populate(next)?;
            return Ok(());
        };
        // Finish validating replacements before changing the index.
        let changed = diff
            .changed
            .iter()
            .map(|id| {
                next.ground()
                    .get(id)
                    .ok_or(Reject::UnknownItem)?
                    .body(next.local().actor().rules())
            })
            .collect::<Result<Vec<_>, _>>()?;
        for &id in diff.removed {
            self.bodies.remove(id);
        }
        for body in changed {
            self.bodies.put(body);
        }
        Ok(())
    }

    /// Passing None hides the grid and does no ray queries. A repeat
    /// with the same eye can still see different geometry or body poses.
    /// Full fallback rebuilds only the index, preserving cell history.
    pub fn present(
        &mut self,
        next: &SeatImage,
        eyes: Option<[f32; 3]>,
        mut clear: impl FnMut([f32; 3], [f32; 3]) -> bool,
    ) -> Result<PanelState, Reject> {
        self.history.check(next)?;
        if eyes.is_some_and(|p| !p.into_iter().all(f32::is_finite)) {
            return Err(Reject::InvalidData);
        }
        self.update(next)?;
        let seen = eyes
            .map(|eye| {
                self.bodies
                    .nearby(eye.into(), |a, b| clear(a.to_array(), b.to_array()))
            })
            .unwrap_or_default();
        let result = next.project_panel(&mut self.history, &seen);
        if result.is_err() {
            // The previous accepted image remains valid. Rebuild only
            // on this exceptional path, keeping normal sparse updates small.
            self.bodies = match self.history.image() {
                Some(image) => Self::populate(image)?,
                None => VisibleBodies::default(),
            };
        }
        result
    }
}
