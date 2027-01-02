mod addresses;
use super::shortcuts::{Changes, History};
mod bindings;
mod consumption;
mod panel;
mod rewards;
mod transfers;
use super::{Connection, Ground, Header, Image, Link, Pull, Stamp, invalid, parts::Assembly};
use crate::{
    network::{Change, Reply},
    protocol::DATAGRAM,
};
use native_engine::{
    inventory::{Item, ItemId, MAX_LOCAL_ITEMS, actor::Scenario},
    simulation::LocalSeat,
};
pub use panel::{PanelFeed, PanelHistory, PanelState};
use std::{
    io,
    num::NonZeroU64,
    sync::{Arc, Weak},
};

/// IDs relative to the actual ground image which the caller rendered.
/// Movement is a position update, never proof of a new pickup or a cue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroundChanges<'a> {
    pub changed: &'a [ItemId],
    pub removed: &'a [ItemId],
}

// Keep the identity of the base, not the old map or an unbounded
// sequence of the snapshots which preceded it.
struct GroundDelta {
    base: Weak<Ground>,
    changed: Vec<ItemId>,
    removed: Vec<ItemId>,
}

/// Membership and pose notifications are not sound or inventory commands.
#[derive(Debug, PartialEq, Eq)]
pub struct Applied {
    pub tick: u64,
    pub full: bool,
    pub changed: Vec<ItemId>,
    pub removed: Vec<ItemId>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Progress {
    Control(Change),
    /// Incomplete, duplicate, or belonging to a previous connection.
    Unchanged,
    Installed(Applied),
}

/// One atomic, immutable view for this connection. The input driver can
/// update the next state without taking the render thread's lock. A frozen
/// snapshot keeps its own items and cannot refer to a newer carried layout.
#[derive(Clone)]
pub struct SeatImage {
    seat: Arc<LocalSeat>,
    ground: Arc<Ground>,
    delta: Option<Arc<GroundDelta>>,
    shortcuts: Arc<History>,
    effects: Arc<super::feedback::Log>,
    doses: u64,
    respawned_at: Option<NonZeroU64>,
    link: Link,
}

impl SeatImage {
    /// Only meaningful within the same connection. No active link
    /// is carried across a group restore.
    pub fn respawned_at(&self) -> Option<NonZeroU64> {
        self.respawned_at
    }
    pub fn local(&self) -> &LocalSeat {
        &self.seat
    }
    pub fn ground(&self) -> &Ground {
        &self.ground
    }
    /// None requires rebuilding from ground(). A skipped personal
    /// update is harmless. Skipping two distinct replacements is not.
    pub fn ground_changes_since(&self, before: &Self) -> Option<GroundChanges<'_>> {
        if self.link != before.link || self.seat.tick < before.seat.tick {
            return None;
        }
        if Arc::ptr_eq(&self.ground, &before.ground) {
            return Some(GroundChanges {
                changed: &[],
                removed: &[],
            });
        }
        let delta = self.delta.as_ref()?;
        delta
            .base
            .ptr_eq(&Arc::downgrade(&before.ground))
            .then_some(GroundChanges {
                changed: &delta.changed,
                removed: &delta.removed,
            })
    }

    pub fn link(&self) -> Link {
        self.link
    }
    pub fn vision(
        &self,
        sequence: &native_engine::simulation::vision::VisionSequence,
    ) -> native_engine::simulation::vision::VisionInput {
        sequence
            .at(self.doses, self.seat.life.vision())
            .expect("validated active vision count")
    }
}

pub struct Mirror {
    scenario: Arc<Scenario>,
    accepted_flags: std::collections::BTreeSet<(u16, i16)>,
    storage: addresses::Storage,
    link: Link,
    joined_at: u64,
    first_tick: u64,
    requests: u64,
    assembly: Option<Assembly>,
    installed: Option<Stamp>,
    local: Option<Arc<LocalSeat>>,
    ground: Arc<Ground>,
    delta: Option<Arc<GroundDelta>>,
    shortcuts: Arc<History>,
    effects: Arc<super::feedback::Log>,
    doses: u64,
    respawned_at: Option<NonZeroU64>,
}

impl Mirror {
    pub(in crate::network) fn belongs_to(&self, link: Link) -> bool {
        self.link == link
    }
    pub(in crate::network) fn scenario(&self) -> &Scenario {
        &self.scenario
    }
    /// Start empty even if this seat had another connection in the same
    /// host tick. The first accepted image must contain a complete set.
    /// Attach once. Keep this mirror across display changes. If its
    /// baseline is lost, leave and join again with a fresh connection.
    pub fn new(c: &mut Connection, scenario: Arc<Scenario>) -> io::Result<Self> {
        let link = c.claim_mirror(scenario.rules().source_sha256())?;
        let accepted_flags = rewards::catalog(&scenario);
        Ok(Self {
            storage: addresses::Storage::from_rules(&scenario),
            scenario,
            accepted_flags,
            link,
            requests: 0,
            joined_at: c.joined_at.expect("confirmed link"),
            first_tick: c.host_tick().expect("confirmed link"),
            assembly: None,
            installed: None,
            local: None,
            ground: Arc::default(),
            delta: None,
            shortcuts: Arc::default(),
            effects: Arc::default(),
            doses: 0,
            respawned_at: None,
        })
    }
    pub(in crate::network) fn respawned_at(&self) -> Option<NonZeroU64> {
        self.respawned_at
    }
    pub fn local(&self) -> Option<&LocalSeat> {
        self.local.as_deref()
    }
    pub fn snapshot(&self) -> Option<SeatImage> {
        Some(SeatImage {
            seat: Arc::clone(self.local.as_ref()?),
            ground: Arc::clone(&self.ground),
            delta: self.delta.clone(),
            shortcuts: Arc::clone(&self.shortcuts),
            effects: Arc::clone(&self.effects),
            doses: self.doses,
            respawned_at: self.respawned_at,
            link: self.link,
        })
    }
    pub fn ground(&self) -> &Ground {
        &self.ground
    }

    /// Request in bounded groups. Only the first missing part is known
    /// before the first datagram for each new state.
    pub fn missing(&self) -> impl Iterator<Item = u16> + '_ {
        self.assembly
            .is_none()
            .then_some(0)
            .into_iter()
            .chain(self.assembly.iter().flat_map(Assembly::missing))
    }
    /// Repeating a pull after loss repeats the last complete stamp. It
    /// cannot acknowledge individual parts or advance an in-flight image.
    pub fn pull(
        &mut self,
        c: &Connection,
        part: u16,
        out: &mut [u8; DATAGRAM],
    ) -> io::Result<usize> {
        if c.link() != Some(self.link) {
            return Err(invalid("inactive state link"));
        }
        let request = self
            .requests
            .checked_add(1)
            .and_then(std::num::NonZeroU64::new)
            .ok_or_else(|| invalid("state requests exhausted"))?;
        let n = Pull {
            link: self.link,
            request,
            installed: self.installed,
            part,
        }
        .encode(out)?;
        self.requests = request.get();
        Ok(n)
    }

    pub fn receive(&mut self, c: &mut Connection, bytes: &[u8]) -> io::Result<Progress> {
        if bytes.first() != Some(&b'+') {
            if !c.owns(self.link) {
                return Ok(Progress::Unchanged);
            }
            let control = Reply::decode(bytes).ok_or_else(|| invalid("invalid state reply"))?;
            return Ok(Progress::Control(c.receive(control)));
        }
        if c.link() != Some(self.link) {
            return Ok(Progress::Unchanged);
        }
        let (header, payload) = Header::parse(bytes)?;
        if header.link != self.link {
            return Ok(Progress::Unchanged);
        }
        if header.host_tick < self.first_tick {
            return Err(invalid("state part predates connection"));
        }
        let previous = self.installed.map_or(0, |s| s.sequence);
        if header.stamp.sequence <= previous {
            return Ok(Progress::Unchanged);
        }
        if header.stamp.sequence - 1 != previous {
            return Err(invalid("missing state baseline"));
        }
        if self.assembly.is_none() {
            self.assembly = Some(Assembly::new(header)?);
        }
        match self
            .assembly
            .as_mut()
            .expect("started above")
            .append(header, payload)
        {
            Err(e) => {
                self.assembly = None;
                return Err(e);
            }
            Ok(false) => {
                c.observe_tick(header.host_tick);
                return Ok(Progress::Unchanged);
            }
            Ok(true) => {}
        }
        let bytes = self.assembly.take().expect("complete").finish()?;
        let image = Image::decode(&bytes, &self.ground)?;
        if image.personal.tick > header.host_tick {
            return Err(invalid("state from a future tick"));
        }
        let applied = self.install(header.stamp, image)?;
        c.respawned_at = self.respawned_at;
        c.observe_tick(header.host_tick);
        Ok(Progress::Installed(applied))
    }

    /// Only compare adjacent *installed* images of this connection. The
    /// owner and personal fields may change. The kind of an already known
    /// instance and the result of a completed input cannot change in place.
    fn check_continuity(
        &self,
        old: &LocalSeat,
        next: &LocalSeat,
        changed: &[super::VisibleItem],
        extra: u64,
        spawn: Option<NonZeroU64>,
    ) -> io::Result<Option<Item>> {
        let before = old.actor();
        let after = next.actor();
        let prior = before.state.gameplay_revision();
        let revision = after.state.gameplay_revision();
        if revision < prior
            || (revision == prior
                && (after.state.items() != before.state.items()
                    || !bindings::consistent(old, next)))
            || (old.ack != next.ack && next.ack.is_none_or(|(t, _, _)| t <= old.tick))
            || (before.last_binding() != after.last_binding()
                && after.last_binding().is_none_or(|a| a.0 <= old.tick))
        {
            return Err(invalid("inconsistent personal revision or receipt"));
        }
        // Use::blocks prevents releasing the active instance on the
        // very next turn. Its appearance date identifies that turn even
        // if the state arrives later. A subsequent drop remains legal.
        if let Some(active) = &before.using
            && let Ok(i) = changed.binary_search_by_key(&active.id(), |v| v.pose.id)
            && changed[i].appeared == old.tick + 1
        {
            return Err(invalid("released item was still in use"));
        }
        // For unchanged carried items, their kinds were checked above
        // and check_ground excludes overlap. Do not build an index on
        // every movement update. Only a new revision can transfer IDs.
        let (previous, current) = if revision == prior {
            (&[][..], &[][..])
        } else {
            (before.state.items(), after.state.items())
        };
        let missing = transfers::check(
            &self.ground,
            previous,
            current,
            changed,
            old.tick,
            next.tick,
        )?;
        let edits = revision - prior;
        if !self.valid_rewards(old, next, changed, edits, missing) {
            return Err(invalid("inconsistent consumption reward"));
        }
        if extra > edits {
            return Err(invalid("impossible vision change"));
        }
        let single = if edits == 1 && extra == 1 {
            Some(
                self.spent_vision_item(old, next, missing)
                    .ok_or_else(|| invalid("missing consumed vision item"))?,
            )
        } else {
            None
        };
        let valid = match spawn {
            Some(at) => next.life.vision_since_spawn(
                Some(&old.life),
                at.get() - old.tick - 1,
                extra,
                single,
            ),
            None => next.accepts_vision_since(old, extra, single),
        };
        if !valid {
            return Err(invalid("inconsistent vision timer"));
        }
        if edits == 1
            && let Some(spent) = missing
            && !self.valid_consumption(
                old,
                next,
                spent,
                changed,
                extra != 0 || before.flags.revision() != after.flags.revision(),
            )
        {
            return Err(invalid("inconsistent replacement after use"));
        }
        Ok(missing)
    }

    /// The one carried edit must remove a dose. A container, if any,
    /// is allocated under a new ID. A successful drop cannot be that use.
    fn spent_vision_item(
        &self,
        old: &LocalSeat,
        next: &LocalSeat,
        missing: Option<Item>,
    ) -> Option<(u8, u32)> {
        use native_engine::inventory::actor::ItemAction;
        if old.ack != next.ack && next.ack.is_some_and(|a| a.2) {
            return None;
        }
        match self.scenario.rules().get(missing?.kind)?.action? {
            ItemAction::Consume { effect, ticks, .. } if effect.vision > 0 => {
                Some((effect.vision, ticks))
            }
            _ => None,
        }
    }

    fn accepts_life(&self, next: &LocalSeat, at: Option<NonZeroU64>) -> bool {
        if at.is_some_and(|t| {
            t.get() <= self.joined_at
                || t.get() > next.tick
                || !next.life.valid_since_spawn(next.tick - t.get() + 1)
        }) {
            return false;
        }
        let Some(old) = self.local() else {
            return at.is_some()
                || next
                    .life
                    .clock_covers_connection(next.tick - self.joined_at);
        };
        if self.respawned_at != at {
            // A live seat needs at least one separate turn to die.
            return at.is_some_and(|t| t.get() > old.tick + u64::from(old.life.alive()));
        }
        next.life.continues_clock(&old.life, next.tick - old.tick)
    }

    fn install(&mut self, stamp: Stamp, image: Image) -> io::Result<Applied> {
        let Image {
            base,
            personal,
            respawned_at,
            doses,
            shortcuts,
            effects,
            changed,
            removed,
        } = image;
        if base != self.installed
            || personal.id != self.link.player
            || personal.tick < self.first_tick
            || self.local.as_ref().is_some_and(|s| s.tick >= personal.tick)
        {
            return Err(invalid("wrong owner, tick or baseline for state"));
        }
        if changed.len() > MAX_LOCAL_ITEMS
            || removed.len() > MAX_LOCAL_ITEMS
            || removed.windows(2).any(|p| p[0] >= p[1])
            || changed.windows(2).any(|p| p[0].pose.id >= p[1].pose.id)
        {
            return Err(invalid("invalid state change order"));
        }
        let next = personal
            .install(&self.scenario)
            .map_err(|_| invalid("invalid personal state"))?;
        if !self.accepts_life(&next, respawned_at) {
            return Err(invalid("inconsistent respawn turn"));
        }
        let doses = doses.map_or(0, std::num::NonZeroU64::get);
        let vision = next.life.vision();
        if doses > next.tick.saturating_add(1) || (doses == 0 && vision.remaining != 0) {
            return Err(invalid("invalid number of vision activations"));
        }
        let missing = if let Some(old) = &self.local {
            let extra = doses
                .checked_sub(self.doses)
                .ok_or_else(|| invalid("decreasing dose count"))?;
            let spawn = respawned_at.filter(|&t| Some(t) != self.respawned_at);
            self.check_continuity(old, &next, &changed, extra, spawn)?
        } else {
            let valid = match respawned_at {
                Some(at) => next
                    .life
                    .vision_since_spawn(None, at.get() - 1, doses, None),
                None => next.life.accepts_initial_vision(doses),
            };
            if !valid {
                return Err(invalid("invalid vision at first image"));
            }
            None
        };
        if !addresses::consistent(
            self.local.as_deref(),
            &next,
            &self.shortcuts,
            &self.storage,
            shortcuts.as_deref(),
            missing,
        ) {
            return Err(invalid("inconsistent shortcut updates"));
        }
        // Never edit the displayed subset until its replacement is complete.
        // Idle scenes need no copy. The private pose can still change cells.
        let mut replacement = None;
        let mut updated = Vec::with_capacity(changed.len());
        if !changed.is_empty() || !removed.is_empty() {
            let mut candidate = (*self.ground).clone();
            for id in &removed {
                if candidate.remove(id).is_none() {
                    return Err(invalid("unknown removal in state"));
                }
            }
            for item in changed {
                let id = item.pose.id;
                if removed.binary_search(&id).is_ok() || self.ground.get(&id) == Some(&item) {
                    return Err(invalid("inconsistent state change"));
                }
                updated.push(id);
                candidate.insert(id, item);
            }
            replacement = Some(candidate);
        }
        next.check_ground(replacement.as_ref().unwrap_or(&self.ground))
            .map_err(|_| invalid("invalid visible items"))?;
        self.effects.check(
            self.local.as_deref(),
            &next,
            &self.ground,
            replacement.as_ref().unwrap_or(&self.ground),
            effects.as_ref(),
            self.scenario.geometry().is_some(),
        )?;
        if let Some(add) = effects {
            Arc::make_mut(&mut self.effects).install(add);
        }
        let tick = next.tick;
        self.respawned_at = respawned_at;
        if let Some(ground) = replacement {
            self.delta = Some(Arc::new(GroundDelta {
                base: Arc::downgrade(&self.ground),
                changed: updated.clone(),
                removed: removed.clone(),
            }));
            self.ground = Arc::new(ground);
        }
        if shortcuts.is_some()
            || self.local.as_ref().is_none_or(|old| {
                old.actor().state.gameplay_revision() != next.actor().state.gameplay_revision()
            })
        {
            let history = Arc::make_mut(&mut self.shortcuts);
            if let Some(changes) = shortcuts {
                history.extend(changes);
            }
            history.observe(next.actor());
        }
        self.doses = doses;
        self.local = Some(Arc::new(next));
        self.installed = Some(stamp);
        Ok(Applied {
            tick,
            full: base.is_none(),
            changed: updated,
            removed,
        })
    }
}
