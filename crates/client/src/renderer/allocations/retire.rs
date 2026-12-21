//! A bounded FIFO for resources whose last use is known on one monotone
//! submission stream. The caller supplies real completion, never frame age.
use std::{collections::VecDeque, fmt, mem::ManuallyDrop};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RetireError {
    Capacity,
    Full,
    Stale,
    OutOfOrder,
    #[cfg(test)]
    Overflow,
    Closed,
}

impl fmt::Display for RetireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Vulkan retirement: {self:?}")
    }
}
impl std::error::Error for RetireError {}

/// One owner, no waits and no internal synchronization. On shutdown call
/// drain_after_idle before dropping the device. An abandoned nonempty queue
/// deliberately leaks its pending owners rather than running destructors
/// against resources that the device may still be using.
#[must_use = "drain pending owners only after confirmed completion or device shutdown"]
pub(crate) struct Retire<T> {
    pending: VecDeque<(u64, ManuallyDrop<T>)>,
    capacity: usize,
    completed: u64,
    closed: bool,
}

impl<T> Retire<T> {
    pub(crate) fn new(capacity: usize) -> Result<Self, RetireError> {
        if capacity == 0 {
            return Err(RetireError::Capacity);
        }
        let mut pending = VecDeque::new();
        pending
            .try_reserve_exact(capacity)
            .map_err(|_| RetireError::Capacity)?;
        Ok(Self {
            pending,
            capacity,
            completed: 0,
            closed: false,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.pending.len()
    }
    #[cfg(test)]
    pub(crate) fn completed(&self) -> u64 {
        self.completed
    }

    /// The first submission is 1. Equal numbers are FIFO until completed.
    /// On any rejection the caller still owns the original resource.
    pub(crate) fn push(&mut self, submission: u64, item: T) -> Result<(), (RetireError, T)> {
        let reason = if self.closed {
            RetireError::Closed
        } else if submission <= self.completed {
            RetireError::Stale
        } else if self
            .pending
            .back()
            .is_some_and(|(last, _)| submission < *last)
        {
            RetireError::OutOfOrder
        } else if self.len() >= self.capacity {
            RetireError::Full
        } else {
            self.pending
                .push_back((submission, ManuallyDrop::new(item)));
            return Ok(());
        };
        Err((reason, item))
    }

    /// For callers deriving a submission number from a known base. No
    /// wrapping and no implicit assumption about frames in flight.
    #[cfg(test)]
    pub(crate) fn push_after(
        &mut self,
        base: u64,
        delta: u64,
        item: T,
    ) -> Result<(), (RetireError, T)> {
        match base.checked_add(delta) {
            Some(id) => self.push(id, item),
            None => Err((RetireError::Overflow, item)),
        }
    }

    /// Advance the confirmed high water mark. A repeated signal is harmless.
    /// Only remove one item at a time, so remaining owners survive unwinding.
    pub(crate) fn complete(
        &mut self,
        completed: u64,
        release: impl FnMut(T),
    ) -> Result<usize, RetireError> {
        if self.closed {
            return Err(RetireError::Closed);
        }
        if completed < self.completed {
            return Err(RetireError::Stale);
        }
        self.completed = completed;
        Ok(self.release_through(completed, release))
    }

    /// Terminal drain. The owner must first establish idle or device loss.
    /// This does not invent a completion value for an unsubmitted operation.
    pub(crate) fn drain_after_idle(&mut self, release: impl FnMut(T)) -> usize {
        self.closed = true;
        self.release_through(u64::MAX, release)
    }

    fn release_through(&mut self, completed: u64, mut release: impl FnMut(T)) -> usize {
        let before = self.len();
        while self.pending.front().is_some_and(|(id, _)| *id <= completed) {
            let (_, owner) = self.pending.pop_front().expect("checked nonempty FIFO");
            release(ManuallyDrop::into_inner(owner));
        }
        before - self.len()
    }
}
