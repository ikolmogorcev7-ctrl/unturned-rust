//! One local connection. The game loop supplies elapsed 60 Hz ticks
//! independently of presentation and a command for each scheduled turn.
//! Datagrams can be passed through a controlled queue or an actual socket.
use super::{
    Change, Connection, Contract, Correction, Link, Mirror, Prediction, Progress, Receipt, Refusal,
    Reply, Request,
};
use crate::{
    protocol::{DATAGRAM, WINDOW},
    save::read_bounded,
};
use native_engine::{
    inventory::actor::Scenario,
    simulation::{Command, LocalSeat, PlayerId, PredictedMotion},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    path::Path,
    sync::Arc,
};

mod schedule;
use schedule::Schedule;

const PARTS: usize = WINDOW + 4;
const RETRY_DELAY: u64 = 3;
/// Wall-clock ticks of the local pump, independent of host simulation
/// dates. A fresh handshake or a strictly newer clock extends the wait.
const SILENCE: u64 = 180;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dispatch {
    pub controls: usize,
    pub inputs: usize,
    pub retries: usize,
    pub parts: usize,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Delivery {
    pub installed: u64,
    pub first: Option<u64>,
    pub accepted: u64,
    pub duplicate: u64,
    pub late: u64,
    pub early: u64,
}

pub struct Participant {
    scenario: Arc<Scenario>,
    regions: Option<std::path::PathBuf>,
    connection: Connection,
    mirror: Option<Mirror>,
    motion: Option<Prediction>,
    /// Confirmed receipt only removes a packet from transport retries.
    /// Prediction retains that turn until an installed image covers it.
    pending: BTreeMap<u64, Request>,
    pulls: VecDeque<(u64, u16)>,
    last_dispatch: Option<u64>,
    last_progress: Option<u64>,
    timed_out: bool,
    last_command: Option<u64>,
    schedule: Schedule,
    delivery: Delivery,
    ready: bool,
}

fn invalid(text: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, text)
}

impl Participant {
    pub fn new(
        player: PlayerId,
        scenario: Arc<Scenario>,
        index: Option<&Path>,
    ) -> io::Result<Self> {
        let rules = scenario
            .rules()
            .source_sha256()
            .ok_or_else(|| invalid("missing rules identity"))?;
        let regions = index
            .map(|p| read_bounded(p, 1 << 20))
            .transpose()?
            .map(|b| Sha256::digest(b).into());
        let connection = Connection::new(player, Contract::new(rules, regions))?;
        Ok(Self {
            scenario,
            regions: index.map(Path::to_owned),
            connection,
            mirror: None,
            motion: None,
            pending: BTreeMap::new(),
            pulls: VecDeque::new(),
            last_dispatch: None,
            last_progress: None,
            timed_out: false,
            last_command: None,
            schedule: Schedule::default(),
            delivery: Delivery::default(),
            ready: false,
        })
    }
    pub(super) fn started(&self) -> bool {
        self.last_dispatch.is_some() || self.closed() || self.link().is_some()
    }
    pub fn link(&self) -> Option<Link> {
        self.connection.link()
    }
    pub fn host_tick(&self) -> Option<u64> {
        self.connection.host_tick()
    }
    pub fn mirror(&self) -> Option<&Mirror> {
        self.link().and(self.mirror.as_ref())
    }
    /// The mirror may already have an old baseline while the client
    /// is still loading. Only a recent first image enables controls.
    pub fn ready_for_input(&self) -> bool {
        self.ready && self.link().is_some()
    }
    pub fn shown(&self) -> Option<&PredictedMotion> {
        self.motion.as_ref()?.shown(&self.connection)
    }
    pub fn delivery(&self) -> Delivery {
        self.delivery
    }
    pub fn last_command(&self) -> Option<u64> {
        self.last_command
    }
    pub fn timed_out(&self) -> bool {
        self.timed_out
    }
    pub fn closed(&self) -> bool {
        self.link().is_none() && self.connection.handshake().is_none()
    }

    /// Request termination. Keep retrying Leave until Closed or until
    /// the window's bounded shutdown deadline. A new attempt starts empty.
    pub fn leave(&mut self) {
        self.connection.leave();
        self.pending.clear();
        self.pulls.clear();
    }

    pub fn receive(&mut self, bytes: &[u8]) -> io::Result<Progress> {
        if self.closed() {
            return Ok(Progress::Unchanged);
        }
        let clock = self.host_tick();
        let update = if let Some(view) = &mut self.mirror {
            view.receive(&mut self.connection, bytes)?
        } else if bytes.first() == Some(&b'+') {
            return Ok(Progress::Unchanged);
        } else {
            let reply = Reply::decode(bytes).ok_or_else(|| invalid("invalid handshake reply"))?;
            Progress::Control(self.connection.receive(reply))
        };
        if self.host_tick() > clock || matches!(update, Progress::Control(Change::Offered)) {
            self.last_progress = self.last_dispatch;
        }
        match &update {
            Progress::Control(Change::Joined { .. }) => {
                let mirror = Mirror::new(&mut self.connection, Arc::clone(&self.scenario))?;
                if self.connection.supports_prediction() {
                    self.motion = Some(Prediction::new(
                        &self.connection,
                        &mirror,
                        self.regions.as_deref(),
                    )?);
                }
                self.mirror = Some(mirror);
            }
            Progress::Control(Change::Refused(reason)) if *reason != Refusal::Busy => {
                return Err(io::Error::other(format!("local seat refused: {reason:?}")));
            }
            Progress::Control(Change::Time { sample, .. }) => {
                self.schedule.answer(*sample, self.last_dispatch);
            }
            Progress::Control(Change::Receipt { tick, result }) => {
                if self.pending.contains_key(tick) {
                    match result {
                        Receipt::Accepted => self.delivery.accepted += 1,
                        Receipt::Duplicate => self.delivery.duplicate += 1,
                        Receipt::Late => self.delivery.late += 1,
                        Receipt::Early => self.delivery.early += 1,
                        Receipt::Invalid | Receipt::Conflict => {
                            return Err(io::Error::other(format!(
                                "local command {tick}: {result:?}"
                            )));
                        }
                    }
                    if *result != Receipt::Early {
                        self.pending.remove(tick);
                    }
                }
            }
            Progress::Installed(s) => {
                self.delivery.installed += 1;
                self.delivery.first.get_or_insert(s.tick);
                self.ready |= self
                    .host_tick()
                    .is_some_and(|clock| super::prediction::ready_for_input(clock, s.tick));
                self.pulls.clear();
            }
            _ => {}
        }
        Ok(update)
    }

    /// The clock here is the caller's monotone tick, unrelated to the
    /// simulated command number. Never multiply a send budget by frame rate.
    pub fn dispatch(
        &mut self,
        now: u64,
        next: impl FnMut(u64, &LocalSeat) -> Command,
        mut send: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<Dispatch> {
        let mut count = Dispatch::default();
        if self.last_dispatch.is_some_and(|t| t > now) {
            return Err(invalid("reversed delivery clock"));
        }
        if self.last_dispatch == Some(now) {
            return Ok(count);
        }
        let elapsed = self.last_dispatch.map_or(1, |t| now - t);
        self.last_dispatch = Some(now);
        if self.closed() {
            return Ok(count);
        }
        if now - *self.last_progress.get_or_insert(now) >= SILENCE {
            self.timed_out = true;
            self.connection.expire();
            self.pending.clear();
            self.pulls.clear();
            self.ready = false;
            self.schedule = Schedule::default();
            self.last_command = None;
            self.mirror = None;
            if let Some(mut motion) = self.motion.take() {
                motion.finish()?;
            }
            return Ok(count);
        }
        let mut data = [0; DATAGRAM];
        if let Some(q) = self.connection.handshake() {
            let size = q.encode(&mut data)?;
            send(&data[..size])?;
            count.controls = 1;
            return Ok(count);
        }
        let Some(clock) = self.host_tick() else {
            return Ok(count);
        };
        let plan = self
            .schedule
            .observe(now, elapsed, clock, self.ready_for_input());
        if plan.is_none() {
            let link = self.link().ok_or_else(|| invalid("sync after departure"))?;
            let n = Request::Probe { link, sample: now }.encode(&mut data)?;
            send(&data[..n])?;
            count.controls = 1;
        }
        let prior = self.last_command;
        self.pending.retain(|t, _| *t > clock);
        // A probe blocks assigning a date to new input. It must not
        // delay a previously assigned command that can be retried now.
        if self.ready
            && let Some(plan) = plan
        {
            self.queue_commands(clock, plan, next)?;
        }
        for (&tick, q) in &self.pending {
            let retry = prior.is_some_and(|p| tick <= p);
            if retry && tick > clock.saturating_add(WINDOW as u64) {
                // A tentative last command at 15 Hz hasn't entered the
                // confirmed window yet. Don't resend it into a stopped host.
                continue;
            }
            let size = q.encode(&mut data)?;
            send(&data[..size])?;
            if retry {
                count.retries += 1;
            } else {
                count.inputs += 1;
            }
        }
        if count.controls == 0 {
            count.parts = self.request_parts(now, &mut data, send)?;
        }
        debug_assert!(
            count.inputs + count.retries + count.parts + count.controls <= 2 * WINDOW + 4
        );
        Ok(count)
    }

    fn queue_commands(
        &mut self,
        clock: u64,
        plan: schedule::Plan,
        mut next: impl FnMut(u64, &LocalSeat) -> Command,
    ) -> io::Result<()> {
        let seat = self
            .mirror
            .as_ref()
            .and_then(Mirror::local)
            .ok_or_else(|| invalid("missing input baseline"))?;
        for tick in plan.turns(clock, self.last_command, self.pending.len()) {
            let cmd = next(tick, seat);
            let request = self
                .connection
                .play(tick, cmd)
                .ok_or_else(|| invalid("bad explicit local input"))?;
            if let Some(motion) = &mut self.motion {
                motion.record(&self.connection, request)?;
            }
            self.pending.insert(tick, request);
            self.last_command = Some(tick);
        }

        Ok(())
    }

    fn request_parts(
        &mut self,
        now: u64,
        data: &mut [u8; DATAGRAM],
        mut send: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<usize> {
        let m = self
            .mirror
            .as_mut()
            .ok_or_else(|| invalid("missing state stream"))?;
        let mut count = 0;
        // Completed parts disappear from missing(). Avoid duplicating a
        // request while its response can still be in the local pipeline.
        self.pulls.retain(|&(t, _)| now - t < RETRY_DELAY);
        let mut selected = [0_u16; PARTS];
        for part in m
            .missing()
            .filter(|n| !self.pulls.iter().any(|(_, i)| n == i))
            .take(PARTS)
        {
            selected[count] = part;
            count += 1;
        }
        // The first reply announces the part count. The final missing
        // reply may be all that blocks installation. In either case,
        // waiting for the normal retry delay can expire a short lease.
        // Retry only one outstanding part and issue a *fresh* pull.
        if !self.ready
            && count == 0
            && let Some(part) = m.missing().next()
        {
            self.pulls.retain(|&(_, i)| i != part);
            selected[0] = part;
            count = 1;
        }
        for &part in &selected[..count] {
            let n = m.pull(&self.connection, part, data)?;
            send(&data[..n])?;
            self.pulls.push_back((now, part));
        }

        Ok(count)
    }

    /// Reconcile even when the renderer has not requested a fresh input.
    /// The installed state can overtake our last submitted command.
    pub fn project(&mut self) -> io::Result<Option<Correction>> {
        if !self.ready_for_input() {
            return Ok(None);
        }
        let Some(m) = &self.mirror else {
            return Ok(None);
        };
        let Some(p) = &mut self.motion else {
            return Ok(None);
        };
        // The first usable baseline can still be older than the reply
        // clock. Reproduce the actual gaps even before the first input.
        let through = self
            .last_command
            .or(self.connection.host_tick())
            .unwrap_or_default();
        p.update(&self.connection, m, through).map(Some)
    }
    pub fn finish(&mut self) -> io::Result<()> {
        if let Some(p) = &mut self.motion {
            p.finish()?;
        }
        Ok(())
    }
}
