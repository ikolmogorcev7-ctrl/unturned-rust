//! The local connection advances on its own 60 Hz clock. Presentation
//! keeps a whole immutable image for as long as it needs and submits input
//! against the one it actually displayed. No socket or region work runs
//! with the window's lock held.
mod input;
#[cfg(test)]
mod tests;
use super::{Correction, Delivery, LocalPlayer, Participant, SeatImage};
use input::Inputs;
use native_engine::simulation::{Command, PredictedMotion, clock};
use std::{
    io,
    num::NonZeroU64,
    sync::{Arc, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::Instant,
};

/// At most one fifth of a second of Leave retries on the normal pump.
/// Failure to receive Closed does not make an old connection reusable.
const LEAVE_TICKS: u64 = 12;

/// The prediction contains no speculative inventory edits. For an
/// unverified map the renderer uses image.local().player directly.
pub struct Frame {
    pub image: SeatImage,
    pub motion: Option<PredictedMotion>,
    /// Only the latest projection. Rendering can miss or repeat a frame.
    /// Use corrections for counts across the lifetime of the connection.
    pub correction: Option<Correction>,
    pub corrections: Corrections,
    pub host_tick: u64,
    pub submitted: Option<u64>,
    pub delivery: Delivery,
}

#[derive(Clone)]
pub enum Status {
    Loading {
        host_tick: Option<u64>,
        installed: Option<u64>,
    },
    Playing(Arc<Frame>),
    Closed(End),
    Failed(Arc<str>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Closed,
    TimedOut,
    LeaveUnconfirmed,
}

/// Updated once per projection in the connection, outside the UI.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corrections {
    pub count: u64,
    pub max_distance: f32,
}
impl Corrections {
    fn record(&mut self, step: Option<Correction>) {
        if let Some([x, y, z]) = step.and_then(|c| c.displacement) {
            let distance = x.hypot(y).hypot(z);
            if distance > 0. {
                self.count += 1;
                self.max_distance = self.max_distance.max(distance);
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub corrections: Corrections,
    pub end: End,
    pub delivery: Delivery,
    pub polls: u64,
    pub max_interval: u64,
}

struct Shared {
    status: Status,
    input: Inputs,
    stop: bool,
    input_since: u64,
}

impl Shared {
    fn new() -> Self {
        Self {
            status: Status::Loading {
                host_tick: None,
                installed: None,
            },
            input: Inputs::default(),
            stop: false,
            input_since: 0,
        }
    }

    fn submit(&mut self, shown: &SeatImage, cmd: Command, now: u64) -> io::Result<()> {
        match &self.status {
            Status::Playing(frame)
                if !self.stop
                    && frame.image.link() == shown.link()
                    && shown.local().tick <= frame.image.local().tick =>
            {
                if !cmd.valid_explicit() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "invalid window command",
                    ));
                }
                // Ordinary controls only come from a displayed living
                // player. An old Enter can never erase a new jump.
                let alive = frame.image.local().life.alive();
                if shown.local().tick < self.input_since
                    || shown.respawned_at() != frame.image.respawned_at()
                    || alive != shown.local().life.alive()
                    || cmd.respawn == alive
                {
                    return Ok(());
                }
                self.input.submit(now, shown, cmd)
            }
            _ => Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "input outside the displayed connection",
            )),
        }
    }

    fn new_life(
        &self,
        next: &native_engine::simulation::LocalSeat,
        at: Option<NonZeroU64>,
    ) -> bool {
        matches!(&self.status,Status::Playing(old) if
            old.image.respawned_at()!=at || old.image.local().life.alive()!=next.life.alive())
    }

    fn next(
        &mut self,
        planned: u64,
        now: u64,
        seat: &native_engine::simulation::LocalSeat,
        respawned_at: Option<NonZeroU64>,
    ) -> Command {
        // Even a ready worker can be preempted after choosing dates.
        // Preserve the unsent queue if the minimum two-turn lead can
        // have elapsed. Already assigned requests keep their old dates.
        if self.input.plan_at(now).saturating_sub(planned) > 1 {
            return Command::pause_input(false);
        }
        // Poll receives the new seat before the new picture is published.
        // Do not hand old input to that very first command either.
        if self.new_life(seat, respawned_at) {
            self.input = Inputs::default();
        }
        self.input.next(now)
    }

    fn publish(&mut self, status: Status) -> Status {
        if let Status::Playing(frame) = &status
            && self.new_life(frame.image.local(), frame.image.respawned_at())
        {
            self.input_since = frame.image.local().tick;
            self.input = Inputs::default();
        }
        std::mem::replace(&mut self.status, status)
    }

    fn frame(p: &Participant, correction: Option<Correction>, corrections: Corrections) -> Status {
        if !p.ready_for_input() {
            return Status::Loading {
                host_tick: p.host_tick(),
                installed: p.mirror().and_then(|m| m.local()).map(|s| s.tick),
            };
        }
        let image = p.mirror().and_then(|m| m.snapshot()).expect("ready state");
        Status::Playing(Arc::new(Frame {
            image,
            motion: p.shown().cloned(),
            correction,
            corrections,
            host_tick: p.host_tick().expect("ready clock"),
            submitted: p.last_command(),
            delivery: p.delivery(),
        }))
    }
}

type Bridge = Arc<Mutex<Shared>>;
fn lock(bridge: &Bridge) -> MutexGuard<'_, Shared> {
    bridge.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct WindowLink {
    bridge: Bridge,
    worker: Option<JoinHandle<io::Result<Report>>>,
    start: Instant,
}

impl WindowLink {
    /// Move a fresh connection into its only owner. A new attempt, even
    /// on the same pair of UDP ports, has its own queue and frame.
    pub fn start(mut local: LocalPlayer) -> io::Result<Self> {
        if local.participant().started() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "window requires a fresh local player",
            ));
        }
        let start = Instant::now();
        let bridge = Arc::new(Mutex::new(Shared::new()));
        let peer = Arc::clone(&bridge);
        let worker = thread::Builder::new()
            .name("local-player".into())
            .spawn(move || {
                let outcome = run(&peer, &mut local, start);
                let result = match (outcome, local.finish()) {
                    (Ok(report), Ok(())) => Ok(report),
                    (Err(e), Ok(())) | (Ok(_), Err(e)) => Err(e),
                    (Err(main), Err(close)) => Err(io::Error::new(
                        main.kind(),
                        format!("{main}, finishing regions: {close}"),
                    )),
                };
                let status = match &result {
                    Ok(report) => Status::Closed(report.end),
                    Err(e) => Status::Failed(e.to_string().into()),
                };
                let mut s = lock(&peer);
                s.status = status;
                s.input = Inputs::default();
                result
            })?;
        Ok(Self {
            bridge,
            worker: Some(worker),
            start,
        })
    }

    pub fn status(&self) -> Status {
        let result = lock(&self.bridge).status.clone();
        if matches!(result, Status::Playing(_) | Status::Loading { .. })
            && self.worker.as_ref().is_some_and(JoinHandle::is_finished)
        {
            // Recheck because the worker may have finished between reads.
            return match &lock(&self.bridge).status {
                Status::Playing(_) | Status::Loading { .. } => {
                    Status::Failed("local player worker stopped".into())
                }
                s => s.clone(),
            };
        }
        result
    }

    /// Call on the window thread with the last image it presented.
    /// Input is accepted for scheduling. Only the server can confirm
    /// that a queued pickup or other action succeeded.
    pub fn submit(&self, shown: &SeatImage, cmd: Command) -> io::Result<()> {
        lock(&self.bridge).submit(shown, cmd, elapsed(self.start))
    }

    /// Called even if the UI has stopped drawing. No key from the old
    /// focus can reach a later turn that has not already been sent.
    pub fn cancel(&self) {
        lock(&self.bridge).input.cancel(elapsed(self.start));
    }

    pub fn finish(mut self) -> io::Result<Report> {
        self.join()
    }
    fn join(&mut self) -> io::Result<Report> {
        let worker = self.worker.take().expect("worker is joined once");
        lock(&self.bridge).stop = true;
        worker
            .join()
            .map_err(|_| io::Error::other("local player worker stopped"))?
    }
}

impl Drop for WindowLink {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.join();
        }
    }
}

fn elapsed(start: Instant) -> u64 {
    // The full elapsed duration matters after a stall. Do not spend one
    // old send budget for each missed deadline.
    let d = start.elapsed();
    d.as_secs() * u64::from(native_engine::FIXED_HZ)
        + u64::from(
            clock::due(
                std::time::Duration::from_nanos(u64::from(d.subsec_nanos())),
                0,
                u32::MAX,
            )
            .steps,
        )
}

fn run(shared: &Bridge, local: &mut LocalPlayer, start: Instant) -> io::Result<Report> {
    let mut last = None;
    let mut leaving = None;
    let mut polls = 0;
    let mut max_interval = 0;
    let mut corrections = Corrections::default();
    let end = loop {
        let now = elapsed(start);
        if last == Some(now) {
            // Sleep against absolute deadlines, without changing the
            // process timer resolution or busy-waiting on the render thread.
            thread::sleep(clock::deadline(now + 1).saturating_sub(start.elapsed()));
            continue;
        }
        local.poll()?;
        // Receiving and assembling a large image can itself take time.
        // Re-read the clock *after* polling, before scheduling new input.
        let now = lock(shared).input.plan_at(elapsed(start));
        if let Some(t) = last.replace(now) {
            max_interval = max_interval.max(now - t);
        }
        polls += 1;
        if leaving.is_none() && lock(shared).stop {
            local.leave();
            leaving = Some(now);
        }
        if local.participant().closed() {
            break End::Closed;
        }
        if leaving.is_some_and(|t| now - t >= LEAVE_TICKS) {
            break End::LeaveUnconfirmed;
        }
        // The life marker and the input seat both come from the image
        // installed by this poll, even before publication to the window.
        let at = local.participant().mirror().and_then(|m| m.respawned_at());
        local.dispatch(now, |_, seat| {
            lock(shared).next(now, elapsed(start), seat, at)
        })?;
        if local.participant().timed_out() {
            break End::TimedOut;
        }
        if leaving.is_none() {
            let correction = local.project()?;
            corrections.record(correction);
            let frame = Shared::frame(local.participant(), correction, corrections);
            let previous = lock(shared).publish(frame);
            drop(previous);
        }
    };
    Ok(Report {
        end,
        delivery: local.participant().delivery(),
        polls,
        max_interval,
        corrections,
    })
}
