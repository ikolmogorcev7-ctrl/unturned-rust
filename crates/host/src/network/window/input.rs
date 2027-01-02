//! Only the latest continuous controls survive when the window samples
//! faster than the connection. Preserve clicks and one-shot operations
//! until a turn is actually available. A queued command owns its hand,
//! direction and item revision, never a borrow of a later image.
use super::SeatImage;
use native_engine::{
    inventory::ItemId,
    simulation::{Command, Presses},
};
use std::{collections::VecDeque, io};

/// Pending actions only. Pointer motion, movement and steady holds need
/// a single slot even if received at many times the simulation frequency.
const LIMIT: usize = 32;
/// If the UI itself stalls, do not renew an old physical hold indefinitely.
/// Normal focus loss is explicit and takes precedence over this fallback.
const STALE: u64 = native_engine::FIXED_HZ as u64 / 2;

#[derive(Default)]
pub(super) struct Inputs {
    latest: Option<Command>,
    edges: VecDeque<Command>,
    updated: Option<u64>,
    cancelled: bool,
}

fn invalid(s: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, s)
}

fn held(c: Command, hand: Option<ItemId>) -> Command {
    Command {
        axes: c.axes,
        yaw: c.yaw,
        pitch: c.pitch,
        lean: c.lean,
        third_person: c.third_person,
        shoulder: c.shoulder,
        stance: c.stance,
        sprint: c.sprint,
        primary: c.primary,
        secondary: c.secondary,
        presses: Some(Presses {
            hand,
            ..Default::default()
        }),
        ..Default::default()
    }
}

impl Inputs {
    // The local UI and worker use the same monotone clock. A callback
    // observed while polling can be newer than the start of the poll.
    pub(super) fn plan_at(&self, now: u64) -> u64 {
        now.max(self.updated.unwrap_or_default())
    }
    pub(super) fn cancel(&mut self, now: u64) {
        *self = Self {
            cancelled: true,
            updated: Some(now),
            ..Default::default()
        };
    }

    // No clock date has been assigned to any entry here. Finish an
    // old hold at its first pending sample, even across intervening
    // slot selections or a newly displayed hand. Never rewrite a
    // command already submitted to the transport.
    fn release_targets(&self, releasing: [bool; 2]) -> [Option<usize>; 2] {
        let mut stop = [None; 2];
        if releasing == [false; 2] {
            return stop;
        }
        for (i, c) in self.edges.iter().enumerate().rev() {
            if releasing[0] && c.primary {
                stop[0] = Some(i);
            }
            if releasing[1] && c.secondary {
                stop[1] = Some(i);
            }
        }
        stop
    }

    fn release_at(&mut self, stop: [Option<usize>; 2]) {
        if stop == [None; 2] {
            return;
        }
        for (i, c) in self.edges.iter_mut().enumerate() {
            if let Some(p) = &mut c.presses {
                if let Some(at) = stop[0] {
                    p.primary_released |= i == at;
                    c.primary = false;
                }
                if let Some(at) = stop[1] {
                    p.secondary_released |= i == at;
                    c.secondary = false;
                }
            }
        }
    }

    // A missing UI update means we no longer have a physical hold.
    // It is not a loss-of-focus event. Keep taps and actions already
    // submitted, but stop stale movement even if the worker has also
    // been stalled and the UI is the first caller after the pause.
    fn release_stale(&mut self, now: u64) {
        if self.updated.is_none_or(|at| now.saturating_sub(at) < STALE) {
            return;
        }
        self.updated = None;
        self.latest = None;
        self.release_at(self.release_targets([true, true]));
        for cmd in &mut self.edges {
            if let Some(p) = cmd.presses.as_mut() {
                cmd.axes = [0, 0];
                cmd.sprint = false;
                // Keep the aim of a directional command, not the
                // physical lean on an unrelated pending operation.
                if !p.secondary && cmd.ground.is_none() && cmd.ladder_target.is_none() {
                    cmd.lean = None;
                }
            }
        }
    }

    /// Called only on the UI side. Freeze the displayed instance even
    /// when the network already knows about a newer selection.
    pub(super) fn submit(
        &mut self,
        now: u64,
        shown: &SeatImage,
        mut cmd: Command,
    ) -> io::Result<()> {
        if self.updated.is_some_and(|t| t > now) || cmd.keep_pose || !cmd.valid_explicit() {
            return Err(invalid("invalid window input"));
        }
        // The user may still see a valid older frame. Check that the
        // request names that appearance, never one from a later callback.
        let actor = shown.local().actor();
        let revision = actor.state.gameplay_revision();
        if cmd.inventory.is_some_and(|e| e.revision != revision)
            || cmd
                .control
                .is_some_and(|(r, request)| r != revision || !actor.matches_hand(request))
            || cmd.ground.is_some_and(|r| r.revision != revision)
        {
            return Err(invalid("input does not match the displayed inventory"));
        }
        if let Some(request) = cmd.ground
            && let native_engine::ground::GroundAction::Take { target, .. } = request.action
            && shown
                .ground()
                .get(&request.id)
                .is_none_or(|body| body.take(revision, target) != request)
        {
            return Err(invalid("pickup does not match the displayed item"));
        }
        // Filter before queuing. Waiting for the next command date
        // must not make an early digit valid. Preserve movement and edges.
        cmd.filter_equipment_input(actor);
        self.release_stale(now);
        let hand = actor.held();
        if cmd.respawn {
            self.edges.clear();
            self.edges.push_back(cmd);
            self.latest = None;
            self.updated = Some(now);
            return Ok(());
        }
        let p = cmd.presses.as_mut().expect("explicit non-respawn command");
        if p.cancel {
            self.cancel(now);
            return Ok(());
        }
        if p.hand.is_some() && p.hand != hand {
            return Err(invalid("input targets a different displayed hand"));
        }
        p.hand = hand;
        // A cursor release can restore a pressed physical button.
        // Steady levels alone never click a newly equipped item.
        let previous = self.latest.unwrap_or_default();
        p.primary |= !previous.primary && cmd.primary;
        p.secondary |= !previous.secondary && cmd.secondary;
        p.primary_released |= previous.primary && !cmd.primary;
        p.secondary_released |= previous.secondary && !cmd.secondary;
        let releasing = [
            previous.primary && (!cmd.primary || p.primary),
            previous.secondary && (!cmd.secondary || p.secondary),
        ];
        let stop = self.release_targets(releasing);
        // Keep both edges of an unassigned tap on its original hand.
        // End high after releasing an existing level means that the
        // sole up edge is already on the older sample. A second tap
        // ending low has a release of its own.
        if stop[0].is_some() && (!p.primary || cmd.primary) {
            p.primary_released = false;
        }
        if stop[1].is_some() && (!p.secondary || cmd.secondary) {
            p.secondary_released = false;
        }
        let levels = held(cmd, hand);
        if cmd != levels && self.edges.len() == LIMIT {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "window actions pending",
            ));
        }
        // Only mutate the queue after admission. The caller can retry
        // a rejected sample without having changed a previous press.
        self.release_at(stop);
        if cmd != levels {
            self.edges.push_back(cmd);
        }
        self.latest = Some(levels);
        self.updated = Some(now);
        Ok(())
    }

    /// Called by the connection, once per *new* scheduled turn. Retries
    /// bypass this queue and send the originally encoded command.
    pub(super) fn next(&mut self, now: u64) -> Command {
        self.release_stale(now);
        if std::mem::take(&mut self.cancelled) {
            return Command::pause_input(true);
        }
        self.edges
            .pop_front()
            .or(self.latest)
            .unwrap_or_else(|| Command::pause_input(false))
    }
}
