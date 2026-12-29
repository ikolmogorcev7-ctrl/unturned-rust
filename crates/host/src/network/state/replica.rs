mod bindings;
mod rewards;
use super::{Connection, Ground, Header, Image, Link, Pull, Stamp, invalid, parts::Assembly};
use crate::{
    network::{Change, Reply},
    protocol::DATAGRAM,
};
use native_engine::{
    inventory::{ItemId, MAX_LOCAL_ITEMS, actor::Scenario},
    simulation::LocalSeat,
};
use std::{io, sync::Arc};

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

pub struct Mirror {
    scenario: Arc<Scenario>,
    accepted_flags: std::collections::BTreeSet<(u16, i16)>,
    link: Link,
    first_tick: u64,
    requests: u64,
    assembly: Option<Assembly>,
    installed: Option<Stamp>,
    local: Option<LocalSeat>,
    ground: Ground,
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
            scenario,
            accepted_flags,
            link,
            requests: 0,
            first_tick: c.host_tick().expect("confirmed link"),
            assembly: None,
            installed: None,
            local: None,
            ground: Ground::default(),
        })
    }
    pub fn local(&self) -> Option<&LocalSeat> {
        self.local.as_ref()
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
    ) -> io::Result<()> {
        let before = old.actor();
        let after = next.actor();
        let prior = before.state.gameplay_revision();
        let revision = after.state.gameplay_revision();
        if revision < prior
            || (revision == prior
                && (after.state.items() != before.state.items()
                    || !bindings::consistent(old, next)))
            || !self.valid_rewards(old, next, changed, revision - prior)
            || (old.ack != next.ack && next.ack.is_none_or(|(t, _, _)| t <= old.tick))
            || (before.last_binding() != after.last_binding()
                && after.last_binding().is_none_or(|a| a.0 <= old.tick))
        {
            return Err(invalid("inconsistent personal revision or receipt"));
        }
        // For unchanged carried items, their kinds were checked above
        // and check_ground excludes overlap. Do not build an index on
        // every movement update. Only a new revision can transfer IDs.
        let (previous, current) = if revision == prior {
            (&[][..], &[][..])
        } else {
            (before.state.items(), after.state.items())
        };
        let carried: std::collections::BTreeMap<_, _> =
            previous.iter().map(|i| (i.id, i.kind)).collect();
        let visible = changed.iter().map(|item| (item.pose.id, item.pose.kind));
        let own = current.iter().map(|i| (i.id, i.kind));
        for (id, kind) in visible.chain(own) {
            let former = carried
                .get(&id)
                .copied()
                .or_else(|| self.ground.get(&id).map(|item| item.pose.kind));
            if former.is_some_and(|previous| previous != kind) {
                return Err(invalid("item kind changed for an existing instance"));
            }
        }
        Ok(())
    }

    fn install(&mut self, stamp: Stamp, image: Image) -> io::Result<Applied> {
        let Image {
            base,
            personal,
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
        if let Some(old) = &self.local {
            self.check_continuity(old, &next, &changed)?;
        }
        // Never edit the displayed subset until its replacement is complete.
        // Idle scenes need no copy. The private pose can still change cells.
        let mut replacement = None;
        let mut updated = Vec::with_capacity(changed.len());
        if !changed.is_empty() || !removed.is_empty() {
            let mut candidate = self.ground.clone();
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
        let tick = next.tick;
        if let Some(ground) = replacement {
            self.ground = ground;
        }
        self.local = Some(next);
        self.installed = Some(stamp);
        Ok(Applied {
            tick,
            full: base.is_none(),
            changed: updated,
            removed,
        })
    }
}
