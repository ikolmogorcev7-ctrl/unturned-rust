//! Two predictions reference the same cache as the visible item. The worker
//! still receives at most one command. Only selection can activate a lease.
use super::{Error, Id, Lease, Residency};

#[derive(Default)]
pub(super) struct Hints {
    ids: [Option<Id>; 2],
    leases: [Option<Lease>; 2],
    failed: [bool; 2],
}

impl Hints {
    fn update(&mut self, mut ids: [Option<Id>; 2]) {
        if ids[0] == ids[1] {
            ids[1] = None
        }
        if self.ids == ids {
            return;
        }
        let mut next = Self {
            ids,
            ..Self::default()
        };
        for (i, id) in ids.into_iter().enumerate() {
            if id.is_some()
                && let Some(j) = self.ids.iter().position(|&old| old == id)
            {
                next.leases[i] = self.leases[j].take();
                next.failed[i] = self.failed[j];
            }
        }
        *self = next;
    }
    pub(super) fn save(&mut self, item: Lease) {
        if let Some(i) = self.ids.iter().position(|&id| id == Some(item.item().id)) {
            self.leases[i] = Some(item);
            self.failed[i] = false;
        }
    }
    pub(super) fn fail(&mut self, id: Id) {
        if let Some(i) = self.ids.iter().position(|&k| k == Some(id)) {
            self.failed[i] = true
        }
    }
    pub(super) fn take(&mut self, id: Id) -> Option<Lease> {
        let i = self.ids.iter().position(|&k| k == Some(id))?;
        self.leases[i].take()
    }
    pub(super) fn release(&mut self) {
        self.leases = [None, None];
    }
}
impl Residency {
    pub(in super::super) fn prefetch(&mut self, hints: [Option<Id>; 2]) {
        self.hints.update(hints);
        self.schedule();
    }
    pub(super) fn predict(&mut self) {
        let Ok(io) = &mut self.loader else { return };
        if io.busy() {
            return;
        }
        // Pin both hits before lending the sole cache owner to the worker.
        let mut miss = None;
        for (i, id) in self.hints.ids.into_iter().enumerate() {
            let Some(id) = id else { continue };
            if Some(id) == self.desired || self.hints.leases[i].is_some() || self.hints.failed[i] {
                continue;
            }
            match io.try_resident(id) {
                Ok(Some(item)) if item.generation() == self.generation && item.item().id == id => {
                    self.hints.leases[i] = Some(item);
                }
                Ok(None) => {
                    miss.get_or_insert(id);
                }
                Ok(Some(_)) => {
                    self.terminal = Some(Error::Invalid("unexpected prefetched held item"));
                    return;
                }
                Err(_) => self.hints.failed[i] = true,
            }
        }
        if let Some(id) = miss {
            match io.try_request(id) {
                Ok(()) => {
                    self.pending = Some(id);
                    self.predicting = true;
                }
                Err(Error::Stopped) => self.terminal = Some(Error::Stopped),
                Err(_) => self.hints.fail(id),
            }
        }
    }
}
