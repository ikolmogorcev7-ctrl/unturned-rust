//! One movement history per connection. A receipt only dates the host
//! clock. Only a completely installed view acknowledges simulated turns.
use super::{Connection, Link, Mirror, Request};
use crate::regions::Stream;
use native_engine::{
    Obstacles,
    simulation::{MotionInput, PredictedMotion, geometry::Map},
};
use std::{collections::BTreeMap, io, path::Path};

/// More than two seconds of input. A long initial download or a stalled
/// host cannot make the next render perform unbounded resimulation.
const HORIZON: u64 = 128;

/// During initial loading, reserve half of the replay budget for the
/// next delta. A complete but old image is a download base, not yet
/// a starting position for a new player's input.
pub(super) fn ready_for_input(clock: u64, anchor: u64) -> bool {
    clock.saturating_sub(anchor) <= HORIZON / 2
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Correction {
    /// Tick of the authoritative state, unrelated to the reply send time.
    pub installed: u64,
    /// Last turn simulated from the current authoritative state.
    pub through: u64,
    /// Position available to draw. Can lead through while waiting for
    /// authoritative inventory results after a delayed correction.
    pub displayed: u64,
    pub simulated: u64,
    /// Difference at the previous predicted tick, if the new anchor let
    /// us reconstruct that exact tick. Never compare two different times.
    pub displacement: Option<[f32; 3]>,
    /// Hold at a consumption boundary or beyond the history horizon.
    pub waiting: bool,
}

pub struct Prediction {
    link: Link,
    map: Option<Map>,
    base: Obstacles,
    regions: Option<Stream>,
    history: BTreeMap<u64, Option<MotionInput>>,
    /// No complete replay is possible until this missing input is covered
    /// by an accepted snapshot. Never silently replace it with a gap.
    discarded: u64,
    installed: Option<u64>,
    shown: Option<PredictedMotion>,
    /// A replay can reach a consumption boundary behind the previously
    /// displayed turn. Never roll back that display or advance it further
    /// until a later anchor can support a new reconstruction.
    stopped_at: Option<u64>,
    dirty: bool,
}

fn invalid(text: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, text)
}

impl Prediction {
    /// Build collision data only once from the already agreed scenario.
    /// No other seat's movement, inventory or drop table is instantiated.
    pub fn new(c: &Connection, m: &Mirror, index: Option<&Path>) -> io::Result<Self> {
        let link = c
            .link()
            .filter(|&l| m.belongs_to(l))
            .ok_or_else(|| invalid("inactive prediction link"))?;
        if !c.supports_prediction() {
            return Err(invalid("host geometry is unavailable to prediction"));
        }
        let map = m
            .scenario()
            .geometry()
            .cloned()
            .map(|g| g.build())
            .transpose()
            .map_err(invalid)?;
        let base = map.as_ref().map(|g| g.boxes.clone()).unwrap_or_default();
        let regions = index
            .map(|path| Stream::open(path, base.clone()))
            .transpose()?;
        if regions.as_ref().map(Stream::digest) != c.region_digest() {
            return Err(invalid("prediction region index mismatch"));
        }
        Ok(Self {
            link,
            map,
            base,
            regions,
            history: BTreeMap::new(),
            discarded: 0,
            installed: None,
            shown: None,
            stopped_at: None,
            dirty: false,
        })
    }

    pub fn shown(&self, c: &Connection) -> Option<&PredictedMotion> {
        if c.link() != Some(self.link) {
            return None;
        }
        self.shown.as_ref()
    }

    /// Remaining inputs are ordered by simulation tick, not arrival.
    pub fn pending_ticks(&self) -> impl Iterator<Item = u64> + '_ {
        self.history.keys().copied()
    }

    /// Retain the movement fields of a scheduled request before loss or
    /// retransmission. An equal retry cannot replay another jump.
    pub fn record(&mut self, c: &Connection, request: Request) -> io::Result<bool> {
        let Request::Play {
            link,
            tick,
            command,
            ..
        } = request
        else {
            return Err(invalid("expected player input"));
        };
        if c.link() != Some(self.link) || link != self.link || tick == 0 || tick == u64::MAX {
            return Err(invalid("invalid prediction input"));
        }
        if self.installed.is_some_and(|s| tick <= s) || tick <= self.discarded {
            return Ok(false);
        }
        let movement =
            MotionInput::from_command(command).map_err(|_| invalid("invalid movement"))?;
        if let Some(old) = self.history.get(&tick) {
            if *old != movement {
                return Err(invalid("conflicting prediction input"));
            }
            return Ok(false);
        }
        self.history.insert(tick, movement);
        if self.history.len() > HORIZON as usize {
            let (oldest, _) = self.history.pop_first().expect("bounded queue");
            self.discarded = oldest;
        }
        if self.shown.as_ref().is_some_and(|s| tick <= s.tick()) {
            self.dirty = true;
        }
        Ok(true)
    }

    /// Correct against the installed tick, then process later records by
    /// their actual sequence numbers, advancing one stationary gap as needed.
    /// Publish only once the entire prediction has valid local geometry.
    pub fn update(&mut self, c: &Connection, m: &Mirror, through: u64) -> io::Result<Correction> {
        if c.link() != Some(self.link) || !m.belongs_to(self.link) || through == u64::MAX {
            return Err(invalid("inactive prediction link or invalid tick"));
        }
        let seat = m
            .local()
            .ok_or_else(|| invalid("waiting for first state"))?;
        let installed = seat.tick;
        if self.installed.is_some_and(|t| t > installed) {
            return Err(invalid("older prediction anchor"));
        }
        let previous = self.shown.as_ref();
        let requested = through.max(installed);
        let waiting = installed < self.discarded || requested - installed > HORIZON;
        if previous.is_some_and(|p| requested < p.tick()) {
            return Err(invalid("prediction time reversed"));
        }
        let fresh = self.installed != Some(installed);
        let rebuild = waiting || self.dirty || fresh;
        if !rebuild && let (Some(t), Some(p)) = (self.stopped_at, previous) {
            return Ok(Correction {
                installed,
                through: t,
                displayed: p.tick(),
                simulated: 0,
                displacement: None,
                waiting: true,
            });
        }
        let mut pose = match previous {
            // Exhausting the history must not snap the camera back to
            // an older position. Hold until the next complete authority.
            Some(p) if !rebuild || (waiting && p.tick() > installed) => p.clone(),
            _ => seat.motion(),
        };
        let start = pose.tick();
        let delta = |pose: &PredictedMotion| {
            previous.filter(|p| p.tick() == pose.tick()).map(|p| {
                std::array::from_fn(|i| pose.player().position[i] - p.player().position[i])
            })
        };
        // An overdue request may still replace the last displayed turn
        // with its exact authoritative counterpart. Report that change
        // once. Holding a later turn is not a correction at this time.
        let mut displacement = if rebuild && (!waiting || (fresh && start == installed)) {
            delta(&pose)
        } else {
            None
        };
        let end = if waiting { start } else { requested };
        while pose.tick() < end && !pose.waiting_for_inventory() {
            let tick = pose.tick() + 1;
            let sample = self.history.get(&tick).copied().flatten();
            let player = pose.player();
            let region = self
                .regions
                .as_mut()
                .map(|s| s.prepare(player.position, player.velocity))
                .transpose()
                .map_err(|e| crate::regions::at_tick(tick, e))?;
            pose.advance(tick, sample, &self.base, self.map.as_ref(), region)
                .map_err(|_| invalid("invalid prediction step"))?;
            if rebuild && displacement.is_none() {
                displacement = delta(&pose);
            }
        }
        let simulated = pose.tick() - start;
        let through = if waiting { installed } else { pose.tick() };
        let blocked = pose.waiting_for_inventory();
        let hold = previous.is_some_and(|p| p.tick() > through);
        self.stopped_at = (hold && blocked && !waiting).then_some(through);
        let displayed = if let Some(p) = previous.filter(|_| hold) {
            p.tick()
        } else {
            self.shown = Some(pose);
            through
        };
        self.dirty = waiting;
        self.installed = Some(installed);
        while self
            .history
            .first_key_value()
            .is_some_and(|(&t, _)| t <= installed)
        {
            self.history.pop_first();
        }
        Ok(Correction {
            installed,
            through,
            displayed,
            simulated,
            displacement,
            waiting: waiting || blocked,
        })
    }
    pub fn finish(&mut self) -> io::Result<()> {
        if let Some(regions) = &mut self.regions {
            regions.finish()?;
        }
        Ok(())
    }
}
