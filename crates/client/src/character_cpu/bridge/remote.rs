//! Visual admission only. The caller owns simulation, clocks, visibility and events.
//! This private module is exercised by the group probe until remote actors exist.
#![cfg_attr(
    not(test),
    allow(dead_code, reason = "group consumer pending in world")
)]

#[cfg(test)]
mod profile;
#[cfg(test)]
mod tests;

pub(crate) const MAX_INSTANCES: usize = 4096;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Request {
    pub id: u64,
    /// Change on replacement of the model, rig or animation set.
    pub version: u64,
    pub visible: bool,
    pub distance: f32,
    pub local: bool,
    pub exact: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    /// Control workload, including invisible instances.
    Full,
    Sparse,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    Config,
    Capacity,
    Distance,
    Duplicate(u64),
    Budget { required: usize },
    TimeReversed,
    Exhausted,
    NotScheduled,
}

#[derive(Debug)]
struct State {
    id: u64,
    version: u64,
    visible: bool,
    last_tick: Option<u64>,
    // Admission turns, independent of the animation clock. Keep at most
    // one outstanding request per ID, regardless of skipped ticks.
    waiting: Option<u64>,
    issued: bool,
}

pub(crate) struct Scheduler {
    capacity: usize,
    near: f32,
    interval: u64,
    tick: u64,
    turn: u64,
    previous: Vec<State>,
    next: Vec<State>,
    order: Vec<usize>,
    lookup: Vec<usize>,
    updates: Vec<usize>,
    unavailable: Vec<usize>,
}

/// All indices refer to the current input snapshot. Confirm only after a
/// successful sample. Dropping a plan leaves unconfirmed work invalid.
#[derive(Debug)]
pub(crate) struct Plan<'a> {
    pub updates: &'a [usize],
    /// Visible entries without a usable pose that did not fit this turn.
    pub unavailable: &'a [usize],
    tick: u64,
    lookup: &'a [usize],
    states: &'a mut [State],
}

impl Plan<'_> {
    pub fn confirm(&mut self, index: usize) -> Result<(), Error> {
        let &slot = self.lookup.get(index).ok_or(Error::NotScheduled)?;
        let state = &mut self.states[slot];
        if !state.issued {
            return Err(Error::NotScheduled);
        }
        state.issued = false;
        state.last_tick = Some(self.tick);
        Ok(())
    }

    /// Check after sampling, including failures and early returns.
    pub fn usable(&self, index: usize) -> bool {
        self.lookup
            .get(index)
            .is_some_and(|&slot| self.states[slot].last_tick.is_some())
    }
}

impl Scheduler {
    pub fn new(capacity: usize, near_distance: f32, far_interval: u64) -> Result<Self, Error> {
        if !(1..=MAX_INSTANCES).contains(&capacity)
            || !near_distance.is_finite()
            || near_distance < 0.
            || far_interval == 0
        {
            return Err(Error::Config);
        }
        Ok(Self {
            capacity,
            near: near_distance,
            interval: far_interval,
            tick: 0,
            turn: 0,
            previous: Vec::with_capacity(capacity),
            next: Vec::with_capacity(capacity),
            order: Vec::with_capacity(capacity),
            lookup: Vec::with_capacity(capacity),
            updates: Vec::with_capacity(capacity),
            unavailable: Vec::with_capacity(capacity),
        })
    }

    /// A complete snapshot for one visual pass. Tick may repeat with another
    /// interpolation fraction. A rejected snapshot does not advance history.
    pub fn select(
        &mut self,
        tick: u64,
        requests: &[Request],
        budget: usize,
        mode: Mode,
    ) -> Result<Plan<'_>, Error> {
        if requests.len() > self.capacity {
            return Err(Error::Capacity);
        }
        if tick < self.tick {
            return Err(Error::TimeReversed);
        }
        let turn = self.turn.checked_add(1).ok_or(Error::Exhausted)?;
        let mut required = 0;
        self.order.clear();
        for (i, request) in requests.iter().enumerate() {
            if !request.distance.is_finite() || request.distance < 0. {
                return Err(Error::Distance);
            }
            required += usize::from(mode == Mode::Full || request.local || request.exact);
            self.order.push(i);
        }
        if required > budget {
            return Err(Error::Budget { required });
        }
        self.order.sort_unstable_by_key(|&i| requests[i].id);
        self.next.clear();
        self.lookup.resize(requests.len(), 0);
        self.updates.clear();
        self.unavailable.clear();
        let mut previous = self.previous.iter().peekable();
        // Both snapshots in ID order: linear merge, no stale ID table.
        for &i in &self.order {
            let r = requests[i];
            if self.next.last().is_some_and(|s| s.id == r.id) {
                return Err(Error::Duplicate(r.id));
            }
            while previous.next_if(|s| s.id < r.id).is_some() {}
            let old = previous
                .next_if(|s| s.id == r.id)
                .filter(|s| s.visible && r.visible);
            let last_tick = old
                .filter(|s| s.version == r.version)
                .and_then(|s| s.last_tick);
            let due = mode == Mode::Full
                || r.local
                || r.exact
                || (r.visible
                    && (r.distance <= self.near
                        || last_tick.is_none_or(|last| tick - last >= self.interval)));
            let waiting = if due {
                self.updates.push(i);
                Some(old.and_then(|s| s.waiting).unwrap_or(turn))
            } else {
                None
            };
            self.lookup[i] = self.next.len();
            self.next.push(State {
                id: r.id,
                version: r.version,
                visible: r.visible,
                last_tick,
                waiting,
                issued: false,
            });
        }
        if self.updates.len() > budget {
            // Mandatory requests all fit. With at least one remaining slot,
            // a continuously due ID enters FIFO after capacity turns, even
            // under fresh arrivals, version churn or a frozen simulation tick.
            self.updates.sort_unstable_by_key(|&i| {
                let r = requests[i];
                let s = &self.next[self.lookup[i]];
                let since = s.waiting.unwrap_or(turn);
                let tier = if r.local {
                    0
                } else if r.exact {
                    1
                } else if turn - since >= self.capacity as u64 {
                    2
                } else if s.last_tick.is_none() {
                    3
                } else {
                    4
                };
                (tier, since, s.last_tick, r.id)
            });
            for &i in &self.updates[budget..] {
                if self.next[self.lookup[i]].last_tick.is_none() {
                    self.unavailable.push(i);
                }
            }
            self.updates.truncate(budget);
        }
        for &i in &self.updates {
            let s = &mut self.next[self.lookup[i]];
            s.last_tick = None;
            s.waiting = None;
            s.issued = true;
        }
        std::mem::swap(&mut self.previous, &mut self.next);
        self.next.clear();
        self.tick = tick;
        self.turn = turn;
        Ok(Plan {
            updates: &self.updates,
            unavailable: &self.unavailable,
            tick,
            lookup: &self.lookup,
            states: &mut self.previous,
        })
    }
}
