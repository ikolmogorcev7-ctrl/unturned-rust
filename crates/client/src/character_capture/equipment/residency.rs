//! One held item drives hands, world, Inspect and emitters. The animation
//! clock is owned by the caller and never waits for a model.
use super::Model;
use crate::held_parts::{
    Action, Error, HeldItem, HeldPose,
    cache::{HeldLoader, Lease, Reply},
};
use native_engine::inventory::DefinitionId;
use std::{collections::BTreeMap, path::PathBuf};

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
    active: Option<Lease>,
    failed: Option<Error>,
    terminal: Option<Error>,
    #[cfg(test)]
    stats: crate::held_parts::cache::Stats,
}

impl Residency {
    pub(super) fn open(
        index: PathBuf,
        generation: String,
        slots: BTreeMap<(Id, usize), Action>,
    ) -> Self {
        let loader = HeldLoader::spawn().and_then(|mut io| {
            io.try_open(index, generation.clone(), BUDGET)?;
            Ok(io)
        });
        Self {
            slots,
            loader,
            generation,
            desired: None,
            pending: None,
            active: None,
            failed: None,
            terminal: None,
            #[cfg(test)]
            stats: Default::default(),
        }
    }

    pub(super) fn select(&mut self, id: Option<Id>) {
        if self.desired != id {
            self.desired = id;
            self.active = None;
            self.failed = None;
        }
        self.schedule();
    }

    // Coalesce rapid switches. A failed request stays failed until selection
    // changes. Do not reopen a broken catalog in the frame loop.
    fn schedule(&mut self) {
        if let Some(id) = self.desired
            && self.active.is_none()
            && self.failed.is_none()
            && self.terminal.is_none()
            && let Ok(io) = &mut self.loader
            && !io.busy()
        {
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
                Ok(None) => match io.try_request(id) {
                    Ok(()) => self.pending = Some(id),
                    Err(e) => self.failed = Some(e),
                },
                Err(e) => self.failed = Some(e),
            }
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
                }
            }
            Err(e) if request.is_none() || matches!(e, Error::Stopped) => {
                // Keep the worker until Gear is destroyed outside the frame.
                self.terminal = Some(e);
            }
            Err(e) => {
                if request == self.desired {
                    self.failed = Some(e);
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
