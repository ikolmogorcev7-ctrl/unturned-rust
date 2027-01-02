//! One held item drives hands, world, Inspect and emitters. The animation
//! clock is owned by the caller and never waits for a model.
use super::Model;
use crate::held_parts::{
    Action, Error, HeldItem, HeldPose,
    cache::{HeldLoader, Lease, Reply},
};
use native_engine::inventory::DefinitionId;
use std::collections::BTreeMap;
#[cfg(test)]
use std::path::PathBuf;
mod prefetch;

#[cfg(test)]
mod tests;

// Includes the index and shared dependencies. The installation bank and the
// renderer's immutable upload are outside this steady-state CPU budget.
const BUDGET: usize = 2 << 20;
type Id = DefinitionId;

pub(super) struct Residency {
    slots: BTreeMap<(Id, usize), Action>,
    loader: Result<HeldLoader, Error>,
    generation: String,
    desired: Option<Id>,
    // With a busy loader, None denotes the one initial Open command.
    pending: Option<Id>,
    predicting: bool,
    hints: prefetch::Hints,
    active: Option<Lease>,
    failed: Option<Error>,
    terminal: Option<Error>,
    #[cfg(test)]
    stats: crate::held_parts::cache::Stats,
}

impl Residency {
    pub(super) fn installed(
        seed: crate::held_parts::cache::Seed,
        generation: String,
        slots: BTreeMap<(Id, usize), Action>,
    ) -> Result<Self, Error> {
        let io = HeldLoader::from_install(seed, BUDGET)?;
        Ok(Self::new(Ok(io), generation, slots))
    }
    #[cfg(test)]
    pub(super) fn open(
        index: PathBuf,
        generation: String,
        slots: BTreeMap<(Id, usize), Action>,
    ) -> Self {
        let loader = HeldLoader::spawn().and_then(|mut io| {
            io.try_open(index, generation.clone(), BUDGET)?;
            Ok(io)
        });
        Self::new(loader, generation, slots)
    }

    fn new(
        loader: Result<HeldLoader, Error>,
        generation: String,
        slots: BTreeMap<(Id, usize), Action>,
    ) -> Self {
        #[cfg(test)]
        let stats = loader
            .as_ref()
            .ok()
            .and_then(HeldLoader::idle_stats)
            .unwrap_or_default();
        Self {
            slots,
            loader,
            generation,
            desired: None,
            pending: None,
            predicting: false,
            hints: Default::default(),
            active: None,
            failed: None,
            terminal: None,
            #[cfg(test)]
            stats,
        }
    }

    pub(super) fn select(&mut self, id: Option<Id>) {
        if self.desired != id {
            self.desired = id;
            if let Some(old) = self.active.take() {
                self.hints.save(old)
            }
            self.failed = None;
        }
        self.schedule();
    }

    // Coalesce rapid switches. A failed request stays failed until selection
    // changes. Do not reopen a broken catalog in the frame loop.
    fn schedule(&mut self) {
        if self.terminal.is_some() || self.failed.is_some() {
            return;
        }
        if let Some(id) = self.desired
            && self.active.is_none()
        {
            if let Some(item) = self.hints.take(id) {
                if item.item().id != id || item.generation() != self.generation {
                    self.terminal = Some(Error::Invalid("unexpected prefetched generation"));
                    return;
                }
                self.active = Some(item);
                return;
            }
            let Ok(io) = &mut self.loader else { return };
            if io.busy() {
                return;
            }
            match io.try_resident(id) {
                Ok(Some(item)) => {
                    if item.item().id != id || item.generation() != self.generation {
                        self.terminal = Some(Error::Invalid("unexpected resident held item"));
                        return;
                    }
                    #[cfg(test)]
                    {
                        self.stats = io.idle_stats().unwrap();
                    }
                    self.active = Some(item);
                }
                Ok(None) => {
                    // A foreground miss gets the whole evictable budget.
                    self.hints.release();
                    match io.try_request(id) {
                        Ok(()) => self.pending = Some(id),
                        Err(e) => self.failed = Some(e),
                    }
                }
                Err(e) => self.failed = Some(e),
            }
        } else {
            self.predict();
        }
    }

    pub(super) fn poll(&mut self) {
        let Ok(io) = &mut self.loader else { return };
        if !io.busy() {
            return;
        }
        let reply = match io.poll() {
            Ok(None) => return,
            other => other,
        };
        let request = self.pending.take();
        let predicting = std::mem::take(&mut self.predicting);
        match reply {
            Ok(Some(Reply::Opened(_stats))) if request.is_none() => {
                #[cfg(test)]
                {
                    self.stats = _stats;
                }
            }
            Ok(Some(Reply::Ready(l, _stats)))
                if Some(l.item().id) == request && l.generation() == self.generation =>
            {
                #[cfg(test)]
                {
                    self.stats = _stats;
                }
                if request == self.desired {
                    self.active = Some(l);
                } else {
                    self.hints.save(l);
                }
            }
            Err(e) if request.is_none() || matches!(e, Error::Stopped) => {
                // Keep the worker until Gear is destroyed outside the frame.
                self.terminal = Some(e);
            }
            Err(e) => {
                if let Some(id) = request {
                    self.hints.fail(id);
                }
                if request == self.desired {
                    // A speculative load may have failed while the previous
                    // item was pinned. Retry once as the foreground owner.
                    if predicting && matches!(e, Error::CacheBudget { .. }) {
                        self.hints.release();
                    } else {
                        self.failed = Some(e);
                    }
                }
            }
            _ => self.terminal = Some(Error::Invalid("unexpected held loader reply")),
        }
        self.schedule();
    }

    pub(super) fn error(&self) -> Option<&Error> {
        self.desired?;
        self.loader
            .as_ref()
            .err()
            .or(self.terminal.as_ref())
            .or(self.failed.as_ref())
    }

    pub(super) fn item(&self) -> Option<&HeldItem> {
        self.active.as_ref().map(Lease::item)
    }

    pub(super) fn sample(
        &self,
        model: &mut Model,
        phase: Option<(usize, f32)>,
        paged: bool,
    ) -> Result<HeldPose, Error> {
        let item = self
            .item()
            .filter(|item| item.id == model.kind)
            .ok_or(Error::MissingItem(model.kind))?;
        let (role, tick) = match phase {
            Some((slot, time)) => (
                *self
                    .slots
                    .get(&(model.kind, slot))
                    .ok_or(Error::Invalid("unbound moving item action"))?,
                f64::from(time),
            ),
            None => (Action::Rest, 0.),
        };
        item.sample_pose_into(
            role,
            tick,
            (!paged).then_some(model.shape.vertices.as_mut_slice()),
        )
    }
    pub(super) fn reject(&mut self, error: Error) {
        self.active = None;
        self.failed = Some(error);
    }
}
